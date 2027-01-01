//! A single Dock window gallery, including the gap crossing, page transitions,
//! live close button hit targets and mouse capture. Windows retains only the
//! DWM registrations, captions and surfaces. No host call borrows this state.
use super::{ABSENT, Hover, Press, ResultKind, View, lens_dock_hover, lens_dock_preview_input};
use crate::dock::{
    Rect, Spring,
    bar::lens_dock_highlight,
    motion::{Preview, lens_dock_preview},
    paint::{Gallery, lens_dock_gallery},
};

const DELAY: u32 = 500;
const LEAVE: u32 = 285; // Allow for crossing the gap and a missed frame.
const SLOTS: usize = 5 * 3;

#[derive(Default, Clone, Copy)]
struct Pixels([i32; 4]);
impl Pixels {
    fn map(rect: Rect, unit: f32) -> Self {
        Self([rect.x, rect.y, rect.x + rect.w, rect.y + rect.h].map(|p| (p * unit).round() as i32))
    }
    fn contains(&self, x: i32, y: i32) -> bool {
        let [l, t, r, b] = self.0;
        l <= x && x < r && t <= y && y < b
    }
}
#[derive(Default, Clone, Copy)]
struct Slot {
    window: u64,
    body: Pixels,
    close: Pixels,
    highlight: Spring,
}

#[derive(Clone, Copy, PartialEq, Default)]
enum Phase {
    #[default]
    Rest,
    Open,
    Page,
    Fade,
}

#[derive(Default)]
pub struct Session {
    index: Option<usize>,
    pending: Option<usize>,
    leaving: bool,
    windows: Vec<u64>,
    slots: [Slot; SLOTS],
    page: usize,
    size: usize,
    press: Press,
    hot: u64,
    inking: bool,
    phase: Phase,
    start: f64,
    alpha: f64,
}
impl Session {
    fn transition(&mut self, phase: Phase, now: f64) {
        self.phase = phase;
        self.start = now;
    }
    fn highlight(&mut self, window: u64) -> bool {
        let change = self.hot != window && self.index.is_some();
        self.hot = window;
        self.inking |= change;
        change
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_gallery_new() -> Box<Session> {
    Box::default()
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_gallery_free(_: Box<Session>) {}

#[repr(C)]
pub struct Status {
    index: usize,
    fading: bool,
    busy: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_gallery_status(s: &Session) -> Status {
    Status {
        index: s.index.unwrap_or(ABSENT),
        fading: s.phase == Phase::Fade,
        busy: s.inking || s.phase != Phase::Rest,
    }
}

#[repr(C)]
pub struct Schedule {
    action: Hover,
    delay: u32,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_gallery_sync(
    s: &mut Session,
    hover: usize,
    kind: i32,
    running: bool,
    dragging: bool,
) -> Schedule {
    let mut action = lens_dock_hover(
        hover,
        kind,
        running,
        dragging,
        s.index.unwrap_or(ABSENT),
        s.pending.unwrap_or(ABSENT),
    );
    let delay = match action {
        Hover::Keep => {
            s.leaving = false;
            0
        }
        Hover::Leave if s.leaving => {
            action = Hover::Idle;
            0
        }
        Hover::Leave => {
            s.leaving = true;
            LEAVE
        }
        Hover::Schedule => DELAY,
        _ => 0,
    };
    Schedule { action, delay }
}

#[repr(i32)]
#[derive(PartialEq, Debug)]
pub enum Retire {
    Finish,
    Fade,
    Keep,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_gallery_hide(
    s: &mut Session,
    pending: usize,
    animated: bool,
    now: f64,
) -> Retire {
    s.pending = (pending != ABSENT).then_some(pending);
    s.index = None;
    s.press = Press::default();
    s.leaving = false;
    s.hot = 0;
    s.inking = false;
    if !animated {
        return Retire::Finish;
    }
    if s.phase == Phase::Fade {
        return Retire::Keep;
    }
    s.transition(Phase::Fade, now);
    Retire::Fade
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_gallery_finish(s: &mut Session) -> bool {
    // The next hover timer may already be armed while the old gallery fades.
    let fading = s.phase == Phase::Fade;
    *s = Session {
        pending: s.pending,
        ..Session::default()
    };
    fading
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_gallery_timeout(s: &mut Session, hover: usize, eligible: bool) -> usize {
    s.pending
        .take()
        .filter(|&i| eligible && hover == i)
        .unwrap_or(ABSENT)
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_gallery_leave_timeout(s: &mut Session, inside: bool) -> bool {
    std::mem::take(&mut s.leaving) && !inside
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_gallery_open(s: &mut Session, index: usize, windows: View<u64>) {
    *s = Session {
        index: Some(index),
        windows: windows.slice().to_vec(),
        ..Session::default()
    };
}

#[repr(C)]
pub struct Scene {
    layout: Gallery,
    highlights: [f32; SLOTS],
    rebuild: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_gallery_scene(
    s: &mut Session,
    width: f32,
    height: f32,
    unit: f32,
    closable: bool,
    highlight_only: bool,
) -> Scene {
    let layout = lens_dock_gallery(width, height, s.windows.len(), s.page);
    let visible = &s.windows[layout.begin..layout.begin + layout.count];
    let rebuild = !highlight_only
        || s.slots
            .iter()
            .enumerate()
            .any(|(i, slot)| slot.window != visible.get(i).copied().unwrap_or(0));
    if rebuild {
        s.slots.fill(Slot::default());
        s.press = Press::default();
    }
    s.size = layout.page_size;
    s.page = layout.page;
    for (i, &window) in visible.iter().enumerate() {
        let (body, close) = layout.card(i);
        let slot = &mut s.slots[i];
        slot.window = window;
        slot.body = Pixels::map(body, unit);
        slot.close = if closable {
            Pixels::map(close, unit)
        } else {
            Pixels::default()
        };
    }
    Scene {
        layout,
        highlights: s.slots.map(|slot| slot.highlight.value),
        rebuild,
    }
}

#[repr(i32)]
#[derive(PartialEq, Debug)]
pub enum Redraw {
    Idle,
    Paint,
    Present,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_gallery_tick(s: &mut Session, dt: f32, reduced: bool) -> Redraw {
    if s.inking {
        s.inking = false;
        for slot in s.slots.iter_mut().take_while(|v| v.window != 0) {
            s.inking |= lens_dock_highlight(&mut slot.highlight, slot.window == s.hot, dt, reduced);
        }
        Redraw::Paint
    } else if s.phase != Phase::Rest {
        Redraw::Present
    } else {
        Redraw::Idle
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_gallery_frame(
    s: &mut Session,
    now: f64,
    dpi: u32,
    edge: i32,
    reduced: bool,
    opening: bool,
) -> Preview {
    if opening {
        s.transition(Phase::Open, now);
    }
    let fading = s.phase == Phase::Fade;
    let frame = lens_dock_preview(
        now - s.start,
        s.alpha,
        dpi,
        edge,
        fading,
        s.phase == Phase::Page,
        s.phase != Phase::Rest && !reduced,
    );
    s.alpha = frame.alpha;
    if frame.done && !fading {
        s.phase = Phase::Rest;
    }
    frame
}

#[repr(C)]
pub struct Response {
    window: u64,
    action: ResultKind,
    leave_delay: u32,
    animate: bool,
    release: bool,
    handled: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_gallery_input(
    s: &mut Session,
    event: u32,
    x: i32,
    y: i32,
    buttons: u32,
    enabled: bool,
    now: f64,
) -> Response {
    let mut result = Response {
        window: 0,
        action: ResultKind::None,
        leave_delay: 0,
        animate: false,
        release: false,
        handled: true,
    };
    if event == 8 || s.index.is_none() {
        s.press = Press::default();
        result.release = true;
        return result;
    }
    if event == 7 {
        s.press = Press::default();
        s.leaving = true;
        result.release = true;
        result.leave_delay = LEAVE;
        result.animate = s.highlight(0);
        return result;
    }
    if event == 0 {
        s.leaving = false
    }
    let slot = s.slots.iter().find(|slot| slot.body.contains(x, y));
    let body = slot.map_or(0, |slot| slot.window);
    let close = slot
        .filter(|slot| slot.close.contains(x, y))
        .map_or(0, |slot| slot.window);
    // Win32 MK_RBUTTON and the opposite press invalidate a click.
    let middle = matches!(event, 3 | 4);
    let conflict = buttons & (2 | if middle { 1 } else { 16 }) != 0;
    let decision = lens_dock_preview_input(
        &mut s.press,
        event,
        body,
        close,
        conflict,
        enabled,
        s.page,
        s.size,
        s.windows.len(),
    );
    result.window = decision.window;
    result.action = decision.action;
    result.release = event == 2 || result.action == ResultKind::Cancel;
    result.handled = event != 3 || enabled;
    if event == 0 {
        result.animate = s.highlight(close)
    }
    if result.action == ResultKind::Page {
        s.inking = false;
        s.hot = 0;
        s.page = decision.page;
        s.transition(Phase::Page, now);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    fn open(s: &mut Session) {
        let ids = [21, 22, 23];
        lens_gallery_open(
            s,
            4,
            View {
                data: ids.as_ptr(),
                len: ids.len(),
            },
        );
        lens_gallery_scene(s, 450., 200., 1.25, true, false);
    }
    fn input(s: &mut Session, event: u32, x: i32) -> Response {
        lens_gallery_input(s, event, x, 10, 0, true, 2.)
    }
    #[test]
    fn schedule_survives_previous_fade_without_reviving_stale_timers() {
        let mut s = lens_gallery_new();
        open(&mut s);
        assert!(!lens_gallery_frame(&mut s, 1., 120, 0, false, true).done);
        let a = lens_gallery_frame(&mut s, 1.055, 120, 0, false, false).alpha;
        assert!(a > 0. && a < 1.);
        let next = lens_gallery_sync(&mut s, 5, 2, true, false);
        assert_eq!((next.action, next.delay), (Hover::Schedule, 500));
        assert_eq!(lens_gallery_hide(&mut s, 5, true, 1.055), Retire::Fade);
        assert_eq!(lens_gallery_hide(&mut s, 6, true, 1.075), Retire::Keep);
        assert_eq!(input(&mut s, 1, 240).action, ResultKind::None);
        let fading = lens_gallery_frame(&mut s, 1.1, 120, 0, false, false);
        assert_eq!(a, fading.alpha);
        assert!(lens_gallery_frame(&mut s, 1.16, 120, 0, false, false).done);
        assert!(lens_gallery_finish(&mut s));
        assert!(!lens_gallery_status(&s).busy);
        assert_eq!(lens_gallery_timeout(&mut s, 6, true), 6);
        assert_eq!(lens_gallery_timeout(&mut s, 6, true), ABSENT);
        lens_gallery_hide(&mut s, 1, false, 2.);
        assert_eq!(lens_gallery_timeout(&mut s, 2, true), ABSENT);
        lens_gallery_hide(&mut s, 1, false, 2.);
        assert_eq!(lens_gallery_timeout(&mut s, 1, false), ABSENT);
    }
    #[test]
    fn gap_grace_is_not_restarted_and_mouse_return_cancels_leave() {
        let mut s = Session::default();
        open(&mut s);
        assert_eq!(
            lens_gallery_sync(&mut s, ABSENT, -1, false, false).delay,
            285
        );
        assert_eq!(
            lens_gallery_sync(&mut s, ABSENT, -1, false, false).action,
            Hover::Idle
        );
        input(&mut s, 0, 240);
        assert!(!lens_gallery_leave_timeout(&mut s, false));
        assert_eq!(input(&mut s, 7, 0).leave_delay, 285);
        assert!(!lens_gallery_leave_timeout(&mut s, true));
        input(&mut s, 7, 0);
        assert!(lens_gallery_leave_timeout(&mut s, false));
        assert!(!lens_gallery_leave_timeout(&mut s, false));
    }
    #[test]
    fn close_is_half_open_cancelled_on_exit_and_never_falls_through() {
        let mut s = Session::default();
        open(&mut s);
        // 182*1.25 rounds up to 228. Right edge 208*1.25 is outside.
        for x in [228, 259] {
            assert_eq!(input(&mut s, 1, x).action, ResultKind::Capture);
            assert_eq!(input(&mut s, 2, x).window, 21);
            input(&mut s, 1, x);
            assert!(input(&mut s, 0, 260).release);
            assert_eq!(input(&mut s, 2, x).action, ResultKind::None);
        }
        input(&mut s, 1, 227);
        assert_eq!(input(&mut s, 2, 228).action, ResultKind::None);
        input(&mut s, 1, 260);
        assert_eq!(input(&mut s, 2, 260).action, ResultKind::Focus);
        input(&mut s, 1, 240);
        input(&mut s, 8, 0);
        assert_eq!(input(&mut s, 2, 240).action, ResultKind::None);
        for buttons in [2, 16] {
            lens_gallery_input(&mut s, 1, 240, 10, buttons, true, 1.);
            assert_eq!(input(&mut s, 2, 240).action, ResultKind::None);
        }
        assert!(!lens_gallery_input(&mut s, 3, 100, 10, 16, false, 1.).handled);
        assert_eq!(input(&mut s, 4, 100).window, 0);
        input(&mut s, 3, 100);
        assert_eq!(input(&mut s, 4, 100).window, 21);
        lens_gallery_scene(&mut s, 450., 200., 1.25, false, false);
        input(&mut s, 1, 240);
        assert_eq!(input(&mut s, 2, 240).action, ResultKind::Focus);
    }
    #[test]
    fn highlight_keeps_registrations_page_change_replaces_them() {
        let mut s = Session::default();
        open(&mut s);
        assert!(input(&mut s, 0, 240).animate);
        assert_eq!(lens_gallery_tick(&mut s, 0.01, false), Redraw::Paint);
        let scene = lens_gallery_scene(&mut s, 450., 200., 1.25, true, true);
        assert!(!scene.rebuild && scene.highlights[0] > 0. && scene.highlights[0] < 1.);
        assert_eq!(lens_gallery_tick(&mut s, 0.01, true), Redraw::Paint);
        assert_eq!(lens_gallery_tick(&mut s, 0.01, true), Redraw::Idle);
        input(&mut s, 1, 240);
        assert_eq!(input(&mut s, 6, 0).action, ResultKind::Page);
        let scene = lens_gallery_scene(&mut s, 450., 200., 1.25, true, false);
        assert!(scene.rebuild && scene.highlights[0] == 0.);
        assert_eq!(scene.layout.count, 1);
        assert_eq!(input(&mut s, 2, 240).action, ResultKind::None);
        assert_eq!(lens_gallery_tick(&mut s, 0.01, true), Redraw::Present);
        assert!(lens_gallery_frame(&mut s, 2., 120, 0, true, false).done);
        assert!(!lens_gallery_status(&s).busy);
        input(&mut s, 1, 240);
        assert_eq!(input(&mut s, 2, 240).window, 23);
        assert_eq!(input(&mut s, 6, 0).action, ResultKind::None);
    }
}

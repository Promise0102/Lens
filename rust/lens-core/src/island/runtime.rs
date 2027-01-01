//! A single scene order governs overlays, tab transitions and caption reveal.
//! The platform supplies the current clock and performs the requested effects.
use super::{
    motion::lens_island_reveal,
    navigation::{
        CLIPBOARD, FILES, HISTORY, HOME, RADAR, REMINDER, Tabs, lens_island_copy, lens_island_dots,
    },
    paint::*,
};
use std::ffi::c_void;

#[repr(u32)]
#[derive(PartialEq, Debug)]
pub enum Layer {
    Destinations,
    Notice,
    Compact,
    Workspace,
    Music,
    Reminder,
    History,
    Radar,
    Tools,
    Navigation,
}
#[repr(C)]
pub struct Scene {
    ctx: *mut c_void,
    layer: unsafe extern "C" fn(*mut c_void, Layer, f32, f32, f32, f32),
    tabs: Tabs,
    w: f32,
    h: f32,
    expansion: f32,
    tuck: f32,
    fade: f32,
    direction: i32,
    reveal: f32,
    copy_ink: f32,
    history_ink: f32,
    link: bool,
    copy: bool,
    notice: bool,
    detail: bool,
    expanded: bool,
    workspace: bool,
    en: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_scene(c: Canvas, s: &Scene) -> f32 {
    let draw = |layer, ink, slide| unsafe { (s.layer)(s.ctx, layer, s.w, s.h, ink, slide) };
    let bounds = rect(0., 0., s.w, s.h);
    if s.link {
        let alpha = ((s.expansion - 0.53) / 0.47).clamp(0., 1.) * s.fade.clamp(0., 1.);
        c.clip(bounds, || draw(Layer::Destinations, alpha, 0.));
        return s.reveal;
    }
    if s.copy {
        lens_island_copy(c, s.w, s.h, s.copy_ink, s.en);
        return s.reveal;
    }
    if s.notice && (s.detail || !s.expanded) {
        draw(Layer::Notice, 1., 0.);
        return s.reveal;
    }
    let r = lens_island_reveal(
        s.expansion,
        s.tuck,
        s.fade,
        s.direction,
        s.reveal,
        s.workspace,
        s.expanded,
    );
    draw(Layer::Compact, r.compact, 0.);
    let (layer, ink) = match s.tabs.page {
        HOME if s.workspace => (Layer::Workspace, r.content),
        REMINDER => (Layer::Reminder, r.content),
        HISTORY => (Layer::History, r.content * (0.64 + 0.36 * s.history_ink)),
        RADAR => (Layer::Radar, r.content),
        CLIPBOARD | FILES => (Layer::Tools, r.content),
        _ => (Layer::Music, r.content),
    };
    c.clip(bounds, || {
        c.clip(rect(0., 30., s.w, (s.h - 30.).max(0.)), || {
            c.offset(r.slide, 0.);
            draw(layer, ink, r.slide);
            c.offset(0., 0.);
        })
    });
    if s.expanded && !s.detail {
        draw(Layer::Navigation, r.navigation, 0.);
    }
    if s.expansion > 0.9 && s.tabs.page != HISTORY {
        lens_island_dots(c, s.tabs, s.w, s.h, r.content);
    }
    r.workspace
}

#[repr(C)]
#[derive(Default)]
pub struct Timer {
    now: u64,
    start: u64,
    exit: u64,
    arrival_age: f64,
    arrivals: u32,
    page: u32,
    link: bool,
    captured: bool,
    expanded: bool,
    animating: bool,
    escape: bool,
    balanced: bool,
    blocked: bool,
    fullscreen: bool,
    suppressed: bool,
    visible: bool,
    flip: bool,
    flipping: bool,
    finished: bool,
    pulse: bool,
    caption: bool,
    changed: bool,
    may_open: bool,
    may_close: bool,
    notice: bool,
    message: bool,
    detail: bool,
    hovered: bool,
}
#[repr(u32)]
#[derive(Default, PartialEq, Debug)]
pub enum Effect {
    #[default]
    None,
    Tick,
    QuietTick,
    ClockTick,
    Frame,
    Expand,
    Collapse,
    Animate,
    Idle,
    Exit,
    Content,
    StopFlip,
    ClearCopy,
    Retry,
    ClearArrival,
    ClearStage,
    CancelDrag,
    MoveDrag,
    CloseLink,
    StopMessage,
    Dismiss,
}
#[repr(C)]
#[derive(Default)]
pub struct Plan {
    effect: Effect,
    rearm: u32,
    kill: bool,
    place: bool,
}
#[repr(C)]
pub struct Message {
    enter: f32,
    leave: f32,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_message(now: u64, start: u64, exit: u64) -> Message {
    let t = |at: u64, span: f32| ((now.saturating_sub(at) as f32) / span).min(1.);
    Message {
        enter: if start == 0 { 1. } else { t(start, 335.) },
        leave: if exit == 0 { 0. } else { t(exit, 155.) },
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_timer(id: usize, s: &Timer) -> Plan {
    use Effect::*;
    let mut p = Plan::default();
    let files = s.expanded && s.page == FILES;
    p.kill = matches!(id, 3 | 4 | 6 | 7 | 12 | 14 | 16);
    match id {
        1 if s.balanced && (s.blocked || s.fullscreen && !s.expanded && !s.suppressed) => {
            p.effect = if s.visible && !s.suppressed {
                ClockTick
            } else {
                QuietTick
            };
        }
        1 => p.effect = Tick,
        2 => p.effect = Frame,
        3 if s.may_open => p.effect = Expand,
        4 if s.may_close => p.effect = Collapse,
        5 if !s.finished && s.pulse && s.changed => p.effect = Animate,
        5 => p.place = !s.animating && (s.finished || s.pulse || s.caption),
        6 => p.effect = Idle,
        7 if s.detail && s.message => {}
        7 if s.hovered && s.notice && !s.message => p.rearm = 2500,
        7 => p.effect = Exit,
        8 => p.effect = Content,
        9 => {
            if !s.flip || !s.flipping {
                p.effect = StopFlip;
            }
            p.place = s.flip && !s.animating;
        }
        11 if !s.captured => {
            p.kill = true;
            p.effect = ClearCopy;
        }
        12 => p.effect = Retry,
        13 => {
            // Finish the last staggered icon even when over six files arrive.
            let deadline = (0.28 + 0.025 * f64::from(s.arrivals.saturating_sub(1))).max(0.42);
            if s.arrival_age < 0. || s.arrival_age >= deadline {
                p.effect = ClearArrival;
                p.kill = true;
            }
            p.place = files && !s.animating;
        }
        14 => {
            p.effect = ClearStage;
            p.place = files && !s.animating;
        }
        15 if s.escape => p.effect = CancelDrag,
        15 => {
            p.kill = !s.expanded || !matches!(s.page, FILES | CLIPBOARD);
            p.place = !p.kill && !s.animating;
            if !p.kill {
                p.effect = MoveDrag;
            }
        }
        16 if s.link => p.effect = CloseLink,
        17 if !s.message || s.detail => p.effect = StopMessage,
        17 => {
            let motion = lens_island_message(s.now, s.start, s.exit);
            if motion.leave >= 1. {
                p.effect = Dismiss;
            } else {
                if s.exit == 0 && motion.enter >= 1. {
                    p.effect = StopMessage;
                }
                p.place = !s.animating && s.visible && !s.suppressed;
            }
        }
        _ => {}
    }
    p
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn silent_ticks_keep_reminders_alive_but_do_not_poll_hidden_surfaces() {
        let mut s = Timer {
            balanced: true,
            fullscreen: true,
            visible: true,
            ..Default::default()
        };
        assert_eq!(lens_island_timer(1, &s).effect, Effect::ClockTick);
        s.blocked = true;
        s.visible = false;
        assert_eq!(lens_island_timer(1, &s).effect, Effect::QuietTick);
        s.balanced = false;
        assert_eq!(lens_island_timer(1, &s).effect, Effect::Tick);
        s.pulse = true;
        s.changed = true;
        assert_eq!(lens_island_timer(5, &s).effect, Effect::Animate);
        s.animating = true;
        s.finished = true;
        assert!(!lens_island_timer(5, &s).place);
    }
    #[test]
    fn press_and_detail_pause_expiry_and_the_last_message_frame_commits() {
        let mut s = Timer {
            captured: true,
            notice: true,
            hovered: true,
            ..Default::default()
        };
        assert!(!lens_island_timer(11, &s).kill);
        assert_eq!(lens_island_timer(7, &s).rearm, 2500);
        s.message = true;
        s.detail = true;
        assert_eq!(lens_island_timer(7, &s).effect, Effect::None);
        s.detail = false;
        s.start = 1;
        s.now = 336;
        s.visible = true;
        let p = lens_island_timer(17, &s);
        assert!(p.place);
        assert_eq!(p.effect, Effect::StopMessage);
        s.exit = 336;
        s.now = 491;
        assert_eq!(lens_island_timer(17, &s).effect, Effect::Dismiss);
        s.arrivals = 32;
        s.arrival_age = 0.45;
        assert!(!lens_island_timer(13, &s).kill);
        s.arrival_age = 1.06;
        assert!(lens_island_timer(13, &s).kill);
    }
    #[test]
    fn link_and_copy_block_lower_layers_and_animation_clip_is_balanced() {
        use super::super::paint::probe::Probe;
        unsafe extern "C" fn layer(ctx: *mut c_void, l: Layer, _: f32, _: f32, _: f32, _: f32) {
            unsafe { &mut *ctx.cast::<Vec<Layer>>() }.push(l);
        }
        let mut log: Vec<Layer> = Vec::new();
        let mut s = Scene {
            ctx: (&mut log as *mut Vec<Layer>).cast(),
            layer,
            tabs: Tabs::default(),
            w: 360.,
            h: 202.,
            expansion: 1.,
            tuck: 0.,
            fade: 0.7,
            direction: 1,
            reveal: 0.,
            copy_ink: 1.,
            history_ink: 1.,
            link: true,
            copy: true,
            notice: true,
            detail: true,
            expanded: true,
            workspace: true,
            en: false,
        };
        let mut p = Probe::default();
        lens_island_scene(p.canvas(), &s);
        assert_eq!(log, [Layer::Destinations]);
        log.clear();
        s.link = false;
        lens_island_scene(p.canvas(), &s);
        assert!(log.is_empty());
        s.copy = false;
        lens_island_scene(p.canvas(), &s);
        assert_eq!(log, [Layer::Notice]);
        log.clear();
        s.detail = false;
        lens_island_scene(p.canvas(), &s);
        assert_eq!(log, [Layer::Compact, Layer::Workspace, Layer::Navigation]);
        assert_eq!(p.depth, 0);
    }
}

/// A preview uses its own render surface. A hidden panel should neither spawn
/// its first sampler nor repaint in response to a buffered sample.
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct MeterView {
    preview: bool,
    window: bool,
    visible: bool,
    compact_meter: bool,
    expanded_meter: bool,
    expanded: bool,
    system_page: bool,
    obscured: bool,
}
#[repr(u32)]
#[derive(PartialEq, Debug)]
enum Sampling {
    Release,
    Sleep,
    Sample,
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_sampling(view: &MeterView) -> Sampling {
    if view.preview {
        return Sampling::Sample;
    }
    if !view.window || !(view.compact_meter || view.expanded_meter) {
        return Sampling::Release;
    }
    let showing = if view.expanded {
        view.system_page && view.expanded_meter
    } else {
        view.compact_meter
    };
    if view.visible && showing && !view.obscured {
        Sampling::Sample
    } else {
        Sampling::Sleep
    }
}

#[test]
fn meters_only_run_for_a_visible_card_or_a_preview() {
    use Sampling::*;
    let mut v = MeterView {
        window: true,
        visible: true,
        expanded_meter: true,
        ..Default::default()
    };
    assert_eq!(lens_island_sampling(&v), Sleep);
    v.expanded = true;
    assert_eq!(lens_island_sampling(&v), Sleep);
    v.system_page = true;
    assert_eq!(lens_island_sampling(&v), Sample);
    v.obscured = true;
    assert_eq!(lens_island_sampling(&v), Sleep);
    v.expanded = false;
    v.compact_meter = true;
    assert_eq!(lens_island_sampling(&v), Sleep);
    v.obscured = false;
    assert_eq!(lens_island_sampling(&v), Sample);
    v.visible = false;
    assert_eq!(lens_island_sampling(&v), Sleep);
    v.window = false;
    assert_eq!(lens_island_sampling(&v), Release);
    v.preview = true;
    assert_eq!(lens_island_sampling(&v), Sample);
    assert_eq!(
        lens_island_sampling(&MeterView {
            window: true,
            visible: true,
            ..Default::default()
        }),
        Release
    );
}

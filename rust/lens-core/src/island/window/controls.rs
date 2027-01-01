use super::{Bytes, Text};
use std::ffi::c_void;

#[repr(C)]
#[derive(Default)]
pub(in crate::island) struct Queue {
    pub(in crate::island) expires: [u64; 10],
    pub(in crate::island) transient: u32,
    pub(in crate::island) count: u32,
    pub(in crate::island) clear: bool,
    pub(in crate::island) window: bool,
    pub(in crate::island) suppressed: bool,
}
#[repr(C)]
pub(in crate::island) struct Advance {
    pub(in crate::island) discard: u32,
    pub(in crate::island) show: bool,
}
pub(in crate::island) fn lens_island_advance_notices(
    q: &Queue,
    ctx: *mut c_void,
    clock: extern "C" fn() -> u64,
    allowed: extern "C" fn(*mut c_void) -> bool,
) -> Advance {
    let count = q.count.min(q.expires.len() as u32);
    if q.clear {
        return Advance {
            discard: count,
            show: false,
        };
    }
    let mut discard = 0;
    while discard < count && q.transient & (1 << discard) != 0 {
        // Ordinary reminders are never aged out. Preserve short-circuiting so
        // an expired row cannot initiate a desktop access query.
        if q.expires[discard as usize] > clock() && allowed(ctx) {
            break;
        }
        discard += 1;
    }
    Advance {
        discard,
        show: discard < count && q.window && !q.suppressed,
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_limit_notice(raw: Text, limit: usize) -> usize {
    let n = raw.size.min(limit);
    if n > 0 && (0xd800..=0xdbff).contains(&raw.view()[n - 1]) {
        n - 1
    } else {
        n
    }
}
#[repr(u32)]
pub(in crate::island) enum Delivery {
    Reject,
    Queue,
    Show,
}
pub(in crate::island) fn lens_island_deliver(
    visible: bool,
    transient: bool,
    same: bool,
    count: usize,
) -> Delivery {
    if visible && (transient || !same) {
        if count >= 10 {
            Delivery::Reject
        } else {
            Delivery::Queue
        }
    } else {
        Delivery::Show
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_detail(
    transient: bool,
    activate: bool,
    message: bool,
    voice: bool,
    detail: bool,
) -> bool {
    transient && (!activate || message) && !voice && !detail
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_history_icon(key: Bytes, update: bool) -> u32 {
    if update {
        return 1;
    }
    match key.string() {
        "update" => 1,
        "todo" => 2,
        "pomodoro" => 3,
        "countdown" => 4,
        _ => 0,
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_file_allowed(len: usize) -> bool {
    (1..=32760).contains(&len)
}
#[repr(u32)]
#[derive(Debug, PartialEq)]
enum Stage {
    Skip,
    Existing,
    Add,
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_stage(count: usize, duplicate: bool) -> Stage {
    if duplicate {
        Stage::Existing
    } else if count >= 32 {
        Stage::Skip
    } else {
        Stage::Add
    }
}
#[repr(C)]
struct Staged {
    offset: usize,
    feedback: u32,
    timer: u32,
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_arrival(
    count: usize,
    columns: usize,
    arrived: bool,
    paths: usize,
) -> Staged {
    Staged {
        offset: if arrived {
            count.saturating_sub(columns)
        } else {
            0
        },
        feedback: paths as u32,
        timer: 1800,
    }
}
#[repr(u32)]
#[derive(Debug, PartialEq)]
enum File {
    Ignore,
    Open,
    Copy,
    Cut,
    Remove,
    Clear,
    All,
    One,
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_file_action(
    index: usize,
    count: usize,
    remove: bool,
    exists: bool,
) -> File {
    if index >= count {
        File::Ignore
    } else if remove || !exists {
        File::Remove
    } else {
        File::Open
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_file_menu(
    command: u32,
    enabled: bool,
    current: bool,
    batch: bool,
    count: usize,
) -> File {
    if !enabled || !current {
        return File::Ignore;
    }
    match (batch, command) {
        (false, 1) => File::Open,
        (false, 2) => File::Copy,
        (false, 3) => File::Cut,
        (false, 4) => File::Remove,
        (true, 1) if count > 0 => File::All,
        (true, 2) => File::Clear,
        (true, 100..) if ((command - 100) as usize) < count => File::One,
        _ => File::Ignore,
    }
}
#[repr(C)]
struct Feedback {
    expanded: bool,
    popup: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_copy_feedback(expanded: bool, automatic: bool, notice: bool) -> Feedback {
    Feedback {
        expanded,
        popup: !expanded && automatic && !notice,
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_tool_width(
    panel: f32,
    canvas: f32,
    work: i32,
    dpi: u32,
    scale: f32,
) -> f32 {
    let available = if work < 0 {
        canvas
    } else {
        (work as f32 * 96. / (dpi as f32 * scale) - 24.).max(280.)
    };
    panel.min(available.min(canvas))
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_preview_scale(scale: f32, width: f32, height: f32) -> f32 {
    scale.min(936. / width.max(1.)).min(284. / height.max(1.))
}
#[repr(C)]
struct Display {
    link: bool,
    visible: bool,
    suppressed: bool,
    expanded: bool,
    notice: bool,
    detail: bool,
    sample: bool,
    tucked: bool,
    music: bool,
    flip: bool,
    has_clock: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_flip_visible(s: Display) -> bool {
    !s.link
        && s.visible
        && !s.suppressed
        && s.expanded
        && !s.notice
        && !s.detail
        && !s.sample
        && !s.tucked
        && s.music
        && s.flip
        && s.has_clock
}
#[repr(C)]
#[derive(Default)]
struct Activity {
    manual: u64,
    automatic: u64,
}
#[repr(C)]
struct Idle {
    delay: u32,
    idle: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_idle(s: &Activity, now: u64, auto_hide: bool) -> Idle {
    let until = s.manual.max(s.automatic);
    Idle {
        delay: if auto_hide && until > now {
            ((until - now) as u32).wrapping_add(20)
        } else {
            0
        },
        idle: auto_hide && now >= until,
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_activity(
    s: &mut Activity,
    now: u64,
    hold: u64,
    automatic: bool,
    enabled: bool,
) -> bool {
    if automatic && !enabled {
        return false;
    }
    let deadline = if automatic {
        &mut s.automatic
    } else {
        &mut s.manual
    };
    *deadline = (*deadline).max(now.wrapping_add(hold));
    true
}
#[repr(C)]
struct FeedbackInput {
    now: f64,
    until: f64,
    duration: f64,
    speed: u32,
    window: bool,
    visible: bool,
    suppressed: bool,
    sample: bool,
    motion: bool,
    balanced: bool,
}
#[repr(C)]
struct Animation {
    start: f64,
    until: f64,
    timer: u32,
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_animation_start(s: &FeedbackInput) -> Animation {
    if !s.window || !s.visible || s.suppressed || s.sample || !s.motion || s.balanced {
        return Animation {
            start: -1.,
            until: s.until,
            timer: 0,
        };
    }
    let end = s.now + super::super::timing::lens_island_duration(s.speed, s.duration);
    Animation {
        start: s.now,
        until: s.until.max(end),
        timer: if s.now >= s.until { 15 } else { 0 },
    }
}
#[repr(C)]
struct Style {
    shape: u32,
    size: u32,
    material: u32,
    face: u32,
    font: u32,
    delay: u32,
    hide: bool,
    time: bool,
    hover: bool,
}
#[repr(C)]
struct Change {
    collapse: u32,
    reveal: bool,
    sync: bool,
    reset: bool,
    detach: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_style_change(
    old: Style,
    next: Style,
    by_hover: bool,
    expanded: bool,
    hovered: bool,
) -> Change {
    let reveal = next.hide && !old.hide
        || old.shape != next.shape
        || old.size != next.size
        || old.material != next.material
        || old.time != next.time
        || old.face != next.face
        || old.font != next.font;
    let sync = old.hover != next.hover || old.delay != next.delay;
    let reset = sync && !next.hover && by_hover;
    Change {
        collapse: if reset && expanded && !hovered {
            3500
        } else {
            0
        },
        reveal,
        sync,
        reset,
        detach: old.material == 3 && next.material != 3,
    }
}
#[repr(C)]
struct Preview {
    width: u32,
    height: u32,
    radius: f32,
    mix: f32,
    offset: f32,
    scale: f32,
    valid: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_preview_frame(
    width: f32,
    height: f32,
    dpi: u32,
    radius: f32,
    scale: f32,
    shape: f32,
    bitmap_width: u32,
    bitmap_height: u32,
) -> Preview {
    let px = |v: f32| (v * dpi as f32 / 96.).round() as u32;
    let (width, height) = (px(width), px(height));
    let mix = shape.clamp(0., 1.);
    Preview {
        width,
        height,
        radius: radius * scale,
        mix,
        offset: 8. * scale * (1. - mix),
        scale: dpi as f32 / 96.,
        valid: width <= bitmap_width && height <= bitmap_height,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn manual_and_automatic_holds_do_not_shorten_each_other() {
        let mut s = Activity::default();
        assert!(lens_island_activity(&mut s, 1, 3000, false, false));
        assert!(!lens_island_activity(&mut s, 1, 5000, true, false));
        assert_eq!(lens_island_idle(&s, 1001, true).delay, 2020);
        assert!(lens_island_activity(&mut s, 1, 5000, true, true));
        assert!(!lens_island_idle(&s, 3001, true).idle);
        assert!(lens_island_idle(&s, 5001, true).idle);
        assert!(!lens_island_idle(&s, 5001, false).idle);
        let exact = lens_island_preview_frame(100., 200., 144, 22., 1.5, 0.25, 150, 300);
        assert!(exact.valid && exact.offset == 9. && exact.radius == 33.);
        assert!(!lens_island_preview_frame(100., 200., 144, 22., 1.5, 0.25, 149, 300).valid);
    }
    extern "C" fn clock() -> u64 {
        100
    }
    extern "C" fn allowed(_: *mut c_void) -> bool {
        true
    }
    extern "C" fn denied(_: *mut c_void) -> bool {
        false
    }
    #[test]
    fn expired_prefix_stops_at_an_ordinary_reminder_even_when_blocked() {
        let mut q = Queue {
            transient: 0b1011,
            count: 4,
            window: true,
            ..Queue::default()
        };
        q.expires[0] = 100;
        q.expires[1] = 101;
        let permit = lens_island_advance_notices(&q, std::ptr::null_mut(), clock, allowed);
        assert!(permit.discard == 1 && permit.show);
        q.suppressed = true;
        let blocked = lens_island_advance_notices(&q, std::ptr::null_mut(), clock, denied);
        assert!(blocked.discard == 2 && !blocked.show);
        q.clear = true;
        assert_eq!(
            lens_island_advance_notices(&q, std::ptr::null_mut(), clock, allowed).discard,
            4
        );
    }
    #[test]
    fn stale_menu_and_out_of_bounds_rows_are_inert() {
        assert_eq!(lens_island_file_action(4, 4, false, false), File::Ignore);
        assert_eq!(lens_island_file_action(3, 4, false, false), File::Remove);
        assert_eq!(
            lens_island_file_menu(103, true, false, true, 4),
            File::Ignore
        );
        assert_eq!(
            lens_island_file_menu(104, true, true, true, 4),
            File::Ignore
        );
        assert_eq!(lens_island_file_menu(103, true, true, true, 4), File::One);
        assert_eq!(lens_island_stage(32, true), Stage::Existing);
        assert_eq!(lens_island_stage(32, false), Stage::Skip);
    }
}

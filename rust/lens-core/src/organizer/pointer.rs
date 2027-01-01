//! Organizer pointer and timer policy. The host supplies Win32 drag and
//! double-click metrics, positions in DIPs, and the actual hit-test result.
use super::{
    ffi::View,
    view::{NONE, Point},
};
use crate::dock::Rect;
const EMPTY: i32 = 0;
const ITEM: i32 = 1;
const TITLE: i32 = 2;
const TAB: i32 = 4;
const HEADER: i32 = 5;
const HOLD: u32 = 350;
fn header(k: i32) -> bool {
    matches!(k, TITLE | TAB | HEADER)
}

#[repr(C)]
struct Insertion {
    index: usize,
    hint: i32,
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_insert_tab(
    p: Point,
    strip: Rect,
    tabs: View<Rect>,
    inside: bool,
    merge: bool,
) -> Insertion {
    let valid = inside
        && p.y >= strip.y - 12.
        && p.y < strip.y + strip.h + 12.
        && p.x >= strip.x - 12.
        && p.x < strip.x + strip.w + 12.;
    let index = if valid {
        tabs.slice().iter().filter(|t| t.x + t.w / 2. < p.x).count()
    } else {
        NONE
    };
    Insertion {
        index,
        hint: if merge {
            3
        } else if valid {
            0
        } else if inside {
            1
        } else {
            2
        },
    }
}

#[repr(u32)]
#[derive(Debug, PartialEq)]
enum Wheel {
    Ignore,
    Back,
    Next,
    Tabs,
    Items,
}
#[repr(C)]
struct Scroll {
    action: Wheel,
    offset: f32,
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_wheel(
    strip: Rect,
    p: Point,
    tabs: bool,
    lifted: bool,
    collapsed: bool,
    delta: i32,
    offset: Point,
    max: Point,
) -> Scroll {
    let adjust =
        |v: f32, step: f32, limit: f32| (v - delta as f32 / 120. * step).clamp(0., limit.max(0.));
    if tabs && strip.inside(p.x, p.y) {
        if lifted {
            return Scroll {
                action: Wheel::Tabs,
                offset: adjust(offset.x, 60., max.x),
            };
        }
        Scroll {
            action: if delta == 0 {
                Wheel::Ignore
            } else if delta > 0 {
                Wheel::Back
            } else {
                Wheel::Next
            },
            offset: offset.x,
        }
    } else if collapsed {
        Scroll {
            action: Wheel::Ignore,
            offset: offset.y,
        }
    } else {
        Scroll {
            action: Wheel::Items,
            offset: adjust(offset.y, 90., max.y),
        }
    }
}

#[repr(C)]
struct Press {
    hold: u32,
    clear: bool,
    close_search: bool,
    consume: bool,
    marquee: bool,
    title: bool,
    collapse: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_press(
    kind: i32,
    search: bool,
    tabs: usize,
    inside: bool,
    collapsed: bool,
    modified: bool,
    selected: bool,
) -> Press {
    let consume = kind == EMPTY && search;
    let clear = consume || header(kind);
    Press {
        hold: if kind == TAB && tabs > 1 { HOLD } else { 0 },
        clear,
        close_search: clear && search,
        consume,
        marquee: kind == EMPTY && !consume && inside && !collapsed,
        title: matches!(kind, TITLE | TAB),
        collapse: kind == ITEM && !modified && selected,
    }
}

#[repr(u32)]
#[derive(Debug, PartialEq)]
enum Drag {
    Wait,
    Move,
    Cancel,
    Start,
    Continue,
    Lift,
}
#[repr(C)]
struct Movement {
    tabs: usize,
    kind: i32,
    elapsed: u32,
    dpi: u32,
    dx: i32,
    dy: i32,
    sx: i32,
    sy: i32,
    lifted: bool,
    locked: bool,
    filtered: bool,
    dragging: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_move_pointer(m: &Movement) -> Drag {
    if m.kind == TAB && m.lifted {
        return Drag::Lift;
    }
    let (sx, sy) = if m.kind == TAB && m.tabs > 1 && m.elapsed < HOLD {
        let px = ((if m.dpi == 0 { 96 } else { m.dpi } as i64) * 10 + 48) / 96;
        (px as i32, px as i32)
    } else {
        (m.sx, m.sy)
    };
    if m.kind == EMPTY || (m.dx.saturating_abs() <= sx && m.dy.saturating_abs() <= sy) {
        return Drag::Wait;
    }
    if header(m.kind) {
        return if m.locked { Drag::Cancel } else { Drag::Move };
    }
    if m.kind == ITEM && !m.filtered && !m.dragging {
        Drag::Start
    } else {
        Drag::Continue
    }
}

#[repr(C)]
#[derive(Default)]
struct Click {
    kind: i32,
    now: u32,
    last: u32,
    timeout: u32,
    dx: i32,
    dy: i32,
    sx: i32,
    sy: i32,
    native: bool,
    moved: bool,
    matched: bool,
    same: bool,
    collapsed: bool,
    other: bool,
    collapse: bool,
    modified: bool,
}
#[repr(u32)]
#[derive(Debug, PartialEq)]
enum Action {
    Pass,
    Ignore,
    Focus,
    Open,
    Edit,
    Activate,
    Expand,
}
#[repr(C)]
#[derive(Debug)]
struct Result {
    action: Action,
    remember: bool,
    select: bool,
    activate: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_click(c: &Click) -> Result {
    use Action::*;
    let mut r = Result {
        action: Ignore,
        remember: false,
        select: false,
        activate: false,
    };
    let tab = c.kind == TAB && c.other;
    if c.native {
        r.action = match c.kind {
            ITEM if c.modified => Focus,
            ITEM => Open,
            TITLE | TAB => Edit,
            _ => Pass,
        };
        r.activate = tab;
        return r;
    }
    if c.moved || !c.matched {
        return r;
    }
    if c.collapsed && header(c.kind) {
        r.action = Expand;
        r.activate = tab;
        return r;
    }
    r.select = c.kind == ITEM && c.collapse;
    if (c.kind == ITEM && c.modified) || c.kind == HEADER {
        return r;
    }
    let twice = c.last != 0
        && c.same
        && c.now.wrapping_sub(c.last) <= c.timeout
        && c.dx.saturating_abs() <= c.sx
        && c.dy.saturating_abs() <= c.sy;
    r.remember = tab || !twice;
    if tab {
        r.action = Activate;
    } else if twice {
        r.action = match c.kind {
            ITEM => Open,
            TITLE | TAB => Edit,
            _ => Ignore,
        };
    }
    r
}

#[repr(C)]
struct Tip {
    kind: i32,
    names: bool,
    pressed: bool,
    marquee: bool,
    dropping: bool,
    editor: bool,
    menu: bool,
    captured: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_can_tip(t: &Tip) -> bool {
    !t.pressed
        && !t.marquee
        && !t.dropping
        && !t.editor
        && !t.menu
        && !t.captured
        && (matches!(t.kind, TITLE | TAB) || t.kind == ITEM && t.names)
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_pointer_hit(
    kind: i32,
    folding: bool,
    collapsed: bool,
    inside: bool,
) -> i32 {
    if (folding && kind != TAB) || (kind == EMPTY && (collapsed || !inside)) {
        HEADER
    } else {
        kind
    }
}

#[repr(C)]
struct Retry {
    interval: u32,
    attempts: u32,
    poll: bool,
    stop: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_icon_retry(
    visible: bool,
    missing: bool,
    stopping: bool,
    armed: bool,
    tick: bool,
    checks: u32,
) -> Retry {
    let poll = tick && armed && visible && missing;
    let attempts = if tick {
        checks.saturating_add(u32::from(poll))
    } else {
        0
    };
    let stop = if tick {
        armed && (!poll || attempts >= 7)
    } else {
        !visible || !missing || stopping
    };
    Retry {
        interval: if !tick && !stop && !armed { 5100 } else { 0 },
        attempts,
        poll,
        stop,
    }
}

#[repr(u32)]
#[derive(PartialEq, Debug)]
enum Fold {
    Stay,
    Finish,
    Strip,
    Previous,
    Live,
}
#[repr(C)]
struct FoldPlan {
    target: Fold,
    from: f32,
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_fold_plan(
    reduced: bool,
    visible: bool,
    fold: bool,
    previous: bool,
    folding: bool,
    progress: f32,
) -> FoldPlan {
    let from = if previous && !folding { 0. } else { progress };
    let target = if reduced || !visible {
        Fold::Finish
    } else if fold == previous {
        Fold::Stay
    } else if from == if fold { 0. } else { 1. } {
        Fold::Finish
    } else if fold {
        Fold::Strip
    } else if folding {
        Fold::Previous
    } else {
        Fold::Live
    };
    FoldPlan { target, from }
}

#[unsafe(no_mangle)]
extern "C" fn lens_organizer_radius(
    w: f32,
    h: f32,
    collapsed: bool,
    folding: bool,
    unfold: f32,
) -> f32 {
    if collapsed && !folding {
        10.
    } else {
        let expanded = (w * 0.064705882353).min(h * 0.061111111111).max(22.);
        10. + (expanded - 10.) * unfold
    }
}

const _: () = {
    assert!(size_of::<Insertion>() == 16 && size_of::<Scroll>() == 8 && size_of::<Press>() == 12);
    assert!(
        size_of::<Movement>() == 40
            && size_of::<Click>() == 40
            && size_of::<Result>() == 8
            && size_of::<Tip>() == 12
    );
    assert!(size_of::<Retry>() == 12 && size_of::<FoldPlan>() == 8);
};

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn folding_reverses_the_last_frame_and_icon_retry_stops_at_seven() {
        assert_eq!(
            lens_organizer_fold_plan(true, true, true, false, false, 1.).target,
            Fold::Finish
        );
        let open = lens_organizer_fold_plan(false, true, false, true, true, 0.3);
        assert_eq!((open.target, open.from), (Fold::Previous, 0.3));
        let from_strip = lens_organizer_fold_plan(false, true, false, true, false, 1.);
        assert_eq!((from_strip.target, from_strip.from), (Fold::Live, 0.));
        assert_eq!(
            lens_organizer_icon_retry(true, true, false, false, false, 0).interval,
            5100
        );
        for n in 0..7 {
            let tick = lens_organizer_icon_retry(true, true, false, true, true, n);
            assert!(tick.poll);
            assert_eq!(tick.stop, n == 6);
        }
        assert!(lens_organizer_icon_retry(false, true, false, true, true, 0).stop);
        assert_eq!(lens_organizer_radius(400., 392., true, false, 1.), 10.);
    }
    #[test]
    fn lifted_tab_slop_and_strip_scroll_respect_dpi_and_half_open_bounds() {
        let mut m = Movement {
            tabs: 2,
            kind: TAB,
            elapsed: 349,
            dpi: 144,
            dx: 15,
            dy: -15,
            sx: 4,
            sy: 4,
            lifted: false,
            locked: false,
            filtered: false,
            dragging: false,
        };
        assert_eq!(lens_organizer_move_pointer(&m), Drag::Wait);
        m.elapsed = 350;
        assert_eq!(lens_organizer_move_pointer(&m), Drag::Move);
        m.locked = true;
        assert_eq!(lens_organizer_move_pointer(&m), Drag::Cancel);
        m.lifted = true;
        assert_eq!(lens_organizer_move_pointer(&m), Drag::Lift);
        let strip = Rect {
            x: 0.,
            y: 0.,
            w: 200.,
            h: 40.,
        };
        let p = Point { x: 100., y: 20. };
        assert_eq!(
            lens_organizer_insert_tab(p, strip, View::new(&[strip]), true, false).index,
            0
        );
        let wheel = |y, lift| {
            lens_organizer_wheel(
                strip,
                Point { x: 0., y },
                true,
                lift,
                false,
                120,
                Point { x: 100., y: 150. },
                Point { x: 200., y: 300. },
            )
        };
        assert_eq!(wheel(39., false).action, Wheel::Back);
        assert_eq!(wheel(39., true).offset, 40.);
        assert_eq!(wheel(40., false).offset, 60.);
        assert_eq!(lens_organizer_pointer_hit(TAB, true, true, false), TAB);
        assert_eq!(
            lens_organizer_pointer_hit(EMPTY, false, false, false),
            HEADER
        );
    }
    #[test]
    fn double_click_handles_tick_wrap_and_modified_or_collapsed_targets() {
        let mut c = Click {
            kind: ITEM,
            matched: true,
            same: true,
            last: u32::MAX - 40,
            now: 20,
            timeout: 61,
            ..Click::default()
        };
        assert_eq!(lens_organizer_click(&c).action, Action::Open);
        c.modified = true;
        assert_eq!(lens_organizer_click(&c).action, Action::Ignore);
        c.native = true;
        assert_eq!(lens_organizer_click(&c).action, Action::Focus);
        c.native = false;
        c.kind = TAB;
        c.collapsed = true;
        c.other = true;
        let plan = lens_organizer_click(&c);
        assert!(plan.activate && plan.action == Action::Expand);
        assert_eq!(
            lens_organizer_press(TAB, true, 2, false, false, false, false).hold,
            350
        );
    }
}

//! The hook and WM_TIMER run on the UI thread. Probe the desktop only after
//! validating the queued request: stale timer messages must be harmless.
use super::{
    ABSENT,
    screen::{lens_dock_edge, lens_dock_occupied},
};
use crate::taskbar::tray::{Bounds, Point};
use std::ffi::c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct Area {
    bounds: Bounds,
    work: Bounds,
}
#[repr(C)]
struct Displays {
    context: *const c_void,
    count: usize,
    get: extern "C" fn(*const c_void, usize) -> Area,
}
impl Displays {
    fn find(&self, p: Point, edge: Option<i32>) -> Option<usize> {
        (0..self.count).find(|&i| {
            let a = (self.get)(self.context, i);
            match edge {
                Some(side) => lens_dock_edge(p, a.bounds, a.work, side),
                None => a.bounds.contains(p),
            }
        })
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_dock_edge_entry(
    screens: &Displays,
    p: Point,
    edge: i32,
    reset: bool,
    known: bool,
    touching: &mut bool,
) -> usize {
    let slot = known.then(|| screens.find(p, Some(edge))).flatten();
    let entered = !reset && !*touching;
    *touching = !known || slot.is_some();
    if entered {
        slot.unwrap_or(ABSENT)
    } else {
        ABSENT
    }
}

#[repr(u32)]
#[derive(Debug, PartialEq, Clone, Copy)]
enum Summon {
    Ignore,
    End,
    Raise,
    Resume,
    Cancel,
    Arm,
    Show,
    Dismiss,
    Post,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Shortcut {
    active: usize,
    stopped: bool,
    capturing: bool,
    enabled: bool,
    summon: bool,
    shortcut: bool,
    assigned: bool,
    registered: bool,
    shown: bool,
    idle: bool,
    cursor: bool,
}
#[repr(C)]
struct Choice {
    action: Summon,
    slot: usize,
}
#[unsafe(no_mangle)]
extern "C" fn lens_dock_shortcut_summon(s: &Shortcut, p: Point, screens: &Displays) -> Choice {
    let mut slot = s.active;
    let action = if s.stopped
        || s.capturing
        || !s.enabled
        || !s.summon
        || !s.shortcut
        || !s.assigned
        || !s.registered
    {
        Summon::Ignore
    } else if s.shown {
        Summon::End
    } else {
        if s.cursor {
            slot = screens.find(p, None).unwrap_or(slot);
        }
        if s.idle {
            Summon::Resume
        } else {
            Summon::Raise
        }
    };
    Choice { action, slot }
}

#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Debug)]
enum Probe {
    Desktop,
    Taskbar,
    Temporary,
    Buttons,
    OwnWindow,
}
#[repr(C)]
struct Input {
    context: *const c_void,
    probe: extern "C" fn(*const c_void, Probe, Point) -> bool,
}
impl Input {
    fn check(&self, q: Probe, p: Point) -> bool {
        (self.probe)(self.context, q, p)
    }
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Edge {
    due: u64,
    now: u64,
    side: i32,
    elapsed: bool,
    pending: bool,
    enabled: bool,
    cursor: bool,
    shown: bool,
}
#[repr(C)]
struct Dwell {
    action: Summon,
    ms: u32,
}
#[unsafe(no_mangle)]
extern "C" fn lens_dock_dwell(e: &Edge, p: Point, area: Option<&Area>, input: &Input) -> Dwell {
    let stale = if e.elapsed {
        e.due == 0 || e.now < e.due
    } else {
        e.due != 0
    };
    let action = if !e.pending || stale {
        Summon::Ignore
    } else if !e.enabled
        || !e.cursor
        || !area.is_some_and(|a| lens_dock_edge(p, a.bounds, a.work, e.side))
        || !input.check(Probe::Desktop, p)
        || input.check(Probe::Taskbar, p)
        || (e.shown && input.check(Probe::Temporary, p))
        || input.check(Probe::Buttons, p)
    {
        Summon::Cancel
    } else if !e.elapsed && area.is_some_and(|a| lens_dock_occupied(a.bounds, a.work, e.side)) {
        Summon::Arm
    } else {
        Summon::Show
    };
    Dwell {
        action,
        ms: if action == Summon::Arm { 150 } else { 0 },
    }
}

#[repr(C)]
struct Hook {
    action: Summon,
    cancel: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_dock_hook(
    input: &Input,
    p: Point,
    click: bool,
    shown: bool,
    pending: bool,
    at_edge: bool,
    entered: bool,
) -> Hook {
    if click {
        let outside = shown && !input.check(Probe::OwnWindow, p);
        return Hook {
            action: if outside {
                Summon::Dismiss
            } else {
                Summon::Ignore
            },
            cancel: !outside && pending,
        };
    }
    let cancel = pending && !at_edge;
    let post = entered && (!pending || cancel) && (!shown || !input.check(Probe::Temporary, p));
    Hook {
        action: if post { Summon::Post } else { Summon::Ignore },
        cancel,
    }
}

#[repr(C)]
struct Poll {
    poll: u32,
    prepare: u32,
    prewarm: bool,
    refresh: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_dock_poll(idle: bool, shown: bool, running: bool, launcher: bool) -> Poll {
    Poll {
        poll: 3000,
        prepare: 2500,
        prewarm: !idle && running && launcher,
        refresh: !idle || shown,
    }
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq)]
enum Add {
    Cancel,
    Create,
    Choose,
    Files,
    Folders,
}
#[unsafe(no_mangle)]
extern "C" fn lens_dock_add_choice(command: u32, submenu: bool) -> Add {
    match (command, submenu) {
        (40, false) => Add::Create,
        (30, false) => Add::Choose,
        (30, true) => Add::Files,
        (31, true) => Add::Folders,
        _ => Add::Cancel,
    }
}

#[repr(u32)]
#[derive(Debug, PartialEq)]
enum Commit {
    Ignore,
    Limit,
    Apply,
}
#[repr(C)]
#[derive(Debug, PartialEq)]
struct Completion {
    action: Commit,
    refresh_failure: bool,
    icons: bool,
    back: bool,
    rename: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_dock_launch_commit(op: u32, change: i32, active: bool) -> Completion {
    // Same discriminants as session::Edit. Only menu-initiated additions
    // repaint an unchanged launcher when applying the new settings fails.
    const ADD: u32 = 0;
    const FLAT: u32 = 1;
    const CREATE: u32 = 2;
    const DELETE: u32 = 3;
    const RENAME: u32 = 4;
    const ARRANGE: u32 = 5;
    const MEMBER: u32 = 6;
    const DROP: u32 = 7;
    let action = match (op, change) {
        (ADD..=DROP, 2) => Commit::Apply,
        (CREATE, _) | (ADD | FLAT | DELETE | ARRANGE | DROP, 3) => Commit::Limit,
        _ => Commit::Ignore,
    };
    Completion {
        action,
        refresh_failure: matches!(op, ADD | FLAT),
        icons: matches!(op, ADD | DROP),
        back: op == MEMBER || op == DELETE && active,
        rename: op == RENAME && active,
    }
}

const _: () = {
    assert!(size_of::<Shortcut>() == 24 && size_of::<Edge>() == 32);
    assert!(size_of::<Choice>() == 16 && size_of::<Completion>() == 8);
    assert!(size_of::<Dwell>() == 8 && size_of::<Hook>() == 8 && size_of::<Poll>() == 12);
};

#[cfg(test)]
mod tests {
    use super::*;
    const SCREEN: Bounds = Bounds {
        left: -100,
        top: 0,
        right: 0,
        bottom: 100,
    };
    const P: Point = Point { x: -2, y: 79 };
    extern "C" fn monitor(_: *const c_void, i: usize) -> Area {
        let bounds = if i == 0 {
            SCREEN
        } else {
            Bounds {
                left: 0,
                right: 100,
                ..SCREEN
            }
        };
        Area {
            bounds,
            work: Bounds {
                bottom: 80,
                ..bounds
            },
        }
    }
    fn screens() -> Displays {
        Displays {
            context: std::ptr::null(),
            count: 2,
            get: monitor,
        }
    }
    extern "C" fn probe(flags: *const c_void, query: Probe, _: Point) -> bool {
        (flags as usize) & (1 << query as u32) != 0
    }
    fn input(mask: usize) -> Input {
        Input {
            context: std::ptr::without_provenance(mask),
            probe,
        }
    }
    #[test]
    fn shortcut_uses_half_open_monitor_and_keeps_active_when_unknown() {
        for bits in 0..1024 {
            let b = |n| bits & (1 << n) != 0;
            let state = Shortcut {
                active: 1,
                stopped: b(0),
                capturing: b(1),
                enabled: b(2),
                summon: b(3),
                shortcut: b(4),
                assigned: b(5),
                registered: b(6),
                shown: b(7),
                idle: b(8),
                cursor: b(9),
            };
            let plan = lens_dock_shortcut_summon(&state, P, &screens());
            let action = match bits & 255 {
                124 => {
                    if b(8) {
                        Summon::Resume
                    } else {
                        Summon::Raise
                    }
                }
                252 => Summon::End,
                _ => Summon::Ignore,
            };
            assert_eq!(plan.action, action);
            assert_eq!(plan.slot, usize::from(bits & 255 != 124 || !b(9)));
            assert_eq!(
                lens_dock_shortcut_summon(&state, Point { x: 0, ..P }, &screens()).slot,
                1
            );
        }
    }
    #[test]
    fn dwell_revalidates_desktop_buttons_and_pending_timer() {
        let mut e = Edge {
            enabled: true,
            cursor: true,
            pending: true,
            ..Edge::default()
        };
        let area = monitor(std::ptr::null(), 0);
        let run = |e: &Edge, mask| lens_dock_dwell(e, P, Some(&area), &input(mask));
        assert_eq!(run(&e, 1).ms, 150);
        for mask in 0..16 {
            e.shown = true;
            assert_eq!(
                run(&e, mask).action,
                if mask == 1 {
                    Summon::Arm
                } else {
                    Summon::Cancel
                }
            );
        }
        e.due = 150;
        assert_eq!(run(&e, 1).action, Summon::Ignore);
        e.elapsed = true;
        e.now = 149;
        assert_eq!(run(&e, 1).action, Summon::Ignore);
        e.now = 150;
        assert_eq!(run(&e, 1).action, Summon::Show);
        assert_eq!(run(&e, 3).action, Summon::Cancel);
        assert_eq!(
            lens_dock_dwell(&e, P, None, &input(1)).action,
            Summon::Cancel
        );
        e.pending = false;
        assert_eq!(run(&e, 1).action, Summon::Ignore);
    }
    #[test]
    fn entry_requires_leave_and_click_dismissal_precedes_cancel() {
        let mut touching = true;
        let mut enter = |p| lens_dock_edge_entry(&screens(), p, 0, false, true, &mut touching);
        assert_eq!(enter(P), ABSENT);
        assert_eq!(enter(Point { x: 0, y: 1 }), ABSENT);
        assert_eq!(enter(P), 0);
        assert_eq!(enter(P), ABSENT);
        let outside = lens_dock_hook(&input(0), P, true, true, true, false, false);
        assert_eq!(outside.action, Summon::Dismiss);
        assert!(!outside.cancel);
        assert!(lens_dock_hook(&input(16), P, true, true, true, false, false).cancel);
        assert_eq!(
            lens_dock_hook(&input(0), P, false, false, true, false, true).action,
            Summon::Post
        );
    }
    #[test]
    fn add_submenu_rejects_unrelated_commands_and_commit_preserves_failure_refresh() {
        assert_eq!(lens_dock_add_choice(40, false), Add::Create);
        assert_eq!(lens_dock_add_choice(40, true), Add::Cancel);
        assert_eq!(lens_dock_add_choice(30, false), Add::Choose);
        assert_eq!(lens_dock_add_choice(30, true), Add::Files);
        assert_eq!(lens_dock_add_choice(31, false), Add::Cancel);
        assert_eq!(lens_dock_add_choice(31, true), Add::Folders);
        assert_eq!(lens_dock_launch_commit(0, 3, false).action, Commit::Limit);
        assert_eq!(lens_dock_launch_commit(0, 1, false).action, Commit::Ignore);
        let add = lens_dock_launch_commit(0, 2, false);
        assert!(add.icons && add.refresh_failure);
        assert!(lens_dock_launch_commit(3, 2, true).back);
        assert!(!lens_dock_launch_commit(7, 2, true).refresh_failure);
        assert!(!lens_dock_poll(true, false, true, true).refresh);
    }
}

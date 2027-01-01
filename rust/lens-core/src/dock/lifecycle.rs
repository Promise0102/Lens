//! Dock host policy. Platform probes (HWND visibility, animation futures,
//! WinEvent hooks and taskbar ownership) stay on the window thread.
use super::{
    ABSENT, Text, View,
    session::{lens_dock_menu_command, lens_dock_retry},
};

#[repr(C)]
struct Watch {
    reset: bool,
    hook: bool,
    cancel: bool,
    release: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_dock_watch(
    edge: bool,
    end: bool,
    reset: bool,
    hooked: bool,
    shown: bool,
) -> Watch {
    Watch {
        reset: edge && (reset || !hooked),
        hook: edge,
        cancel: !edge,
        release: !edge && (end || !shown),
    }
}
#[repr(C)]
struct Timing {
    check_screens: bool,
    artwork: u32,
}
#[unsafe(no_mangle)]
extern "C" fn lens_dock_timing(
    force: bool,
    now: u64,
    checked: u64,
    artwork: u64,
    helper: bool,
) -> Timing {
    Timing {
        check_screens: force || now.wrapping_sub(checked) >= 1000,
        artwork: if now >= artwork && helper { 2500 } else { 0 },
    }
}
#[repr(C)]
struct Refresh {
    skip: bool,
    reset: bool,
    notify: bool,
    prewarm: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_dock_refresh(
    force: bool,
    moved: bool,
    same: bool,
    visible: bool,
    inventory: bool,
    applying: bool,
    center: bool,
) -> Refresh {
    let skip = !force && !moved && same && visible;
    Refresh {
        skip,
        reset: moved,
        notify: inventory && (skip || !applying),
        prewarm: !skip && center,
    }
}

#[repr(C)]
struct Startup {
    active: bool,
    running: bool,
    idle: bool,
    animation: bool,
    stopped: bool,
    helper: bool,
    task: bool,
    applying: bool,
}
#[repr(C)]
struct Motion {
    enabled: bool,
    poll: bool,
    delay: u32,
}
#[unsafe(no_mangle)]
extern "C" fn lens_dock_motion_plan(s: &Startup) -> Motion {
    Motion {
        enabled: s.active && s.animation && !s.idle,
        poll: !s.applying && !s.stopped && s.helper,
        // The game transition hides the bar before disabling animation.
        // A now-invisible HWND must still get the stop operation. Starting
        // the host, on the other hand, needs an actual running bar.
        delay: if (s.running || (s.idle && s.active))
            && s.animation
            && !s.stopped
            && s.helper
            && !s.task
        {
            150
        } else {
            0
        },
    }
}

#[repr(u32)]
#[derive(Debug, PartialEq)]
enum Completion {
    Done,
    Reconcile,
    Error,
}

#[unsafe(no_mangle)]
extern "C" fn lens_dock_motion_complete(
    requested: bool,
    desired: bool,
    success: bool,
) -> Completion {
    if requested != desired {
        // Compare against the latest preference, even if the old operation
        // failed. It is obsolete and must not consume the new retry budget.
        Completion::Reconcile
    } else if success {
        Completion::Done
    } else {
        Completion::Error
    }
}

#[repr(u32)]
#[derive(Debug, PartialEq)]
enum Restore {
    Wait,
    Cancel,
    Retry,
}
#[unsafe(no_mangle)]
extern "C" fn lens_dock_restore_tick(
    applying: bool,
    stopped: bool,
    idle: bool,
    enabled: bool,
) -> Restore {
    if applying {
        Restore::Wait
    } else if stopped || idle || !enabled {
        Restore::Cancel
    } else {
        Restore::Retry
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_dock_restore_delay(
    attempts: u32,
    pending: bool,
    stopped: bool,
    enabled: bool,
) -> u32 {
    if pending || stopped || !enabled {
        0
    } else {
        lens_dock_retry(attempts, false, false)
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_dock_event_delay(idle: bool, minimize: bool) -> u32 {
    if idle {
        0
    } else if minimize {
        40
    } else {
        250
    }
}
#[repr(u32)]
#[derive(Debug, PartialEq)]
enum Drop {
    None,
    Recycle,
    Group,
    Pin,
}
#[unsafe(no_mangle)]
extern "C" fn lens_dock_popup_drop(bin: bool, group: bool, slot: usize) -> Drop {
    if bin {
        Drop::Recycle
    } else if group {
        Drop::Group
    } else if slot != ABSENT {
        Drop::Pin
    } else {
        Drop::None
    }
}

#[repr(u32)]
#[derive(Debug, PartialEq)]
enum Group {
    Ignore,
    Rename,
    Delete,
    Pin,
    Unpin,
    Reveal,
    Move,
}
#[unsafe(no_mangle)]
extern "C" fn lens_dock_group_command(
    menu: u32,
    command: u32,
    ready: bool,
    stopped: bool,
) -> Group {
    if menu != 0 && (!ready || stopped) {
        return Group::Ignore;
    }
    match (menu, command) {
        (0 | 1, 40) => Group::Rename,
        (0 | 1, 41) => Group::Delete,
        (0, 44) => Group::Pin,
        (0, 45) => Group::Unpin,
        (2, 22) => Group::Reveal,
        (2, 20 | 42) => Group::Move,
        _ => Group::Ignore,
    }
}
#[repr(u32)]
#[derive(Debug, PartialEq)]
enum Icon {
    Ignore,
    Open,
    Rename,
    Delete,
    Reveal,
    Command,
}
#[repr(C)]
struct Menu {
    action: Icon,
    command: u32,
}
#[unsafe(no_mangle)]
extern "C" fn lens_dock_icon_command(
    action: u32,
    mask: u32,
    group: bool,
    ready: bool,
    stopped: bool,
) -> Menu {
    let mut plan = Menu {
        action: Icon::Ignore,
        command: 0,
    };
    if stopped || !ready || mask & 1u32.checked_shl(action).unwrap_or(0) == 0 {
        return plan;
    }
    plan.action = match (action, group) {
        (7, _) => Icon::Open,
        (16, true) => Icon::Rename,
        (17, true) => Icon::Delete,
        (_, true) => Icon::Ignore,
        (18, false) => Icon::Reveal,
        _ => {
            plan.command = lens_dock_menu_command(action);
            if plan.command != 0 {
                Icon::Command
            } else {
                Icon::Ignore
            }
        }
    };
    plan
}

#[unsafe(no_mangle)]
extern "C" fn lens_dock_lookup(keys: View<Text>, id: Text) -> usize {
    keys.slice()
        .iter()
        .position(|key| key.slice() == id.slice())
        .unwrap_or(ABSENT)
}
#[repr(u32)]
#[derive(Debug, PartialEq)]
enum IconSource {
    Skip,
    Manager,
    Path,
    Preview,
}
#[unsafe(no_mangle)]
extern "C" fn lens_dock_icon_source(kind: i32, snapshot: bool) -> IconSource {
    match kind {
        1 => IconSource::Manager,
        5 if !snapshot => IconSource::Preview,
        0 | 4 | 5 | 7..=9 if snapshot => IconSource::Skip,
        _ => IconSource::Path,
    }
}
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Default)]
struct InputKey {
    vk: u16,
    extended: bool,
    up: bool,
}
#[repr(C)]
struct Start {
    keys: [InputKey; 4],
    count: u32,
}
#[unsafe(no_mangle)]
extern "C" fn lens_dock_start_keys(
    quick: bool,
    left: bool,
    right: bool,
    control: bool,
    alt: bool,
    shift: bool,
    x: bool,
) -> Start {
    let mut plan = Start {
        keys: [InputKey::default(); 4],
        count: 0,
    };
    if left || right || control || alt || shift || quick && x {
        return plan;
    }
    // Win opens Start. Its quick-links menu uses Win+X.
    let win = InputKey {
        vk: 0x5b,
        extended: true,
        up: false,
    };
    let x = InputKey {
        vk: 0x58,
        extended: false,
        up: false,
    };
    plan.keys[0] = win;
    if quick {
        plan.keys[1] = x;
        plan.keys[2] = InputKey { up: true, ..x };
        plan.count = 4;
    } else {
        plan.count = 2;
    }
    plan.keys[plan.count as usize - 1] = InputKey { up: true, ..win };
    plan
}
#[unsafe(no_mangle)]
extern "C" fn lens_dock_start_release(count: u32, sent: u32) -> u32 {
    // A short write releases only keys left down by the sent prefix.
    match (count, sent) {
        (4, 2) => 2,
        (4, 1 | 3) | (2, 1) => 1,
        _ => 0,
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_dock_control_anchor(
    mut icon: crate::taskbar::tray::Bounds,
    screen: crate::taskbar::tray::Bounds,
    edge: i32,
) -> crate::taskbar::tray::Bounds {
    if matches!(edge, 2 | 3) {
        icon.left = screen.left;
        icon.right = screen.right;
    } else {
        icon.top = screen.top;
        icon.bottom = screen.bottom;
    }
    icon
}

const _: () = {
    assert!(size_of::<InputKey>() == 4 && size_of::<Start>() == 20);
    assert!(size_of::<Watch>() == 4 && size_of::<Startup>() == 8 && size_of::<Motion>() == 8);
    assert!(size_of::<Menu>() == 8 && size_of::<Timing>() == 8 && size_of::<Refresh>() == 4);
};

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn start_short_write_releases_exactly_the_keys_still_down() {
        for quick in [false, true] {
            for mask in 0..64 {
                let bit = |n| mask & (1 << n) != 0;
                let plan =
                    lens_dock_start_keys(quick, bit(0), bit(1), bit(2), bit(3), bit(4), bit(5));
                let count = if mask & 31 != 0 || quick && bit(5) {
                    0
                } else if quick {
                    4
                } else {
                    2
                };
                assert_eq!(plan.count, count);
                for sent in 0..=count {
                    let mut down = Vec::new();
                    let unpress = lens_dock_start_release(count, sent);
                    for key in plan.keys[..sent as usize]
                        .iter()
                        .chain(&plan.keys[(count - unpress) as usize..count as usize])
                    {
                        assert_eq!(key.extended, key.vk == 0x5b);
                        if key.up {
                            assert_eq!(down.pop(), Some(key.vk));
                        } else {
                            down.push(key.vk);
                        }
                    }
                    assert!(down.is_empty());
                }
            }
        }
    }

    #[test]
    fn game_pause_stops_a_hidden_dock_without_spawning_overlapping_workers() {
        let mut state = Startup {
            active: true,
            running: false,
            idle: true,
            animation: true,
            stopped: false,
            helper: true,
            task: false,
            applying: false,
        };
        let plan = lens_dock_motion_plan(&state);
        assert!(!plan.enabled && plan.delay > 0);
        state.task = true;
        assert_eq!(lens_dock_motion_plan(&state).delay, 0);
        state.idle = false;
        state.task = false;
        assert_eq!(lens_dock_motion_plan(&state).delay, 0);
        state.running = true;
        assert!(lens_dock_motion_plan(&state).enabled);
        for success in [false, true] {
            assert_eq!(
                lens_dock_motion_complete(true, false, success),
                Completion::Reconcile
            );
            assert_eq!(
                lens_dock_motion_complete(false, true, success),
                Completion::Reconcile
            );
        }
        assert_eq!(
            lens_dock_motion_complete(true, true, true),
            Completion::Done
        );
        assert_eq!(
            lens_dock_motion_complete(false, false, false),
            Completion::Error
        );
        state.stopped = true;
        assert_eq!(lens_dock_motion_plan(&state).delay, 0);
    }
    #[test]
    fn recovery_and_polling_keep_idle_suppression_and_hidden_layer_repair() {
        assert_eq!(
            lens_dock_restore_tick(true, true, true, false),
            Restore::Wait
        );
        assert_eq!(
            lens_dock_restore_tick(false, false, true, true),
            Restore::Cancel
        );
        assert_eq!(
            lens_dock_restore_tick(false, false, false, true),
            Restore::Retry
        );
        assert_eq!(lens_dock_restore_delay(1, false, false, true), 1500);
        assert_eq!(lens_dock_restore_delay(1, true, false, true), 0);
        assert!(lens_dock_refresh(false, false, true, true, true, true, false).notify);
        let repair = lens_dock_refresh(false, false, true, false, true, true, true);
        assert!(repair.prewarm && !repair.skip && !repair.notify);
        assert!(!lens_dock_timing(false, 1999, 1000, 2000, true).check_screens);
        assert_eq!(
            lens_dock_timing(false, 2000, 1000, 2000, true).artwork,
            2500
        );
        assert!(lens_dock_watch(true, false, false, false, false).reset);
        assert!(!lens_dock_watch(false, false, false, true, true).release);
        assert!(lens_dock_watch(false, true, false, true, true).release);
    }
    #[test]
    fn launcher_and_shell_actions_are_scoped_and_masked() {
        assert_eq!(lens_dock_group_command(0, 44, true, false), Group::Pin);
        assert_eq!(lens_dock_group_command(1, 44, true, false), Group::Ignore);
        assert_eq!(lens_dock_group_command(2, 42, true, false), Group::Move);
        assert_eq!(lens_dock_group_command(2, 42, false, false), Group::Ignore);
        assert_eq!(
            lens_dock_icon_command(17, 1 << 16, true, true, false).action,
            Icon::Ignore
        );
        assert_eq!(
            lens_dock_icon_command(17, 1 << 17, true, true, false).action,
            Icon::Delete
        );
        assert_eq!(
            lens_dock_icon_command(7, 1 << 7, true, true, false).action,
            Icon::Open
        );
        assert_eq!(
            lens_dock_icon_command(35, u32::MAX, false, true, false).action,
            Icon::Ignore
        );
        assert_eq!(lens_dock_popup_drop(false, true, ABSENT), Drop::Group);
        assert_eq!(lens_dock_popup_drop(true, true, 0), Drop::Recycle);
    }
}

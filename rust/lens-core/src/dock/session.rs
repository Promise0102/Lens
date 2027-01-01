//! Session transitions. Rust sequences activation, persistent settings and
//! recovery. Native callbacks own window handles and may only run synchronously.
use super::{ABSENT, Text, View};
use std::ffi::c_void;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Mode {
    edge: i32,
    enabled: bool,
    launcher: bool,
    animation: bool,
    summon: bool,
    edge_trigger: bool,
}
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Effect {
    Dismiss,
    Swap,
    Resolve,
    JoinMotion,
    Disable,
    Enable,
    Launchpad,
    StopLaunchpad,
    Visible,
    BeginMotion,
    Configure,
    Save,
    CancelRetry,
    Retry,
    EndSummon,
    ResetTriggers,
    UpdateTriggers,
}
#[repr(C)]
pub struct Ports {
    host: *mut c_void,
    run: extern "C" fn(*mut c_void, Effect) -> bool,
}
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Outcome {
    Ok,
    Runtime,
    Save,
    Rollback,
}
impl Ports {
    fn call(&self, e: Effect) -> bool {
        (self.run)(self.host, e)
    }
    fn configure(&self, mode: Mode, restoring: bool, idle: bool) -> bool {
        use Effect::*;
        self.call(JoinMotion);
        if !mode.enabled {
            return self.call(Disable);
        }
        if !self.call(Enable)
            || !self.call(if mode.launcher {
                Launchpad
            } else {
                StopLaunchpad
            })
            || !self.call(Visible)
        {
            return false;
        }
        // During startup keep the UI responsive while the motion host starts.
        self.call(if restoring && mode.animation && !idle {
            BeginMotion
        } else {
            Configure
        })
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_transition(
    ops: &Ports,
    previous: Mode,
    next: Mode,
    restore: bool,
    idle: bool,
) -> Outcome {
    use Effect::*;
    if !restore {
        if previous.edge != next.edge {
            ops.call(Dismiss);
        }
        if !ops.call(Swap) {
            return Outcome::Runtime;
        }
    }
    let live = ops.call(Resolve) && ops.configure(next, restore, idle);
    if restore {
        if !live {
            ops.configure(Mode::default(), true, idle);
            ops.call(Retry);
            return Outcome::Runtime;
        }
        ops.call(ResetTriggers);
        return Outcome::Ok;
    }
    if !live || !ops.call(Save) {
        // Rebind the original snapshot before attempting recovery. Never save
        // a partly constructed runtime or overwrite the failed preference file.
        let rollback = ops.call(Swap) && ops.call(Resolve) && ops.configure(previous, true, idle);
        if rollback {
            ops.call(CancelRetry);
        } else if previous.enabled {
            ops.call(Retry);
        }
        ops.call(ResetTriggers);
        return if !rollback {
            Outcome::Rollback
        } else if live {
            Outcome::Save
        } else {
            Outcome::Runtime
        };
    }
    ops.call(CancelRetry);
    let changed = next.edge != previous.edge
        || next.summon != previous.summon
        || next.edge_trigger != previous.edge_trigger;
    if changed && (next.edge_trigger || previous.edge_trigger) {
        ops.call(EndSummon);
    }
    ops.call(if changed {
        ResetTriggers
    } else {
        UpdateTriggers
    });
    Outcome::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_retry(attempt: u32, motion: bool, permanent: bool) -> u32 {
    if permanent {
        0
    } else if motion {
        match attempt {
            1 => 3000,
            2 => 10000,
            _ => 0,
        }
    } else {
        [750, 1500, 3000, 6000, 12000]
            .get(attempt as usize)
            .copied()
            .unwrap_or(0)
    }
}

#[repr(C)]
pub struct Triggers {
    modifiers: u32,
    key: u32,
    edge: bool,
    end: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_triggers(
    mode: Mode,
    available: bool,
    capturing: bool,
    idle: bool,
    code: u32,
) -> Triggers {
    let enabled = mode.enabled && mode.summon;
    let active = enabled && available && !capturing;
    let shortcut = active && !mode.edge_trigger && code != 0;
    Triggers {
        modifiers: 0x4000 | ((code >> 8) & 15),
        key: if shortcut { code & 255 } else { 0 },
        edge: active && mode.edge_trigger && !idle,
        end: !enabled || !mode.edge_trigger && code == 0,
    }
}

#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    None,
    Collection,
    Notification,
    ControlCenter,
    Launchpad,
    Start,
    Manager,
    Switch,
    Window,
}
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Target {
    None,
    Path,
    Program,
    Shortcut,
    Manager,
}
#[repr(C)]
pub struct Activation {
    action: Action,
    target: Target,
    settle: u32,
    dismiss_popup: bool,
    dismiss_launcher: bool,
    fallback: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_activation(
    kind: i32,
    manager: bool,
    program: bool,
    resolved: bool,
) -> Activation {
    let (action, target, settle) = match kind {
        0 => (Action::Launchpad, Target::None, 0),
        1 => (Action::Manager, Target::Manager, 0),
        2 => (
            Action::Switch,
            if program {
                Target::Program
            } else if resolved {
                Target::Shortcut
            } else {
                Target::Path
            },
            600,
        ),
        3 if manager => (Action::Manager, Target::Path, 600),
        3 => (Action::Switch, Target::Path, 600),
        5 => (Action::Collection, Target::None, 0),
        6 => (Action::Window, Target::Path, 40),
        7 => (Action::ControlCenter, Target::None, 0),
        8 => (Action::Start, Target::None, 0),
        9 => (Action::Notification, Target::None, 0),
        _ => (Action::None, Target::None, 0),
    };
    Activation {
        action,
        target,
        settle,
        dismiss_popup: kind != 5,
        dismiss_launcher: matches!(kind, 1..=3 | 6 | 7),
        // A stale running icon must never start a second instance.
        fallback: kind == 2,
    }
}

#[repr(u32)]
#[derive(Debug, PartialEq)]
enum Discard {
    None,
    Start,
    Manager,
    Unpin,
    Close,
}

#[unsafe(no_mangle)]
extern "C" fn lens_dock_discard(kind: i32, path: bool, manager: bool) -> Discard {
    match kind {
        8 => Discard::Start,
        1 => Discard::Manager,
        2 if path => Discard::Unpin,
        3 if path && !manager => Discard::Close,
        _ => Discard::None,
    }
}

#[repr(u32)]
#[derive(Debug, PartialEq)]
enum Placement {
    Ignore,
    Pin,
    Move,
    Reveal,
}

#[unsafe(no_mangle)]
extern "C" fn lens_dock_placement(kind: i32, manager: bool) -> Placement {
    match kind {
        1 => Placement::Move,
        2 | 3 if manager => Placement::Reveal,
        2 | 3 => Placement::Pin,
        _ => Placement::Ignore,
    }
}

#[repr(u32)]
#[derive(Debug, PartialEq)]
enum Route {
    Background,
    Start,
    Shell,
    Collection,
    Item,
}
#[repr(C)]
struct MenuRoute {
    route: Route,
    close_center: bool,
    on_bar: bool,
    can_close: bool,
}

#[unsafe(no_mangle)]
extern "C" fn lens_dock_menu_route(
    kind: i32,
    verification: bool,
    provider: bool,
    manager: bool,
) -> MenuRoute {
    let route = match kind {
        -1 | 0 | 4 | 7 | 9 => Route::Background,
        8 => Route::Start,
        _ if !verification || provider => Route::Shell,
        5 => Route::Collection,
        _ => Route::Item,
    };
    MenuRoute {
        route,
        close_center: kind == 7,
        on_bar: matches!(kind, 1 | 2),
        can_close: kind == 3 && !manager,
    }
}

#[repr(u32)]
#[derive(Debug, PartialEq)]
enum MenuEffect {
    Ignore,
    Settings,
    Create,
    Pin,
    Unpin,
    ShowManager,
    HideManager,
    Close,
    Refresh,
}
#[unsafe(no_mangle)]
extern "C" fn lens_dock_menu_effect(
    command: u32,
    kind: i32,
    manager: bool,
    path: bool,
) -> MenuEffect {
    match command {
        11 => MenuEffect::Settings,
        40 => MenuEffect::Create,
        20 if manager => MenuEffect::ShowManager,
        20 if path => MenuEffect::Pin,
        21 if kind == 1 => MenuEffect::HideManager,
        21 if path => MenuEffect::Unpin,
        24 if kind == 3 && !manager => MenuEffect::Close,
        24 => MenuEffect::Refresh,
        _ => MenuEffect::Ignore,
    }
}

#[repr(u32)]
#[derive(Debug, PartialEq)]
enum Launcher {
    Ignore,
    Hide,
    Show,
}
#[unsafe(no_mangle)]
extern "C" fn lens_dock_launcher(enabled: bool, dock_visible: bool, visible: bool) -> Launcher {
    if !enabled || !dock_visible {
        Launcher::Ignore
    } else if visible {
        Launcher::Hide
    } else {
        Launcher::Show
    }
}
#[repr(u32)]
#[derive(Debug, PartialEq)]
enum Game {
    NoChange,
    Record,
    Retry,
    Pause,
    Resume,
}
#[unsafe(no_mangle)]
extern "C" fn lens_dock_game(
    previous: bool,
    idle: bool,
    ready: bool,
    enabled: bool,
    stopped: bool,
    helper: bool,
    attempts: u32,
    timer: bool,
) -> Game {
    if previous == idle {
        return Game::NoChange;
    }
    if !idle && !ready && enabled && !stopped && attempts != 0 && !timer {
        return Game::Retry;
    }
    if !helper || !ready || stopped {
        return Game::Record;
    }
    if idle { Game::Pause } else { Game::Resume }
}

#[unsafe(no_mangle)]
extern "C" fn lens_dock_close_target(
    kind: i32,
    running: bool,
    explicit: bool,
    middle: bool,
    ready: bool,
    stopped: bool,
    verify: bool,
    program: bool,
    shortcut: bool,
) -> Target {
    if (!explicit && !middle)
        || !ready
        || stopped
        || verify
        || !(matches!(kind, 3 | 6) || (kind == 2 && running))
    {
        return Target::None;
    }
    // Only an explicit preview may close a related process resolved by
    // the launcher's install-folder heuristic.
    if explicit && program {
        Target::Program
    } else if shortcut {
        Target::Shortcut
    } else {
        Target::Path
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_dock_middle_enabled(value: Text) -> bool {
    value.slice() == br#"{"enabled":true}"#
}

// DockShellMenuAction is shared with the isolated Explorer context-menu host.
#[repr(C)]
pub struct Menu {
    actions: u32,
    material: u32,
    english: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_menu(
    kind: i32,
    shell: bool,
    manager: bool,
    path: bool,
    start: bool,
    transparent: bool,
    acrylic: bool,
    frosted: bool,
) -> Menu {
    let mut menu = Menu {
        actions: 0,
        material: 0,
        english: false,
    };
    let mut add = |bit: u32| menu.actions |= 1 << bit;
    if kind == 5 {
        for bit in [7, 16, 17] {
            add(bit);
        }
        return menu;
    }
    // Settings, new collection, close Dock, and four material choices.
    for bit in [5, 8, 10, 11, 12, 13, 14] {
        add(bit);
    }
    menu.material = if transparent {
        11
    } else if acrylic {
        14
    } else if frosted {
        13
    } else {
        12
    };
    if !start {
        add(15);
    }
    if !shell {
        add(7);
    }
    if matches!(kind, 1 | 2) {
        add(3);
    } else if kind == 3 && path {
        add(2);
        if !manager {
            add(4);
        }
    }
    menu
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_menu_command(action: u32) -> u32 {
    match action {
        2 => 20,
        3 => 21,
        4 => 24,
        5 => 11,
        8 => 40,
        10 => 1,
        11 => 7,
        12 => 8,
        13 => 9,
        14 => 1461,
        15 => 60,
        _ => 0,
    }
}
#[repr(C)]
pub struct Pin {
    path: Text,
    target: Text,
    program: Text,
    rank: usize,
}
#[repr(C)]
#[derive(Debug, PartialEq)]
pub struct Position {
    existing: usize,
    pinned: usize,
    manager: usize,
}
/// # Safety
/// Normalized path keys and pin descriptors are live for this call only.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_dock_repin(
    key: Text,
    pins: View<Pin>,
    pinned: usize,
    manager: usize,
    old_manager: usize,
) -> Position {
    let mut pos = Position {
        existing: ABSENT,
        pinned,
        manager,
    };
    let key = key.slice();
    for (i, pin) in pins.slice().iter().enumerate() {
        if pin.path.slice() == key
            || pin.target.len != 0 && pin.target.slice() == key
            || pin.program.len != 0 && pin.program.slice() == key
        {
            pos.existing = i;
            if pin.rank < pinned {
                pos.pinned = pinned.saturating_sub(1);
            }
            if manager != ABSENT && pin.rank < old_manager {
                pos.manager = manager.saturating_sub(1);
            }
            break;
        }
    }
    pos
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_menu_setting(command: u32, start: bool) -> i32 {
    // These codes route to the same Rust setting edits as the manager page.
    match command {
        1 => 1,
        8 => 2,
        9 => 3,
        1461 => 4,
        7 => 5,
        60 if !start => 37,
        _ => -1,
    }
}

const _: () = {
    use std::mem::size_of;
    assert!(size_of::<MenuRoute>() == 8);
    assert!(size_of::<Mode>() == 12 && size_of::<Triggers>() == 12);
    assert!(size_of::<Activation>() == 16 && size_of::<Menu>() == 12);
    assert!(size_of::<Pin>() == size_of::<usize>() * 7);
    assert!(size_of::<Position>() == size_of::<usize>() * 3);
};

#[cfg(test)]
mod tests {
    use super::*;
    use Effect::*;
    #[derive(Default)]
    struct Trace {
        ops: Vec<Effect>,
        fail: Vec<Effect>,
        candidate: bool,
    }
    extern "C" fn run(ptr: *mut c_void, e: Effect) -> bool {
        // SAFETY: the driver borrows one local trace and never re-enters.
        let t = unsafe { &mut *ptr.cast::<Trace>() };
        t.ops.push(e);
        if t.fail.first() == Some(&e) {
            t.fail.remove(0);
            return false;
        }
        if e == Swap {
            t.candidate = !t.candidate;
        }
        true
    }
    fn execute(
        fail: &[Effect],
        previous: Mode,
        next: Mode,
        restore: bool,
        idle: bool,
    ) -> (Outcome, Trace) {
        let mut trace = Trace {
            fail: fail.to_vec(),
            ..Default::default()
        };
        let ops = Ports {
            host: std::ptr::from_mut(&mut trace).cast(),
            run,
        };
        (
            lens_dock_transition(&ops, previous, next, restore, idle),
            trace,
        )
    }
    fn active() -> Mode {
        Mode {
            edge: 0,
            enabled: true,
            launcher: true,
            animation: true,
            summon: true,
            edge_trigger: true,
        }
    }
    #[test]
    fn save_failure_rolls_back_before_retry_and_preserves_original() {
        let next = Mode {
            edge: 2,
            ..active()
        };
        let (outcome, t) = execute(&[Save], active(), next, false, false);
        assert_eq!(outcome, Outcome::Save);
        assert!(!t.candidate);
        assert_eq!(
            t.ops,
            [
                Dismiss,
                Swap,
                Resolve,
                JoinMotion,
                Enable,
                Launchpad,
                Visible,
                Configure,
                Save,
                Swap,
                Resolve,
                JoinMotion,
                Enable,
                Launchpad,
                Visible,
                BeginMotion,
                CancelRetry,
                ResetTriggers
            ]
        );
        let (outcome, t) = execute(&[Launchpad, Enable], active(), next, false, false);
        assert_eq!(outcome, Outcome::Rollback);
        assert!(!t.candidate && t.ops.contains(&Retry) && !t.ops.contains(&Save));
        let (outcome, t) = execute(&[Enable], Mode::default(), next, false, false);
        assert_eq!(outcome, Outcome::Runtime);
        assert!(t.ops.contains(&Disable) && !t.ops.contains(&Save));
    }
    #[test]
    fn commit_ends_old_edge_summon_and_restore_respects_game_idle() {
        let next = Mode {
            edge: 2,
            launcher: false,
            ..active()
        };
        let (outcome, t) = execute(&[], active(), next, false, false);
        assert_eq!(outcome, Outcome::Ok);
        assert!(
            t.candidate
                && t.ops
                    .ends_with(&[Save, CancelRetry, EndSummon, ResetTriggers])
        );
        assert!(t.ops.contains(&StopLaunchpad));
        let (_, t) = execute(&[], next, next, true, true);
        assert!(t.ops.contains(&Configure) && !t.ops.contains(&BeginMotion));
        assert!(!t.ops.contains(&Swap) && !t.ops.contains(&Save));
        let (_, t) = execute(&[Visible], next, next, true, false);
        assert!(t.ops.ends_with(&[JoinMotion, Disable, Retry]));
        assert_eq!(
            (0..6)
                .map(|n| lens_dock_retry(n, false, false))
                .collect::<Vec<_>>(),
            [750, 1500, 3000, 6000, 12000, 0]
        );
        assert_eq!(lens_dock_retry(1, true, true), 0);
        assert_eq!(lens_dock_retry(2, true, false), 10000);
    }
    #[test]
    fn summon_triggers_and_running_activation_are_context_sensitive() {
        assert!(lens_dock_triggers(active(), true, false, false, 0).edge);
        assert!(!lens_dock_triggers(active(), true, false, true, 0).edge);
        let mode = Mode {
            edge_trigger: false,
            ..active()
        };
        let hot = lens_dock_triggers(mode, true, false, true, 0x341);
        assert_eq!((hot.key, hot.modifiers), (0x41, 0x4003));
        assert_eq!(lens_dock_triggers(mode, true, true, false, 0x341).key, 0);
        assert!(lens_dock_triggers(mode, true, false, false, 0).end);
        let pinned = lens_dock_activation(2, false, true, true);
        assert!(pinned.fallback && pinned.dismiss_launcher && pinned.target == Target::Program);
        let running = lens_dock_activation(3, false, true, true);
        assert!(
            !running.fallback && running.action == Action::Switch && running.target == Target::Path
        );
        assert_eq!(
            lens_dock_activation(3, true, false, false).action,
            Action::Manager
        );
        assert_eq!(lens_dock_activation(6, false, false, false).settle, 40);
        assert!(!lens_dock_activation(5, false, false, false).dismiss_popup);
    }
    #[test]
    fn game_wake_and_active_window_close_preserve_safety_checks() {
        assert_eq!(
            lens_dock_game(true, false, false, true, false, false, 1, false),
            Game::Retry
        );
        assert_eq!(
            lens_dock_game(true, false, false, true, false, false, 1, true),
            Game::Record
        );
        assert_eq!(
            lens_dock_game(false, true, true, true, false, true, 0, false),
            Game::Pause
        );
        assert_eq!(
            lens_dock_game(true, false, true, true, false, true, 0, false),
            Game::Resume
        );
        let close = |explicit, middle, verify| {
            lens_dock_close_target(2, true, explicit, middle, true, false, verify, true, true)
        };
        assert_eq!(close(false, true, false), Target::Shortcut);
        assert_eq!(close(true, false, false), Target::Program);
        assert_eq!(close(false, false, false), Target::None);
        assert_eq!(close(true, true, true), Target::None);
        assert_eq!(
            lens_dock_menu_effect(24, 3, true, true),
            MenuEffect::Refresh
        );
        assert_eq!(lens_dock_menu_effect(24, 3, false, true), MenuEffect::Close);
        assert_eq!(
            lens_dock_menu_route(8, false, false, false).route,
            Route::Start
        );
        assert_eq!(
            lens_dock_menu_route(5, true, false, false).route,
            Route::Collection
        );
        assert_eq!(
            lens_dock_menu_route(5, true, true, false).route,
            Route::Shell
        );
        assert_eq!(lens_dock_launcher(true, false, false), Launcher::Ignore);
    }
    #[test]
    fn menu_permissions_and_repin_preserve_ownership() {
        let folder = lens_dock_menu(5, false, false, true, false, false, false, false);
        assert_eq!(folder.actions, (1 << 7) | (1 << 16) | (1 << 17));
        let running = lens_dock_menu(3, true, false, true, true, false, true, false);
        assert!(running.actions & (1 << 4) != 0 && running.actions & (1 << 7) == 0);
        assert_eq!(running.material, 14);
        let manager = lens_dock_menu(3, true, true, true, true, false, false, false);
        assert_eq!(manager.actions & (1 << 4), 0);
        for (action, code) in [(11, 5), (12, 2), (13, 3), (14, 4), (15, 37)] {
            assert_eq!(
                lens_dock_menu_setting(lens_dock_menu_command(action), false),
                code
            );
        }
        fn span<T>(s: &[T]) -> View<T> {
            View {
                data: s.as_ptr(),
                len: s.len(),
            }
        }
        let pins = [Pin {
            path: span(b"link"),
            target: span(b"launcher"),
            program: span(b"ui"),
            rank: 1,
        }];
        // SAFETY: local normalized keys and pin descriptors remain live.
        unsafe {
            let pos = lens_dock_repin(span(b"ui"), span(&pins), 4, 3, 2);
            assert_eq!(
                pos,
                Position {
                    existing: 0,
                    pinned: 3,
                    manager: 2
                }
            );
            let pos = lens_dock_repin(span(b"launcher"), span(&pins), 4, 0, 3);
            assert_eq!(pos.manager, 0);
            let pos = lens_dock_repin(span(b"other"), span(&pins), 4, ABSENT, 1);
            assert_eq!(
                pos,
                Position {
                    existing: ABSENT,
                    pinned: 4,
                    manager: ABSENT
                }
            );
        }
    }
}

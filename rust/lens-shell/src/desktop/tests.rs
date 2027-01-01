use super::*;
use std::collections::VecDeque;

#[derive(Default)]
struct Fake {
    commands: RefCell<Vec<(Command, usize)>>,
    calls: RefCell<Vec<(Service, Op)>>,
    messages: RefCell<VecDeque<Action>>,
    text: RefCell<Vec<String>>,
    fail: Cell<Option<Command>>,
    fail_service: Cell<Option<(Service, Op)>>,
    active: Cell<Option<Service>>,
    com_error: Cell<bool>,
    com_left: Cell<bool>,
    resume_reads: Cell<u32>,
    quit: Cell<u32>,
    tray: Cell<bool>,
    window: Cell<bool>,
}

enum Action {
    Open,
    Exit,
    Error,
}

extern "C" fn service(context: *mut c_void, service: Service, op: Op) -> i32 {
    let f = unsafe { &*context.cast::<Fake>() };
    f.calls.borrow_mut().push((service, op));
    if f.fail_service.get() == Some((service, op)) {
        return -1;
    }
    i32::from(op != Op::Active || f.active.get() == Some(service))
}

extern "C" fn command(context: *mut c_void, command: Command, arg: usize, len: usize) -> i32 {
    let f = unsafe { &*context.cast::<Fake>() };
    f.commands.borrow_mut().push((command, arg));
    if f.fail.get() == Some(command) {
        return i32::MIN;
    }
    match command {
        CreateTray => i32::from(f.tray.get()),
        RunManager => 7,
        HasWindow => i32::from(f.window.get()),
        PageReady | GlassChanged => 1,
        PostNavigation | Trace => {
            let data = unsafe { std::slice::from_raw_parts(arg as *const u8, len) };
            f.text
                .borrow_mut()
                .push(String::from_utf8_lossy(data).into_owned());
            0
        }
        _ => 0,
    }
}

extern "C" fn slow(_: *mut c_void, _: *const MSG, _: f64, _: f64) {}

impl Fake {
    fn session(&self, config: Config) -> Session {
        Session {
            host: Host {
                context: std::ptr::from_ref(self).cast_mut().cast(),
                service,
                command,
                slow,
            },
            config,
            state: State::default(),
        }
    }
    fn actions(&self) -> Vec<Command> {
        self.commands.borrow().iter().map(|e| e.0).collect()
    }
    fn order(&self, op: Op) -> Vec<Service> {
        self.calls
            .borrow()
            .iter()
            .filter(|e| e.1 == op)
            .map(|e| e.0)
            .collect()
    }
}

impl Platform for Fake {
    fn queue(&self) -> u32 {
        42
    }
    fn enter_com(&self) -> bool {
        !self.com_error.get()
    }
    fn leave_com(&self) {
        self.com_left.set(true);
    }
    fn resume_link(&self) -> bool {
        self.resume_reads.set(self.resume_reads.get() + 1);
        true
    }
    fn quit(&self) {
        self.quit.set(self.quit.get() + 1);
    }
    fn pump(&self, s: &Session) -> Result<bool, ()> {
        let next = self.messages.borrow_mut().pop_front();
        match next {
            Some(Action::Open) => s.open(1, ""),
            Some(Action::Exit) => {
                s.exit(self);
                s.exit(self);
                s.open(1, "");
            }
            Some(Action::Error) => return Err(()),
            None => return Ok(false),
        }
        Ok(true)
    }
}

#[test]
fn hidden_activation_reentrant_exit_and_ordered_cleanup() {
    use Service::*;
    let f = Fake::default();
    f.tray.set(true);
    f.messages.borrow_mut().extend([Action::Open, Action::Exit]);
    let s = f.session(Config {
        hidden: true,
        built_in_music: true,
        ..Config::default()
    });
    assert_eq!(s.run(&f), 7);
    assert!(f.com_left.get());
    assert!(f.messages.borrow().is_empty());
    assert_eq!(f.quit.get(), 1);
    assert_eq!(f.resume_reads.get(), 1);
    assert_eq!(f.actions().iter().filter(|&&c| c == RunManager).count(), 1);
    assert_eq!(
        &f.actions()[..9],
        &[
            Attach,
            Watch,
            Observe,
            Backdrop,
            ResumeLink,
            MusicTimer,
            StartReminders,
            CreateTray,
            LogPath
        ]
    );
    assert!(
        f.actions()
            .ends_with(&[Detach, DestroyTray, Unwatch, StopTimer])
    );
    assert_eq!(
        f.order(Op::Restore),
        [
            Clock,
            Calendar,
            Performance,
            Mifi,
            SystemGlass,
            HomeBackdrop,
            Link,
            IslandLyrics,
            Spectrum,
            Pomodoro,
            Countdown,
            Moments,
            Almanac,
            TodayTodo,
            Weather,
            Organizer,
            Icons,
            Taskbar,
            Dock,
            BongoCat,
            Island,
            Settings
        ]
    );
    assert_eq!(
        f.order(Op::Stop),
        [
            Material,
            Radial,
            Dock,
            BongoCat,
            Link,
            IslandLyrics,
            Island,
            Notes,
            MusicDesktop,
            Settings,
            Flush,
            Join,
            Reminders,
            Icons,
            Organizer,
            Weather,
            TodayTodo,
            Almanac,
            Performance,
            Mifi,
            Spectrum,
            Pomodoro,
            Countdown,
            Moments,
            Calendar,
            Clock,
            Minimize,
            Taskbar,
            SystemGlass
        ]
    );
    assert!(s.shutdown_services());
    assert_eq!(f.order(Op::Stop).len(), 29);
    assert_eq!(s.run(&f), 1);
    assert_eq!(f.resume_reads.get(), 1);
}

#[test]
fn verification_never_consumes_resume_signal_and_only_it_can_restore_player() {
    use Service::*;
    let f = Fake::default();
    let s = f.session(Config {
        verification: true,
        built_in_music: true,
        library: true,
        ..Config::default()
    });
    assert_eq!(s.run(&f), 7);
    assert_eq!(f.resume_reads.get(), 0);
    assert!(!f.actions().contains(&Watch));
    assert!(!f.order(Op::Restore).contains(&Link));
    assert!(!f.order(Op::Stop).contains(&IslandLyrics));
    assert!(
        f.order(Op::Restore)
            .ends_with(&[MusicBackground, MusicLibrary])
    );
    assert!(
        f.order(Op::Stop)
            .windows(4)
            .any(|seq| seq == [MusicFonts, SaveQueue, Music, MusicLibrary])
    );
}

#[test]
fn partial_startup_and_native_errors_close_every_owner() {
    for failure in [
        Watch,
        Observe,
        Backdrop,
        MusicTimer,
        StartReminders,
        CreateTray,
        RunManager,
        Detach,
    ] {
        let f = Fake::default();
        f.fail.set(Some(failure));
        let s = f.session(Config::default());
        assert_eq!(s.run(&f), 1, "{failure:?}");
        assert!(f.com_left.get());
        assert_eq!(f.order(Op::Stop).last(), Some(&Service::SystemGlass));
        assert!(f.actions().ends_with(&[DestroyTray, Unwatch, StopTimer]));
        if failure != RunManager && failure != Detach {
            assert!(!f.actions().contains(&RunManager));
        }
    }
    let f = Fake::default();
    f.com_error.set(true);
    assert_eq!(f.session(Config::default()).run(&f), 1);
    assert!(!f.com_left.get());
    assert!(f.commands.borrow().is_empty());
}

#[test]
fn stop_retries_only_failures_and_status_cannot_reactivate_a_stopped_service() {
    for op in [Op::Restore, Op::Active, Op::Stop] {
        let f = Fake::default();
        f.fail_service.set(Some((Service::Dock, op)));
        let s = f.session(Config::default());
        assert_eq!(s.run(&f), 1);
        assert!(!s.has_work());
        assert_eq!(f.order(Op::Stop).last(), Some(&Service::SystemGlass));
        f.calls.borrow_mut().clear();
        f.fail_service.set(None);
        assert!(s.shutdown_services());
        s.restore();
        assert!(f.order(Op::Restore).is_empty());
        assert_eq!(
            f.order(Op::Stop),
            if op == Op::Stop {
                vec![Service::Dock]
            } else {
                vec![]
            }
        );
    }
}

#[test]
fn pending_recovery_keeps_visible_launch_alive_and_queue_error_fails() {
    let f = Fake::default();
    f.active.set(Some(Service::Icons));
    f.tray.set(true);
    f.messages.borrow_mut().push_back(Action::Error);
    let s = f.session(Config::default());
    assert_eq!(s.run(&f), 1);
    assert_eq!(f.order(Op::Active).last(), Some(&Service::Icons));
    assert!(s.exiting.get());
    assert!(f.com_left.get());
}

#[test]
fn game_and_visibility_suspend_refresh_without_acknowledging_hidden_state() {
    let f = Fake::default();
    let s = f.session(Config::default());
    s.visible.set(true);
    s.ready.set(true);
    s.drain();
    assert_eq!(
        f.actions(),
        [
            GlassChanged,
            PublishGlass,
            PasteCount,
            DrainLink,
            Covered,
            DrainMaterial,
            FeedWidgets
        ]
    );
    f.commands.borrow_mut().clear();
    s.game(true, true);
    s.game(true, true);
    s.drain();
    assert_eq!(
        f.actions(),
        [
            Wake,
            GlassChanged,
            DrainLink,
            SetIdle,
            MusicTimer,
            Covered,
            DrainMaterial
        ]
    );
    assert!(!f.actions().contains(&DropSources));
    assert!(f.commands.borrow().contains(&(DrainLink, 0)));
    f.commands.borrow_mut().clear();
    s.game(false, false);
    s.visibility(false);
    s.drain();
    assert!(f.actions().contains(&FeedLyrics));
    assert!(!f.actions().contains(&PasteCount));
    s.visibility(true);
    assert_eq!(f.order(Op::Publish).last(), Some(&Service::Reminders));
    f.window.set(true);
    s.exit(&f);
    assert_eq!(f.quit.get(), 0);
    assert!(f.actions().ends_with(&[
        CancelPermission,
        StopReminders,
        CancelEditor,
        HasWindow,
        RequestClose,
        Wake
    ]));
}

#[test]
fn last_navigation_wins_and_only_allowed_pages_open() {
    let f = Fake::default();
    let s = f.session(Config::default());
    for page in [9, 11, 13, 21, u32::MAX] {
        s.open(page, "");
    }
    assert!(f.actions().is_empty());
    s.open(1, "");
    s.open(16, "tile\"");
    s.visible.set(true);
    lens_desktop_ready(&s);
    s.open(10, "");
    s.open(12, "");
    s.open(0, "");
    let messages: Vec<serde_json::Value> = f
        .text
        .borrow()
        .iter()
        .map(|r| serde_json::from_str(r).unwrap())
        .collect();
    assert_eq!(messages.len(), 3);
    assert_eq!(messages[0]["page"], "dynamicIsland");
    assert_eq!(messages[0]["section"], "tile\"");
    assert_eq!(messages[1]["section"], "general");
    assert_eq!(messages[2]["section"], "desktop");
    assert_eq!(f.actions().iter().filter(|&&c| c == Present).count(), 3);
}

#[test]
fn only_healthy_hidden_snapshots_are_skipped_and_diagnostics_are_deduplicated() {
    let f = Fake::default();
    let s = f.session(Config::default());
    let send = |v: &str| s.post(&v.encode_utf16().collect::<Vec<_>>());
    let raw = r#"{"type":"weather-state","result":"snapshot","error":"","weatherError":"","cacheWriteFailed":false}"#;
    assert!(!send(raw));
    for bad in [
        raw.replace("false", "true"),
        raw.replace("snapshot", "command"),
        raw.replace("weather-state", "notes-state"),
        raw.replace("weatherError", "missing"),
        raw.replace("weatherError", "error"),
        raw.replace("}", r#","materialStatus":"transparent-fallback"}"#),
        raw.replace("}", r#","loadStatus":"failed"}"#),
    ] {
        assert!(send(&bad), "{bad}");
    }
    assert!(send(&format!("{}{}", " ".repeat(262_145), raw)));
    assert!(s.post(&[0xdc00]));
    s.visible.set(true);
    let state = r#"{"type":"dock-state","enabled":true,"secret":"not for diagnostics"}"#;
    assert!(send(state));
    assert!(send(state));
    assert_eq!(
        f.text
            .borrow()
            .iter()
            .filter(|s| s.as_str() == "dock-state enabled=true")
            .count(),
        1
    );
    assert!(f.text.borrow().iter().all(|m| !m.contains("secret")));
}

#[test]
fn native_abi_enums_and_record_sizes_match() {
    fn names(text: &str, key: &str) -> Vec<String> {
        text.split_once(key)
            .unwrap()
            .1
            .split_once('{')
            .unwrap()
            .1
            .split_once('}')
            .unwrap()
            .0
            .split(',')
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
            .collect()
    }
    let ffi = include_str!("../../../../Lumedesktop-1.1.7/native-rebuild/apps/shell/desktop_ffi.h");
    let services = include_str!("services.rs");
    assert_eq!(
        names(ffi, "enum class LensService"),
        names(services, "enum Service")
    );
    assert_eq!(
        names(ffi, "enum class LensOperation"),
        names(services, "enum Op")
    );
    assert_eq!(
        names(ffi, "enum class LensCommand"),
        names(include_str!("../desktop.rs"), "enum Command")
    );
    let tray = include_str!(
        "../../../../Lumedesktop-1.1.7/native-rebuild/platform/windows/application_tray.h"
    );
    let app = include_str!(
        "../../../../Lumedesktop-1.1.7/native-rebuild/apps/shell/desktop_application.h"
    );
    assert_eq!(
        names(tray, "enum class TrayAction"),
        ["Open", "OpenDiagnostics", "ExportDiagnostics", "Exit"]
    );
    assert_eq!(
        names(app, "enum class ManagerPage"),
        [
            "Home",
            "Clock",
            "Calendar",
            "Performance",
            "Almanac",
            "Weather",
            "Organizer",
            "Icons",
            "Taskbar",
            "MinimizeAnimation",
            "ApplicationSettings",
            "Music",
            "MusicDesktop",
            "Radial",
            "Dock",
            "TodayTodo",
            "DynamicIsland",
            "Spectrum",
            "Pomodoro",
            "Countdown",
            "Moments",
        ]
    );
    assert_eq!(std::mem::size_of::<View>(), 5);
    assert_eq!(std::mem::size_of::<Config>(), 9);
    assert_eq!(
        std::mem::size_of::<Host>(),
        4 * std::mem::size_of::<usize>()
    );
}

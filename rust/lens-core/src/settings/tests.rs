use super::{
    codec::{Preferences, Snapshot},
    service::{Change, Ports, Service},
    startup::{Entry, Kind},
    *,
};
use std::cell::{Cell, RefCell};

const EXE: &str = r"D:\Portable\Lens.exe";
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}
fn entry(s: &str) -> Entry {
    Entry::enabled(&wide(s))
}
fn current() -> Entry {
    Entry::enabled(&startup::command(&wide(EXE)).unwrap())
}
#[derive(Default)]
struct Fake {
    bytes: RefCell<Option<String>>,
    entry: RefCell<Entry>,
    cancelled: Cell<bool>,
    cancel_on_read: Cell<bool>,
    failed_save: Cell<bool>,
    fail_call: Cell<u32>,
    fail_write: Cell<usize>,
    ignore_write: Cell<usize>,
    replace_on_save: RefCell<Option<Entry>>,
    writes: Cell<usize>,
    saves: Cell<usize>,
    runtime: RefCell<Vec<String>>,
}
impl Ports for Fake {
    fn cancelled(&self) -> bool {
        self.cancelled.get()
    }
    fn read(&self) -> Result<Option<String>, ()> {
        if self.cancel_on_read.get() {
            self.cancelled.set(true);
        }
        Ok(self.bytes.borrow().clone())
    }
    fn save(&self, s: &str) -> bool {
        self.saves.set(self.saves.get() + 1);
        if let Some(next) = self.replace_on_save.take() {
            self.entry.replace(next);
        }
        if self.failed_save.get() {
            return false;
        }
        self.bytes.replace(Some(s.into()));
        true
    }
    fn registration(&self) -> Option<Entry> {
        Some(self.entry.borrow().clone())
    }
    fn write(&self, e: &Entry) -> bool {
        let n = self.writes.get() + 1;
        self.writes.set(n);
        if self.ignore_write.get() != n {
            self.entry.replace(e.clone());
        }
        self.fail_write.get() != n
    }
    fn apply(&self, p: &codec::Performance) -> bool {
        let mut calls = self.runtime.borrow_mut();
        calls.push(p.fullscreen_behavior.clone());
        calls.len() as u32 != self.fail_call.get()
    }
}
#[test]
fn version_migration_and_strict_input() {
    for version in 1..=5 {
        let mut value =
            json!({"version":version,"balancedMode":false,"language":"zh-TW","autostart":true});
        if version >= 3 {
            value["interfaceScale"] = 62.into();
            value["wallpaperDirectory"] = "D:/示例".into();
            value["gamePrograms"] = json!(["a.exe"]);
        }
        if version >= 4 {
            value["uiTheme"] = "light-blue".into();
        }
        if version >= 5 {
            value["updateReminders"] = true.into();
        }
        let p = Preferences::decode(&value.to_string()).unwrap();
        assert!(!p.balanced_mode && p.autostart);
        assert_eq!(p.performance_settings.fullscreen_behavior, "ignore");
        let encoded = p.encode();
        assert!(!encoded.contains("balancedMode"));
        assert_eq!(codec::object(&encoded).unwrap()["version"], 7);
        assert_eq!(Preferences::decode(&encoded).unwrap().encode(), encoded);
    }
    let valid = Preferences::default().encode();
    for malformed in [
        valid.replace(
            "\"audioBehavior\":",
            "\"audioBehavi\\u006fr\":\"ignore\",\"audioBehavior\":",
        ),
        valid.replace("\"version\":7", "\"version\":7.0"),
        valid.replace("\"interfaceScale\":75", "\"interfaceScale\":76"),
        valid.replace("\"version\":7", "\"version\":7,\"extra\":true"),
        valid.replace("\"version\":7", "\"version\":7,\"balancedMode\":true"),
        valid.replace(
            "\"version\":7",
            "\"version\":7,\"gamePrograms\":[\"a\\n.exe\"]",
        ),
        valid.replace("\"monitor\"", "\"bad\""),
        valid.replace("\"wallpaperDirectory\":\"\"", "\"wallpaperDirectory\":null"),
        valid + "{}",
    ] {
        assert_eq!(Preferences::decode(&malformed), Err("preferences-invalid"));
    }
}
#[test]
fn page_snapshot_and_disabled_commands() {
    use wire::{Route, lens_settings_route as route};
    for id in [3, 6, 7, 8, 9, 10, 11, 14, 18, -1] {
        assert_eq!(route(id), Route::Ignore);
    }
    assert_eq!(route(15), Route::Game);
    assert_eq!(route(17), Route::Queue);
    let mut s = Snapshot::default();
    s.preferences.update_reminders = true;
    s.update.progress = 301;
    let raw = s.json(["D:/数据", "", "D:/🌤", ""], true);
    assert!(raw.is_ascii());
    let state = codec::object(&raw).unwrap();
    assert_eq!(state["pendingDataDirectory"], "D:/🌤");
    assert_eq!(state["updateReminders"], false);
    assert_eq!(state["update"]["progress"], 100);
    assert_eq!(state["gamePrograms"], json!([]));
    assert_eq!(state["gameBehaviors"], json!([]));
    assert_eq!(
        state["performanceSettings"],
        json!({
            "focusBehavior":"ignore","maximizedBehavior":"monitor","fullscreenBehavior":"monitor",
            "audioBehavior":"ignore","displayOffBehavior":"pause","batteryBehavior":"ignore"
        })
    );
    assert!(state.get("dataDirectoryError").is_none() && state.get("balancedMode").is_none());
}
#[test]
fn launch_ownership_and_validation() {
    let exe = wide(EXE);
    assert_eq!(current().kind(&exe), Kind::Current);
    for (name, kind) in [
        (r#""d:/portable/lume.exe" -tray-only"#, Kind::Legacy),
        (r#""d:/portable/LumaDesk.exe" --tray-only"#, Kind::Legacy),
        (r#""d:/else/Lens.exe" --tray-only"#, Kind::OtherInstallation),
        (r#""d:/portable/Lens.exe" --tray-only extra"#, Kind::Foreign),
        (r#""d:/portable/Lens.exe" -tray-only"#, Kind::Foreign),
    ] {
        assert_eq!(entry(name).kind(&exe), kind);
    }
    for invalid in ["relative.exe", "D:\\a\nb.exe", "D:\\\"a.exe"] {
        assert!(startup::command(&wide(invalid)).is_none());
    }
    assert!(startup::command(&wide(&format!(r"D:\{}.exe", "a".repeat(245)))).is_none());
    let mut raw = current();
    raw.value.as_mut().unwrap().1.pop();
    assert_eq!(raw.kind(&exe), Kind::Foreign);
}
#[test]
fn first_run_and_verification_are_opt_in() {
    let io = Fake::default();
    let mut service = Service::new(&wide(EXE), true);
    assert!(service.load_preferences(&io));
    assert!(io.runtime.borrow().is_empty());
    assert!(service.load(&io, true));
    assert_eq!(io.writes.get(), 0);
    assert_eq!(io.saves.get(), 1);
    assert!(!service.state.preferences.autostart);
    assert!(!service.state.preferences.update_reminders);
    assert!(service.load(&io, true));
    assert_eq!(io.saves.get(), 1);
    io.entry.replace(current());
    let mut verify = Service::new(&wide(EXE), false);
    assert!(verify.load(&io, true));
    assert!(verify.state.preferences.autostart);
    assert_eq!(io.writes.get(), 0);
    assert!(verify.change(&io, Change::Language("en".into())));
    assert!(
        !Preferences::decode(io.bytes.borrow().as_ref().unwrap())
            .unwrap()
            .autostart
    );
}
#[test]
fn stale_storage_and_failed_runtime_rollback() {
    let io = Fake::default();
    let mut s = Service::new(&wide(EXE), true);
    assert!(s.load_preferences(&io));
    io.failed_save.set(true);
    io.fail_call.set(2);
    assert!(!s.change(&io, Change::Balanced(false)));
    assert_eq!(*io.runtime.borrow(), ["ignore", "monitor"]);
    assert_eq!(s.state.error, "performance-rollback");
    io.failed_save.set(false);
    assert!(s.change(&io, Change::Language("en".into())));
    assert_eq!(s.state.error, "performance-rollback");
    assert!(s.change(&io, Change::Balanced(true)));
    assert!(s.state.error.is_empty());
    io.bytes.replace(Some(r#"{"version":8}"#.into()));
    assert!(!s.change(&io, Change::Scale(50)));
    assert_eq!(s.state.error, "preferences-version");
    assert!(!s.change(&io, Change::Autostart(true)));
    assert_eq!(io.writes.get(), 0);
}
#[test]
fn startup_write_verification_and_foreign_replacement() {
    for partial in [true, false] {
        let io = Fake::default();
        let mut s = Service::new(&wide(EXE), true);
        assert!(s.load(&io, false));
        if partial {
            io.fail_write.set(1);
        } else {
            io.ignore_write.set(1);
        }
        assert!(!s.change(&io, Change::Autostart(true)));
        assert_eq!(s.state.error, "autostart-write");
        assert_eq!(*io.entry.borrow(), Entry::default());
        assert_eq!(io.saves.get(), 0);
    }
    let io = Fake::default();
    let mut s = Service::new(&wide(EXE), true);
    let legacy = entry(r#""d:/portable/lume.exe" -tray-only"#);
    io.entry.replace(legacy.clone());
    io.failed_save.set(true);
    assert!(!s.load(&io, true));
    assert_eq!(*io.entry.borrow(), legacy);
    assert_eq!(s.state.error, "preferences-save");
    let foreign = Entry {
        value: Some((7, vec![0, 255, 12])),
    };
    io.replace_on_save.replace(Some(foreign.clone()));
    assert!(!s.change(&io, Change::Autostart(false)));
    assert_eq!(s.state.error, "autostart-rollback");
    assert_eq!(*io.entry.borrow(), foreign);
    assert!(!s.change(&io, Change::Autostart(true)));
    assert_eq!(s.state.error, "autostart-conflict");
}
#[test]
fn game_edits_and_cancellation() {
    let io = Fake::default();
    let mut s = Service::new(&wide(EXE), true);
    assert!(s.load_preferences(&io));
    for name in ["A.EXE", "a.exe", "a.txt", ".exe"] {
        assert!(s.change(&io, Change::AddGame(name.into())));
    }
    assert_eq!(s.state.preferences.game_programs, ["A.EXE"]);
    assert_eq!(io.saves.get(), 1);
    assert!(s.change(&io, Change::RemoveGame(0)));
    assert!(s.state.preferences.game_programs.is_empty());
    assert!(!s.change(&io, Change::Games(vec!["a.exe".into(); 17])));
    assert!(!s.change(&io, Change::Scale(49)));
    io.cancel_on_read.set(true);
    assert!(!s.change(&io, Change::Balanced(false)));
    assert_eq!(s.state.error, "cancelled");
    assert_eq!(*io.runtime.borrow(), ["ignore", "monitor"]);
    assert_eq!(io.saves.get(), 2);
}

#[test]
fn v6_keeps_effective_rules_without_activating_wallpaper_presets() {
    for action in ["ignore", "pause"] {
        let mut old = json!({
            "version":6, "language":"zh-CN", "uiTheme":"dark-violet", "autostart":true,
            "wallpaperDirectory":"", "interfaceScale":75,"updateReminders":false,
            "gamePrograms":["C:/界面/示例.exe"],
            "performanceSettings":{
                "fullscreenBehavior":action,"focusBehavior":"pause","batteryBehavior":"pause",
                "powerSaverBehavior":"pause","remoteDesktopBehavior":"pause",
                "restartAfterLockScreen":true,"displayPausePolicy":"all","algorithm":"foreground"
            }
        });
        let prefs = Preferences::decode(&old.to_string()).unwrap();
        let rules = &prefs.performance_settings;
        assert_eq!(rules.fullscreen_behavior, action);
        assert_eq!(rules.maximized_behavior, "monitor");
        assert_eq!(rules.focus_behavior, "ignore");
        assert_eq!(rules.battery_behavior, "ignore");
        assert_eq!(prefs.game_behaviors, [action]);
        let upgraded = prefs.encode();
        assert!(
            !upgraded.contains("powerSaverBehavior")
                && !upgraded.contains("restartAfterLockScreen")
        );
        assert_eq!(Preferences::decode(&upgraded).unwrap(), prefs);
        old["performanceSettings"]["displayPausePolicy"] = json!("per-display");
        let per_display = Preferences::decode(&old.to_string()).unwrap();
        assert_eq!(per_display.performance_settings.fullscreen_behavior,
                   if action == "pause" { "monitor" } else { "ignore" });
        old["performanceSettings"]["algorithm"] = json!("unknown");
        assert!(Preferences::decode(&old.to_string()).is_err());
    }
}
#[test]
fn program_rules_remain_paired_through_reorder_removal_and_rollback() {
    let io = Fake::default();
    let mut s = Service::new(&wide(EXE), true);
    assert!(s.load_preferences(&io));
    assert!(s.change(&io, Change::AddGame("A.exe".into())));
    assert!(s.change(&io, Change::AddGame("B.exe".into())));
    assert_eq!(s.state.preferences.game_behaviors, ["pause", "pause"]);
    assert!(s.change(&io, Change::GameBehavior(1, "monitor".into())));
    assert!(s.change(&io, Change::Games(vec!["B.exe".into(), "A.exe".into()])));
    assert_eq!(s.state.preferences.game_behaviors, ["monitor", "pause"]);
    assert!(s.change(&io, Change::RemoveGame(1)));
    let committed = s.state.preferences.clone();
    assert_eq!(committed.game_programs, ["B.exe"]);
    assert_eq!(committed.game_behaviors, ["monitor"]);
    assert_eq!(Preferences::decode(&committed.encode()).unwrap(), committed);
    for invalid in [
        Change::GameBehavior(0, "stop".into()),
        Change::GameBehavior(1, "ignore".into()),
    ] {
        assert!(!s.change(&io, invalid));
        assert_eq!(s.state.preferences, committed);
    }
    io.failed_save.set(true);
    assert!(!s.change(&io, Change::GameBehavior(0, "ignore".into())));
    assert_eq!(s.state.preferences, committed);
    let mut raw = codec::object(&committed.encode()).unwrap();
    for invalid in [
        json!([]),
        json!(["pause", "ignore"]),
        json!(["stop"]),
        json!(null),
    ] {
        raw["gameBehaviors"] = invalid;
        assert!(Preferences::decode(&raw.to_string()).is_err());
    }
    raw.as_object_mut().unwrap().remove("gameBehaviors");
    assert!(Preferences::decode(&raw.to_string()).is_err());
}

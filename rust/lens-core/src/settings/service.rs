use super::codec::{Performance, Preferences, Snapshot, Update};
use super::startup::{self, Entry, Kind};

pub(super) trait Ports {
    fn cancelled(&self) -> bool;
    fn read(&self) -> Result<Option<String>, ()>;
    fn save(&self, bytes: &str) -> bool;
    fn registration(&self) -> Option<Entry>;
    fn write(&self, entry: &Entry) -> bool;
    fn apply(&self, settings: &Performance) -> bool;
}

pub(super) enum Change {
    Invalid(&'static str),
    Language(String),
    Theme(String),
    Balanced(bool),
    Performance(Performance),
    Autostart(bool),
    Reminders(bool),
    Directory(String),
    Scale(i32),
    AddGame(String),
    RemoveGame(usize),
    GameBehavior(usize, String),
    Games(Vec<String>),
}

pub(super) struct Service {
    pub state: Snapshot,
    exe: Vec<u16>,
    cmd: Option<Vec<u16>>,
    restore_startup: bool,
    loaded: bool,
    initializing: bool,
    intent: bool,
    compatible: bool,
    storage_error: &'static str,
    performance_error: &'static str,
    startup_error: &'static str,
    operation_error: String,
}
impl Service {
    pub fn new(exe: &[u16], restore_startup: bool) -> Self {
        Self {
            state: Snapshot::default(),
            exe: exe.to_vec(),
            cmd: startup::command(exe),
            restore_startup,
            loaded: false,
            initializing: false,
            intent: false,
            compatible: false,
            storage_error: "",
            performance_error: "",
            startup_error: "",
            operation_error: String::new(),
        }
    }
    fn refresh(&mut self) {
        self.state.error = if !self.performance_error.is_empty() {
            self.performance_error
        } else if !self.startup_error.is_empty() {
            self.startup_error
        } else {
            &self.operation_error
        }
        .to_owned();
    }
    fn record(&mut self, error: &str) -> bool {
        self.operation_error = error.to_owned();
        self.refresh();
        self.state.revision = self.state.revision.wrapping_add(1);
        error.is_empty()
    }
    fn observe(&mut self, entry: &Entry) -> Kind {
        let kind = entry.kind(&self.exe);
        self.state.preferences.autostart =
            matches!(kind, Kind::Current | Kind::Legacy | Kind::OtherInstallation);
        self.startup_error = if kind.conflict() {
            "autostart-conflict"
        } else {
            ""
        };
        self.refresh();
        kind
    }
    fn read_startup(&mut self, io: &impl Ports) -> Option<(Entry, Kind)> {
        self.startup_error = if self.cmd.is_none() {
            "autostart-command"
        } else if let Some(entry) = io.registration() {
            let kind = self.observe(&entry);
            return Some((entry, kind));
        } else {
            "autostart-read"
        };
        self.record(self.startup_error);
        None
    }
    fn read_preferences(io: &impl Ports) -> Result<Option<Preferences>, &'static str> {
        io.read()
            .map_err(|_| "preferences-read")?
            .as_deref()
            .map(Preferences::decode)
            .transpose()
    }
    pub fn load_preferences(&mut self, io: &impl Ports) -> bool {
        self.loaded = true;
        let read = Self::read_preferences(io);
        self.initializing = matches!(read, Ok(None));
        self.storage_error = read.as_ref().err().copied().unwrap_or("");
        self.state.preferences = read.ok().flatten().unwrap_or_default();
        self.intent = self.state.preferences.autostart;
        self.record(self.storage_error)
    }
    pub fn load(&mut self, io: &impl Ports, restore: bool) -> bool {
        if restore && io.cancelled() {
            return self.record("cancelled");
        }
        self.load_preferences(io);
        let startup = self.read_startup(io);
        if !self.storage_error.is_empty() {
            return self.record(self.storage_error);
        }
        if !restore {
            return startup.is_some() && self.record("");
        }
        if io.cancelled() {
            return self.record("cancelled");
        }
        let mut ok = startup.is_some();
        if let Some((_, kind)) = startup.filter(|_| self.restore_startup) {
            if kind.conflict() {
                ok = self.record("autostart-conflict");
            } else if self.initializing
                || kind == Kind::Legacy
                || (!self.intent && kind == Kind::Current)
            {
                ok = self.autostart(io, self.intent, true);
            }
        }
        if io.cancelled() {
            return self.record("cancelled");
        }
        if !io.apply(&self.state.preferences.performance_settings) {
            if self.performance_error.is_empty() {
                self.performance_error = "performance-runtime";
            }
            return self.record("performance-runtime");
        }
        self.performance_error = "";
        if ok {
            self.operation_error.clear();
        }
        self.refresh();
        self.state.revision = self.state.revision.wrapping_add(1);
        self.state.error.is_empty()
    }
    // Re-read the file after runtime callbacks. The observed Run value is
    // displayed independently of the intent written to the preferences file.
    fn save(
        &mut self,
        io: &impl Ports,
        mut next: Preferences,
        save_startup: bool,
        restoring: bool,
    ) -> bool {
        if io.cancelled() {
            return self.record("cancelled");
        }
        let mut intent = if save_startup {
            next.autostart
        } else {
            self.intent
        };
        match Self::read_preferences(io) {
            Err(e) => {
                if e != "preferences-read" {
                    self.storage_error = e;
                }
                return self.record(e);
            }
            Ok(Some(current)) => {
                if restoring {
                    let mut expected = next.clone();
                    expected.autostart = self.intent;
                    // balancedMode is a read-only legacy field; fullscreenBehavior
                    // carries its meaning after migration to the rendering rules.
                    expected.balanced_mode = current.balanced_mode;
                    if self.initializing || expected != current {
                        return self.record("preferences-save");
                    }
                }
                if !save_startup {
                    intent = current.autostart;
                }
            }
            Ok(None) if restoring && !self.initializing => return self.record("preferences-save"),
            Ok(None) => {}
        }
        if io.cancelled() {
            return self.record("cancelled");
        }
        next.autostart = intent;
        if !io.save(&next.encode()) {
            return self.record("preferences-save");
        }
        next.autostart = self.state.preferences.autostart;
        self.state.preferences = next;
        self.intent = intent;
        if save_startup {
            self.initializing = false;
        }
        self.record("")
    }
    fn rollback(&mut self, io: &impl Ports, old: &Entry, expected: &Entry) -> bool {
        let Some(actual) = io.registration() else {
            return false;
        };
        let kind = self.observe(&actual);
        if actual == *old {
            return true;
        }
        // Never resurrect a removed entry or clobber a new owner's value.
        if actual != *expected || kind.conflict() {
            return false;
        }
        let written = io.write(old);
        let Some(actual) = io.registration() else {
            return false;
        };
        self.observe(&actual);
        written && actual == *old
    }
    fn autostart(&mut self, io: &impl Ports, enabled: bool, restoring: bool) -> bool {
        let Some((old, kind)) = self.read_startup(io) else {
            return false;
        };
        if kind.conflict() {
            return self.record("autostart-conflict");
        }
        if io.cancelled() {
            return self.record("cancelled");
        }
        let Some(command) = &self.cmd else {
            return self.record("autostart-command");
        };
        let desired = if enabled {
            Entry::enabled(command)
        } else {
            Entry::default()
        };
        let applied = old == desired || {
            let written = io.write(&desired);
            io.registration().is_some_and(|actual| {
                self.observe(&actual);
                written && actual == desired
            })
        };
        if applied {
            let mut next = self.state.preferences.clone();
            next.autostart = enabled;
            if self.save(io, next, true, restoring) {
                return true;
            }
        }
        if !self.rollback(io, &old, &desired) {
            self.startup_error = "autostart-rollback";
            self.record(self.startup_error);
        } else if !applied {
            self.record("autostart-write");
        }
        false
    }
    fn performance(&mut self, io: &impl Ports, next: Preferences) -> bool {
        let previous = self.state.preferences.performance_settings.clone();
        let applied = io.apply(&next.performance_settings);
        let saved = applied && self.save(io, next, false, false);
        if !saved && !io.apply(&previous) {
            self.performance_error = "performance-rollback";
            return self.record(self.performance_error);
        }
        self.performance_error = "";
        if !applied {
            return self.record("performance-runtime");
        }
        self.refresh();
        saved
    }
    pub fn change(&mut self, io: &impl Ports, change: Change) -> bool {
        if io.cancelled() {
            return self.record("cancelled");
        }
        if !self.loaded {
            return self.record("not-restored");
        }
        if !self.storage_error.is_empty() {
            return self.record(self.storage_error);
        }
        if self.state.busy {
            return self.record("busy");
        }
        let performance = matches!(change, Change::Performance(_) | Change::Balanced(_));
        let mut next = self.state.preferences.clone();
        match change {
            Change::Invalid(error) => return self.record(error),
            Change::Language(s) => next.language = s,
            Change::Theme(s) => next.ui_theme = s,
            Change::Scale(n) => next.interface_scale = n,
            Change::Directory(s) => next.wallpaper_directory = s,
            Change::Reminders(enabled) => next.update_reminders = enabled,
            Change::Autostart(enabled) => return self.autostart(io, enabled, false),
            Change::Performance(p) => next.performance_settings = p,
            Change::Balanced(enabled) => {
                next.performance_settings.fullscreen_behavior =
                    if enabled { "pause" } else { "ignore" }.into()
            }
            Change::Games(games) => {
                if games.len() > 16 {
                    return self.record("preferences-save");
                }
                next.game_behaviors = games
                    .iter()
                    .map(|path| {
                        next.game_programs
                            .iter()
                            .position(|item| item.eq_ignore_ascii_case(path))
                            .and_then(|index| next.game_behaviors.get(index).cloned())
                            .unwrap_or_else(|| "pause".into())
                    })
                    .collect();
                next.game_programs = games;
            }
            Change::AddGame(s) => {
                let name = s.rsplit(['\\', '/']).next().unwrap_or("");
                if name.len() <= 4
                    || !name.to_ascii_lowercase().ends_with(".exe")
                    || next
                        .game_programs
                        .iter()
                        .any(|p| p.eq_ignore_ascii_case(&s))
                {
                    return true;
                }
                next.game_programs.push(s);
                next.game_behaviors.push("pause".into());
            }
            Change::RemoveGame(index) => {
                if index >= next.game_programs.len() {
                    return true;
                }
                next.game_programs.remove(index);
                next.game_behaviors.remove(index);
            }
            Change::GameBehavior(index, value) => {
                let Some(action) = next.game_behaviors.get_mut(index) else {
                    return self.record("performance-settings-invalid");
                };
                *action = value;
            }
        }
        if let Err(e) = next.validate() {
            return self.record(e);
        }
        if performance {
            self.performance(io, next)
        } else {
            self.save(io, next, false, false)
        }
    }
    pub fn begin(&mut self, io: &impl Ports) -> bool {
        if self.state.busy {
            return false;
        }
        if io.cancelled() {
            return self.record("cancelled");
        }
        self.compatible = false;
        self.state.busy = true;
        self.state.update = Update {
            status: "checking".into(),
            ..Update::default()
        };
        self.record("")
    }
    pub fn update(&mut self, done: bool, update: Update, error: &str) {
        self.state.busy = !done && update.status == "downloading";
        if done {
            self.compatible = matches!(
                (update.status.as_str(), error),
                ("available", "") | ("incompatible", "update-disabled")
            );
        }
        self.state.update = update;
        self.record(error);
    }
    pub fn unsupported(&mut self) {
        self.state.update.status = "incompatible".into();
        self.record(if self.compatible {
            "update-disabled"
        } else {
            "update-incompatible"
        });
    }
    pub fn cancel(&mut self) {
        if self.state.busy {
            self.state.busy = false;
            self.state.update.status = "error".into();
            self.record("update-cancelled");
        }
    }
}

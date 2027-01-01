//! The native adapters own their strings. Output views are valid only inside
//! the synchronous callback, including the array of game path spans.
use super::{
    codec::*,
    service::{Change, Ports, Service},
    startup::{Entry, Registration},
    *,
};
#[repr(C)]
#[derive(Clone, Copy)]
struct Perf {
    behaviors: [Str; 6],
}
impl Perf {
    fn view(p: &Performance) -> Self {
        Self {
            behaviors: [
                &p.focus_behavior,
                &p.maximized_behavior,
                &p.fullscreen_behavior,
                &p.audio_behavior,
                &p.display_off_behavior,
                &p.battery_behavior,
            ]
            .map(|s| Str::new(s)),
        }
    }
    fn copy(&self) -> Performance {
        let [
            focus_behavior,
            maximized_behavior,
            fullscreen_behavior,
            audio_behavior,
            display_off_behavior,
            battery_behavior,
        ] = self.behaviors.map(|s| s.owned().unwrap_or_default());
        Performance {
            focus_behavior,
            maximized_behavior,
            fullscreen_behavior,
            audio_behavior,
            display_off_behavior,
            battery_behavior,
        }
    }
}
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct List {
    data: *const Str,
    size: usize,
}
impl List {
    pub fn copy(&self) -> Option<Vec<String>> {
        if self.size == 0 {
            return Some(Vec::new());
        }
        if self.data.is_null() || self.size > 16 {
            return None;
        }
        // SAFETY: the host passes the contiguous view of a live vector for this call.
        unsafe { std::slice::from_raw_parts(self.data, self.size) }
            .iter()
            .map(Str::owned)
            .collect()
    }
}
#[repr(C)]
struct Prefs {
    language: Str,
    theme: Str,
    directory: Str,
    games: List,
    game_behaviors: List,
    performance: Perf,
    scale: i32,
    balanced: bool,
    autostart: bool,
    reminders: bool,
}
impl Prefs {
    fn copy(&self) -> Option<Preferences> {
        Some(Preferences {
            language: self.language.owned()?,
            ui_theme: self.theme.owned()?,
            wallpaper_directory: self.directory.owned()?,
            game_programs: self.games.copy()?,
            game_behaviors: self.game_behaviors.copy()?,
            performance_settings: self.performance.copy(),
            interface_scale: self.scale,
            balanced_mode: self.balanced,
            autostart: self.autostart,
            update_reminders: self.reminders,
        })
    }
}
#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<Perf>() == 96 && size_of::<Prefs>() == 184);
#[repr(C)]
#[derive(Clone, Copy)]
struct Progress {
    status: Str,
    version: Str,
    progress: i32,
}
impl Progress {
    fn copy(&self) -> Update {
        Update {
            status: self.status.owned().unwrap_or_default(),
            version: self.version.owned().unwrap_or_default(),
            progress: self.progress,
        }
    }
}
#[repr(C)]
struct State {
    preferences: Prefs,
    revision: u64,
    error: Str,
    update: Progress,
    busy: bool,
}
type Output = extern "C" fn(Ptr, &State) -> bool;
fn send(s: &Snapshot, ctx: Ptr, callback: Output) -> bool {
    let p = &s.preferences;
    let games: Vec<_> = p.game_programs.iter().map(|s| Str::new(s)).collect();
    let game_behaviors: Vec<_> = p.game_behaviors.iter().map(|s| Str::new(s)).collect();
    let preferences = Prefs {
        language: Str::new(&p.language),
        theme: Str::new(&p.ui_theme),
        directory: Str::new(&p.wallpaper_directory),
        games: List {
            data: games.as_ptr(),
            size: games.len(),
        },
        game_behaviors: List {
            data: game_behaviors.as_ptr(),
            size: game_behaviors.len(),
        },
        performance: Perf::view(&p.performance_settings),
        scale: p.interface_scale,
        balanced: p.balanced_mode,
        autostart: p.autostart,
        reminders: p.update_reminders,
    };
    callback(
        ctx,
        &State {
            preferences,
            revision: s.revision,
            error: Str::new(&s.error),
            update: Progress {
                status: Str::new(&s.update.status),
                version: Str::new(&s.update.version),
                progress: s.update.progress,
            },
            busy: s.busy,
        },
    )
}
#[unsafe(no_mangle)]
extern "C" fn lens_settings_valid(p: &Perf) -> bool {
    p.copy().valid()
}
#[unsafe(no_mangle)]
extern "C" fn lens_settings_decode(bytes: Str, ctx: Ptr, callback: Output) -> bool {
    let mut s = Snapshot::default();
    match Preferences::decode(bytes.get().unwrap_or_default()) {
        Ok(p) => s.preferences = p,
        Err(e) => s.error = e.into(),
    }
    send(&s, ctx, callback)
}
#[unsafe(no_mangle)]
extern "C" fn lens_settings_encode(p: &Prefs, out: Sink) -> bool {
    p.copy().is_some_and(|p| out.send(&p.encode()))
}
#[unsafe(no_mangle)]
extern "C" fn lens_settings_snapshot(state: &State, paths: &[Str; 4], page: bool, out: Writer) {
    let Some(preferences) = state.preferences.copy() else {
        return;
    };
    let snapshot = Snapshot {
        preferences,
        revision: state.revision,
        busy: state.busy,
        error: state.error.owned().unwrap_or_default(),
        update: state.update.copy(),
    };
    out.send(&snapshot.json(paths.each_ref().map(|s| s.get().unwrap_or_default()), page));
}
#[repr(C)]
struct Host {
    ctx: Ptr,
    cancelled: extern "C" fn(Ptr) -> bool,
    read: extern "C" fn(Ptr, Sink) -> i32,
    save: extern "C" fn(Ptr, Str) -> bool,
    registration: extern "C" fn(Ptr, Ptr, extern "C" fn(Ptr, &Registration) -> bool) -> bool,
    write: extern "C" fn(Ptr, &Registration) -> bool,
    apply: extern "C" fn(Ptr, &Perf) -> bool,
}
impl Ports for Host {
    fn cancelled(&self) -> bool {
        (self.cancelled)(self.ctx)
    }
    fn read(&self) -> Result<Option<String>, ()> {
        let mut status = 2;
        let bytes = Sink::receive(|sink| {
            status = (self.read)(self.ctx, sink);
            status == 1
        });
        match status {
            0 => Ok(None),
            1 => Ok(bytes),
            _ => Err(()),
        }
    }
    fn save(&self, bytes: &str) -> bool {
        (self.save)(self.ctx, Str::new(bytes))
    }
    fn registration(&self) -> Option<Entry> {
        extern "C" fn copy(ctx: Ptr, entry: &Registration) -> bool {
            let Some(value) = entry.copy() else {
                return false;
            };
            // SAFETY: ctx points to this call's result slot, never retained by the host.
            unsafe {
                *ctx.cast::<Option<Entry>>() = Some(value);
            }
            true
        }
        let mut result: Option<Entry> = None;
        if !(self.registration)(self.ctx, (&raw mut result).cast(), copy) {
            return None;
        }
        result
    }
    fn write(&self, entry: &Entry) -> bool {
        (self.write)(self.ctx, &Registration::view(entry))
    }
    fn apply(&self, settings: &Performance) -> bool {
        (self.apply)(self.ctx, &Perf::view(settings))
    }
}
#[repr(C)]
struct Request {
    action: i32,
    number: i32,
    flag: bool,
    language: Str,
    theme: Str,
    directory: Str,
    performance: Perf,
    games: List,
    game_behavior: Str,
    update: Progress,
    error: Str,
}
#[unsafe(no_mangle)]
extern "C" fn lens_settings_new(exe: Wide, restore_startup: bool) -> *mut Service {
    Box::into_raw(Box::new(Service::new(exe.units(), restore_startup)))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_settings_drop(service: *mut Service) {
    if !service.is_null() {
        // SAFETY: this is the unique handle returned by lens_settings_new.
        unsafe {
            drop(Box::from_raw(service));
        }
    }
}
// 0..17 mirror ApplicationSettingsAction. Negative operations are internal
// service calls only; a page may only queue actions accepted by route().
#[unsafe(no_mangle)]
extern "C" fn lens_settings_execute(
    service: &mut Service,
    host: &Host,
    r: &Request,
    ctx: Ptr,
    callback: Output,
) -> bool {
    let change = |service: &mut Service, change| service.change(host, change);
    let ok = match r.action {
        -1 => service.load_preferences(host),
        -2 | -3 => service.load(host, r.action == -3),
        -4 => change(
            service,
            r.games
                .copy()
                .map_or(Change::Invalid("preferences-save"), Change::Games),
        ),
        -5 => service.begin(host),
        -6 | -7 => {
            service.update(
                r.action == -6,
                r.update.copy(),
                r.error.get().unwrap_or_default(),
            );
            true
        }
        -8 => {
            service.unsupported();
            true
        }
        -9 => {
            service.cancel();
            true
        }
        1 => change(
            service,
            Change::Language(r.language.owned().unwrap_or_default()),
        ),
        2 => change(service, Change::Theme(r.theme.owned().unwrap_or_default())),
        3 => change(service, Change::Balanced(r.flag)),
        4 => change(service, Change::Performance(r.performance.copy())),
        5 => change(service, Change::Autostart(r.flag)),
        6 => change(service, Change::Reminders(r.flag)),
        11 => change(
            service,
            r.directory.owned().map_or(
                Change::Invalid("wallpaper-directory-invalid"),
                Change::Directory,
            ),
        ),
        13 => change(service, Change::Scale(r.number)),
        15 => change(
            service,
            Change::AddGame(r.directory.owned().unwrap_or_default()),
        ),
        16 => change(service, Change::RemoveGame(r.number as usize)),
        17 => change(
            service,
            Change::GameBehavior(
                r.number as usize,
                r.game_behavior.owned().unwrap_or_default(),
            ),
        ),
        _ => false,
    };
    send(&service.state, ctx, callback) && ok
}
#[derive(Debug, PartialEq)]
#[repr(i32)]
pub(super) enum Route {
    Ignore,
    Snapshot,
    Queue,
    DataFolder,
    Game,
}
#[unsafe(no_mangle)]
pub(super) extern "C" fn lens_settings_route(action: i32) -> Route {
    match action {
        0 => Route::Snapshot,
        1 | 2 | 4 | 5 | 13 | 16 | 17 => Route::Queue,
        12 => Route::DataFolder,
        15 => Route::Game,
        _ => Route::Ignore,
    }
}

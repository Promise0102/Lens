//! UI-thread session. Never hold a borrow of mutable state across a native
//! window callback: configuration and painting can deliver synchronous messages.
use super::*;
use preferences::{Preferences, Settings, Target, Window};
use std::cell::{Cell, RefCell};

// Numeric values are the existing page protocol (pages/commands.rs).
// The native adapter asserts the PageCommand range boundaries at compile time.
const CITY_FIRST: i32 = 5_897_964;
const SCALE_FIRST: i32 = 5_906_188;
const TRANSPARENT: i32 = 5_897_957;
const MATERIALS: [i32; 4] = [56, 57, 58, TRANSPARENT];

#[repr(i32)]
#[derive(PartialEq, Eq, Debug)]
enum Reply {
    Ignore,
    State,
    Saved,
    Failed,
    Refresh,
    LocationSettings,
    Settings,
    Create,
    Material,
}
enum Decision {
    Reply(Reply),
    Material(i32),
    Apply(Preferences),
}
fn decide(
    mut p: Preferences,
    source: i32,
    cmd: i32,
    bounds: Option<Window>,
    city: &str,
    choose: bool,
) -> Decision {
    use Decision::{Apply, Material, Reply as Return};
    let command = match source {
        0 => cmd,
        1 => match cmd {
            0 => 55,
            1 => return Return(Reply::Settings),
            2 => 59,
            3 => {
                p.window.locked = !p.window.locked;
                return Apply(p);
            }
            4 => 56,
            5 => 57,
            6 => {
                let Some(bounds) = bounds else {
                    return Return(Reply::Ignore);
                };
                p.window = bounds;
                return Apply(p);
            }
            7 => 60,
            9 => TRANSPARENT,
            10 => return Return(Reply::Create),
            11 => 58,
            _ => return Return(Reply::Ignore),
        },
        2 if valid_city(city) => {
            p.city = city.into();
            return Apply(p);
        }
        3 if (0..4).contains(&cmd) => 72 + cmd,
        _ => return Return(Reply::Ignore),
    };
    if source == 1 && choose && MATERIALS.contains(&command) {
        return Material(command);
    }
    match command {
        1 => return Return(Reply::State),
        54 | 55 => p.window.enabled = command == 54,
        56 | 57 | 58 | TRANSPARENT => {
            p.window.set_material(match command {
                56 => "liquid-glass",
                57 => "frosted-glass",
                58 => "acrylic",
                _ => "none",
            });
        }
        59 => {
            p = Preferences {
                city: "auto".into(),
                style: 1,
                window: Window {
                    enabled: p.window.enabled,
                    ..Window::default()
                },
            };
        }
        60 => return Return(Reply::Refresh),
        61 => return Return(Reply::LocationSettings),
        62 => p.city = "auto".into(),
        63..=71 => {
            let Some(city) = places::city((command - 63) as usize) else {
                return Return(Reply::Ignore);
            };
            p.city = city.into()
        }
        72..=75 => p.style = command - 71,
        c if (CITY_FIRST..CITY_FIRST + 8192).contains(&c) => {
            let Some(id) = places::search((c - CITY_FIRST) as usize) else {
                return Return(Reply::Ignore);
            };
            p.city = id;
        }
        c if (SCALE_FIRST..=SCALE_FIRST + 250).contains(&c) => {
            let w = &mut p.window;
            let aspect = if w.width > 0 {
                w.height as f64 / w.width as f64
            } else {
                190. / 400.
            };
            w.width = ((50 + c - SCALE_FIRST) * 4).clamp(320, 720);
            w.height = (w.width as f64 * aspect).round() as i32;
            w.clamp();
        }
        _ => return Return(Reply::Ignore),
    }
    Apply(p)
}

#[repr(C)]
struct Hooks {
    ctx: Ptr,
    stop: extern "C" fn(Ptr),
    configure: extern "C" fn(Ptr, &Window, Str, bool) -> bool,
    start: extern "C" fn(Ptr, Str) -> bool,
    placement_failed: extern "C" fn(Ptr) -> bool,
    bounds: extern "C" fn(Ptr, &mut Window),
    save: extern "C" fn(Ptr, &Settings) -> bool,
    committed: Target,
}
impl Hooks {
    fn runtime(&self, p: &Preferences, shared: bool) -> bool {
        let active = p.window.enabled || shared;
        if !active {
            (self.stop)(self.ctx)
        }
        let city = Str::new(&p.city);
        if !(self.configure)(self.ctx, &p.window, city, active) {
            return false;
        }
        if active && !(self.start)(self.ctx, city) {
            (self.stop)(self.ctx);
            return false;
        }
        true
    }
}
struct Session {
    prefs: RefCell<Preferences>,
    loaded: Cell<i32>,
    shared: Cell<bool>,
    stopped: Cell<bool>,
    applying: Cell<bool>,
    error: Cell<&'static str>,
}
impl Session {
    fn new(p: Preferences, loaded: i32) -> Self {
        Self {
            prefs: RefCell::new(p),
            loaded: Cell::new(loaded),
            shared: Cell::new(false),
            stopped: Cell::new(false),
            applying: Cell::new(false),
            error: Cell::new(""),
        }
    }
    fn ready(&self) -> bool {
        !self.stopped.get() && !self.applying.get()
    }
    fn restore(&self, h: &Hooks) -> bool {
        if !self.ready() {
            return false;
        }
        self.applying.set(true);
        let p = self.prefs.borrow().clone();
        let ok = h.runtime(&p, self.shared.get());
        if !ok {
            self.error.set(if (h.placement_failed)(h.ctx) {
                "layer"
            } else {
                "runtime"
            });
            (h.stop)(h.ctx)
        }
        self.applying.set(false);
        ok
    }
    fn share(&self, h: &Hooks, active: bool) -> bool {
        if !self.ready() {
            return false;
        }
        if active == self.shared.get() {
            return true;
        }
        self.applying.set(true);
        let p = self.prefs.borrow().clone();
        let ok = h.runtime(&p, active);
        if ok {
            self.shared.set(active);
            if self.error.get() == "runtime" {
                self.error.set("")
            }
        } else {
            h.runtime(&p, self.shared.get());
        }
        self.applying.set(false);
        ok
    }
    fn apply(&self, h: &Hooks, mut next: Preferences) -> Reply {
        self.applying.set(true);
        let previous = self.prefs.borrow().clone();
        let shared = self.shared.get();
        let failure = if !h.runtime(&next, shared) {
            Some(if (h.placement_failed)(h.ctx) {
                "layer"
            } else {
                "runtime"
            })
        } else {
            if next.window.enabled {
                (h.bounds)(h.ctx, &mut next.window);
                next.window.clamp()
            }
            if (h.save)(h.ctx, &next.borrow()) {
                None
            } else {
                Some("save")
            }
        };
        let reply = if let Some(reason) = failure {
            let rollback = h.runtime(&previous, shared);
            self.error.set(if rollback || reason == "layer" {
                reason
            } else {
                "rollback"
            });
            Reply::Failed
        } else {
            h.committed.send(&next);
            self.prefs.replace(next);
            self.loaded.set(1);
            self.error.set("");
            Reply::Saved
        };
        self.applying.set(false);
        reply
    }
    fn state(&self, info: &Info, data: Option<&Snapshot>) -> String {
        let p = self.prefs.borrow();
        let w = &p.window;
        let status = match info.material {
            0 => "inactive",
            1 => "native-starting",
            2 => "native-ready",
            _ => "transparent-fallback",
        };
        let loaded = match self.loaded.get() {
            1 => "loaded",
            2 => "recovered",
            3 => "failed",
            _ => "fresh",
        };
        let error = match info.status.error {
            Error::Ok => "",
            Error::Invalid => "location",
            Error::Unavailable => "unavailable",
            Error::Delayed => "retry-delayed",
            Error::Cancelled => "cancelled",
        };
        let mut value = json!({
            "version": 1, "type": "weather-state",
            "enabled": w.enabled, "running": info.running, "locked": w.locked,
            "material": w.material(), "materialStatus": status, "loadStatus": loaded,
            "error": self.error.get(), "city": p.city, "style": p.style.to_string(),
            "width": w.width, "height": w.height,
            "result": if info.applied { "applied" } else { "snapshot" },
            "saved": info.saved, "loading":info.status.loading, "weatherError":error,
            "cacheWriteFailed": info.status.failed, "hasWeather": data.is_some(),
            "systemLocation": info.access.get().unwrap_or("unknown")
        });
        if let Some(s) = data {
            value["source"] = json!(if s.source == Source::Observation {
                "qweather"
            } else {
                "met-norway"
            });
            value["fetchedAt"] = json!(s.updated_at);
            value["sourceUpdatedAt"] = json!(s.source_updated_at);
            value["validAt"] = json!(s.valid_at);
            value["remainingDay"] = json!(s.remaining_day);
            if s.approximate_location {
                value["approximateLocation"] = json!(true)
            }
        }
        value.to_string()
    }
}
#[repr(C)]
struct Info {
    status: Status,
    material: i32,
    running: bool,
    applied: bool,
    saved: bool,
    access: Str,
}
#[repr(C)]
struct Input {
    source: i32,
    command: i32,
    city: Str,
    choose: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_session_new(p: &Settings, loaded: i32) -> *mut Session {
    let Some(p) = p.read() else {
        return std::ptr::null_mut();
    };
    Box::into_raw(Box::new(Session::new(p, loaded)))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_weather_session_free(p: *mut Session) {
    // SAFETY: UI owner is destroyed after shutdown and all messages are drained.
    if !p.is_null() {
        unsafe { drop(Box::from_raw(p)) }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_session_state(s: &Session, info: &Info, data: Option<&Data>, out: Sink) {
    out.send(&s.state(info, data.and_then(Data::read).as_ref()));
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_session_restore(s: &Session, h: &Hooks) -> bool {
    s.restore(h)
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_session_shared(s: &Session, h: &Hooks, active: bool) -> i32 {
    if !s.ready() {
        return 0;
    }
    if s.shared.get() == active {
        return 1;
    }
    if s.share(h, active) { 2 } else { 0 }
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_session_ready(s: &Session) -> bool {
    s.ready()
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_session_refresh(s: &Session, visible: bool) -> bool {
    s.ready() && (visible || s.shared.get())
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_session_stop(s: &Session) -> bool {
    !s.stopped.replace(true)
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_session_event(
    s: &Session,
    h: &Hooks,
    input: &Input,
    bounds: Option<&Window>,
    material: &mut i32,
) -> Reply {
    if !s.ready() {
        return Reply::Ignore;
    }
    let p = s.prefs.borrow().clone();
    match decide(
        p,
        input.source,
        input.command,
        bounds.copied(),
        input.city.get().unwrap_or_default(),
        input.choose,
    ) {
        Decision::Reply(reply) => reply,
        Decision::Material(cmd) => {
            *material = cmd;
            Reply::Material
        }
        Decision::Apply(next) => s.apply(h, next),
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct FakeWindow {
        city: String,
        visible: bool,
        worker: bool,
        fail_save: bool,
        failed: bool,
        saves: usize,
        commits: usize,
    }
    fn fake<'a>(ctx: Ptr) -> &'a mut FakeWindow {
        // SAFETY: called synchronously on one thread, while the fixture lives.
        unsafe { &mut *ctx.cast::<FakeWindow>() }
    }
    fn hooks(ctx: Ptr) -> Hooks {
        extern "C" fn stop(p: Ptr) {
            fake(p).worker = false;
        }
        extern "C" fn configure(p: Ptr, w: &Window, city: Str, _: bool) -> bool {
            let f = fake(p);
            f.city = city.get().unwrap().into();
            f.visible = w.enabled;
            f.failed = f.city == "shenzhen";
            !f.failed
        }
        extern "C" fn start(p: Ptr, _: Str) -> bool {
            fake(p).worker = true;
            true
        }
        extern "C" fn failed(p: Ptr) -> bool {
            fake(p).failed
        }
        extern "C" fn bounds(_: Ptr, _: &mut Window) {}
        extern "C" fn save(p: Ptr, _: &Settings) -> bool {
            let f = fake(p);
            f.saves += 1;
            !f.fail_save
        }
        extern "C" fn put(p: Ptr, _: &Settings) -> bool {
            fake(p).commits += 1;
            true
        }
        Hooks {
            ctx,
            stop,
            configure,
            start,
            placement_failed: failed,
            bounds,
            save,
            committed: Target { ctx, put },
        }
    }
    fn prefs() -> Preferences {
        Preferences {
            window: Window::default(),
            style: 1,
            city: "auto".into(),
        }
    }
    #[test]
    fn shared_consumer_and_transaction_rollback() {
        let s = Session::new(prefs(), 0);
        let mut f = FakeWindow::default();
        let h = hooks((&raw mut f).cast());
        let page = |command| {
            lens_weather_session_event(
                &s,
                &h,
                &Input {
                    source: 0,
                    command,
                    city: Str::default(),
                    choose: false,
                },
                None,
                &mut 0,
            )
        };
        assert!(s.restore(&h));
        assert!(!f.worker);
        assert!(s.share(&h, true));
        assert!(f.worker && !f.visible && f.saves == 0);
        assert_eq!(page(54), Reply::Saved);
        assert_eq!(page(63), Reply::Saved);
        assert_eq!(page(66), Reply::Failed);
        assert_eq!(s.error.get(), "layer");
        assert!(f.visible && f.worker && f.city == "beijing");
        f.fail_save = true;
        assert_eq!(page(64), Reply::Failed);
        assert_eq!(s.error.get(), "save");
        assert!(f.visible && f.worker && f.city == "beijing" && f.commits == 2);
        f.fail_save = false;
        assert_eq!(page(55), Reply::Saved);
        assert!(f.worker && !f.visible);
        assert!(s.share(&h, false));
        assert!(!f.worker);
        assert!(lens_weather_session_stop(&s));
        assert!(!s.share(&h, true));
        assert_eq!(page(54), Reply::Ignore);
    }
    #[test]
    fn menu_page_and_search_follow_one_protocol() {
        let s = Session::new(prefs(), 2);
        let mut f = FakeWindow::default();
        let h = hooks((&raw mut f).cast());
        let event = |source, command, city: &str| {
            lens_weather_session_event(
                &s,
                &h,
                &Input {
                    source,
                    command,
                    city: Str::new(city),
                    choose: false,
                },
                None,
                &mut 0,
            )
        };
        assert_eq!(event(0, CITY_FIRST, ""), Reply::Saved);
        assert_eq!(s.prefs.borrow().city, "geo-1279433");
        assert_eq!(event(0, CITY_FIRST + 8191, ""), Reply::Ignore);
        assert_eq!(event(0, SCALE_FIRST + 100, ""), Reply::Saved);
        assert_eq!(s.prefs.borrow().window.width, 600);
        assert_eq!(s.prefs.borrow().window.height, 285);
        assert_eq!(event(1, 3, ""), Reply::Saved);
        assert_eq!(event(2, 0, "shanghai"), Reply::Saved);
        assert_eq!(event(3, 3, ""), Reply::Saved);
        assert_eq!(event(0, TRANSPARENT, ""), Reply::Saved);
        let state = Info {
            status: Status {
                error: Error::Invalid,
                loading: false,
                failed: false,
            },
            material: 2,
            running: false,
            applied: true,
            saved: true,
            access: Str::new("unknown"),
        };
        let value: Value = serde_json::from_str(&s.state(&state, None)).unwrap();
        assert_eq!(value["style"], "4");
        assert_eq!(value["city"], "shanghai");
        assert_eq!(value["locked"], true);
        assert_eq!(value["material"], "none");
        assert_eq!(value["weatherError"], "location");
        assert_eq!(value["loadStatus"], "loaded");
        assert_eq!(value["result"], "applied");
        assert_eq!(event(0, 59, ""), Reply::Saved);
        assert_eq!(s.prefs.borrow().city, "auto");
        assert!(matches!(
            decide(prefs(), 1, 5, None, "", true),
            Decision::Material(57)
        ));
    }
}

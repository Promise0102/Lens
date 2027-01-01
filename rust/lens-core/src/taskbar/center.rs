//! Dock control center. This state belongs to one UI thread. Device workers only
//! publish snapshots; they never own the current page, input targets or animation.
use crate::widgets::{
    paint::*,
    wire::{Ptr, Sink, Str},
};
use serde_json::{Value, json};
use std::collections::HashMap;

mod draw;
mod input;
#[cfg(test)]
mod tests;
mod worker;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Page {
    #[default]
    Main,
    Wifi,
    Bluetooth,
    Brightness,
    Power,
}
impl Page {
    fn name(self) -> &'static str {
        match self {
            Self::Main => "",
            Self::Wifi => "wifi",
            Self::Bluetooth => "bluetooth",
            Self::Brightness => "brightness",
            Self::Power => "accessories",
        }
    }
}

#[derive(Clone, PartialEq)]
enum Action {
    Page(Page),
    Settings,
    OutputPicker,
    Select(String),
    Preset(String, i32),
    Link,
    Rescan,
    Battery,
    Password(String),
    Send(&'static str, Value),
    Slider(String, f32),
}
#[derive(Clone)]
struct Hit {
    area: Area,
    action: Action,
    enabled: bool,
}

#[derive(Default)]
struct Interaction {
    hits: Vec<Hit>,
    pressed: Option<(usize, Action)>,
    focus: Option<usize>,
    hover: Option<usize>,
    highlight: Area,
    drag: Option<(String, f32)>,
    wheel_id: String,
    remainder: i32,
    picker: bool,
    scroll: usize,
}

#[derive(Default)]
struct Motion {
    opacity: f32,
    slide: f32,
    lift: f32,
    ink: f32,
    switch: [f32; 3],
    link: f32,
}

#[derive(Default)]
pub struct Center {
    state: Value,
    devices: Value,
    dedicated: bool,
    en: bool,
    shown: bool,
    failed: bool,
    page: Page,
    reserved: i32,
    link: bool,
    topology: u64,
    scanned: u64,
    full_read: Option<u64>,
    pending: HashMap<String, (Value, u64)>,
    ui: Interaction,
    motion: Motion,
}
const RADIOS: [&str; 3] = ["wifi", "bluetooth", "airplane"];

fn field<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}
fn flag(v: &Value, key: &str) -> bool {
    v[key] == true
}
fn integer(v: &Value, key: &str) -> i32 {
    v[key]
        .as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .unwrap_or(0)
}
fn rows(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn screens(v: &Value) -> &[Value] {
    rows(&v["brightness"]["displays"])
}
fn internal(v: &Value) -> bool {
    flag(v, "internal")
}
fn id(v: &Value) -> &str {
    field(v, "id")
}
fn light(v: &Value) -> String {
    format!("light:{}", id(v))
}
fn failed(state: &Value, screen: &Value) -> bool {
    rows(&state["brightness"]["failed"])
        .iter()
        .any(|s| *s == id(screen))
}

impl Center {
    fn t<'a>(&self, zh: &'a str, en: &'a str) -> &'a str {
        if self.en { en } else { zh }
    }
    fn available(&self, key: &str) -> bool {
        flag(&self.state[key], "available")
    }
    fn on(&self, key: &str) -> bool {
        flag(&self.state[key], "on")
    }
    fn radio(&self) -> bool {
        self.shown && self.page == Page::Bluetooth && self.on("bluetooth")
    }
    fn quick(&self, built_in: bool) -> Option<&Value> {
        let selected = field(&self.state["brightness"], "display");
        screens(&self.state)
            .iter()
            .filter(|m| internal(m) == built_in && !id(m).is_empty())
            .min_by_key(|m| id(m) != selected)
    }
    fn quick_count(&self) -> i32 {
        i32::from(self.quick(true).is_some()) + i32::from(self.quick(false).is_some())
    }
    fn can_link(&self) -> bool {
        screens(&self.state).iter().filter(|m| !internal(m)).count() > 1
    }
    fn height(&self) -> i32 {
        if self.page == Page::Main {
            328 + 52 * self.reserved.max(self.quick_count())
        } else {
            380
        }
    }
    fn actual<'a>(&'a self, key: &str) -> &'a Value {
        let audio = &self.state["audio"];
        match key {
            "volume" => &audio["volume"],
            "mute" => &audio["muted"],
            _ => key
                .strip_prefix("light:")
                .and_then(|target| screens(&self.state).iter().find(|s| id(s) == target))
                .map(|s| s.get("level").unwrap_or(&self.state["brightness"]["level"]))
                .unwrap_or(&Value::Null),
        }
    }
    fn value(&self, key: &str) -> &Value {
        self.pending
            .get(key)
            .map(|p| &p.0)
            .unwrap_or_else(|| self.actual(key))
    }
    fn level(&self, key: &str) -> i32 {
        self.value(key).as_i64().unwrap_or(0).clamp(0, 100) as i32
    }
    fn expire(&mut self, now: u64) {
        let mut pending = std::mem::take(&mut self.pending);
        pending.retain(|key, (v, until)| {
            now <= *until
                && self.actual(key) != v
                && key.strip_prefix("light:").is_none_or(|target| {
                    screens(&self.state)
                        .iter()
                        .any(|s| id(s) == target && !failed(&self.state, s))
                })
        });
        self.pending = pending;
    }
    fn disconnect(&mut self, e: &mut Effects) {
        self.link = false;
        self.motion.link = 0.;
        self.ui.wheel_id.clear();
        self.ui.remainder = 0;
        if self
            .ui
            .drag
            .as_ref()
            .is_some_and(|(key, _)| key.starts_with("light:"))
        {
            self.ui.drag = None;
            e.release = true;
        }
        if matches!(self.page, Page::Brightness | Page::Main) {
            self.ui.pressed = None;
            self.ui.focus = None;
            self.ui.hover = None;
            self.motion.ink = 0.;
        }
    }
    fn snapshot(&mut self, mut next: Value, e: &mut Effects) {
        if next
            .get("brightnessTopology")
            .is_some_and(|v| v != self.topology)
        {
            next["brightness"] = self.state["brightness"].clone();
        }
        let before = self.height();
        self.reserved = 0;
        if let Some(list) = next
            .get_mut("brightness")
            .and_then(|v| v.get_mut("displays"))
            .and_then(Value::as_array_mut)
        {
            let mut unique = std::collections::HashSet::new();
            list.retain(|m| !id(m).is_empty() && unique.insert(id(m).to_owned()));
        }
        let identity = |s: &Value| (id(s).to_string(), internal(s));
        if screens(&next)
            .iter()
            .map(identity)
            .ne(screens(&self.state).iter().map(identity))
        {
            self.disconnect(e);
        }
        // Only animate acknowledged radio changes, including simultaneous changes.
        for (i, key) in RADIOS.iter().enumerate() {
            let to = flag(&next[key], "on");
            if self.shown
                && self.page == Page::Main
                && self.available(key)
                && flag(&next[key], "available")
                && to != self.on(key)
            {
                e.animate = true;
            } else if !self.available(key)
                || !flag(&next[key], "available")
                || self.page != Page::Main
                || !self.shown
            {
                self.motion.switch[i] = if to { 1. } else { 0. };
            }
        }
        self.state = next;
        if !self.radio() {
            self.devices = Value::Null;
        }
        e.bluetooth = self.shown;
        e.place = self.shown && before != self.height();
        e.redraw = self.shown;
    }
    fn clear(&mut self) {
        if self.state.get("brightness").is_some() {
            self.reserved = self.quick_count()
        }
        if let Some(obj) = self.state.as_object_mut() {
            obj.remove("brightness");
            obj.remove("networks");
            obj.remove("devices");
        }
        self.shown = false;
        self.page = Page::Main;
        self.link = false;
        self.ui = Interaction::default();
        self.topology = 0;
        self.scanned = 0;
        self.full_read = None;
        self.pending.clear();
        self.devices = Value::Null;
    }
}

// The queue callback never calls back into the center. HWND operations which
// can deliver messages synchronously are deferred until this borrow ends.
#[repr(C)]
pub struct Queue {
    ctx: Ptr,
    push: extern "C" fn(Ptr, Str, Str) -> bool,
    ssid: Sink,
}
impl Queue {
    fn send(&self, key: &str, value: &Value) -> bool {
        (self.push)(self.ctx, Str::new(key), Str::new(&value.to_string()))
    }
}

#[repr(C)]
#[derive(Default)]
pub struct Effects {
    redraw: bool,
    place: bool,
    animate: bool,
    capture: bool,
    release: bool,
    track: bool,
    bluetooth: bool,
    battery: bool,
    close: bool,
    password: bool,
    settings: u8,
    check_ms: u32,
}

#[repr(C)]
pub struct Status {
    height: i32,
    opacity: f32,
    slide: f32,
    cached: bool,
    bluetooth: bool,
    battery: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_center_status(c: &Center) -> Status {
    Status {
        height: c.height(),
        opacity: c.motion.opacity,
        slide: c.motion.slide,
        cached: c.state.is_object(),
        bluetooth: c.radio(),
        battery: c.page == Page::Power,
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_center_new() -> *mut Center {
    Box::into_raw(Box::<Center>::default())
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_center_free(c: *mut Center) {
    if !c.is_null() {
        // SAFETY: unique owner released once by ControlCenterWindow::Impl.
        drop(unsafe { Box::from_raw(c) });
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_center_show(c: &mut Center, en: bool, dedicated: bool, animate: bool) {
    c.en = en;
    c.dedicated = dedicated;
    c.shown = true;
    c.failed = false;
    c.ui = Interaction::default();
    c.motion = Motion {
        opacity: if animate { 0.32 } else { 1. },
        switch: RADIOS.map(|k| if c.on(k) { 1. } else { 0. }),
        ..Motion::default()
    };
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_center_close(c: &mut Center) {
    c.clear()
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_center_read(c: &mut Center, q: &Queue, now: u64, force: bool) {
    if c.shown && c.topology != c.scanned {
        if q.send("brightness-rescan", &json!(c.topology)) {
            c.scanned = c.topology;
            c.full_read = Some(now)
        }
        return;
    }
    let period = if c.page == Page::Brightness {
        10_000
    } else {
        20_000
    };
    let full = c.shown
        && c.ui.drag.is_none()
        && (force
            || c.full_read
                .is_none_or(|at| now.saturating_sub(at) >= period));
    if q.send("refresh", &json!(full)) && full {
        c.full_read = Some(now);
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_center_snapshot(
    c: &mut Center,
    raw: Str,
    now: u64,
    bluetooth: bool,
) -> Effects {
    let mut e = Effects::default();
    if let Some(next) = raw
        .get()
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
        .filter(Value::is_object)
    {
        if bluetooth {
            if c.radio() {
                c.devices = next;
                e.redraw = true;
            }
        } else {
            c.snapshot(next, &mut e);
            c.expire(now);
        }
    }
    e
}
#[repr(C)]
pub struct Frame {
    moving: bool,
    redraw: bool,
    done: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_center_step(c: &mut Center, dt: f32, retiring: bool) -> Frame {
    // Exponential easing gives the same curve at 60 Hz and 144 Hz. Snap the
    // tail so no timer remains active. A one-second step settles reduced motion.
    let mut frame = Frame {
        moving: false,
        redraw: false,
        done: false,
    };
    let mut approach = |v: &mut f32, to: f32, rate: f32, paint: bool| {
        if *v == to {
            return;
        }
        let remaining = (*v - to) * (-rate * dt.max(0.)).exp();
        *v = if dt >= 1. || remaining.abs() < 0.003 {
            to
        } else {
            to + remaining
        };
        frame.moving |= *v != to;
        frame.redraw |= paint;
    };
    if retiring {
        approach(&mut c.motion.opacity, 0., 53., false);
        frame.done = !frame.moving;
    } else {
        approach(&mut c.motion.opacity, 1., 36., false);
        approach(&mut c.motion.slide, 0., 42., true);
        approach(&mut c.motion.lift, 0., 48., true);
        approach(
            &mut c.motion.ink,
            if c.ui.hover.is_some() { 1. } else { 0. },
            40.,
            true,
        );
        approach(&mut c.motion.link, if c.link { 1. } else { 0. }, 36., true);
        for (i, key) in RADIOS.iter().enumerate() {
            let on = c.on(key);
            approach(&mut c.motion.switch[i], if on { 1. } else { 0. }, 36., true);
        }
    }
    frame
}

const _: () = {
    assert!(size_of::<Status>() == 16);
    assert!(size_of::<Effects>() == 16);
    assert!(size_of::<Frame>() == 3);
};

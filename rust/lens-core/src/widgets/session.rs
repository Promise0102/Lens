//! Shared page protocol, native menu commands and transactional window changes.
use super::{paint::*, settings::*, wire::*};
use serde::Serialize;
pub mod panel;
#[repr(C)]
struct Fields {
    kind: Str,
    enabled: bool,
    running: bool,
    locked: bool,
    material: Str,
    status: i32,
    load: i32,
    error: Wide,
    width: i32,
    height: i32,
    applied: bool,
    saved: bool,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct State<'a> {
    version: u8,
    #[serde(rename = "type")]
    kind: String,
    enabled: bool,
    running: bool,
    locked: bool,
    material: &'a str,
    material_status: &'a str,
    load_status: &'a str,
    error: String,
    width: i32,
    height: i32,
    result: &'a str,
    saved: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_widget_state(f: &Fields, extra: Wide, out: Writer) {
    let state = State {
        version: 1,
        kind: format!("{}-state", f.kind.get().unwrap_or_default()),
        enabled: f.enabled,
        running: f.running,
        locked: f.locked,
        material: f.material.get().unwrap_or("none"),
        material_status: match f.status {
            0 => "inactive",
            1 => "native-starting",
            2 => "native-ready",
            _ => "transparent-fallback",
        },
        load_status: match f.load {
            1 => "loaded",
            2 => "recovered",
            3 => "failed",
            _ => "fresh",
        },
        error: String::from_utf16_lossy(f.error.units()),
        width: f.width,
        height: f.height,
        result: if f.applied { "applied" } else { "snapshot" },
        saved: f.saved,
    };
    if let Ok(mut s) = serde_json::to_string(&state) {
        if !extra.units().is_empty() {
            s.pop();
            s.push_str(&String::from_utf16_lossy(extra.units()));
            s.push('}')
        }
        out.send(&s)
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_widget_material(w: &Window, solid: bool) -> *const std::ffi::c_char {
    let value = if w.transparent {
        c"none"
    } else if solid && w.solid {
        c"solid"
    } else if w.acrylic {
        c"acrylic"
    } else if w.frosted {
        c"frosted-glass"
    } else {
        c"liquid-glass"
    };
    value.as_ptr()
}
pub(super) fn color(rgb: u32) -> String {
    format!("#{:06x}", rgb & 0xffffff)
}
pub(super) fn extra(value: impl Serialize, out: Writer) {
    let Ok(mut s) = serde_json::to_string(&value) else {
        return;
    };
    if s.len() > 2 {
        s.pop();
        s.replace_range(..1, ",");
        out.send(&s)
    }
}
#[unsafe(no_mangle)]
pub(crate) extern "C" fn lens_widget_action(
    id: i32,
    w: &mut Window,
    b: &Window,
    limits: Limits,
    solid: bool,
) -> bool {
    match id {
        0 => w.enabled = false,
        2 => {
            *w = Window {
                enabled: w.enabled,
                ..Window::defaults(limits)
            }
        }
        3 => w.locked = !w.locked,
        4 | 5 | 9 | 11 => {
            w.acrylic = id == 11;
            w.frosted = id == 5;
            w.transparent = id == 9;
            if solid || id == 11 {
                w.solid = false
            }
        }
        6 => {
            w.x = b.x;
            w.y = b.y;
            w.width = b.width;
            w.height = b.height;
            w.placed = true;
        }
        8 => {
            if solid {
                w.acrylic = false;
                w.solid = true;
                w.transparent = false
            }
        }
        _ => return false,
    }
    true
}
#[unsafe(no_mangle)]
extern "C" fn lens_widget_fit(w: &mut Window, l: Limits, square: bool) {
    if square {
        w.width = 190;
        w.height = 190
    } else if w.width < l.width {
        w.width = l.width;
        w.height = l.height
    }
}
pub(super) struct Page {
    pub(super) enable: i32,
    none: i32,
    scale: i32,
    solid: bool,
}
impl Page {
    pub(super) fn new(kind: &str) -> Option<Self> {
        let (enable, none, scale) = match kind {
            "almanac" => (48, 5897956, 5906439),
            "performance" => (41, 5897955, 5906690),
            "todayTodo" => (16272, 5897960, 5906941),
            "pomodoro" => (2964051, 5897961, 5907694),
            "countdown" => (2964330, 5897962, 5907945),
            "moments" => (5897267, 5897963, 5907443),
            _ => return None,
        };
        Some(Self {
            enable,
            none,
            scale,
            solid: kind == "todayTodo",
        })
    }
    pub(super) fn material(&self, id: i32) -> i32 {
        match id {
            4 => self.enable + 2,
            5 => self.enable + 3,
            11 => self.enable + 4,
            9 => self.none,
            8 if self.solid => self.enable + 5,
            _ => 0,
        }
    }
    pub(super) fn apply(&self, w: &mut Window, id: i32, l: Limits, square: bool) -> i32 {
        if id == self.enable || id == self.enable + 1 {
            w.enabled = id == self.enable
        } else if id == self.enable + 5 + i32::from(self.solid) {
            *w = Window {
                enabled: w.enabled,
                ..Window::defaults(l)
            };
            if square {
                lens_widget_fit(w, l, true)
            }
            return 2;
        } else if (self.scale..=self.scale + 250).contains(&id) {
            w.scale(50 + id - self.scale, if square { 190 } else { l.width }, l);
        } else if let Some(action) = [4, 5, 9, 11, 8]
            .into_iter()
            .find(|&a| id != 0 && self.material(a) == id)
        {
            lens_widget_action(action, w, &Window::default(), l, self.solid);
        } else {
            return 0;
        }
        1
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_widget_selection(kind: Str, id: i32) -> i32 {
    kind.get().and_then(Page::new).map_or(0, |p| p.material(id))
}
#[unsafe(no_mangle)]
extern "C" fn lens_widget_page(kind: Str, id: i32, w: &mut Window, l: Limits, square: bool) -> i32 {
    kind.get()
        .and_then(Page::new)
        .map_or(0, |p| p.apply(w, id, l, square))
}
#[unsafe(no_mangle)]
extern "C" fn lens_widget_midnight(h: u32, m: u32, s: u32, ms: u32) -> u32 {
    let elapsed = ((h as u64 * 60 + m as u64) * 60 + s as u64) * 1000 + ms as u64;
    86400000u64.saturating_sub(elapsed).clamp(100, 3600000) as u32
}
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum FailurePolicy {
    Runtime,
    LayerFirst,
    RollbackFirst,
}
#[repr(C)]
pub(crate) struct Host {
    pub(crate) ctx: Ptr,
    pub(crate) run: extern "C" fn(Ptr, &Window, bool) -> bool,
    save: extern "C" fn(Ptr, &Window) -> bool,
    bounds: extern "C" fn(Ptr, &mut Window),
    pub(crate) layer: extern "C" fn(Ptr) -> bool,
}
impl Host {
    pub(crate) fn apply(
        &self,
        old: &Window,
        next: &mut Window,
        l: Limits,
        policy: FailurePolicy,
    ) -> Result<(), &'static str> {
        self.transact(old, next, l, policy)
    }
}
impl Transaction for Host {
    fn run(&self, p: &Window, rollback: bool) -> bool {
        (self.run)(self.ctx, p, rollback)
    }
    fn save(&self, p: &Window) -> bool {
        (self.save)(self.ctx, p)
    }
    fn bounds(&self, p: &mut Window) {
        (self.bounds)(self.ctx, p)
    }
    fn layer(&self) -> bool {
        (self.layer)(self.ctx)
    }
}
trait Transaction {
    fn run(&self, p: &Window, rollback: bool) -> bool;
    fn save(&self, p: &Window) -> bool;
    fn bounds(&self, p: &mut Window);
    fn layer(&self) -> bool;
    fn transact(
        &self,
        old: &Window,
        next: &mut Window,
        l: Limits,
        policy: FailurePolicy,
    ) -> Result<(), &'static str> {
        let applied = self.run(next, false);
        let layer = !applied && self.layer();
        if applied {
            if next.enabled {
                let mut b = Window::default();
                self.bounds(&mut b);
                b.constrain(l);
                next.x = b.x;
                next.y = b.y;
                next.width = b.width;
                next.height = b.height;
                next.placed = b.placed;
            }
            if self.save(next) {
                return Ok(());
            }
        }
        let restored = self.run(old, true);
        Err(
            if layer && (restored || policy != FailurePolicy::RollbackFirst) {
                "layer"
            } else if !restored && (applied || policy != FailurePolicy::Runtime) {
                "rollback"
            } else if applied {
                "save"
            } else {
                "runtime"
            },
        )
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_widget_apply(
    host: &Host,
    old: &Window,
    next: &mut Window,
    l: Limits,
    report: bool,
    error: Writer,
) -> bool {
    let policy = if report {
        FailurePolicy::LayerFirst
    } else {
        FailurePolicy::Runtime
    };
    let result = host.apply(old, next, l, policy);
    error.send(result.err().unwrap_or(""));
    result.is_ok()
}
pub(super) fn read(files: &Files, path: Str, limit: usize) -> serde_json::Value {
    path.get()
        .and_then(|s| files.text(s, limit))
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}
pub(super) fn number(
    data: &serde_json::Value,
    key: &str,
    low: i32,
    high: i32,
    default: i32,
) -> i32 {
    data[key]
        .as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .filter(|v| (low..=high).contains(v))
        .unwrap_or(default)
}

#[unsafe(no_mangle)]
extern "C" fn lens_widget_scroll_input(
    almanac: bool,
    message: u32,
    key: u32,
    wheel: i32,
    visible: f32,
    delta: &mut f32,
) -> i32 {
    let step = if almanac { 40. } else { 28. };
    *delta = match message {
        0x020a => -(wheel as f32) * if almanac { 40. } else { 84. } / 120.,
        0x020e if almanac => wheel as f32 * 40. / 120.,
        0x0100 => match key {
            0x25 if almanac => -step,
            0x27 if almanac => step,
            0x26 => -step,
            0x28 => step,
            0x21 if !almanac => -visible,
            0x22 if !almanac => visible,
            0x24 => 0.,
            0x23 => f32::MAX,
            _ => return 0,
        },
        _ => return 0,
    };
    if message == 0x0100 && matches!(key, 0x23 | 0x24) {
        2
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transaction_and_window_pages() {
        let mut w = Window::default();
        let mut d = 0.;
        assert_eq!(
            lens_widget_scroll_input(false, 0x20a, 0, 120, 150., &mut d),
            1
        );
        assert_eq!(d, -84.);
        assert_eq!(
            lens_widget_scroll_input(true, 0x100, 0x23, 0, 0., &mut d),
            2
        );
        assert_eq!(d, f32::MAX);
        let page = Page::new("pomodoro").unwrap();
        assert_eq!(page.apply(&mut w, 2964051, STANDARD, false), 1);
        assert!(w.enabled);
        page.apply(&mut w, page.scale + 100, STANDARD, false);
        assert_eq!((w.width, w.height), (600, 285));
        assert_eq!(lens_widget_midnight(23, 59, 59, 999), 100);
        extern "C" fn run(_: Ptr, _: &Window, rollback: bool) -> bool {
            !rollback
        }
        extern "C" fn bounds(_: Ptr, b: &mut Window) {
            b.width = 950
        }
        extern "C" fn save(_: Ptr, _: &Window) -> bool {
            false
        }
        extern "C" fn layer(_: Ptr) -> bool {
            false
        }
        let host = Host {
            ctx: std::ptr::null_mut(),
            run,
            save,
            bounds,
            layer,
        };
        assert_eq!(
            host.apply(&Window::default(), &mut w, STANDARD, FailurePolicy::Runtime),
            Err("rollback")
        );
        assert_eq!(w.width, 720);
        extern "C" fn placement(_: Ptr) -> bool {
            true
        }
        extern "C" fn failed(_: Ptr, _: &Window, _: bool) -> bool {
            false
        }
        let failed_host = Host {
            run: failed,
            layer: placement,
            ..host
        };
        let apply = |policy| {
            failed_host.apply(&Window::default(), &mut Window::default(), STANDARD, policy)
        };
        assert_eq!(apply(FailurePolicy::LayerFirst), Err("layer"));
        assert_eq!(apply(FailurePolicy::RollbackFirst), Err("rollback"));
    }
}

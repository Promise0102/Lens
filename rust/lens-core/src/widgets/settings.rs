//! Shared window geometry, material and recoverable widget settings.
use super::wire::*;
use serde::{Deserialize, Serialize};
const COLOR: i32 = 0x2c2c2e;
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Window {
    pub enabled: bool,
    pub locked: bool,
    pub frosted: bool,
    pub placed: bool,
    pub transparent: bool,
    pub solid: bool,
    pub color: i32,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub acrylic: bool,
}
impl Default for Window {
    fn default() -> Self {
        Self {
            enabled: false,
            locked: false,
            frosted: false,
            placed: false,
            transparent: false,
            solid: false,
            color: COLOR,
            x: 0,
            y: 0,
            width: 400,
            height: 190,
            acrylic: false,
        }
    }
}
impl Window {
    pub fn material(&self) -> &'static str {
        if self.transparent {
            "none"
        } else if self.solid {
            "solid"
        } else if self.acrylic {
            "acrylic"
        } else if self.frosted {
            "frosted-glass"
        } else {
            "liquid-glass"
        }
    }
    pub fn set_material(&mut self, name: &str) -> bool {
        if !matches!(
            name,
            "none" | "solid" | "acrylic" | "frosted-glass" | "liquid-glass" | "liquid-glass-studio"
        ) {
            return false;
        }
        self.transparent = name == "none";
        self.solid = name == "solid";
        self.acrylic = name == "acrylic";
        self.frosted = name == "frosted-glass";
        true
    }
    pub fn clamp(&mut self) {
        self.constrain(STANDARD)
    }
    pub fn constrain(&mut self, l: Limits) {
        self.width = self.width.max(l.min_w).min(l.max_w);
        self.height = self.height.max(l.min_h).min(l.max_h);
        self.x = self.x.clamp(-100000, 100000);
        self.y = self.y.clamp(-100000, 100000);
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct WindowFile {
    version: u8,
    enabled: bool,
    locked: bool,
    material: String,
    placed: bool,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    #[serde(default = "color", skip_serializing_if = "is_default_color")]
    panel_color: i32,
}
fn color() -> i32 {
    COLOR
}
fn is_default_color(n: &i32) -> bool {
    *n == COLOR
}
impl From<&Window> for WindowFile {
    fn from(w: &Window) -> Self {
        Self {
            version: 1,
            enabled: w.enabled,
            locked: w.locked,
            material: w.material().into(),
            placed: w.placed,
            x: w.x,
            y: w.y,
            width: w.width,
            height: w.height,
            panel_color: w.color,
        }
    }
}
impl WindowFile {
    pub fn unpack(self) -> Option<Window> {
        let w = self;
        let mut window = Window {
            enabled: w.enabled,
            locked: w.locked,
            placed: w.placed,
            x: w.x,
            y: w.y,
            width: w.width,
            height: w.height,
            color: w.panel_color,
            ..Window::default()
        };
        if w.version != 1 || !window.set_material(&w.material) {
            return None;
        }
        Some(window)
    }
}
#[repr(C)]
pub(crate) struct Files {
    ctx: Ptr,
    exists: extern "C" fn(Ptr, Str) -> bool,
    read: extern "C" fn(Ptr, Str, usize, Sink) -> bool,
    write: extern "C" fn(Ptr, Str, Str) -> bool,
    rename: extern "C" fn(Ptr, Str, Str) -> bool,
    remove: extern "C" fn(Ptr, Str),
}
impl Files {
    pub(crate) fn exists(&self, path: &str) -> bool {
        (self.exists)(self.ctx, Str::new(path))
    }
    fn read(&self, path: &str) -> Option<String> {
        self.text(path, 8192)
    }
    pub fn text(&self, path: &str, limit: usize) -> Option<String> {
        if path.is_empty() {
            return None;
        }
        Sink::receive(|out| (self.read)(self.ctx, Str::new(path), limit, out))
    }
    // Secondary timer, media and appearance files use an atomic replacement
    // with no backups. A disabled store is intentionally a successful no-op.
    pub fn replace(&self, path: &str, text: &str) -> bool {
        if path.is_empty() {
            return true;
        }
        let pending = format!("{path}.tmp");
        if self.write(&pending, text) && self.rename(&pending, path) {
            return true;
        }
        self.remove(&pending);
        false
    }
    pub(crate) fn write(&self, path: &str, s: &str) -> bool {
        (self.write)(self.ctx, Str::new(path), Str::new(s))
    }
    pub(crate) fn rename(&self, a: &str, b: &str) -> bool {
        (self.rename)(self.ctx, Str::new(a), Str::new(b))
    }
    pub(crate) fn remove(&self, path: &str) {
        (self.remove)(self.ctx, Str::new(path))
    }
    pub fn save<T>(&self, path: &str, text: &str, decode: impl FnOnce(&str) -> Option<T>) -> bool {
        if path.is_empty() {
            return false;
        }
        let mut original = None;
        if self.exists(path) {
            let Some(data) = self.read(path) else {
                return false;
            };
            if decode(&data).is_some() {
                original = Some(data)
            } else {
                let base = format!("{path}.corrupt");
                let free = (0..1024)
                    .map(|n| {
                        if n == 0 {
                            base.clone()
                        } else {
                            format!("{base}.{n}")
                        }
                    })
                    .find(|p| !self.exists(p));
                if !free.is_some_and(|p| self.rename(path, &p)) {
                    return false;
                }
            }
        }
        let temp = format!("{path}.tmp");
        let backup = format!("{path}.bak.tmp");
        if self.write(&temp, text)
            && original.as_ref().is_none_or(|s| {
                self.write(&backup, s) && self.rename(&backup, &format!("{path}.bak"))
            })
            && self.rename(&temp, path)
        {
            return true;
        }
        self.remove(&temp);
        self.remove(&backup);
        false
    }
}
impl Files {
    pub fn load<T>(
        &self,
        path: Str,
        decode: impl Fn(&str) -> Option<T>,
        mut accept: impl FnMut(T) -> bool,
    ) -> i32 {
        let Some(path) = path.get().filter(|s| !s.is_empty()) else {
            return 3;
        };
        let mut state = 0;
        for (i, p) in [path, &format!("{path}.bak")].into_iter().enumerate() {
            if self.exists(p) {
                if let Some(s) = self.read(p).and_then(|text| decode(&text)) {
                    if accept(s) {
                        return i as i32 + 1;
                    }
                }
                state = 3
            }
        }
        state
    }
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Limits {
    pub width: i32,
    pub height: i32,
    pub min_w: i32,
    pub min_h: i32,
    pub max_w: i32,
    pub max_h: i32,
    pub fit: bool,
}
pub const STANDARD: Limits = Limits {
    width: 400,
    height: 190,
    min_w: 320,
    min_h: 152,
    max_w: 720,
    max_h: 720,
    fit: false,
};
impl Window {
    pub fn defaults(l: Limits) -> Self {
        Self {
            width: l.width,
            height: l.height,
            ..Self::default()
        }
    }
    pub fn valid(&self, l: Limits) -> bool {
        (l.min_w..=l.max_w).contains(&self.width)
            && (l.min_h..=l.max_h).contains(&self.height)
            && (-100000..=100000).contains(&self.x)
            && (-100000..=100000).contains(&self.y)
            && (0..=0xffffff).contains(&self.color)
    }
    pub fn percent(&self, base: i32) -> i32 {
        if base <= 0 {
            return 100;
        }
        ((self.width as i64 * 100 + (base / 2) as i64) / base as i64).clamp(50, 300) as i32
    }
    pub fn scale(&mut self, pct: i32, base: i32, l: Limits) {
        let base = if base > 0 { base } else { l.width };
        let aspect = if self.width > 0 {
            self.height as f64 / self.width as f64
        } else {
            l.height as f64 / base.max(1) as f64
        };
        self.width = ((base as i64 * pct.clamp(50, 300) as i64 + 50) / 100)
            .max(l.min_w as i64)
            .min(l.max_w as i64) as i32;
        self.height = ((self.width as f64 * aspect).round() as i32)
            .max(l.min_h)
            .min(l.max_h);
    }
    fn decode(text: &str, l: Limits) -> Option<Self> {
        if text.len() > 8192 || !text.trim_start().starts_with('{') {
            return None;
        }
        serde_json::from_str::<WindowFile>(text)
            .ok()?
            .unpack()
            .filter(|w| w.valid(l))
    }
    fn encode(&self, l: Limits) -> Option<String> {
        if !self.valid(l) {
            return None;
        }
        serde_json::to_string(&WindowFile::from(self)).ok()
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_widget_default(l: Limits) -> Window {
    Window::defaults(l)
}
#[unsafe(no_mangle)]
extern "C" fn lens_widget_valid(w: &Window, l: Limits) -> bool {
    w.valid(l)
}
#[unsafe(no_mangle)]
extern "C" fn lens_widget_clamp(w: &mut Window, l: Limits) {
    w.constrain(l)
}
#[unsafe(no_mangle)]
extern "C" fn lens_widget_percent(w: &Window, base: i32) -> i32 {
    w.percent(base)
}
#[unsafe(no_mangle)]
extern "C" fn lens_widget_scale(w: &mut Window, pct: i32, base: i32, l: Limits) {
    w.scale(pct, base, l)
}
#[unsafe(no_mangle)]
extern "C" fn lens_widget_decode(s: Str, w: &mut Window, l: Limits) -> bool {
    s.get().and_then(|s| Window::decode(s, l)).is_some_and(|v| {
        *w = v;
        true
    })
}
#[unsafe(no_mangle)]
extern "C" fn lens_widget_encode(w: &Window, out: Sink, l: Limits) -> bool {
    w.encode(l).is_some_and(|s| out.send(&s))
}
#[unsafe(no_mangle)]
pub(super) extern "C" fn lens_widget_load(files: &Files, path: Str, w: &mut Window, l: Limits) -> i32 {
    files.load(
        path,
        |s| Window::decode(s, l),
        |v| {
            *w = v;
            true
        },
    )
}
#[unsafe(no_mangle)]
pub(super) extern "C" fn lens_widget_save(files: &Files, path: Str, w: &Window, l: Limits) -> bool {
    w.encode(l).is_some_and(|s| {
        path.get()
            .is_some_and(|path| files.save(path, &s, |s| Window::decode(s, l)))
    })
}

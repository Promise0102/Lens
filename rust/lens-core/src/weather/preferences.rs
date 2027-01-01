//! Strict weather preferences. Includes the pre-style file format and
//! file-store replacement protocol used by the other widgets.
use super::*;
pub(super) use crate::widgets::settings::{Files, Window, WindowFile};
fn default_style() -> i32 {
    1
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    city: String,
    #[serde(default = "default_style")]
    style: i32,
    window: WindowFile,
}
#[repr(C)]
pub(super) struct Settings {
    pub window: Window,
    pub style: i32,
    pub city: Str,
}
#[derive(Clone)]
pub(super) struct Preferences {
    pub window: Window,
    pub style: i32,
    pub city: String,
}
impl Settings {
    pub fn read(&self) -> Option<Preferences> {
        Some(Preferences {
            window: self.window,
            style: self.style,
            city: self.city.get()?.into(),
        })
    }
}
impl Preferences {
    pub fn borrow(&self) -> Settings {
        Settings {
            window: self.window,
            style: self.style,
            city: Str::new(&self.city),
        }
    }
    fn valid(&self) -> bool {
        let w = &self.window;
        valid_city(&self.city)
            && (1..=4).contains(&self.style)
            && w.valid(crate::widgets::settings::STANDARD)
    }
    fn encode(&self) -> Option<String> {
        if !self.valid() {
            return None;
        }
        let w = &self.window;
        serde_json::to_string(&File {
            city: self.city.clone(),
            style: self.style,
            window: WindowFile::from(w),
        })
        .ok()
    }
    fn decode(text: &str) -> Option<Self> {
        // Serde structs also accept positional arrays. Keep both objects
        // mandatory and let the typed parse reject duplicate or unknown keys.
        if !codec::parse(text, 8192, 3)?["window"].is_object() {
            return None;
        }
        let File {
            city,
            style,
            window: w,
        } = serde_json::from_str(text).ok()?;
        let window = w.unpack()?;
        let p = Self {
            city,
            style,
            window,
        };
        p.valid().then_some(p)
    }
}
#[repr(C)]
pub(super) struct Target {
    pub(super) ctx: Ptr,
    pub(super) put: extern "C" fn(Ptr, &Settings) -> bool,
}
impl Target {
    pub fn send(&self, p: &Preferences) -> bool {
        (self.put)(self.ctx, &p.borrow())
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_preferences_decode(text: Str, out: Target) -> bool {
    text.get()
        .and_then(Preferences::decode)
        .is_some_and(|p| out.send(&p))
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_preferences_encode(p: &Settings, out: Sink) -> bool {
    p.read()
        .and_then(|p| p.encode())
        .is_some_and(|s| out.send(&s))
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_preferences_load(files: &Files, path: Str, out: Target) -> i32 {
    files.load(path, Preferences::decode, |s| out.send(&s))
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_preferences_save(files: &Files, path: Str, p: &Settings) -> bool {
    p.read().and_then(|p| p.encode()).is_some_and(|s| {
        path.get()
            .is_some_and(|path| files.save(path, &s, Preferences::decode))
    })
}

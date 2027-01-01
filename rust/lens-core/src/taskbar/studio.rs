//! Per-widget glass, corner and acrylic settings. The material ABI supplies the
//! defaults and slot IDs. Rust owns page edits and the sparse file.
use crate::widgets::{
    paint::Wide,
    settings::Files,
    wire::{Ptr, Sink, Str},
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
const LIMIT: usize = 512 * 1024;
const FIELDS: [&str; 31] = [
    "refThickness",
    "refFactor",
    "refDistance",
    "refDispersion",
    "tintRed",
    "tintGreen",
    "tintBlue",
    "tintAlpha",
    "blurRadius",
    "glareAngle",
    "glareFactor",
    "glareRange",
    "glareHardness",
    "glareConvergence",
    "glareOppositeFactor",
    "fresnelFactor",
    "fresnelRange",
    "fresnelHardness",
    "darkEdgeFactor",
    "darkEdgeWidth",
    "darkEdgeRange",
    "darkEdgeFade",
    "darkEdgeSoftness",
    "darkEdgeLighting",
    "shadowFactor",
    "shadowExpand",
    "shadowX",
    "shadowY",
    "frostTint",
    "frostBlur",
    "frostBrightness",
];
const ACRYLIC: [&str; 4] = [
    "acrylicColor",
    "acrylicOpacity",
    "acrylicBlur",
    "acrylicGrain",
];

#[path = "acrylic.rs"]
pub(super) mod acrylic;
#[path = "studio_settings.rs"]
mod studio_settings;
use studio_settings::Studio;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Defaults {
    glass: Studio,
    acrylic: [u32; 4],
    corner: f32,
    min: f32,
    max: f32,
}
#[repr(C)]
pub struct Host {
    context: Ptr,
    shown: extern "C" fn(Ptr, u32) -> u32,
    glass: extern "C" fn(u32, *const Studio, *const f32),
    acrylic: extern "C" fn(u32, *const [u32; 4]),
}
#[repr(i32)]
#[derive(Debug, PartialEq)]
pub enum Reply {
    Ignore,
    State,
    Flush,
}
#[derive(Clone, Copy, Default)]
struct Entry {
    glass: Option<Studio>,
    corner: Option<f32>,
    acrylic: Option<[u32; 4]>,
}
#[derive(Clone, Copy, PartialEq)]
enum Target {
    All,
    Glass,
    Acrylic,
}
impl Entry {
    fn empty(&self) -> bool {
        self.glass.is_none() && self.corner.is_none() && self.acrylic.is_none()
    }
    fn set(&mut self, d: &Defaults, k: &str, v: &Value) -> Option<Target> {
        if let Some(index) = ACRYLIC.iter().position(|&key| key == k) {
            let max = if index == 0 { 0xffffff } else { 100 };
            let n = v.as_f64()?;
            if n.fract() != 0.0 || !(0.0..=f64::from(max)).contains(&n) {
                return None;
            }
            self.acrylic.get_or_insert(d.acrylic)[index] = n as u32;
            return Some(Target::Acrylic);
        }
        if k == "cornerRadius" {
            let value = v.as_f64()? as f32;
            if !(d.min..=d.max).contains(&value) {
                return None;
            }
            self.corner = Some(value);
        } else if k == "blurEdge" {
            let bit = v.as_bool()?;
            self.glass.get_or_insert(d.glass).edge = bit as u32;
        } else {
            let index = FIELDS.iter().position(|&key| key == k)?;
            let n = v.as_f64()? as f32;
            let g = self.glass.get_or_insert(d.glass);
            *g.first.iter_mut().chain(&mut g.rest).nth(index)? = n;
            *g = g.sanitized();
        }
        Some(Target::Glass)
    }
    fn decode(&mut self, d: &Defaults, v: &Value) {
        let Some(obj) = v.as_object() else { return };
        // A mistyped glass key still establishes a fresh default glass record.
        if obj.contains_key("blurEdge") || FIELDS.iter().any(|&key| obj.contains_key(key)) {
            self.glass = Some(d.glass)
        }
        for (k, v) in obj {
            self.set(d, k, v);
        }
    }
    fn json(self) -> Value {
        let rounded = |n: f32| json!((f64::from(n) * 1000.0).round() / 1000.0);
        let mut v = json!({});
        if let Some(g) = self.glass {
            v["blurEdge"] = json!(g.edge != 0);
            for (k, n) in FIELDS.into_iter().zip(g.first.into_iter().chain(g.rest)) {
                v[k] = rounded(n)
            }
        }
        if let Some(radius) = self.corner {
            v["cornerRadius"] = rounded(radius)
        }
        if let Some(a) = self.acrylic {
            for (k, n) in ACRYLIC.into_iter().zip(a) {
                v[k] = json!(n)
            }
        }
        v
    }
    fn apply(&self, host: &Host, scope: u32, target: Target) {
        if target != Target::Acrylic {
            (host.glass)(
                scope,
                self.glass
                    .as_ref()
                    .map_or(std::ptr::null(), std::ptr::from_ref),
                self.corner
                    .as_ref()
                    .map_or(std::ptr::null(), std::ptr::from_ref),
            );
        }
        if target != Target::Glass {
            (host.acrylic)(
                scope,
                self.acrylic
                    .as_ref()
                    .map_or(std::ptr::null(), std::ptr::from_ref),
            );
        }
    }
}

struct Kind {
    name: String,
    slots: Vec<u32>,
}
pub struct Model {
    defaults: Defaults,
    kinds: Vec<Kind>,
    rows: BTreeMap<u32, Entry>,
    dirty: bool,
    failed: bool,
}
impl Model {
    fn file_scope(&self, key: &str) -> Option<u32> {
        let (kind, slot) = match key.split_once('.') {
            Some((k, s)) if s.bytes().all(|c| c.is_ascii_digit()) => {
                (k, s.parse::<usize>().ok().filter(|&n| n != 0)?)
            }
            Some(_) => return None,
            None => (key, 0),
        };
        self.kinds
            .iter()
            .find(|v| v.name == kind)?
            .slots
            .get(slot)
            .copied()
    }
    fn shown(&self, host: &Host, key: &str) -> u32 {
        self.kinds
            .iter()
            .find(|v| v.name == key)
            .map_or(0, |v| (host.shown)(host.context, v.slots[0]))
    }
    fn restore(&mut self, host: &Host, text: &str) {
        let old = std::mem::take(&mut self.rows);
        self.dirty = false;
        if let Ok(v) = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}'))
            && let Some(obj) = v["components"].as_object()
        {
            for (key, entry) in obj {
                let Some(scope) = self.file_scope(key) else {
                    continue;
                };
                let mut parsed = Entry::default();
                parsed.decode(&self.defaults, entry);
                // Slot aliases (e.g. .01 and .1) override only present surfaces.
                if !parsed.empty() {
                    let row = self.rows.entry(scope).or_default();
                    row.glass = parsed.glass.or(row.glass);
                    row.corner = parsed.corner.or(row.corner);
                    row.acrylic = parsed.acrylic.or(row.acrylic);
                }
            }
        }
        for kind in &self.kinds {
            let scope = kind.slots[0];
            self.rows
                .get(&scope)
                .copied()
                .unwrap_or_default()
                .apply(host, scope, Target::Glass);
        }
        for (&scope, row) in &self.rows {
            if row.glass.is_some() {
                row.apply(host, scope, Target::Glass)
            }
        }
        for (&scope, row) in &self.rows {
            if row.corner.is_some() {
                row.apply(host, scope, Target::Glass)
            }
        }
        for (&scope, row) in &old {
            if row.acrylic.is_some() && self.rows.get(&scope).is_none_or(|r| r.acrylic.is_none()) {
                Entry::default().apply(host, scope, Target::Acrylic)
            }
        }
        for (&scope, row) in &self.rows {
            if row.acrylic.is_some() {
                row.apply(host, scope, Target::Acrylic)
            }
        }
    }
    fn document(&self, page: Option<&Host>) -> Value {
        let mut components = json!({});
        for kind in &self.kinds {
            if let Some(host) = page {
                let scope = (host.shown)(host.context, kind.slots[0]);
                let mut row = self.rows.get(&scope).copied().unwrap_or_default();
                row.glass.get_or_insert(self.defaults.glass);
                row.corner.get_or_insert(self.defaults.corner);
                row.acrylic.get_or_insert(self.defaults.acrylic);
                components[&kind.name] = row.json();
            } else {
                for (slot, id) in kind.slots.iter().enumerate() {
                    if let Some(row) = self.rows.get(id) {
                        let key = if slot == 0 {
                            kind.name.clone()
                        } else {
                            format!("{}.{slot}", kind.name)
                        };
                        components[key] = row.json();
                    }
                }
            }
        }
        let mut result = json!({"version":1,"components":components});
        if page.is_some() {
            result["type"] = json!("glass-settings-state");
            result["saved"] = json!(!self.failed);
        }
        result
    }
    fn reset(&mut self, host: &Host, scope: u32, target: Target) -> bool {
        if scope == 0 {
            return false;
        }
        let mut row = self.rows.get(&scope).copied().unwrap_or_default();
        if target != Target::Acrylic {
            self.dirty |= row.glass.take().is_some();
            self.dirty |= row.corner.take().is_some();
            row.apply(host, scope, Target::Glass);
        }
        if target != Target::Glass && row.acrylic.take().is_some() {
            self.dirty = true;
            row.apply(host, scope, Target::Acrylic);
        }
        if row.empty() {
            self.rows.remove(&scope);
        } else {
            self.rows.insert(scope, row);
        }
        true
    }
    fn message(&mut self, host: &Host, raw: &str) -> Reply {
        if !raw.contains("glass-settings") {
            return Reply::Ignore;
        }
        let Ok(m) = serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}')) else {
            return Reply::Ignore;
        };
        if m["scope"] != "glass-settings" {
            return Reply::Ignore;
        }
        if m["version"].as_i64() != Some(1) {
            return Reply::State;
        }
        let component = m["component"].as_str().unwrap_or_default();
        match m["action"].as_str() {
            Some("reset") => {
                let target = match m.get("target") {
                    None => Target::All,
                    Some(v) if v == "glass" => Target::Glass,
                    Some(v) if v == "acrylic" => Target::Acrylic,
                    _ => return Reply::State,
                };
                self.reset(host, self.shown(host, component), target);
                Reply::Flush
            }
            Some("set") => {
                let scope = self.shown(host, component);
                if scope == 0 {
                    return Reply::State;
                }
                let mut row = self.rows.get(&scope).copied().unwrap_or_default();
                let Some(target) = row.set(
                    &self.defaults,
                    m["key"].as_str().unwrap_or_default(),
                    &m["value"],
                ) else {
                    return Reply::State;
                };
                self.rows.insert(scope, row);
                self.dirty = true;
                row.apply(host, scope, target);
                if m["final"] == false {
                    Reply::Ignore
                } else {
                    Reply::Flush
                }
            }
            _ => Reply::State,
        }
    }
    fn flush(&mut self, save: impl FnOnce(&str) -> bool) -> bool {
        if self.dirty {
            self.failed =
                !serde_json::to_string_pretty(&self.document(None)).is_ok_and(|text| save(&text));
            self.dirty = self.failed;
        }
        !self.failed
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_studio_new(d: &Defaults) -> *mut Model {
    Box::into_raw(Box::new(Model {
        defaults: *d,
        kinds: Vec::new(),
        rows: BTreeMap::new(),
        dirty: false,
        failed: false,
    }))
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_studio_free(p: *mut Model) {
    if !p.is_null() {
        // SAFETY: unique owner in GlassSettingsSession.
        drop(unsafe { Box::from_raw(p) });
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_studio_kind(
    m: &mut Model,
    key: Str,
    slots: *const u32,
    count: usize,
) {
    let Some(name) = key.owned() else { return };
    if slots.is_null() || !(1..=32).contains(&count) {
        return;
    }
    // SAFETY: the platform provides one array of valid scope IDs for this kind.
    let slots = unsafe { std::slice::from_raw_parts(slots, count) }.to_vec();
    m.kinds.push(Kind { name, slots });
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_studio_restore(m: &mut Model, host: &Host, files: &Files, path: Str) {
    let text = path
        .get()
        .and_then(|p| files.text(p, LIMIT))
        .unwrap_or_default();
    m.restore(host, &text);
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_studio_reset(m: &mut Model, host: &Host, id: u32, key: Str) -> bool {
    m.reset(
        host,
        if id == 0 {
            m.shown(host, key.get().unwrap_or_default())
        } else {
            id
        },
        Target::All,
    )
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_studio_copy(m: &mut Model, host: &Host, from: u32, to: u32) {
    if from == 0 || to == 0 || from == to {
        return;
    }
    let row = m.rows.get(&from).copied().unwrap_or_default();
    if row.empty() {
        m.rows.remove(&to);
    } else {
        m.rows.insert(to, row);
    }
    m.dirty = true;
    row.apply(host, to, Target::All)
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_studio_message(m: &mut Model, host: &Host, raw: Wide) -> Reply {
    if raw.len > 512 {
        return Reply::Ignore;
    }
    String::from_utf16(raw.units()).map_or(Reply::Ignore, |s| m.message(host, &s))
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_studio_flush(m: &mut Model, files: &Files, path: Str) -> bool {
    m.flush(|text| path.get().is_some_and(|p| files.replace(p, text)))
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_studio_state(m: &Model, host: &Host, out: Sink) -> bool {
    out.send(&m.document(Some(host)).to_string())
}
#[cfg(target_pointer_width = "64")]
const _: () =
    assert!(size_of::<Studio>() == 132 && size_of::<Defaults>() == 160 && size_of::<Host>() == 32);
#[cfg(test)]
mod tests;

//! Protocol and persisted policy for system glass. Native code owns only
//! existing Explorer and DWM adapters. No glass is requested during verification.
use crate::widgets::{
    paint::Wide,
    settings::Files,
    wire::{Sink, Str},
};
use serde_json::{Value, json};

const TARGETS: [&str; 6] = [
    "start",
    "explorer",
    "notifications",
    "settings",
    "search",
    "quickSettings",
];
const MODES: [&str; 4] = ["zen", "frame", "lite", "frost"];
const STYLES: [&str; 4] = ["zen", "liquid", "clear", "soft"];
const FRAME: usize = 1;
const EXPLORER: u32 = 2;

#[derive(Clone, Copy, PartialEq, Debug)]
struct Settings {
    enabled: bool,
    mask: u32,
    material: i32,
    mode: usize,
    opacity: i32,
    style: usize,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            mask: 63,
            material: 3,
            mode: 0,
            opacity: 77,
            style: 0,
        }
    }
}
impl Settings {
    fn set(&mut self, key: &str, v: &Value) -> Option<()> {
        match key {
            "enabled" => self.enabled = v.as_bool()?,
            "material" => self.material = v.as_i64().filter(|v| (2..=4).contains(v))? as i32,
            "explorerMode" => self.mode = MODES.iter().position(|m| v == m)?,
            "explorerOpacity" => {
                self.opacity = v.as_i64().filter(|v| (45..=100).contains(v))? as i32
            }
            "shellStyle" => self.style = STYLES.iter().position(|m| v == m)?,
            _ => {
                let bit = 1 << TARGETS.iter().position(|&name| name == key)?;
                if v.as_bool()? {
                    self.mask |= bit
                } else {
                    self.mask &= !bit
                }
            }
        }
        Some(())
    }
    fn decode(s: &str) -> Option<Self> {
        if s.len() > 2048 {
            return None;
        }
        let obj: Value = serde_json::from_str(s).ok()?;
        let n = obj.as_object()?.len();
        if obj["version"] != 1 || !matches!(n, 7 | 9 | 10 | 12) {
            return None;
        }
        let mut p = Self {
            mask: 0,
            ..Self::default()
        };
        for key in ["enabled", "material"] {
            p.set(key, &obj[key])?;
        }
        for key in TARGETS.iter().take(if n == 12 { 6 } else { 4 }) {
            p.set(key, &obj[key])?;
        }
        if n >= 9 {
            p.set("explorerMode", &obj["explorerMode"])?;
            p.set("explorerOpacity", &obj["explorerOpacity"])?;
        }
        if n >= 10 {
            p.set("shellStyle", &obj["shellStyle"])?;
        }
        // Only legacy builds grouped Start/Search and notifications/quick
        // settings. The nine-field build additionally forced both groups off.
        if n < 12 {
            if n == 9 {
                p.mask |= 5
            }
            if p.mask & 1 != 0 {
                p.mask |= 16
            }
            if p.mask & 4 != 0 {
                p.mask |= 32
            }
            p.reset_style();
        }
        Some(p)
    }
    fn reset_style(&mut self) {
        *self = Self {
            mask: self.mask,
            enabled: self.enabled,
            material: self.material,
            ..Self::default()
        }
    }
    fn values(&self) -> Value {
        let mut obj = json!({"version":1,"enabled":self.enabled,"material":self.material,
            "explorerMode":MODES[self.mode],"explorerOpacity":self.opacity,"shellStyle":STYLES[self.style]});
        for (i, key) in TARGETS.iter().enumerate() {
            obj[*key] = json!(self.mask & (1 << i) != 0);
        }
        obj
    }
    fn command(self, s: &str) -> Option<Option<Self>> {
        let obj: Value = serde_json::from_str(s).ok()?;
        if obj["version"] != 1 || obj["scope"] != "systemGlass" {
            return None;
        }
        let mut next = self;
        match (obj["action"].as_str()?, obj.as_object()?.len()) {
            ("snapshot", 3) => return Some(None),
            ("reset", 3) => next = Self::default(),
            ("zen", 3) => next.reset_style(),
            ("set", 5) => next.set(obj["key"].as_str()?, &obj["value"])?,
            _ => return None,
        }
        Some(Some(next))
    }
}

#[derive(Default)]
pub struct Glass {
    settings: Settings,
    failed: bool,
    verification: bool,
    stopped: bool,
}
#[repr(C)]
pub struct Plan {
    mode: Str,
    style: Str,
    modules: u32,
    material: i32,
    opacity: i32,
    enabled: bool,
    apply: bool,
    frame: bool,
}
impl Glass {
    fn plan(&self) -> Plan {
        let s = self.settings;
        let enabled = s.enabled && !self.stopped && s.mask != 0;
        let frame = enabled && s.mask & EXPLORER != 0 && s.mode == FRAME;
        let targets = if enabled { s.mask } else { 0 };
        Plan {
            mode: Str::new(MODES[s.mode]),
            style: Str::new(STYLES[s.style]),
            modules: if frame { targets & !EXPLORER } else { targets },
            material: s.material,
            opacity: s.opacity,
            enabled,
            apply: !self.stopped && !self.verification,
            frame,
        }
    }
    fn state(&self, status: &str, applied: u32, unavailable: u32) -> Value {
        let mut obj = self.settings.values();
        let p = self.plan();
        let explorer = if !p.enabled || self.settings.mask & EXPLORER == 0 {
            "off"
        } else if p.frame && status != "pending" {
            "frame"
        } else {
            status
        };
        obj["glassStatus"] = json!(status);
        obj["explorerStatus"] = json!(explorer);
        obj["type"] = json!("system-glass-state");
        obj["error"] = json!(if self.failed { "save" } else { "" });
        obj["applied"] = json!(applied | if status == "active" { p.modules } else { 0 });
        obj["unavailable"] = json!(
            unavailable
                | if matches!(status, "missing" | "failed" | "conflict") {
                    p.modules
                } else {
                    0
                }
        );
        obj
    }
    fn receive(&mut self, s: &str, save: impl FnOnce(&str) -> bool) -> Reply {
        if self.stopped {
            return Reply::Unknown;
        }
        match self.settings.command(s) {
            None => Reply::Unknown,
            Some(None) => Reply::Retry,
            Some(Some(next)) => {
                self.failed = !save(&next.values().to_string());
                if self.failed {
                    return Reply::Failed;
                }
                self.settings = next;
                Reply::Apply
            }
        }
    }
}
#[repr(i32)]
#[derive(PartialEq, Debug)]
pub enum Reply {
    Unknown,
    Retry,
    Apply,
    Failed,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_system_glass_new(verification: bool) -> *mut Glass {
    Box::into_raw(Box::new(Glass {
        verification,
        ..Glass::default()
    }))
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_system_glass_free(g: *mut Glass) {
    if !g.is_null() {
        // SAFETY: the native session holds this pointer in a unique_ptr.
        drop(unsafe { Box::from_raw(g) });
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_system_glass_stop(g: &mut Glass) {
    g.stopped = true;
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_system_glass_plan(g: &Glass) -> Plan {
    g.plan()
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_system_glass_frame(g: &Glass, status: Str) -> bool {
    let plan = g.plan();
    plan.apply && plan.frame && matches!(status.get(), Some("active" | "off"))
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_system_glass_restore(g: &mut Glass, files: &Files, path: Str) -> bool {
    if g.stopped {
        return false;
    }
    let Some(s) = path
        .get()
        .and_then(|p| files.text(p, 2048))
        .as_deref()
        .and_then(Settings::decode)
    else {
        return false;
    };
    g.settings = s;
    true
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_system_glass_message(
    g: &mut Glass,
    files: &Files,
    path: Str,
    raw: Wide,
) -> Reply {
    if raw.len > 384 || g.stopped {
        return Reply::Unknown;
    }
    let Ok(s) = String::from_utf16(raw.units()) else {
        return Reply::Unknown;
    };
    g.receive(&s, |text| {
        path.get()
            .is_some_and(|p| !p.is_empty() && files.replace(p, text))
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_system_glass_state(
    g: &Glass,
    status: Str,
    applied: u32,
    unavailable: u32,
    sink: Sink,
) -> bool {
    sink.send(
        &g.state(status.get().unwrap_or("failed"), applied, unavailable)
            .to_string(),
    )
}
#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<Plan>() == 48);

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn expand_only_legacy_target_groups() {
        let mut data = json!({"version":1,"enabled":true,"start":true,"notifications":false,"explorer":true,"settings":false,"material":3});
        assert_eq!(Settings::decode(&data.to_string()).unwrap().mask, 19);
        data["explorerMode"] = json!("frame");
        data["explorerOpacity"] = json!(68);
        let v9 = Settings::decode(&data.to_string()).unwrap();
        assert_eq!((v9.mask, v9.mode, v9.opacity), (55, 0, 77));
        data["shellStyle"] = json!("liquid");
        assert_eq!(Settings::decode(&data.to_string()).unwrap().mask, 19);
        data["search"] = json!(false);
        data["quickSettings"] = json!(true);
        let split = Settings::decode(&data.to_string()).unwrap();
        assert_eq!((split.mask, split.mode, split.opacity), (35, FRAME, 68));
        assert_eq!(split.values(), data);
        data["explorerOpacity"] = json!(44);
        assert!(Settings::decode(&data.to_string()).is_none());
    }
    #[test]
    fn save_failure_and_verification_never_apply_and_frame_is_exclusive() {
        let mut g = Glass::default();
        let on =
            r#"{"version":1,"scope":"systemGlass","action":"set","key":"enabled","value":true}"#;
        assert_eq!(g.receive(on, |_| false), Reply::Failed);
        assert!(!g.plan().enabled && g.failed);
        assert_eq!(g.receive(on, |_| true), Reply::Apply);
        assert_eq!(g.state("pending", 0, 0)["applied"], 0);
        g.settings.mode = FRAME;
        assert_eq!(g.plan().modules, 61);
        assert_eq!(g.state("active", 2, 0)["applied"], 63);
        assert_eq!(g.state("conflict", 0, 0)["unavailable"], 61);
        assert!(!lens_system_glass_frame(&g, Str::new("pending")));
        assert!(lens_system_glass_frame(&g, Str::new("active")));
        g.verification = true;
        assert!(!lens_system_glass_frame(&g, Str::new("active")));
        lens_system_glass_stop(&mut g);
        assert_eq!(g.receive(on, |_| panic!()), Reply::Unknown);
        assert!(!g.plan().enabled);
    }
}

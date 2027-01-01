use super::*;
use serde::de::{self, DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};
use std::fmt;

// Value alone silently keeps the last occurrence of a key. Check keys after
// unescaping, including objects nested inside an otherwise unused manifest field.
struct Strict(u8);
impl<'de> DeserializeSeed<'de> for Strict {
    type Value = Value;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Value, D::Error> {
        if self.0 > 8 {
            return Err(de::Error::custom("depth"));
        }
        d.deserialize_any(self)
    }
}
impl<'de> Visitor<'de> for Strict {
    type Value = Value;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("settings field")
    }
    fn visit_bool<E>(self, n: bool) -> Result<Value, E> {
        Ok(n.into())
    }
    fn visit_u64<E>(self, n: u64) -> Result<Value, E> {
        Ok(n.into())
    }
    fn visit_i64<E>(self, n: i64) -> Result<Value, E> {
        Ok(n.into())
    }
    fn visit_f64<E>(self, n: f64) -> Result<Value, E> {
        Ok(n.into())
    }
    fn visit_str<E>(self, s: &str) -> Result<Value, E> {
        Ok(s.into())
    }
    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut source: A) -> Result<Value, A::Error> {
        let mut out = Vec::new();
        while let Some(value) = source.next_element_seed(Strict(self.0 + 1))? {
            out.push(value);
        }
        Ok(Value::Array(out))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut source: A) -> Result<Value, A::Error> {
        let mut out = serde_json::Map::new();
        while let Some(key) = source.next_key::<String>()? {
            if out.contains_key(&key) {
                return Err(de::Error::custom("duplicate"));
            }
            out.insert(key, source.next_value_seed(Strict(self.0 + 1))?);
        }
        Ok(Value::Object(out))
    }
}
pub(super) fn object(s: &str) -> Option<Value> {
    if s.len() > 65536 {
        return None;
    }
    let mut d = serde_json::Deserializer::from_str(s.strip_prefix('\u{feff}').unwrap_or(s));
    let value = Strict(0).deserialize(&mut d).ok()?;
    d.end().ok()?;
    value.is_object().then_some(value)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Performance {
    pub fullscreen_behavior: String,
    pub focus_behavior: String,
    pub battery_behavior: String,
    pub power_saver_behavior: String,
    pub remote_desktop_behavior: String,
    pub restart_after_lock_screen: bool,
    pub display_pause_policy: String,
    pub algorithm: String,
}
impl Default for Performance {
    fn default() -> Self {
        Self {
            fullscreen_behavior: "pause".into(),
            focus_behavior: "ignore".into(),
            battery_behavior: "ignore".into(),
            power_saver_behavior: "ignore".into(),
            remote_desktop_behavior: "pause".into(),
            restart_after_lock_screen: false,
            display_pause_policy: "per-display".into(),
            algorithm: "grid".into(),
        }
    }
}
impl Performance {
    pub fn valid(&self) -> bool {
        [
            &self.fullscreen_behavior,
            &self.focus_behavior,
            &self.battery_behavior,
            &self.power_saver_behavior,
            &self.remote_desktop_behavior,
        ]
        .iter()
        .all(|s| matches!(s.as_str(), "pause" | "ignore"))
            && matches!(self.display_pause_policy.as_str(), "per-display" | "all")
            && matches!(self.algorithm.as_str(), "foreground" | "all" | "grid")
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Preferences {
    pub language: String,
    #[serde(skip_serializing)]
    pub balanced_mode: bool,
    pub autostart: bool,
    pub wallpaper_directory: String,
    pub interface_scale: i32,
    pub game_programs: Vec<String>,
    pub ui_theme: String,
    pub update_reminders: bool,
    pub performance_settings: Performance,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            language: "zh-CN".into(),
            balanced_mode: true,
            autostart: false,
            wallpaper_directory: String::new(),
            interface_scale: 75,
            game_programs: Vec::new(),
            ui_theme: "dark-violet".into(),
            update_reminders: false,
            performance_settings: Performance::default(),
        }
    }
}
impl Preferences {
    pub fn validate(&self) -> Result<(), &'static str> {
        if !matches!(self.language.as_str(), "zh-CN" | "zh-TW" | "en") {
            return Err("language-invalid");
        }
        if !(50..=75).contains(&self.interface_scale) {
            return Err("interface-scale-invalid");
        }
        if self.wallpaper_directory.len() > 260 || self.wallpaper_directory.bytes().any(|b| b < 32)
        {
            return Err("wallpaper-directory-invalid");
        }
        if !self.performance_settings.valid() {
            return Err("performance-settings-invalid");
        }
        if !matches!(self.ui_theme.as_str(), "dark-violet" | "light-blue")
            || self.game_programs.len() > 16
            || self
                .game_programs
                .iter()
                .any(|s| s.is_empty() || s.len() > 2048 || s.contains(['\0', '\n', '\r']))
        {
            return Err("preferences-save");
        }
        Ok(())
    }
    pub fn decode(text: &str) -> Result<Self, &'static str> {
        const BAD: &str = "preferences-invalid";
        let mut data = object(text).ok_or(BAD)?;
        let fields = data.as_object_mut().ok_or(BAD)?;
        let version = fields.remove("version").ok_or(BAD)?;
        if !(version.is_i64() || version.is_u64()) {
            return Err(BAD);
        }
        let v = version
            .as_u64()
            .filter(|n| (1..=6).contains(n))
            .ok_or("preferences-version")?;
        let has = |k: &str| fields.contains_key(k);
        if !has("language")
            || !has("autostart")
            || (v >= 3 && !has("wallpaperDirectory"))
            || (v < 3 && has("gamePrograms"))
            || has("interfaceScale") != (v >= 3)
            || has("uiTheme") != (v >= 4)
            || has("updateReminders") != (v >= 5)
            || has("balancedMode") != (v < 6)
            || has("performanceSettings") != (v == 6)
            || (v == 6 && !fields["performanceSettings"].is_object())
        {
            return Err(BAD);
        }
        let mut prefs: Self = serde_json::from_value(data).map_err(|_| BAD)?;
        if !prefs.balanced_mode {
            prefs.performance_settings.fullscreen_behavior = "ignore".into();
        }
        prefs.validate().map_err(|_| BAD)?;
        Ok(prefs)
    }
    pub fn encode(&self) -> String {
        let mut value = json!(self);
        value["version"] = 6.into();
        if self.game_programs.is_empty() {
            if let Some(fields) = value.as_object_mut() {
                fields.remove("gamePrograms");
            }
        }
        value.to_string()
    }
}

#[derive(Clone)]
pub(super) struct Update {
    pub status: String,
    pub version: String,
    pub progress: i32,
}
impl Default for Update {
    fn default() -> Self {
        Self {
            status: "idle".into(),
            version: String::new(),
            progress: 0,
        }
    }
}

#[derive(Default)]
pub(super) struct Snapshot {
    pub revision: u64,
    pub preferences: Preferences,
    pub busy: bool,
    pub error: String,
    pub update: Update,
}
impl Snapshot {
    pub fn json(&self, paths: [&str; 4], page: bool) -> String {
        let mut value = json!(self.preferences);
        value["version"] = 1.into();
        value["type"] = "app-settings-state".into();
        value["revision"] = self.revision.into();
        value["dataDirectory"] = paths[0].into();
        value["wallpaperDirectory"] = paths[1].into();
        if !paths[2].is_empty() {
            value["pendingDataDirectory"] = paths[2].into();
        }
        if !paths[3].is_empty() {
            value["dataDirectoryError"] = paths[3].into();
        }
        if page {
            value["updateReminders"] = false.into();
        }
        value["busy"] = self.busy.into();
        value["error"] = self.error.as_str().into();
        value["update"] = json!({"status":self.update.status,"version":self.update.version,"progress":self.update.progress.clamp(0,100)});
        // The native manager also consumes this JSON as ASCII in legacy paths.
        let mut ascii = String::with_capacity(512);
        for code in value.to_string().encode_utf16() {
            if code < 128 {
                ascii.push(code as u8 as char);
            } else {
                use std::fmt::Write;
                let _ = write!(ascii, "\\u{code:04x}");
            }
        }
        ascii
    }
}

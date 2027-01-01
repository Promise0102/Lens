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

// v6 stored several inert wallpaper options. Validate them to avoid
// rewriting a corrupt file, but never turn them into live rendering rules.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LegacyPerformance {
    pub fullscreen_behavior: String,
    pub focus_behavior: String,
    pub battery_behavior: String,
    pub power_saver_behavior: String,
    pub remote_desktop_behavior: String,
    pub restart_after_lock_screen: bool,
    pub display_pause_policy: String,
    pub algorithm: String,
}
impl LegacyPerformance {
    pub fn valid(&self) -> bool {
        let _ = self.restart_after_lock_screen;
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
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Performance {
    pub focus_behavior: String,
    pub maximized_behavior: String,
    pub fullscreen_behavior: String,
    pub audio_behavior: String,
    pub display_off_behavior: String,
    pub battery_behavior: String,
}
impl Default for Performance {
    fn default() -> Self {
        Self {
            focus_behavior: "ignore".into(),
            maximized_behavior: "monitor".into(),
            fullscreen_behavior: "monitor".into(),
            audio_behavior: "ignore".into(),
            display_off_behavior: "pause".into(),
            battery_behavior: "ignore".into(),
        }
    }
}
pub(super) fn action_valid(value: &str) -> bool {
    matches!(value, "ignore" | "monitor" | "pause")
}
impl Performance {
    pub fn valid(&self) -> bool {
        [
            &self.focus_behavior,
            &self.maximized_behavior,
            &self.fullscreen_behavior,
            &self.audio_behavior,
            &self.display_off_behavior,
            &self.battery_behavior,
        ]
        .iter()
        .all(|value| action_valid(value))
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
    pub game_behaviors: Vec<String>,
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
            game_behaviors: Vec::new(),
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
        if !self.performance_settings.valid()
            || self.game_behaviors.len() != self.game_programs.len()
            || !self.game_behaviors.iter().all(|item| action_valid(item))
        {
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
            .filter(|n| (1..=7).contains(n))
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
            || has("performanceSettings") != (v >= 6)
            || has("gameBehaviors") != (v == 7 && has("gamePrograms"))
            || (v >= 6 && !fields["performanceSettings"].is_object())
        {
            return Err(BAD);
        }
        let inherited = if v == 6 {
            let old: LegacyPerformance =
                serde_json::from_value(fields.remove("performanceSettings").ok_or(BAD)?)
                    .map_err(|_| BAD)?;
            if !old.valid() {
                return Err(BAD);
            }
            // Preserve the previous screen scope for users who already
            // opted into pausing. Never activate dormant wallpaper triggers.
            Some(if old.fullscreen_behavior == "pause" && old.display_pause_policy == "per-display" {
                "monitor".to_owned()
            } else {
                old.fullscreen_behavior
            })
        } else {
            None
        };
        let mut prefs: Self = serde_json::from_value(data).map_err(|_| BAD)?;
        if v < 7 {
            let fullscreen = inherited.unwrap_or_else(|| {
                if prefs.balanced_mode {
                    "pause"
                } else {
                    "ignore"
                }
                .to_owned()
            });
            let action = if fullscreen == "ignore" {
                "ignore"
            } else {
                "pause"
            };
            prefs.performance_settings.fullscreen_behavior = fullscreen;
            prefs.game_behaviors = vec![action.to_owned(); prefs.game_programs.len()];
        }
        prefs.validate().map_err(|_| BAD)?;
        Ok(prefs)
    }
    pub fn encode(&self) -> String {
        let mut value = json!(self);
        value["version"] = 7.into();
        if self.game_programs.is_empty() {
            if let Some(fields) = value.as_object_mut() {
                fields.remove("gamePrograms");
                fields.remove("gameBehaviors");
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

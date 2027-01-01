//! Bounded JSON objects for the manager. Only scalars and nested objects
//! occur in the supported schemas. Reject duplicate decoded keys at every
//! level, including escaped aliases such as "val\u0075e".
use super::{Input, Text};
use serde::de::{self, DeserializeSeed, Deserializer, MapAccess, Visitor};
use serde_json::{Map, Value};
use std::fmt;

mod music;

struct Field(Value);
struct Strict(u8);

impl<'de> DeserializeSeed<'de> for Strict {
    type Value = Field;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
        d.deserialize_any(self)
    }
}
impl<'de> Visitor<'de> for Strict {
    type Value = Field;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("page command field")
    }
    fn visit_bool<E>(self, v: bool) -> Result<Field, E> {
        Ok(Field(v.into()))
    }
    fn visit_i64<E>(self, v: i64) -> Result<Field, E> {
        Ok(Field(v.into()))
    }
    fn visit_u64<E>(self, v: u64) -> Result<Field, E> {
        Ok(Field(v.into()))
    }
    fn visit_f64<E>(self, v: f64) -> Result<Field, E> {
        Ok(Field(v.into()))
    }
    fn visit_str<E>(self, v: &str) -> Result<Field, E> {
        Ok(Field(v.into()))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<Field, A::Error> {
        // At most envelope / preferences / sonnetColors.
        if self.0 >= 3 {
            return Err(de::Error::custom("nested command"));
        }
        let mut map = Map::new();
        while let Some(key) = entries.next_key::<String>()? {
            if map.len() >= 9 || map.contains_key(&key) {
                return Err(de::Error::custom("invalid command fields"));
            }
            map.insert(key, entries.next_value_seed(Strict(self.0 + 1))?.0);
        }
        Ok(Field(Value::Object(map)))
    }
}

fn object(text: &str, scope: &str) -> Option<Value> {
    let mut decoder =
        serde_json::Deserializer::from_str(text.strip_prefix('\u{feff}').unwrap_or(text));
    let json = Strict(0).deserialize(&mut decoder).ok()?.0;
    decoder.end().ok()?;
    if json.get("version")?.as_u64()? != 1 || json.get("scope")?.as_str()? != scope {
        return None;
    }
    Some(json)
}

fn exact(json: &Value, count: usize) -> Option<()> {
    (json.as_object()?.len() == count).then_some(())
}
fn number(json: &Value, key: &str, min: u64, max: u64) -> Option<u64> {
    json.get(key)?.as_u64().filter(|n| (min..=max).contains(n))
}
fn choice<const N: usize>(json: &Value, key: &str, allowed: &[&str]) -> Option<Text<N>> {
    let value = json.get(key)?.as_str()?;
    allowed.contains(&value).then(|| Text::new(value))?
}
fn safe_id(s: &str) -> bool {
    // Same filename policy as the catalog and local playback records.
    if s.is_empty()
        || s.len() > 96
        || s.ends_with('.')
        || !s
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
    {
        return false;
    }
    let stem = s.split('.').next().unwrap_or_default().to_ascii_lowercase();
    !matches!(stem.as_str(), "con" | "prn" | "aux" | "nul")
        && !(stem.len() == 4
            && (stem.starts_with("com") || stem.starts_with("lpt"))
            && matches!(stem.as_bytes()[3], b'1'..=b'9'))
}

#[derive(Default)]
#[repr(C)]
pub struct Lifecycle {
    action: i32,
    generation: u32,
    scroll: u32,
}
fn lifecycle(text: &str) -> Option<Lifecycle> {
    if !text.is_ascii() {
        return None;
    }
    let json = object(text, "lifecycle")?;
    let action = match json["action"].as_str()? {
        "cleanup" => 0,
        "idleHome" => 1,
        "idleWidgets" => 2,
        _ => return None,
    };
    let has_scroll = action != 0 && json.get("scroll").is_some();
    exact(&json, 4 + usize::from(has_scroll))?;
    Some(Lifecycle {
        action,
        generation: number(&json, "generation", 1, u32::MAX as u64)? as u32,
        scroll: if has_scroll {
            number(&json, "scroll", 0, 999999)? as u32
        } else {
            0
        },
    })
}
decoder!(lens_page_lifecycle, Lifecycle, 256, lifecycle);

#[repr(C)]
pub struct Account {
    action: i32,
    value: Text<128>,
}
fn account(text: &str) -> Option<Account> {
    if text.len() > 8192 {
        return None;
    }
    let json = object(text, "account")?;
    let action = match json["action"].as_str()? {
        "snapshot" => 0,
        "login" => 1,
        "cancelLogin" => 2,
        "logout" => 3,
        "refresh" => 4,
        "updateName" => 5,
        "chooseAvatar" => 6,
        "retryRestore" => 7,
        _ => return None,
    };
    exact(&json, if action == 5 { 4 } else { 3 })?;
    let value = if action == 5 {
        let raw = json["value"].as_str()?;
        if raw.len() > 512 {
            return None;
        }
        let name = raw.trim_matches(|c| {
            matches!(
                c,
                ' ' | '\t' | '\n' | '\r' | '\u{a0}' | '\u{1680}' | '\u{2000}'
                    ..='\u{200a}'
                        | '\u{2028}'
                        | '\u{2029}'
                        | '\u{202f}'
                        | '\u{205f}'
                        | '\u{3000}'
                        | '\u{feff}'
            )
        });
        if !(2..=32).contains(&name.chars().count()) || name.chars().any(char::is_control) {
            return None;
        }
        Text::new(name)?
    } else {
        Text::default()
    };
    Some(Account { action, value })
}
decoder!(lens_page_account, Account, 4096, account);

#[derive(Default)]
#[repr(C)]
pub struct Settings {
    action: i32,
    scale: i32,
    game: u32,
    flag: bool,
    language: Text<5>,
    theme: Text<11>,
    behaviors: [Text<7>; 6],
    game_behavior: Text<7>,
}
fn settings(text: &str) -> Option<Settings> {
    if !text.is_ascii() {
        return None;
    }
    let json = object(text, "app-settings")?;
    let mut out = Settings {
        scale: 75,
        ..Settings::default()
    };
    let value = &json["value"];
    let action = json["action"].as_str()?;
    // Directory paths, installers and update operations are never page input.
    out.action = match action {
        "snapshot" => 0,
        "chooseDataDirectory" => 12,
        "chooseGame" => 15,
        "language" => {
            out.language = choice(&json, "value", &["zh-CN", "zh-TW", "en"])?;
            1
        }
        "uiTheme" => {
            out.theme = choice(&json, "value", &["dark-violet", "light-blue"])?;
            2
        }
        "autostart" => {
            out.flag = value.as_bool()?;
            5
        }
        "removeGame" => {
            out.game = number(&json, "value", 0, 15)? as u32;
            16
        }
        "gameBehavior" => {
            exact(value, 2)?;
            out.game = number(value, "index", 0, 15)? as u32;
            out.game_behavior = choice(value, "behavior", &["ignore", "monitor", "pause"])?;
            17
        }
        "interfaceScale" | "previewInterfaceScale" => {
            out.scale = number(&json, "value", 50, 75)? as i32;
            if action == "interfaceScale" { 13 } else { 14 }
        }
        "performanceSettings" => {
            exact(value, 6)?;
            for (field, key) in out.behaviors.iter_mut().zip([
                "focusBehavior",
                "maximizedBehavior",
                "fullscreenBehavior",
                "audioBehavior",
                "displayOffBehavior",
                "batteryBehavior",
            ]) {
                *field = choice(value, key, &["ignore", "monitor", "pause"])?;
            }
            4
        }
        _ => return None,
    };
    exact(
        &json,
        if matches!(out.action, 0 | 12 | 15) {
            3
        } else {
            4
        },
    )?;
    Some(out)
}
decoder!(lens_page_settings, Settings, 1024, settings);

#[derive(Default)]
#[repr(C)]
pub struct Wallpaper {
    action: i32,
    volume: i32,
    display: u64,
    flag: bool,
    id: Text<96>,
}
fn wallpaper(text: &str) -> Option<Wallpaper> {
    if !text.is_ascii() {
        return None;
    }
    let json = object(text, "wallpaper")?;
    let mut out = Wallpaper::default();
    let action = json["action"].as_str()?;
    out.action = match action {
        "snapshot" => 0,
        "refresh" => 1,
        "import" => 2,
        "stopAll" => 3,
        "download" => 4,
        "cancel" => 5,
        "remove" => 6,
        "apply" => 7,
        "pause" => 8,
        "resume" => 9,
        "stop" => 10,
        "fit" => 11,
        "volume" => 12,
        "pauseFullscreen" => 13,
        "preview" => 14,
        "endPreview" => 15,
        "like" => 16,
        "applyAll" => 17,
        "stats" => 18,
        "endStats" => 19,
        "refreshVideos" => 20,
        "cancelDownload" => 21,
        _ => return None,
    };
    let id = matches!(
        action,
        "download"
            | "remove"
            | "apply"
            | "preview"
            | "like"
            | "applyAll"
            | "stats"
            | "cancelDownload"
    );
    let display = matches!(
        action,
        "apply" | "pause" | "resume" | "stop" | "fit" | "volume"
    );
    let value = matches!(action, "fit" | "volume" | "pauseFullscreen" | "like");
    exact(&json, 3 + id as usize + display as usize + value as usize)?;
    if id {
        let id = json["id"].as_str()?;
        if !safe_id(id) {
            return None;
        }
        out.id = Text::new(id)?;
    }
    if display {
        let key = json["display"].as_str()?;
        if key.len() > 20 || key.starts_with('0') || !super::commands::decimal(key) {
            return None;
        }
        out.display = key.parse().ok()?;
    }
    match action {
        "volume" => out.volume = number(&json, "value", 0, 100)? as i32,
        "fit" => {
            out.flag = match json["value"].as_str()? {
                "cover" => true,
                "contain" => false,
                _ => return None,
            }
        }
        "pauseFullscreen" | "like" => out.flag = json["value"].as_bool()?,
        _ => {}
    }
    Some(out)
}
decoder!(lens_page_wallpaper, Wallpaper, 1024, wallpaper);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoded_duplicates_and_trailing_data_are_rejected() {
        for bad in [
            r#"{"version":1,"scope":"app-settings","action":"autostart","value":true,"val\u0075e":false}"#,
            r#"{"version":1,"scope":"app-settings","action":"installUpdate"}"#,
            r#"{"version":1,"scope":"app-settings","action":"setWallpaperDirectory","value":"foo"}"#,
            r#"{"version":1,"scope":"app-settings","action":"snapshot"}{}"#,
        ] {
            assert!(settings(bad).is_none());
        }
        assert!(object(r#"{"version":1,"scope":"x","v":{"x":1,"\u0078":2}}"#, "x").is_none());
        assert!(object(r#"{"version":1,"scope":"x","v":{"x":{"y":{"z":1}}}}"#, "x").is_none());
        assert!(object("{\"version\":1,\"scope\":\"x\"}\0extra", "x").is_none());
    }
    #[test]
    fn account_limits_unicode_scalars_and_utf16_is_strict() {
        let text =
            r#"{"version":1,"scope":"account","action":"updateName","value":"\ufeff 中文😀　"}"#;
        let result = account(text).unwrap();
        assert_eq!(
            &result.value.bytes[..result.value.len as usize],
            "中文😀".as_bytes()
        );
        for name in ["😀", "a\u{85}b", "x\0y", &"字".repeat(33)] {
            let payload = serde_json::json!({"version":1,"scope":"account","action":"updateName","value":name});
            assert!(account(&payload.to_string()).is_none());
        }
        let malformed = [0xd800, 0xd800];
        assert!(
            unsafe {
                Input {
                    data: malformed.as_ptr(),
                    len: 2,
                }
                .read(4096)
            }
            .is_none()
        );
    }

    #[test]
    fn desktop_render_commands_are_bounded_and_exact() {
        let command = |action: &str, value: Value| {
            serde_json::json!({"version":1,"scope":"app-settings","action":action,"value":value})
                .to_string()
        };
        let mut values = serde_json::json!({
            "focusBehavior":"ignore","maximizedBehavior":"monitor","fullscreenBehavior":"pause",
            "audioBehavior":"ignore","displayOffBehavior":"pause","batteryBehavior":"monitor"
        });
        assert_eq!(
            settings(&command("performanceSettings", values.clone()))
                .unwrap()
                .action,
            4
        );
        values["audioBehavior"] = Value::from("stop");
        assert!(settings(&command("performanceSettings", values.clone())).is_none());
        values["audioBehavior"] = Value::from("pause");
        values["algorithm"] = Value::from("grid");
        assert!(settings(&command("performanceSettings", values)).is_none());
        for behavior in ["ignore", "monitor", "pause"] {
            let request = command(
                "gameBehavior",
                serde_json::json!({"index":15,"behavior":behavior}),
            );
            let parsed = settings(&request).unwrap();
            assert_eq!((parsed.action, parsed.game), (17, 15));
            assert_eq!(
                &parsed.game_behavior.bytes[..parsed.game_behavior.len as usize],
                behavior.as_bytes()
            );
        }
        for value in [
            serde_json::json!({"index":-1,"behavior":"pause"}),
            serde_json::json!({"index":16,"behavior":"ignore"}),
            serde_json::json!({"index":0,"behavior":"pause","path":"a.exe"}),
            serde_json::json!({"index":0,"behavior":"stop"}),
            serde_json::json!({"index":0.0,"behavior":"monitor"}),
        ] {
            assert!(settings(&command("gameBehavior", value)).is_none());
        }
        assert!(settings(&command("chooseGame", Value::from("a.exe"))).is_none());
    }

    #[test]
    fn wallpaper_identifiers_and_numeric_boundaries() {
        for id in ["AUX", "coM1.a", "lpt9", "nul.x", "ab.", "../a", "a\\b", ""] {
            assert!(!safe_id(id));
        }
        for id in ["local-1", "com0", "nice.JPG", "name_0"] {
            assert!(safe_id(id));
        }
        assert_eq!(wallpaper(r#"{"version":1,"scope":"wallpaper","action":"apply","id":"a","display":"18446744073709551615"}"#).unwrap().display,u64::MAX);
        for id in ["18446744073709551616", "012", "0", "-1", "+1"] {
            let input = serde_json::json!({"version":1,"scope":"wallpaper","action":"apply","id":"a","display":id});
            assert!(wallpaper(&input.to_string()).is_none());
        }
    }
}

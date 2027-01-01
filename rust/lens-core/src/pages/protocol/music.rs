//! Pure manager message validation. The host decides whether this feature
//! is enabled and owns the playback sessions. No source paths or URLs are resolved here.
use super::{Input, Text, choice, exact, number, object, safe_id};
use crate::pages::commands::decimal;

const SAFE: u64 = (1 << 53) - 1;

#[derive(Default)]
#[repr(C)]
pub struct Player {
    action: i32,
    flag: bool,
    session: u64,
    index: u64,
    position: f64,
    volume: f64,
    id: Text<128>,
    value: Text<8>,
}

fn player(text: &str) -> Option<Player> {
    let json = object(text, "music")?;
    let mut out = Player {
        volume: 1.0,
        ..Player::default()
    };
    let mut count = 3;
    if json.get("session").is_some() {
        out.session = number(&json, "session", 1, u64::MAX)?;
        count += 1;
    }
    let action = json["action"].as_str()?;
    out.action = match action {
        "snapshot" => 0,
        "open" => 1,
        "close" => 2,
        "visibility" => 3,
        "login" => 4,
        "logout" => 5,
        "loadHome" => 6,
        "loadLyrics" => 7,
        "loadScore" => 8,
        "play" => 9,
        "pause" => 10,
        "toggle" => 11,
        "previous" => 12,
        "next" => 13,
        "seek" => 14,
        "playNow" => 15,
        "enqueue" => 16,
        "removeFromQueue" => 17,
        "clearQueue" => 18,
        "setRepeat" => 19,
        "setShuffle" => 20,
        "insertNext" => 21,
        "setVolume" => 22,
        "setMuted" => 23,
        "setQuality" => 24,
        _ => return None,
    };
    count += match action {
        "visibility" => {
            out.flag = json["visible"].as_bool()?;
            1
        }
        "setShuffle" | "setMuted" => {
            out.flag = json["value"].as_bool()?;
            1
        }
        "setRepeat" => {
            out.value = choice(&json, "value", &["none", "one", "all"])?;
            1
        }
        "setQuality" => {
            out.value = choice(
                &json,
                "value",
                &[
                    "standard", "high", "lossless", "hires", "jyeffect", "sky", "jymaster",
                ],
            )?;
            1
        }
        "setVolume" => {
            out.volume = json["value"].as_f64().filter(|v| (0.0..=1.0).contains(v))?;
            1
        }
        "seek" => {
            out.position = json["position"]
                .as_f64()
                .filter(|v| (0.0..=1e9).contains(v))?;
            1
        }
        "playNow" | "enqueue" | "insertNext" | "removeFromQueue" | "loadLyrics" | "loadScore" => {
            let id = json["id"].as_str()?;
            if id.contains('\0') || (id.is_empty() && action != "removeFromQueue") {
                return None;
            }
            if matches!(action, "loadLyrics" | "loadScore") && !(1..=SAFE).contains(&out.session) {
                return None;
            }
            out.id = Text::new(id)?;
            if action == "playNow" {
                out.index = number(&json, "index", 0, 100_000)?;
                2
            } else {
                1
            }
        }
        _ => 0,
    };
    exact(&json, count)?;
    Some(out)
}
decoder!(lens_page_music, Player, 4096, player);

#[derive(Default)]
#[repr(C)]
pub struct Library {
    offset: u64,
    limit: u64,
    visible: bool,
    action: Text<10>,
    id: Text<96>,
}
fn library(text: &str) -> Option<Library> {
    let json = object(text, "music-library")?;
    let action = json["action"].as_str()?;
    let mut out = Library {
        action: Text::new(action)?,
        limit: 100,
        ..Library::default()
    };
    match action {
        "snapshot" => exact(&json, 3)?,
        "page" => {
            exact(&json, 5)?;
            out.offset = number(&json, "offset", 0, 4096)?;
            out.limit = number(&json, "limit", 1, 100)?;
        }
        "visibility" => {
            exact(&json, 4)?;
            out.visible = json["visible"].as_bool()?;
        }
        "play" | "enqueue" | "insertNext" | "remove" => {
            exact(&json, 4)?;
            let id = json["id"].as_str()?;
            if !decimal(id.strip_prefix("local-")?) {
                return None;
            }
            out.id = Text::new(id)?;
        }
        _ => return None,
    }
    Some(out)
}
decoder!(lens_page_library, Library, 2048, library);

#[derive(Default)]
#[repr(C)]
pub struct Background {
    action: i32,
    request: u64,
    revision: u64,
    offset: u64,
    limit: u64,
    id: Text<96>,
}
fn background(text: &str) -> Option<Background> {
    let json = object(text, "music-background")?;
    let mut out = Background::default();
    let action = json["action"].as_str()?;
    out.action = match action {
        "snapshot" => {
            exact(&json, 3)?;
            return Some(out);
        }
        "catalog" => {
            exact(&json, 6)?;
            out.offset = number(&json, "offset", 0, 20_000)?;
            out.limit = number(&json, "limit", 1, 120)?;
            3
        }
        "select" | "choose" | "clear" => {
            out.revision = number(&json, "revision", 0, SAFE)?;
            if action == "select" {
                exact(&json, 6)?;
                let id = json["id"].as_str()?;
                if !safe_id(id) {
                    return None;
                }
                out.id = Text::new(id)?;
                4
            } else {
                exact(&json, 5)?;
                if action == "choose" { 1 } else { 2 }
            }
        }
        _ => return None,
    };
    out.request = number(&json, "request", 1, SAFE)?;
    Some(out)
}
decoder!(lens_page_background, Background, 1024, background);

#[derive(Default)]
#[repr(C)]
pub struct Preferences {
    action: i32,
    request: u64,
    revision: u64,
    mode: Text<16>,
    effect: Text<16>,
    subtitle: Text<16>,
    family: Text<128>,
    intensity: Text<8>,
    colors: [Text<7>; 5],
}

fn color(value: &str) -> Option<Text<7>> {
    if value.len() != 7
        || !value
            .strip_prefix('#')?
            .bytes()
            .all(|c| c.is_ascii_hexdigit())
    {
        return None;
    }
    Text::new(&value.to_ascii_lowercase())
}

fn preferences(text: &str) -> Option<Preferences> {
    let json = object(text, "music-preferences")?;
    let mut out = Preferences::default();
    out.action = match json["action"].as_str()? {
        "snapshot" => {
            exact(&json, 3)?;
            return Some(out);
        }
        "reset" => {
            exact(&json, 5)?;
            2
        }
        "apply" => {
            exact(&json, 6)?;
            1
        }
        _ => return None,
    };
    out.request = number(&json, "request", 1, SAFE)?;
    out.revision = number(&json, "revision", 0, SAFE)?;
    if out.action == 2 {
        return Some(out);
    }
    // Each historical version added one required field. Only the exact
    // corresponding schema is accepted; omitted fields migrate to v4.
    let prefs = &json["preferences"];
    let version = number(prefs, "version", 1, 4)?;
    exact(prefs, 5 + version as usize)?;
    out.mode = if prefs["mode"] == "monet" {
        Text::new("partita")?
    } else {
        choice(
            prefs,
            "mode",
            &[
                "partita", "fume", "sonnet", "gallery", "3d", "lumiere", "motif", "cadenza",
                "tilt", "cappella", "diorama", "pendolo", "classic", "tempera", "nebbia", "hanabi",
                "machi",
            ],
        )?
    };
    out.intensity = choice(prefs, "animationIntensity", &["calm", "normal", "chaotic"])?;
    let family = prefs["fontFamily"].as_str()?;
    if family.chars().any(char::is_control) {
        return None;
    }
    out.family = Text::new(family)?;
    out.colors[0] = color(prefs["lyricsFontColor"].as_str()?)?;
    out.colors[1] = color(prefs["lyricsKaraokeFillColor"].as_str()?)?;
    if version >= 2 {
        let colors = &prefs["sonnetColors"];
        exact(colors, 3)?;
        out.colors[2] = color(colors["lyricsFontColor"].as_str()?)?;
        out.colors[3] = color(colors["karaokeFillColor"].as_str()?)?;
        out.colors[4] = color(colors["glowColor"].as_str()?)?;
    } else {
        out.colors[2] = color("#ffffff")?;
        out.colors[3] = color("#38bdf8")?;
        out.colors[4] = color("#60a5fa")?;
    }
    out.effect = if version >= 3 {
        choice(
            prefs,
            "effectMode",
            &["none", "rain-window", "snow", "star-river"],
        )?
    } else {
        Text::new("none")?
    };
    out.subtitle = if version >= 4 {
        choice(
            prefs,
            "subtitleContentMode",
            &["translation", "romanization", "both", "none"],
        )?
    } else {
        Text::new("translation")?
    };
    Some(out)
}
decoder!(lens_page_preferences, Preferences, 4096, preferences);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_ambiguous_commands_and_unsafe_counters() {
        for input in [
            r#"{"version":true,"scope":"music","action":"play"}"#,
            r#"{"version":1.0,"scope":"music","action":"play"}"#,
            r#"{"version":1,"scope":"music","action":"play","act\u0069on":"next"}"#,
            r#"{"version":1,"scope":"music","action":"loadScore","session":9007199254740992,"id":"x"}"#,
            r#"{"version":1,"scope":"music","action":"removeFromQueue","id":"a\u0000b"}"#,
        ] {
            assert!(player(input).is_none());
        }
        assert!(
            library(r#"{"version":1,"scope":"music-library","action":"enqueue","id":"local-01"}"#)
                .is_some()
        );
        assert!(background(r#"{"version":1,"scope":"music-background","action":"select","id":"con.txt","request":1,"revision":0}"#).is_none());
    }

    #[test]
    fn legacy_preferences_migrate_with_color_and_font_preserved() {
        let json = r##"{"version":1,"scope":"music-preferences","action":"apply","request":9,"revision":2,"preferences":{"version":1,"mode":"monet","fontFamily":"演示😀","animationIntensity":"calm","lyricsFontColor":"#F1f2F3","lyricsKaraokeFillColor":"#abcdef"}}"##;
        let result = preferences(json).unwrap();
        assert_eq!(&result.mode.bytes[..7], b"partita");
        assert_eq!(&result.subtitle.bytes[..11], b"translation");
        assert_eq!(&result.colors[0].bytes, b"#f1f2f3");
        assert_eq!(
            &result.family.bytes[..result.family.len as usize],
            "演示😀".as_bytes()
        );
        assert!(preferences(&json.replace("monet", "invalid")).is_none());
        assert!(preferences(&json.replace("演示😀", r"\u0085")).is_none());
    }
}

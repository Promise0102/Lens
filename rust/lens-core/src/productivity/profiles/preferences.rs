//! Strict calendar preference formats 1 through 6. The native host supplies
//! the default profiles, including the palette for themes added in later versions.
use super::{Appearance, Preferences, Profile, slot};
use crate::productivity::text::Text;
use serde::Deserialize;
use std::fmt::Write;

const MAX_BYTES: usize = 8192;
const THEMES: [&str; 8] = [
    "spacious",
    "split",
    "todo",
    "island",
    "tile",
    "grid",
    "countdown",
    "remaining",
];
const VIEWS: [&str; 4] = ["all", "day", "week", "month"];
const MATERIALS: [&str; 5] = ["liquid-glass", "frosted-glass", "solid", "none", "acrylic"];

fn index(names: &[&str], name: &str) -> Option<i32> {
    names.iter().position(|&s| s == name).map(|i| i as i32)
}
#[unsafe(no_mangle)]
extern "C" fn lens_material_name(value: i32, len: &mut usize) -> *const u8 {
    let name = MATERIALS.get(value as usize).copied().unwrap_or_default();
    *len = name.len();
    name.as_ptr()
}
#[unsafe(no_mangle)]
extern "C" fn lens_material_parse(data: *const u8, len: usize) -> i32 {
    Text { data, len }
        .read()
        .and_then(|s| index(&MATERIALS, s))
        .unwrap_or(-1)
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Rgba(i32, i32);
#[unsafe(no_mangle)]
extern "C" fn lens_color_valid(color: Rgba) -> bool {
    (0..=0xffffff).contains(&color.0) && u8::try_from(color.1).is_ok()
}
#[unsafe(no_mangle)]
extern "C" fn lens_profile_valid(p: &Profile) -> bool {
    i16::try_from(p.x).is_ok()
        && i16::try_from(p.y).is_ok()
        && (152..=1440).contains(&p.width)
        && (152..=720).contains(&p.height)
}
#[unsafe(no_mangle)]
pub(super) extern "C" fn lens_calendar_valid(s: &Preferences) -> bool {
    slot(s.theme).is_some()
        && (0..4).contains(&s.board)
        && s.profiles
            .iter()
            .enumerate()
            .all(|(i, p)| lens_profile_valid(p) && (i >= 4 || p.width >= 320))
        && s.looks.iter().all(|a| {
            (0..5).contains(&a.material)
                && [a.text, a.highlight, a.panel]
                    .iter()
                    .all(|&[rgb, alpha]| lens_color_valid(Rgba(rgb, alpha)))
        })
}
fn color(text: &str) -> Option<[i32; 2]> {
    let hex = text.strip_prefix('#')?;
    if !matches!(hex.len(), 6 | 8) || !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let rgb = i32::from_str_radix(&hex[..6], 16).ok()?;
    let alpha = if hex.len() == 8 {
        i32::from_str_radix(&hex[6..], 16).ok()?
    } else {
        255
    };
    Some([rgb, alpha])
}
fn hex([rgb, a]: [i32; 2]) -> String {
    if a == 255 {
        format!("#{rgb:06x}")
    } else {
        format!("#{rgb:06x}{a:02x}")
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_color_parse(data: *const u8, len: usize, out: &mut Rgba) -> bool {
    let Some([rgb, a]) = (Text { data, len }).read().and_then(color) else {
        return false;
    };
    *out = Rgba(rgb, a);
    true
}
#[unsafe(no_mangle)]
extern "C" fn lens_color_format(value: Rgba, out: &mut [u8; 9]) -> usize {
    if !lens_color_valid(value) {
        return 0;
    }
    let text = hex([value.0, value.1]);
    out[..text.len()].copy_from_slice(text.as_bytes());
    text.len()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Saved {
    version: i32,
    enabled: bool,
    theme: String,
    locked: bool,
    board_view: Option<String>,
    material: Option<String>,
    text_color: Option<String>,
    highlight_color: Option<String>,
    panel_color: Option<String>,
    island_text_color: Option<String>,
    island_highlight_color: Option<String>,
    island_panel_color: Option<String>,
    profiles: Profiles,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profiles {
    spacious: SavedProfile,
    split: Option<SavedProfile>,
    island: Option<SavedProfile>,
    todo: Option<SavedProfile>,
    tile: Option<SavedProfile>,
    grid: Option<SavedProfile>,
    countdown: Option<SavedProfile>,
    remaining: Option<SavedProfile>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct SavedProfile {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    has_position: bool,
    material: Option<String>,
    text_color: Option<String>,
    highlight_color: Option<String>,
    panel_color: Option<String>,
}
impl SavedProfile {
    fn apply(self, legacy: bool, p: &mut Profile, a: &mut Appearance) -> Option<()> {
        *p = Profile {
            x: self.x,
            y: self.y,
            width: self.width,
            height: self.height,
            positioned: self.has_position,
        };
        if !lens_profile_valid(p) {
            return None;
        }
        if legacy {
            if self.material.is_some()
                || self.text_color.is_some()
                || self.highlight_color.is_some()
                || self.panel_color.is_some()
            {
                return None;
            }
        } else {
            a.material = index(&MATERIALS, &self.material?)?;
            a.text = color(&self.text_color?)?;
            a.highlight = color(&self.highlight_color?)?;
            a.panel = color(&self.panel_color?)?;
        }
        Some(())
    }
}
fn decode(input: &str, s: &mut Preferences) -> Option<()> {
    // The fixed private schema never accepts escaped strings, arrays or
    // explicit nulls. Deriving structs also rejects duplicate object keys.
    if input.len() > MAX_BYTES || input.contains(['\\', '[']) || input.contains("null") {
        return None;
    }
    // The previous integer reader accepts -0. serde_json otherwise treats it
    // as a float. All valid string values are names and hex colours.
    let normalized;
    let text = if input.contains("-0") {
        normalized = input.replace("-0", " 0");
        &normalized
    } else {
        input
    };
    let f: Saved = serde_json::from_str(text).ok()?;
    let version = f.version;
    if !(1..=6).contains(&version) {
        return None;
    }
    s.enabled = f.enabled;
    s.locked = f.locked;
    s.theme = index(&THEMES, &f.theme)?;
    s.board = index(&VIEWS, f.board_view.as_deref().unwrap_or("all"))?;
    let p = f.profiles;
    let legacy = version < 3;
    if legacy {
        if p.split.is_some() == p.todo.is_some() {
            return None;
        }
        let shared = Appearance {
            material: index(&MATERIALS, &f.material?)?,
            text: color(&f.text_color?)?,
            highlight: color(&f.highlight_color?)?,
            panel: if let Some(v) = f.panel_color {
                color(&v)?
            } else {
                s.looks[0].panel
            },
        };
        let mut island = s.looks[2];
        island.material = shared.material;
        if let Some(v) = f.island_text_color {
            island.text = color(&v)?;
        }
        if let Some(v) = f.island_highlight_color {
            island.highlight = color(&v)?;
        }
        if let Some(v) = f.island_panel_color {
            island.panel = color(&v)?;
        }
        s.looks[..4].fill(shared);
        s.looks[2] = island;
    } else if [
        f.material,
        f.text_color,
        f.highlight_color,
        f.panel_color,
        f.island_text_color,
        f.island_highlight_color,
        f.island_panel_color,
    ]
    .iter()
    .any(Option::is_some)
    {
        return None;
    }
    let split = p.split.is_some();
    let profiles = [
        Some(p.spacious),
        p.split,
        p.island,
        p.todo,
        p.tile,
        p.grid,
        p.countdown,
        p.remaining,
    ];
    for (i, profile) in profiles.into_iter().enumerate() {
        let target = &mut s.profiles[i];
        if let Some(saved) = profile {
            if legacy && i >= 4 {
                return None;
            }
            saved.apply(legacy, target, &mut s.looks[i])?;
        } else if i >= 4 && version < 6 {
            (target.width, target.height) = (152, 152);
        } else if legacy && i == 2 {
            (target.width, target.height) = (320, 152);
        } else if !(legacy && matches!(i, 1 | 3)) {
            return None;
        }
    }
    if legacy {
        // Split and Todo originally shared a geometry under either name.
        s.profiles[if split { 3 } else { 1 }] = s.profiles[if split { 1 } else { 3 }];
    }
    for (i, p) in s.profiles.iter_mut().enumerate() {
        let size = (p.width, p.height);
        if version == 1 && p.positioned && size == (320, 320) {
            p.height = 240;
        }
        if (version < 4 && i < 2 && size == (820, 500))
            || (version < 5 && i < 3 && size == (480, 260))
        {
            (p.width, p.height) = (320, 152);
        }
    }
    lens_calendar_valid(s).then_some(())
}
#[unsafe(no_mangle)]
extern "C" fn lens_calendar_decode(data: *const u8, len: usize, out: &mut Preferences) -> bool {
    len <= MAX_BYTES
        && Text { data, len }
            .read()
            .and_then(|s| decode(s, out))
            .is_some()
}
fn encode(s: &Preferences) -> Option<String> {
    if !lens_calendar_valid(s) {
        return None;
    }
    let mut text = format!(
        r#"{{"version":6,"enabled":{},"theme":"{}","locked":{},"boardView":"{}","profiles":{{"#,
        s.enabled, THEMES[s.theme as usize], s.locked, VIEWS[s.board as usize]
    );
    for (i, (p, a)) in s.profiles.iter().zip(&s.looks).enumerate() {
        if i != 0 {
            text.push(',');
        }
        let theme = THEMES[slot(i as i32)?];
        write!(text,r#""{theme}":{{"x":{},"y":{},"width":{},"height":{},"hasPosition":{},"material":"{}","textColor":"{}","highlightColor":"{}","panelColor":"{}"}}"#,
            p.x,p.y,p.width,p.height,p.positioned,MATERIALS[a.material as usize],hex(a.text),hex(a.highlight),hex(a.panel)).ok()?;
    }
    text.push_str("}}");
    Some(text)
}
#[unsafe(no_mangle)]
extern "C" fn lens_calendar_encode(s: &Preferences, out: &mut [u8; MAX_BYTES]) -> usize {
    let Some(text) = encode(s) else {
        return 0;
    };
    if text.len() > out.len() {
        return 0;
    }
    out[..text.len()].copy_from_slice(text.as_bytes());
    text.len()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_file_round_trip_and_rejections() {
        let profile = Profile {
            x: 0,
            y: 0,
            width: 400,
            height: 190,
            positioned: false,
        };
        let appearance = Appearance {
            material: 0,
            text: [0xffffff, 255],
            highlight: [0x112233, 0],
            panel: [0, 64],
        };
        let mut s = Preferences {
            enabled: true,
            theme: 2,
            board: 1,
            locked: false,
            profiles: [profile; 8],
            looks: [appearance; 8],
        };
        s.profiles[2].x = -37;
        s.profiles[3].x = 270;
        let original = encode(&s).unwrap();
        assert!(original.contains(r##""panelColor":"#00000040""##));
        assert!(original.contains(r##""textColor":"#ffffff""##));
        let negative_zero = original.replacen("\"x\":0", "\"x\":-0", 1);
        decode(&negative_zero, &mut s).unwrap();
        assert_eq!(encode(&s), Some(original.clone()));
        for replacement in [
            "\"x\":0,\"x\":0",
            "\"x\":null",
            "\"x\":-0.0",
            "\"x\":01",
            "\"x\":false",
        ] {
            assert!(decode(&original.replacen("\"x\":0", replacement, 1), &mut s).is_none());
        }
        assert!(decode(&original.replace("todo", "to\\u0064o"), &mut s).is_none());
        assert!(
            decode(
                &original.replace("\"boardView\":\"day\"", "\"boardView\":null"),
                &mut s
            )
            .is_none()
        );
    }
}

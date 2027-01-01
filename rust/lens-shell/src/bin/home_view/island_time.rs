//! Compact-island settings are a fixed set of native choices. Build their
//! presentation and supported input domain once, before the WebView opens.
use serde_json::{Value, json};
use std::fmt::Write;

const FACE: &str = "compactFace";
const FONT: &str = "compactTimeFont";
const ENABLED: &str = "compactTimeEnabled";
const FACES: [[&str; 2]; 7] = [
    ["微笑", "Smile"],
    ["眨眼", "Wink"],
    ["小猫", "Cat"],
    ["星星眼", "Stars"],
    ["爱心眼", "Hearts"],
    ["困困脸", "Sleepy"],
    ["无", "None"],
];
const FONTS: [[&str; 2]; 7] = [
    ["默认", "Default"],
    ["等宽", "Mono"],
    ["圆体", "Rounded"],
    ["经典衬线", "Serif"],
    ["电子钟", "Digital"],
    ["像素", "Pixel"],
    ["无", "None"],
];

// Ordinals match IslandFace and IslandTimeFont in the native menu.
fn expression(id: usize) -> Value {
    let eye = match id {
        0..=2 => "normal",
        3 => "star",
        4 => "heart",
        5 => "sleep",
        _ => return Value::Null,
    };
    json!({
        "eyes": [eye, if id == 1 { "wink" } else { eye }],
        "side": match id { 2 => "ears", 0..=3 => "blush", _ => "plain" },
        "mouth": match id { 2 => "cat", 5 => "sleep", _ => "smile" },
    })
}

fn font(id: usize) -> Value {
    match id {
        0..=3 => json!("text"),
        4 => json!("digital"),
        5 => json!("pixel"),
        _ => Value::Null,
    }
}

// Match the native island_clock_card.h glyph masks. A glyph is stored once
// at the origin. Only its horizontal position depends on the live timestamp.
fn digital() -> Vec<String> {
    let masks = [63, 6, 91, 79, 102, 109, 125, 7, 127, 111];
    let strokes = [
        "M0.8 .5H5.2",
        "M5.5 1V4.5",
        "M5.5 5.5V9",
        "M0.8 9.5H5.2",
        "M0.5 5.5V9",
        "M0.5 1V4.5",
        "M0.8 5H5.2",
    ];
    masks
        .iter()
        .map(|mask| {
            let mut path = String::from("M0 0");
            for (i, stroke) in strokes.iter().enumerate() {
                if mask & (1 << i) != 0 {
                    path.push_str(stroke);
                }
            }
            path
        })
        .collect()
}

fn pixel() -> Vec<String> {
    let rows = [
        [63, 51, 51, 51, 63],
        [12, 28, 12, 12, 63],
        [63, 3, 63, 48, 63],
        [63, 3, 31, 3, 63],
        [51, 51, 63, 3, 3],
        [63, 48, 63, 3, 63],
        [63, 48, 63, 51, 63],
        [63, 3, 6, 12, 12],
        [63, 51, 63, 51, 63],
        [63, 51, 63, 3, 63],
    ];
    rows.iter()
        .map(|glyph| {
            let mut path = String::new();
            for y in 0..10 {
                for col in 0..6 {
                    if glyph[y / 2] & (32 >> col) != 0 {
                        write!(path, "M{col}.5 {y}.08v.84").unwrap();
                    }
                }
            }
            path
        })
        .collect()
}

fn group(key: &str, label: [&str; 2], choices: &[[&str; 2]], draw: fn(usize) -> Value) -> Value {
    let items: Vec<_> = choices
        .iter()
        .enumerate()
        .map(|(id, text)| json!({"label":text, "sample":draw(id)}))
        .collect();
    json!({"key":key,"label":label,"choices":items})
}

// Disabling the header hides the preview and stops the timer without
// overwriting the two choices. A pending save locks interaction only.
fn controls(enabled: bool, pending: bool) -> Value {
    json!({
        "enabled":enabled,
        "toggleDisabled":pending,
        "choicesDisabled":pending || !enabled,
        "nextEnabled":!enabled,
        "plain":if enabled {None} else {Some(["黑色短条与单行歌词","Plain bar and single-line lyrics"])}
    })
}

pub(super) fn model() -> Value {
    let groups = [
        group(FACE, ["表情样式", "Expression"], &FACES, expression),
        group(FONT, ["时间字体", "Time font"], &FONTS, font),
    ];
    let mut allowed = json!({ ENABLED:[false,true] });
    for group in &groups {
        let count = group["choices"].as_array().unwrap().len();
        allowed[group["key"].as_str().unwrap()] = json!((0..count).collect::<Vec<_>>());
    }
    json!({
        "defaults":{ ENABLED:true, FACE:0, FONT:0 },
        "controls":([false,true].map(|enabled| [false,true].map(|pending| controls(enabled,pending)))),
        "groups":groups, "allowed":allowed,
        "glyphs":{
            "digital":{"paths":digital(),"width":1},
            "pixel":{"paths":pixel(),"width":0.84},
            "colon":"M1 2.5v1M1 6.5v1",
            "offsets":[0,7,14,17,24,31,34,41]
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_indices_and_independent_off_states() {
        let view = model();
        assert_eq!(view["defaults"][ENABLED], true);
        assert_eq!(view["allowed"][ENABLED], json!([false, true]));
        for (index, key) in [FACE, FONT].iter().enumerate() {
            assert_eq!(view["defaults"][key], 0);
            assert_eq!(view["allowed"][key], json!([0, 1, 2, 3, 4, 5, 6]));
            let group = &view["groups"][index];
            assert_eq!(group["key"], *key);
            for id in 0..7 {
                assert_eq!(group["choices"][id]["sample"].is_null(), id == 6);
            }
        }
        assert_eq!(expression(1)["eyes"], json!(["normal", "wink"]));
        assert_eq!(expression(2)["side"], "ears");
        assert_eq!(font(4), "digital");
        assert_eq!(font(5), "pixel");
    }

    #[test]
    fn switching_off_preserves_the_choice_and_stops_edits() {
        let modes = &model()["controls"];
        for enabled in 0..=1 {
            for pending in 0..=1 {
                let mode = &modes[enabled][pending];
                assert_eq!(mode["choicesDisabled"], enabled == 0 || pending == 1);
                assert_eq!(mode["toggleDisabled"], pending == 1);
                assert_eq!(mode["nextEnabled"], enabled == 0);
                assert_eq!(mode["plain"].is_null(), enabled == 1);
            }
        }
    }

    #[test]
    fn native_digit_shapes() {
        assert_eq!(digital()[1], "M0 0M5.5 1V4.5M5.5 5.5V9");
        assert_eq!(pixel()[8].matches('M').count(), 52);
        assert!(pixel()[7].starts_with("M0.5 0.08v.84"));
    }
}

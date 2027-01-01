//! Strict v1/v2 recovery records. Decode into scratch storage before exposing
//! any ownership. A corrupt current journal is never replaced with a backup.
use super::*;
use crate::widgets::{
    settings::Files,
    wire::{Sink, Str},
};
use serde::{Deserialize, Deserializer, Serialize};
use std::ffi::c_char;

const LIMIT: usize = 16384;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Hidden {
    window: u64,
    process: u32,
    process_created: u64,
    extended_style: u32,
    color_key: u32,
    alpha: u8,
    layered_flags: u32,
    visible: bool,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Behavior {
    AutoHide,
    FullyHidden,
}

// v1 omits both v2 fields. A present null is malformed in either version.
fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Record {
    version: u8,
    enabled: bool,
    transparent_taskbar: bool,
    auto_hide_taskbar: bool,
    #[serde(default, deserialize_with = "present")]
    hide_behavior: Option<Behavior>,
    #[serde(default, deserialize_with = "present")]
    hidden_taskbars: Option<Vec<Hidden>>,
    owns_auto_hide: bool,
    original_auto_hide: bool,
    owns_core: bool,
    appearances: Vec<Appearance>,
}
fn valid<T: Target>(items: &[T]) -> bool {
    items.len() <= MAX
        && items.iter().enumerate().all(|(i, item)| {
            let (window, pid, created) = item.identity();
            window != 0
                && pid != 0
                && created != 0
                && !items[..i].iter().any(|v| v.identity() == item.identity())
        })
}
fn encode(j: &Journal) -> Option<String> {
    let appearances = j.appearances.items.get(..j.appearances.count)?;
    let hidden = j.hidden.items.get(..j.hidden.count)?;
    if !valid(appearances) || !valid(hidden) || hidden.iter().any(|v| v.layered_flags > 3) {
        return None;
    }
    let behavior = match j.preferences.hide_behavior {
        0 => Behavior::AutoHide,
        FULLY_HIDDEN => Behavior::FullyHidden,
        _ => return None,
    };
    let record = Record {
        version: 2,
        enabled: j.preferences.enabled,
        transparent_taskbar: j.preferences.transparent,
        auto_hide_taskbar: j.preferences.auto_hide,
        hide_behavior: Some(behavior),
        owns_auto_hide: j.owns_hide,
        original_auto_hide: j.original_hide,
        owns_core: j.owns_core,
        appearances: appearances.to_vec(),
        hidden_taskbars: Some(
            hidden
                .iter()
                .map(|v| Hidden {
                    window: v.original.hwnd,
                    process: v.original.pid,
                    process_created: v.original.created,
                    extended_style: v.extended_style,
                    color_key: v.color_key,
                    alpha: v.alpha,
                    layered_flags: v.layered_flags,
                    visible: v.visible,
                })
                .collect(),
        ),
    };
    serde_json::to_string(&record)
        .ok()
        .filter(|s| s.len() <= LIMIT)
}
fn decode(s: &str) -> Option<Journal> {
    if s.len() > LIMIT || !s.trim_start().starts_with('{') {
        return None;
    }
    // serde struct deserializers can also accept positional arrays. The
    // durable protocol accepts named records only, even for nested rows.
    let shape: serde_json::Value = serde_json::from_str(s).ok()?;
    for key in ["appearances", "hiddenTaskbars"] {
        if let Some(list) = shape.get(key) {
            let rows = list.as_array()?;
            if rows.len() > MAX || !rows.iter().all(serde_json::Value::is_object) {
                return None;
            }
        }
    }
    let data: Record = serde_json::from_str(s).ok()?;
    let (hide_behavior, hidden) = match (data.version, data.hide_behavior, data.hidden_taskbars) {
        (1, None, None) => (0, vec![]),
        (2, Some(b), Some(rows)) => (
            match b {
                Behavior::AutoHide => 0,
                Behavior::FullyHidden => FULLY_HIDDEN,
            },
            rows,
        ),
        _ => return None,
    };
    if !valid(&data.appearances) || hidden.len() > MAX {
        return None;
    }
    let mut j = Journal {
        preferences: Preferences {
            enabled: data.enabled,
            transparent: data.transparent_taskbar,
            auto_hide: data.auto_hide_taskbar,
            hide_behavior,
        },
        owns_hide: data.owns_auto_hide,
        original_hide: data.original_auto_hide,
        owns_core: data.owns_core,
        ..Journal::default()
    };
    j.appearances.count = data.appearances.len();
    j.appearances.items[..j.appearances.count].copy_from_slice(&data.appearances);
    j.hidden.count = hidden.len();
    for (dest, v) in j.hidden.items.iter_mut().zip(hidden) {
        if v.layered_flags > 3 {
            return None;
        }
        *dest = Visibility {
            original: Appearance {
                hwnd: v.window,
                pid: v.process,
                created: v.process_created,
                ..Appearance::default()
            },
            extended_style: v.extended_style,
            color_key: v.color_key,
            alpha: v.alpha,
            layered_flags: v.layered_flags,
            visible: v.visible,
        };
    }
    valid(&j.hidden.items[..j.hidden.count]).then_some(j)
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_taskbar_encode(j: &Journal, out: Sink) -> bool {
    encode(j).is_some_and(|s| out.send(&s))
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_taskbar_decode(raw: Str, out: &mut Journal) -> bool {
    let Some(j) = raw.get().and_then(decode) else {
        return false;
    };
    *out = j;
    true
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_taskbar_save(files: &Files, path: Str, j: &Journal) -> bool {
    let Some(path) = path.get().filter(|s| !s.is_empty()) else {
        return false;
    };
    encode(j).is_some_and(|s| files.replace(path, &s))
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_taskbar_load(files: &Files, path: Str, out: &mut Journal) -> i32 {
    let Some(path) = path.get().filter(|s| !s.is_empty()) else {
        return FAILED;
    };
    if !files.exists(path) {
        return 0;
    }
    let Some(j) = files.text(path, LIMIT).as_deref().and_then(decode) else {
        return FAILED;
    };
    *out = j;
    LOADED
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_taskbar_retry_required(error: i32) -> bool {
    matches!(error, 22..=25 | 27)
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_taskbar_error(error: i32) -> *const c_char {
    const NAMES: [&std::ffi::CStr; 28] = [
        c"",
        c"load",
        c"save",
        c"busy",
        c"unsupported",
        c"missing-payload",
        c"payload-integrity",
        c"conflict",
        c"discover",
        c"read-appearance",
        c"apply-appearance",
        c"read-auto-hide",
        c"apply-auto-hide",
        c"core-start",
        c"core-exited",
        c"core-stop",
        c"cancelled",
        c"recovery",
        c"watch",
        c"system-effects-disabled",
        c"read-visibility",
        c"apply-visibility",
        c"framework-install",
        c"core-access-denied",
        c"core-restart-required",
        c"core-attach-timeout",
        c"core-effect-unconfirmed",
        c"core-failure",
    ];
    NAMES
        .get(error as usize)
        .copied()
        .unwrap_or(c"unknown")
        .as_ptr()
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_taskbar_mode(mode: i32) -> *const c_char {
    match mode {
        1 => c"classic",
        2 => c"windows11-x64",
        3 => c"windows11-arm64",
        _ => c"unavailable",
    }
    .as_ptr()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restore_exact_window_id_and_reject_duplicate_identity_or_member() {
        let mut j = Journal {
            owns_hide: true,
            owns_core: true,
            ..Journal::default()
        };
        j.appearances.items[0] = Appearance {
            hwnd: u64::MAX,
            pid: u32::MAX,
            created: u64::MAX - 1,
            ..Appearance::default()
        };
        j.appearances.count = 1;
        j.hidden.items[0] = Visibility {
            original: j.appearances.items[0],
            alpha: 177,
            layered_flags: 3,
            ..Visibility::default()
        };
        j.hidden.count = 1;
        let raw = encode(&j).unwrap();
        let restored = decode(&raw).unwrap();
        assert_eq!(
            restored.appearances.items[0].identity(),
            j.appearances.items[0].identity()
        );
        assert_eq!(restored.hidden.items[0].alpha, 177);
        assert!(decode(&raw.replace("\"alpha\":177", "\"alpha\":0,\"alpha\":177")).is_none());
        assert!(decode(&raw.replace("\"alpha\":177", "\"alpha\":256")).is_none());
        assert!(decode(&raw.replace("\"version\":2", "\"version\":1")).is_none());
        j.hidden.items[1] = j.hidden.items[0];
        j.hidden.count = 2;
        assert!(encode(&j).is_none());
    }
    #[test]
    fn old_record_is_upgraded_without_guessing_visibility() {
        let raw = r#"{"version":1,"enabled":false,"transparentTaskbar":true,"autoHideTaskbar":false,"ownsAutoHide":true,"originalAutoHide":false,"ownsCore":false,"appearances":[]}"#;
        let j = decode(raw).unwrap();
        assert!(j.owns_hide && !j.preferences.enabled && j.hidden.count == 0);
        assert_eq!(j.preferences.hide_behavior, 0);
        assert!(
            decode(&raw.replace("\"version\":1", "\"version\":1,\"hiddenTaskbars\":null"))
                .is_none()
        );
        assert!(lens_taskbar_retry_required(24));
        assert!(!lens_taskbar_retry_required(26));
    }
}

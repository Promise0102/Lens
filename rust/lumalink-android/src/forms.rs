//! Non-secret form rules. The JVM parses localized decimal digits, supplies
//! localized messages and keeps all credential and certificate checks.
use crate::{files::read, transfer::space};
use jni::{
    JNIEnv,
    objects::{JIntArray, JObject, JObjectArray, JString},
    sys::{jboolean, jint, jstring},
};
use std::ptr;

fn endpoint(host: Option<&str>, port: i32, optional: bool) -> i32 {
    let host = host.map(|s| s.trim_matches(space));
    if host == Some("") {
        return if optional { 0 } else { 1 };
    }
    if !(1..=65535).contains(&port) {
        return 2;
    }
    if let Some(host) = host {
        let clean = host
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .unwrap_or(host)
            .trim_matches(space);
        if clean.is_empty() || clean.chars().any(space) {
            return 1;
        }
    }
    0
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_formEndpoint(
    mut env: JNIEnv,
    _: JObject,
    host: JString,
    port: jint,
    optional: jboolean,
) -> jint {
    if host.is_null() {
        return endpoint(None, port, false);
    }
    let Ok(raw) = env.get_string(&host) else {
        return 1;
    };
    endpoint(Some(&String::from(raw)), port, optional != 0)
}

// -2 is a missing name, -1 is available, nonnegative identifies a collision.
// Auto-pairing compares normalized labels. Manual edits compare stored labels verbatim.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_deviceName(
    mut env: JNIEnv,
    _: JObject,
    name: JString,
    existing: JObjectArray,
    trim: jboolean,
) -> jint {
    (|| {
        let name = String::from(env.get_string(&name).ok()?);
        let name = name.trim_matches(space);
        if name.is_empty() {
            return Some(-2);
        }
        for i in 0..env.get_array_length(&existing).ok()? {
            let other = read(&mut env, &existing, i)?;
            let other = if trim != 0 {
                other.trim_matches(space)
            } else {
                &other
            };
            if name == other {
                return Some(i);
            }
        }
        Some(-1)
    })()
    .unwrap_or(-2)
}

fn valid_package(s: &str) -> bool {
    (3..=255).contains(&s.len())
        && s.contains('.')
        && s.split('.').all(|segment| {
            let mut bytes = segment.bytes();
            bytes.next().is_some_and(|c| c.is_ascii_alphabetic())
                && bytes.all(|c| c.is_ascii_alphanumeric() || c == b'_')
        })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_validPackage(
    mut env: JNIEnv,
    _: JObject,
    raw: JString,
) -> jboolean {
    env.get_string(&raw)
        .ok()
        .is_some_and(|s| valid_package(String::from(s).trim_matches(space)))
        .into()
}

fn settings(
    name: Option<&str>,
    days: i32,
    count: i32,
    picker: Option<&str>,
    target: Option<&str>,
) -> i32 {
    let invalid = |s: &str| s.is_empty() || s.trim_matches(space) != s;
    if name.is_some_and(invalid) {
        1
    } else if days < 0 || count < 0 {
        2
    } else if picker.is_some_and(|s| !valid_package(s)) {
        3
    } else if target.is_some_and(invalid) {
        4
    } else {
        0
    }
}

// The 14 slots follow SettingField. Keep the allowlist explicit: file/image
// tree grants (6,7) and the notification prompt (10) never travel in backups.
const FIELDS: usize = 14;
const PORTABLE: i32 = 0b11_1011_0011_1111;
const NAME: usize = 5;
const DAYS: usize = 12;
const COUNT: usize = 13;

// Input 0 absent, 1 present, 2 blank or the hardware default. Output 0 keep,
// 1 replace, 2 restore the default. A disk read cannot undo a more recent
// user edit. A validated backup does replace portable edits, but an omitted
// name or sync target keeps the destination's current selection.
fn merge_preferences(restore: bool, dirty: i32, values: &mut [i32; FIELDS + 2]) {
    let allowed = if restore { PORTABLE } else { !dirty };
    for (field, source) in values[..FIELDS].iter_mut().enumerate() {
        *source = match (allowed & (1 << field) != 0, *source) {
            (true, 1) => 1,
            (true, 2) if field == NAME && restore => 2,
            _ => 0,
        };
    }
    for field in [DAYS, COUNT] {
        let index = FIELDS + field - DAYS;
        values[index] = if values[field] == 0 {
            0
        } else {
            values[index].max(0)
        };
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_settingsMerge(
    env: JNIEnv,
    _: JObject,
    restore: jboolean,
    dirty: jint,
    fields: JIntArray,
) -> jint {
    if fields.is_null() {
        return PORTABLE;
    }
    let mut values = [0; FIELDS + 2];
    if env.get_array_length(&fields).ok() != Some(values.len() as jint)
        || env.get_int_array_region(&fields, 0, &mut values).is_err()
    {
        return -1;
    }
    merge_preferences(restore != 0, dirty, &mut values);
    if env.set_int_array_region(&fields, 0, &values).is_err() {
        return -1;
    }
    PORTABLE
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_settingsCheck(
    mut env: JNIEnv,
    _: JObject,
    name: JString,
    days: jint,
    count: jint,
    picker: JString,
    target: JString,
) -> jint {
    let mut text = |s: &JString| {
        if s.is_null() {
            Ok(None)
        } else {
            env.get_string(s).map(|s| Some(String::from(s)))
        }
    };
    match (text(&name), text(&picker), text(&target)) {
        (Ok(name), Ok(picker), Ok(target)) => settings(
            name.as_deref(),
            days,
            count,
            picker.as_deref(),
            target.as_deref(),
        ),
        _ => -1,
    }
}

fn rgb(raw: &str) -> Option<i32> {
    let raw = raw.trim_matches(space);
    let hex = raw.strip_prefix('#').unwrap_or(raw);
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some((u32::from_str_radix(hex, 16).ok()? | 0xff000000) as i32)
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_shortcutColor(
    mut env: JNIEnv,
    _: JObject,
    input: JString,
) -> jint {
    env.get_string(&input)
        .ok()
        .and_then(|s| rgb(&String::from(s)))
        .unwrap_or(0)
}

fn label(raw: &str, max: i32, restore: bool) -> Option<String> {
    let value = raw.replace(['\r', '\n'], " ");
    let value = if restore {
        value.trim_matches(space)
    } else {
        &value
    };
    (value.chars().count() <= usize::try_from(max).ok()?).then(|| value.to_owned())
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_shortcutLabel(
    mut env: JNIEnv,
    _: JObject,
    input: JString,
    max: jint,
    restore: jboolean,
) -> jstring {
    (|| {
        let raw = String::from(env.get_string(&input).ok()?);
        Some(
            env.new_string(label(&raw, max, restore != 0)?)
                .ok()?
                .into_raw(),
        )
    })()
    .unwrap_or(ptr::null_mut())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hosts_keep_error_precedence_and_optional_relay_rules() {
        assert_eq!(endpoint(Some("  "), -1, false), 1);
        assert_eq!(endpoint(Some("  "), -1, true), 0);
        assert_eq!(endpoint(Some("h x"), 0, false), 2);
        assert_eq!(endpoint(Some("h x"), 1, false), 1);
        assert_eq!(endpoint(Some("[  ]"), 1, true), 1);
        assert_eq!(endpoint(Some(" [ ::1 ] "), 65535, false), 0);
        assert_eq!(endpoint(None, 65536, false), 2);
    }
    #[test]
    fn every_dirty_combination_protects_edits_and_restores_only_portable_fields() {
        for mask in 0..(1 << FIELDS) {
            let mut disk = [1; FIELDS + 2];
            disk[FIELDS] = -5;
            disk[FIELDS + 1] = 500;
            let mut restore = disk;
            merge_preferences(false, mask, &mut disk);
            merge_preferences(true, mask, &mut restore);
            for i in 0..FIELDS {
                assert_eq!(disk[i] != 0, mask & (1 << i) == 0);
                assert_eq!(restore[i] != 0, !matches!(i, 6 | 7 | 10));
            }
            assert_eq!(disk[FIELDS], 0);
            assert_eq!(disk[FIELDS + 1], if disk[COUNT] == 0 { 0 } else { 500 });
        }
        for restore in [false, true] {
            let mut values = [0; FIELDS + 2];
            values[NAME..=7].fill(2);
            merge_preferences(restore, 0, &mut values);
            assert_eq!(values[NAME], if restore { 2 } else { 0 });
            assert_eq!(values[6..10], [0; 4]);
        }
    }

    #[test]
    fn picker_is_ascii_and_backup_fields_must_already_be_normalized() {
        for s in [
            "a", "a.", "a.b.", "a.5b", "a..b", "a.中", " a.b", "a.b ", "a._b",
        ] {
            assert!(!valid_package(s));
        }
        assert!(valid_package("A.b_2"));
        assert!(valid_package(&format!("A.{}", "a".repeat(253))));
        assert!(!valid_package(&format!("A.{}", "a".repeat(254))));
        assert_eq!(settings(None, 0, 0, None, None), 0);
        assert_eq!(settings(Some(" "), -1, 0, None, None), 1);
        assert_eq!(settings(None, 0, -1, Some("x"), None), 2);
        assert_eq!(settings(None, 0, 1, Some("a.b "), Some(" ")), 3);
        assert_eq!(settings(None, 0, 1, None, Some(" dev")), 4);
    }
    #[test]
    fn shortcut_pixels_and_unicode_limits() {
        assert_eq!(rgb(" #aA0023 "), Some(0xffaa0023u32 as i32));
        assert_eq!(rgb("000000"), Some(0xff000000u32 as i32));
        assert_eq!(rgb("#+ab123"), None);
        assert_eq!(label(" 🦊\r\n中 ", 4, true).as_deref(), Some("🦊  中"));
        assert_eq!(label(" 🦊\r\n中 ", 4, false), None);
    }
}

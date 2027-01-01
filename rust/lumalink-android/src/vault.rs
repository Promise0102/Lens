//! Storage and restore decisions without Android URIs, passwords or secret keys.
//! Group numbers are local to a single preview and convey pairing equality only.
use crate::{
    files::read,
    transfer::{media, path, space},
    wire::strings,
};
use jni::{
    JNIEnv,
    objects::{JIntArray, JObject, JObjectArray, JString},
    sys::{jboolean, jint, jlong, jobjectArray, jstring},
};
use std::{
    collections::{HashMap, HashSet},
    ptr,
};

fn blank(s: &str) -> bool {
    s.chars().all(space)
}
fn unique(request: &str, taken: &HashSet<String>) -> String {
    let request = request.trim_matches(space);
    let base = if request.is_empty() {
        "Desktop"
    } else {
        request
    };
    if !taken.contains(base) {
        return base.into();
    }
    let mut suffix = 2;
    loop {
        let value = format!("{base} ({suffix})");
        if !taken.contains(&value) {
            return value;
        }
        suffix += 1;
    }
}

fn valid_id(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_digit() || (b'a'..=b'f').contains(&b)
            }
        })
}

fn check_devices(
    fields: &[String],
    meta: &mut [i32],
    created: i64,
    settings: bool,
) -> Option<&'static str> {
    if fields.len() < 2 || fields.len() % 2 != 0 {
        return None;
    }
    if created <= 0 || blank(&fields[0]) || blank(&fields[1]) {
        return Some("metadata");
    }
    let count = fields.len() / 2 - 1;
    if count == 0 && !settings {
        return Some("empty_archive");
    }
    if count > 512 {
        return Some("too_large");
    }
    if meta.len() != count * 8 {
        return None;
    }
    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    for (i, device) in fields[2..].chunks_exact(2).enumerate() {
        let id = &device[0];
        let name = &device[1];
        let [port, ip, direct, relay, valid_relay, can_relay, up, down] =
            meta[8 * i..8 * i + 8].try_into().ok()?;
        // The JVM checks key/certificate validity after each row. Retaining
        // per-row errors preserves which malformed device is reported first.
        meta[i] = if !valid_id(id) || !ids.insert(id) {
            1
        } else if blank(name) || name.trim_matches(space) != name || !names.insert(name) {
            2
        } else if !(1..=65535).contains(&port) {
            3
        } else if ip != 0 && direct == 0 {
            4
        } else if relay != 0 && valid_relay == 0 {
            5
        } else if direct == 0 && can_relay == 0 {
            6
        } else if !(1..=30).contains(&up) || !(1..=30).contains(&down) {
            7
        } else {
            0
        };
    }
    Some("")
}

// fields is [id, name] for local then incoming devices. The first local
// metadata slots contain pairing group IDs. Each incoming pair of slots
// starts as [group, selected] and returns [matching local index, action].
fn restore(fields: &[String], local: usize, meta: &mut [i32], update: bool) -> Option<Vec<String>> {
    if fields.len() % 2 != 0 {
        return None;
    }
    let n = (fields.len() / 2).checked_sub(local)?;
    if meta.len() != local + 2 * n {
        return None;
    }
    let (local_fields, incoming) = fields.split_at(2 * local);
    let existing = local_fields.chunks_exact(2).collect::<Vec<_>>();
    let source = incoming.chunks_exact(2).collect::<Vec<_>>();
    let positions: HashMap<_, _> = existing
        .iter()
        .enumerate()
        .map(|(i, d)| (&d[0], i))
        .collect();
    let mut reserved: HashSet<_> = source.iter().map(|s| &s[0]).collect();
    let mut names: HashSet<_> = existing.iter().map(|d| d[1].clone()).collect();
    let (groups, decisions) = meta.split_at_mut(local);
    for (src, row) in source.iter().zip(decisions.chunks_exact_mut(2)) {
        let found = positions.get(&src[0]).copied().or_else(|| {
            let mut same = existing
                .iter()
                .enumerate()
                .filter(|(i, d)| groups[*i] == row[0] && !reserved.contains(&d[0]));
            let (index, _) = same.next()?;
            same.next().is_none().then_some(index)
        });
        if let Some(i) = found {
            reserved.insert(&existing[i][0]);
            if update && row[1] != 0 {
                names.remove(&existing[i][1]);
            }
        }
        row[0] = found.map_or(-1, |i| i as i32);
    }
    let mut taken = names
        .into_iter()
        .map(|s| s.trim_matches(space).to_owned())
        .collect::<HashSet<_>>();
    let mut assigned = Vec::with_capacity(n);
    for (src, row) in source.iter().zip(decisions.chunks_exact_mut(2)) {
        let action = if row[1] == 0 {
            0
        } else if row[0] < 0 {
            2
        } else if update {
            3
        } else {
            1
        };
        row[1] = action;
        if action >= 2 {
            let name = unique(&src[1], &taken);
            taken.insert(name.clone());
            assigned.push(name);
        } else {
            assigned.push(String::new());
        }
    }
    Some(assigned)
}

fn storage_name(kind: i32, name: &str, suffix: i32, timestamp: i64) -> Option<String> {
    match kind {
        0 => {
            let clean = path(1, name);
            if clean.is_empty() {
                None
            } else if media(&clean) == 1 {
                Some(clean)
            } else {
                Some(format!("{clean}.png"))
            }
        }
        1 => {
            if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\', '\0']) {
                return None;
            }
            let dot = name.rfind('.').filter(|&i| i > 0).unwrap_or(name.len());
            let (stem, ext) = name.split_at(dot);
            match suffix {
                0 => Some(name.to_owned()),
                1..=999 => Some(format!("{stem}({suffix}){ext}")),
                1000 => Some(format!("{stem}_{timestamp}{ext}")),
                _ => None,
            }
        }
        2 => {
            if blank(name) {
                return None;
            }
            let tree = name.split_once("/tree/").map_or(name, |(_, s)| s);
            let (volume, tail) = tree.split_once(':').unwrap_or((tree, tree));
            let tail = tail.trim_matches('/');
            let value = if tail.is_empty() { volume } else { tail };
            (!blank(value)).then(|| value.to_owned())
        }
        _ => None,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_storageName(
    mut env: JNIEnv,
    _: JObject,
    kind: jint,
    name: JString,
    suffix: jint,
    timestamp: jlong,
) -> jstring {
    (|| {
        let name = String::from(env.get_string(&name).ok()?);
        Some(
            env.new_string(storage_name(kind, &name, suffix, timestamp)?)
                .ok()?
                .into_raw(),
        )
    })()
    .unwrap_or(ptr::null_mut())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_storageTarget(
    mut env: JNIEnv,
    _: JObject,
    image: jboolean,
    files: JString,
    images: JString,
    modern: jboolean,
) -> jint {
    let tree = if image != 0 { images } else { files };
    let Ok(tree) = env.get_string(&tree) else {
        return -1;
    };
    if !blank(&String::from(tree)) {
        1
    } else if modern != 0 {
        2
    } else {
        3
    }
}

fn read_all(env: &mut JNIEnv<'_>, fields: &JObjectArray<'_>) -> Option<Vec<String>> {
    (0..env.get_array_length(fields).ok()?)
        .map(|i| read(env, fields, i))
        .collect()
}
fn ints(env: &JNIEnv, meta: &JIntArray) -> Option<Vec<i32>> {
    let mut values = vec![0; env.get_array_length(meta).ok()? as usize];
    if !values.is_empty() {
        env.get_int_array_region(meta, 0, &mut values).ok()?;
    }
    Some(values)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_backupCheck(
    mut env: JNIEnv,
    _: JObject,
    fields: JObjectArray,
    meta: JIntArray,
    created: jlong,
    settings: jboolean,
) -> jstring {
    (|| {
        let fields = read_all(&mut env, &fields)?;
        let mut values = ints(&env, &meta)?;
        let result = check_devices(&fields, &mut values, created, settings != 0)?;
        if !values.is_empty() {
            env.set_int_array_region(meta, 0, &values).ok()?;
        }
        Some(env.new_string(result).ok()?.into_raw())
    })()
    .unwrap_or(ptr::null_mut())
}

// Resolve against the source list, never against the new ordering. An
// inaccessible or missing explicit peer has no fallback.
fn recipient(policy: &str, requested: &str, ids: &[String]) -> Option<usize> {
    match policy {
        "FIRST_DEVICE" => (!ids.is_empty()).then_some(0),
        "SPECIFIC_DEVICE" if !blank(requested) => ids.iter().position(|id| id == requested),
        _ => None,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_pullRecipient(
    mut env: JNIEnv,
    _: JObject,
    policy: JString,
    requested: JString,
    ids: JObjectArray,
) -> jint {
    (|| {
        let policy = String::from(env.get_string(&policy).ok()?);
        let requested = String::from(env.get_string(&requested).ok()?);
        recipient(&policy, &requested, &read_all(&mut env, &ids)?).map(|i| i as i32)
    })()
    .unwrap_or(-1)
}

// A settings-only import preserves the phone's choice. A requested first
// device stays relative only if the same pairing is still the first device.
fn restored_target(local: usize, before: &[i32], after: &[i32], request: [i32; 3]) -> i32 {
    const KEEP: i32 = -3;
    const FIRST: i32 = -2;
    const DISABLED: i32 = -1;
    let [source, first, selected] = request;
    if source == -2 || selected == 0 {
        return KEEP;
    }
    let Ok(source) = usize::try_from(source) else {
        return DISABLED;
    };
    let decisions = &after[local..];
    let Some([existing, action]) = decisions.chunks_exact(2).nth(source) else {
        return DISABLED;
    };
    let index = match action {
        2 => {
            local
                + decisions
                    .chunks_exact(2)
                    .take(source)
                    .filter(|row| row[1] == 2)
                    .count()
        }
        3 => *existing as usize,
        // An unselected/skipped same-ID peer may have unrelated credentials.
        _ if *existing >= 0 && before[*existing as usize] == before[local + 2 * source] => {
            *existing as usize
        }
        _ => return DISABLED,
    };
    if first != 0 && index == 0 {
        FIRST
    } else {
        index as i32
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_restorePlan(
    mut env: JNIEnv,
    _: JObject,
    fields: JObjectArray,
    local: jint,
    meta: JIntArray,
    update: jboolean,
    target: JIntArray,
) -> jobjectArray {
    (|| {
        let fields = read_all(&mut env, &fields)?;
        let mut values = ints(&env, &meta)?;
        let local = usize::try_from(local).ok()?;
        let request = ints(&env, &target)?.try_into().ok()?;
        let before = values.clone();
        let result = restore(&fields, local, &mut values, update != 0)?;
        let recipient = restored_target(local, &before, &values, request);
        env.set_int_array_region(target, 0, &[recipient]).ok()?;
        if !values.is_empty() {
            env.set_int_array_region(meta, 0, &values).ok()?;
        }
        strings(&mut env, &result)
    })()
    .unwrap_or(ptr::null_mut())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_availableName(
    mut env: JNIEnv,
    _: JObject,
    name: JString,
    existing: JObjectArray,
) -> jstring {
    (|| {
        let name = String::from(env.get_string(&name).ok()?);
        let taken = read_all(&mut env, &existing)?
            .into_iter()
            .map(|s| s.trim_matches(space).to_owned())
            .collect();
        Some(env.new_string(unique(&name, &taken)).ok()?.into_raw())
    })()
    .unwrap_or(ptr::null_mut())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pull_selection_never_substitutes_a_new_first_device() {
        let ids = ["local".to_owned(), "peer".to_owned()];
        assert_eq!(recipient("FIRST_DEVICE", "", &ids), Some(0));
        assert_eq!(recipient("SPECIFIC_DEVICE", "peer", &ids), Some(1));
        assert_eq!(recipient("SPECIFIC_DEVICE", "missing", &ids), None);
        assert_eq!(recipient("DISABLED", "", &ids), None);
        // Local is not in the archive. The first incoming device would become second.
        assert_eq!(restored_target(1, &[7, 9, 1], &[7, -1, 2], [0, 1, 1]), 1);
        assert_eq!(restored_target(1, &[7, 9, 0], &[7, -1, 0], [0, 1, 1]), -1);
        assert_eq!(restored_target(1, &[7, 9, 0], &[7, -1, 0], [0, 1, 0]), -3);
        assert_eq!(restored_target(0, &[9, 1], &[-1, 2], [0, 1, 1]), -2);
        assert_eq!(restored_target(0, &[9, 1], &[-1, 2], [0, 0, 1]), 0);
    }
    #[test]
    fn skipped_identity_requires_a_pairing_match_and_updates_use_the_new_pairing() {
        assert_eq!(restored_target(1, &[7, 9, 1], &[7, 0, 1], [0, 0, 1]), -1);
        assert_eq!(restored_target(1, &[7, 7, 1], &[7, 0, 1], [0, 0, 1]), 0);
        assert_eq!(restored_target(1, &[7, 9, 1], &[7, 0, 3], [0, 0, 1]), 0);
    }
    #[test]
    fn names_preserve_chinese_and_do_not_traverse() {
        assert_eq!(storage_name(0, "备份?.jpg", 0, 0).unwrap(), "备份_.jpg");
        assert_eq!(
            storage_name(1, "图纸.模型.step", 1, 0).unwrap(),
            "图纸.模型(1).step"
        );
        assert_eq!(
            storage_name(1, ".nomedia", 999, 0).unwrap(),
            ".nomedia(999)"
        );
        assert_eq!(storage_name(1, "报告", 1000, 123).unwrap(), "报告_123");
        assert!(storage_name(1, "../x", 0, 0).is_none());
        assert!(storage_name(1, "..", 0, 0).is_none());
        assert_eq!(
            storage_name(2, "content://provider/tree/primary:目录/测试", 0, 0).unwrap(),
            "目录/测试"
        );
    }
    #[test]
    fn exact_ids_win_before_credentials_and_swaps_release_names() {
        let fields = ["a", "甲", "b", "乙", "new", "甲", "a", "乙"].map(String::from);
        let mut meta = [1, 1, 1, 1, 1, 1];
        let names = restore(&fields, 2, &mut meta, true).unwrap();
        assert_eq!(meta, [1, 1, 1, 3, 0, 3]);
        assert_eq!(names, ["甲", "乙"]);
        let mut skip = [1, 1, 1, 0, 1, 1];
        restore(&fields, 2, &mut skip, false).unwrap();
        assert_eq!(skip, [1, 1, 1, 0, 0, 1]);
    }
    #[test]
    fn ambiguous_pairings_do_not_replace_existing_devices() {
        let fields = ["a", "设备", "b", "设备 (2)", "new", "设备"].map(String::from);
        let mut meta = [1, 1, 1, 1];
        assert_eq!(restore(&fields, 2, &mut meta, true).unwrap(), ["设备 (3)"]);
        assert_eq!(meta, [1, 1, -1, 2]);
    }
    #[test]
    fn reject_invalid_devices_without_importing_credentials() {
        let id = "d63f5324-8283-4498-ae60-50f0b631dda5";
        let fields = ["phone", "1", id, "设备", id, "别名"].map(String::from);
        let mut meta = [1, 1, 1, 0, 0, 0, 1, 30, 1, 1, 1, 0, 0, 0, 1, 30];
        assert_eq!(check_devices(&fields, &mut meta, 1, false), Some(""));
        assert_eq!(&meta[..2], &[0, 1]);
        assert!(!valid_id(&id.to_uppercase()));
        assert!(!valid_id("1-1-1-1-1"));
        assert_eq!(
            check_devices(&fields[..2], &mut [], 1, false),
            Some("empty_archive")
        );
    }
}

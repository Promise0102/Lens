//! Transfer metadata normalization. The original remote paths stay in Kotlin
//! and are sent verbatim when fetching a range, including Windows separators.
use crate::transfer::{media, path, space};
use jni::{
    JNIEnv,
    objects::{JByteArray, JLongArray, JObject, JObjectArray, JString},
    sys::{jboolean, jbyteArray, jint, jlong},
};
use serde::{Serialize, Serializer, ser::SerializeMap};
use std::{
    collections::{BTreeSet, HashSet},
    ptr,
};

const SKIP: i8 = 0;
const DIR: i8 = 1;
const FILE: i8 = 2;
const IMAGE: i8 = 3;

fn item(
    index: i32,
    kind: i8,
    remote: &str,
    save: &str,
    dirs: &mut HashSet<String>,
) -> (i8, String, String) {
    if remote.chars().all(space) || !matches!(kind, DIR | FILE) {
        return (SKIP, String::new(), String::new());
    }
    let mut name = path(3, remote);
    if name.is_empty() {
        name = format!("item_{}", index + 1)
    }
    let parent = path(2, save);
    if kind == DIR {
        let dir = if parent.is_empty() { name } else { parent };
        return (
            if dirs.insert(dir.clone()) { DIR } else { SKIP },
            dir,
            String::new(),
        );
    }
    let bucket = if parent.is_empty() && media(&name) == 1 {
        IMAGE
    } else {
        FILE
    };
    (bucket, name, parent)
}

// jni-rs get_string also creates temporary class references for type checks.
// Bound every local (including those classes) when reading large listings.
pub(super) fn read(env: &mut JNIEnv<'_>, array: &JObjectArray<'_>, i: i32) -> Option<String> {
    env.with_local_frame(8, |frame| {
        let text = JString::from(frame.get_object_array_element(array, i)?);
        frame.get_string(&text).map(String::from)
    })
    .ok()
}

fn write(env: &mut JNIEnv<'_>, array: &JObjectArray<'_>, i: i32, value: &str) -> Option<()> {
    let text = env.auto_local(env.new_string(value).ok()?);
    env.set_object_array_element(array, i, &text).ok()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_downloadItems(
    mut env: JNIEnv,
    _: JObject,
    fields: JObjectArray,
    types: JByteArray,
    sizes: JLongArray,
) -> jboolean {
    (|| {
        let n = env.get_array_length(&types).ok()?;
        if env.get_array_length(&fields).ok()? != n.checked_mul(2)?
            || env.get_array_length(&sizes).ok()? != n
        {
            return None;
        }
        let mut kinds = vec![0; n as usize];
        let mut lengths = vec![0; n as usize];
        env.get_byte_array_region(&types, 0, &mut kinds).ok()?;
        env.get_long_array_region(&sizes, 0, &mut lengths).ok()?;
        let mut dirs = HashSet::new();
        for (i, (kind, size)) in kinds.iter_mut().zip(&mut lengths).enumerate() {
            let i = i as i32;
            let remote = read(&mut env, &fields, 2 * i)?;
            let save = read(&mut env, &fields, 2 * i + 1)?;
            let (bucket, name, parent) = item(i, *kind, &remote, &save, &mut dirs);
            *kind = bucket;
            *size = (*size).max(0);
            if bucket != SKIP {
                write(&mut env, &fields, 2 * i, &name)?
            }
            if matches!(bucket, FILE | IMAGE) {
                write(&mut env, &fields, 2 * i + 1, &parent)?
            }
        }
        env.set_byte_array_region(&types, 0, &kinds).ok()?;
        env.set_long_array_region(&sizes, 0, &lengths).ok()
    })()
    .is_some()
    .into()
}

fn populated(parents: &BTreeSet<String>, dir: &str) -> bool {
    // A prefix lookup avoids constructing a potentially quadratic number
    // of ancestor substrings for deeply nested, untrusted save paths.
    if dir.is_empty() || parents.contains(dir) {
        return !dir.is_empty();
    }
    let prefix = format!("{dir}/");
    parents
        .range(prefix.clone()..)
        .next()
        .is_some_and(|p| p.starts_with(&prefix))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_occupied(
    mut env: JNIEnv,
    _: JObject,
    paths: JObjectArray,
    directories: JObjectArray,
) -> jbyteArray {
    (|| {
        let mut parents = BTreeSet::new();
        for i in 0..env.get_array_length(&paths).ok()? {
            parents.insert(read(&mut env, &paths, i)?);
        }
        let mut result = Vec::new();
        for i in 0..env.get_array_length(&directories).ok()? {
            let dir = read(&mut env, &directories, i)?;
            result.push(u8::from(populated(&parents, &dir)));
        }
        Some(env.byte_array_from_slice(&result).ok()?.into_raw())
    })()
    .unwrap_or(ptr::null_mut())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_averageRate(
    _: JNIEnv,
    _: JObject,
    bytes: jlong,
    elapsed: jlong,
) -> jlong {
    (bytes.max(0) as f64 * 1000.0 / elapsed.max(1) as f64).round() as i64
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_adjustedSize(
    _: JNIEnv,
    _: JObject,
    total: jlong,
    planned: jlong,
    actual: jlong,
) -> jlong {
    total.wrapping_add(actual.wrapping_sub(planned)).max(0)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    files_size_in_this_op: i64,
    files_count_in_this_op: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    upload_paths: Option<UploadPaths>,
    #[serde(skip_serializing_if = "Option::is_none")]
    empty_dirs: Option<Vec<String>>,
}

#[derive(Serialize)]
struct UploadPath {
    path: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    size: Option<i64>,
}

// Preserve the caller's map iteration order without sorting or rehashing keys.
struct UploadPaths(Vec<(String, UploadPath)>);
impl Serialize for UploadPaths {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (key, entry) in &self.0 {
            map.serialize_entry(key, entry)?
        }
        map.end()
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_uploadInfo(
    mut env: JNIEnv,
    _: JObject,
    size: jlong,
    count: jint,
    paths: JObjectArray,
    dirs: JObjectArray,
) -> jbyteArray {
    (|| {
        // The normal batch path omits uploadPaths entirely. Preserve the
        // distinction between absent and empty fields for explicit manifests.
        let upload_paths = if paths.is_null() {
            None
        } else {
            let n = env.get_array_length(&paths).ok()?;
            if n % 4 != 0 {
                return None;
            }
            let mut entries = Vec::with_capacity((n / 4) as usize);
            for i in (0..n).step_by(4) {
                let key = read(&mut env, &paths, i)?;
                let path = read(&mut env, &paths, i + 1)?;
                let kind = read(&mut env, &paths, i + 2)?;
                let length = read(&mut env, &paths, i + 3)?;
                let size = if length.is_empty() {
                    None
                } else {
                    Some(length.parse().ok()?)
                };
                entries.push((key, UploadPath { path, kind, size }));
            }
            Some(UploadPaths(entries))
        };
        let empty_dirs = if dirs.is_null() {
            None
        } else {
            let n = env.get_array_length(&dirs).ok()?;
            let contents = (0..n)
                .map(|i| read(&mut env, &dirs, i))
                .collect::<Option<Vec<_>>>()?;
            Some(contents)
        };
        let bytes = serde_json::to_vec(&Manifest {
            files_size_in_this_op: size,
            files_count_in_this_op: count,
            upload_paths,
            empty_dirs,
        })
        .ok()?;
        Some(env.byte_array_from_slice(&bytes).ok()?.into_raw())
    })()
    .unwrap_or(ptr::null_mut())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn absent_and_empty_upload_fields_remain_distinct() {
        let mut batch = Manifest {
            files_size_in_this_op: 0,
            files_count_in_this_op: 0,
            upload_paths: None,
            empty_dirs: None,
        };
        assert_eq!(
            serde_json::to_string(&batch).unwrap(),
            r#"{"filesSizeInThisOp":0,"filesCountInThisOp":0}"#
        );
        batch.empty_dirs = Some(Vec::new());
        batch.upload_paths = Some(UploadPaths(Vec::new()));
        assert_eq!(
            serde_json::to_string(&batch).unwrap(),
            r#"{"filesSizeInThisOp":0,"filesCountInThisOp":0,"uploadPaths":{},"emptyDirs":[]}"#
        );
    }
    #[test]
    fn local_paths_are_safe_and_standalone_images_do_not_split_trees() {
        let mut dirs = HashSet::new();
        let mut plan = |i, t, name, parent| item(i, t, name, parent, &mut dirs);
        assert_eq!(plan(0, DIR, "C:/root", "").1, "root");
        assert_eq!(plan(1, DIR, "other", "root").0, SKIP);
        assert_eq!(plan(2, DIR, "ignored", r"root\..\empty").1, "root/empty");
        assert_eq!(plan(3, FILE, "../.png", "").0, FILE);
        assert_eq!(plan(4, FILE, r"C:\a\a.HEIC", "").0, IMAGE);
        assert_eq!(plan(5, FILE, r"C:\a\a.jpg", r"root\a").0, FILE);
        assert_eq!(plan(6, FILE, "///", "").1, "item_7");
        assert_eq!(plan(7, FILE, "\u{3000}", "").0, SKIP);
        assert_eq!(plan(8, 42, "unknown", "").0, SKIP);
    }
    #[test]
    fn ancestor_matching_requires_a_separator() {
        let parents = BTreeSet::from(["foo/bar/sub".to_owned(), "z".to_owned(), "".to_owned()]);
        for dir in ["foo", "foo/bar", "foo/bar/sub", "z"] {
            assert!(populated(&parents, dir))
        }
        for dir in ["", "fo", "foo/ba", "z/sub", "foo/bar/empty"] {
            assert!(!populated(&parents, dir))
        }
    }
}

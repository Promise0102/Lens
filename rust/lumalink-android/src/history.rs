//! History v1 storage rules. SQLite ownership, transactions, spill I/O and
//! observer callbacks stay on Android. All persisted counts use the old units.
mod writes;

use crate::{files::read, protocol::snapshot, transfer::space, wire::strings};
use jni::{
    JNIEnv,
    objects::{JByteArray, JIntArray, JLongArray, JObject, JObjectArray, JString},
    sys::{jboolean, jbyteArray, jint, jlong, jobjectArray, jstring},
};
use serde::Serialize;
use serde_json::Value;
use std::ptr;
use zeroize::Zeroizing;

const MAX_ITEMS: usize = 200;
const MAX_SEARCH: usize = 4096;
const ITEM_FIELDS: i32 = 8;

fn blank(s: &str) -> bool {
    s.chars().all(space)
}

/// Classify a text body only by the persisted UTF-16 length. A truncated
/// spill or preview may be shown, but must never authorize full-text copy.
fn readable(kind: i32, body: i32, preview: i32, expected: i32) -> i32 {
    if kind != 0 {
        0
    } else if body > 0 && body == expected {
        1
    } else if body > preview && body > 0 {
        2
    } else if preview > 0 {
        3
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_historyReadable(
    _: JNIEnv,
    _: JObject,
    kind: jint,
    body: jint,
    preview: jint,
    expected: jint,
) -> jint {
    readable(kind, body, preview, expected)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_historyRecord(
    mut env: JNIEnv,
    _: JObject,
    kind: jint,
    incoming: jboolean,
    peer: JString,
    size: jlong,
    files: jint,
    dirs: jint,
) -> jint {
    let Ok(peer) = env.get_string(&peer) else {
        return 0;
    };
    if blank(&String::from(peer))
        || !match kind {
            0 => size > 0,
            1 => size > 0 || files > 0 || dirs > 0,
            2 => true,
            _ => false,
        }
    {
        0
    } else if incoming != 0 {
        2
    } else {
        1
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_historyRetention(
    env: JNIEnv,
    _: JObject,
    days: jint,
    count: jint,
    now: jlong,
    values: JLongArray,
) -> jint {
    let cutoff = now.wrapping_sub(i64::from(days.max(0)) * 86_400_000);
    if env
        .set_long_array_region(values, 0, &[cutoff, i64::from(count.max(0))])
        .is_err()
    {
        return 0;
    }
    i32::from(days > 0) | (i32::from(count > 0) << 1)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_historyPayload(
    env: JNIEnv,
    _: JObject,
    flags: JByteArray,
    totals: JLongArray,
) -> jint {
    (|| {
        let mut stats = snapshot::<3>(&env, &totals)?;
        let n = (env.get_array_length(&flags).ok()? as usize).min(MAX_ITEMS);
        let mut entries = [0; MAX_ITEMS];
        if n > 0 {
            env.get_byte_array_region(flags, 0, &mut entries[..n])
                .ok()?
        }
        let dirs = entries[..n].iter().filter(|&&d| d != 0).count();
        stats[0] = stats[0].max(0);
        stats[1] = stats[1].max((n - dirs) as i64);
        stats[2] = stats[2].max(dirs as i64);
        env.set_long_array_region(totals, 0, &stats).ok()?;
        Some(n as i32)
    })()
    .unwrap_or(-1)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    relative_path: Option<String>,
    size_bytes: i64,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    is_directory: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    mime_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    location_uri: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    standalone_download_bucket: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    uri_access: Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Payload {
    total_bytes: i64,
    total_file_count: i64,
    total_directory_count: i64,
    items: Vec<Entry>,
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_historyEncode(
    mut env: JNIEnv,
    _: JObject,
    fields: JObjectArray,
    totals: JLongArray,
) -> jbyteArray {
    (|| {
        let [total_bytes, total_file_count, total_directory_count] = snapshot(&env, &totals)?;
        let n = env.get_array_length(&fields).ok()?;
        if n % ITEM_FIELDS != 0 {
            return None;
        }
        let mut items = Vec::with_capacity((n / ITEM_FIELDS) as usize);
        for i in (0..n).step_by(ITEM_FIELDS as usize) {
            let mut field = |offset| read(&mut env, &fields, i + offset);
            let nonblank = |s: String| (!blank(&s)).then_some(s);
            let name = field(0)?;
            let path = field(1)?;
            let access = field(7)?;
            items.push(Entry {
                relative_path: (name != path).then_some(path),
                name,
                size_bytes: field(2)?.parse().ok()?,
                is_directory: field(3)? == "1",
                mime_type: nonblank(field(4)?),
                location_uri: nonblank(field(5)?),
                standalone_download_bucket: nonblank(field(6)?),
                uri_access: (access != "unavailable").then_some(access),
            });
        }
        let bytes = serde_json::to_vec(&Payload {
            total_bytes,
            total_file_count,
            total_directory_count,
            items,
        })
        .ok()?;
        Some(env.byte_array_from_slice(&bytes).ok()?.into_raw())
    })()
    .unwrap_or(ptr::null_mut())
}

// v1 tolerated missing totals, string-encoded numbers, unknown keys and
// incomplete items. Old rows without an origin must not gain URI privileges.
fn primitive(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(_) | Value::Bool(_) => Some(value.to_string()),
        _ => None,
    }
}

fn decode(bytes: &[u8]) -> Option<Payload> {
    let root = serde_json::from_slice::<Value>(bytes).ok()?;
    root.as_object()?;
    let mut items = Vec::new();
    let mut bytes = 0i64;
    let mut dirs = 0i64;
    let mut files = 0i64;
    for item in root["items"].as_array().into_iter().flatten() {
        let Some(name) = primitive(&item["name"]).filter(|s| !s.is_empty()) else {
            continue;
        };
        let path = primitive(&item["relativePath"]).filter(|s| !s.is_empty() && *s != name);
        let size = primitive(&item["sizeBytes"])
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0)
            .max(0);
        let dir = primitive(&item["isDirectory"]).is_some_and(|s| s.eq_ignore_ascii_case("true"));
        if dir {
            dirs += 1
        } else {
            files += 1
        }
        bytes = bytes.wrapping_add(size);
        items.push(Entry {
            name,
            relative_path: path,
            size_bytes: size,
            is_directory: dir,
            mime_type: primitive(&item["mimeType"]),
            location_uri: primitive(&item["locationUri"]),
            standalone_download_bucket: primitive(&item["standaloneDownloadBucket"]),
            uri_access: primitive(&item["uriAccess"]),
        });
    }
    let count = |key: &str, default| {
        primitive(&root[key])
            .and_then(|s| s.parse::<i32>().ok())
            .map(i64::from)
            .unwrap_or(default)
    };
    let total = primitive(&root["totalBytes"])
        .and_then(|s| s.parse::<i64>().ok())
        .map(|v| v.max(0))
        .unwrap_or(bytes);
    Some(Payload {
        total_bytes: total,
        total_file_count: count("totalFileCount", files),
        total_directory_count: count("totalDirectoryCount", dirs),
        items,
    })
}

// Transient JNI packet, never written to SQLite. A fixed header holds list
// metadata, followed by one offset per valid item. Individual labels, URIs
// and permissions can then be bound lazily without touching SQLite again.
fn packet(payload: &Payload) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let count = i32::try_from(payload.items.len()).ok()?;
    let images = count > 0
        && payload.total_directory_count == 0
        && payload.items.iter().all(|item| {
            !item.is_directory
                && (item
                    .mime_type
                    .as_deref()
                    .and_then(|s| s.get(..6))
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case("image/"))
                    || crate::transfer::media(&item.name) == 1)
        });
    out.extend(payload.total_bytes.to_le_bytes());
    out.extend((payload.total_file_count as i32).to_le_bytes());
    out.extend((payload.total_directory_count as i32).to_le_bytes());
    out.extend(count.to_le_bytes());
    out.extend(i32::from(images).to_le_bytes());
    let base = out.len();
    out.resize(base.checked_add(payload.items.len().checked_mul(4)?)?, 0);
    for (index, item) in payload.items.iter().enumerate() {
        let slot = base + index * 4;
        let offset = i32::try_from(out.len()).ok()?;
        out[slot..slot + 4].copy_from_slice(&offset.to_le_bytes());
        out.extend(item.size_bytes.to_le_bytes());
        out.push(u8::from(item.is_directory));
        for text in [
            Some(&item.name),
            item.relative_path.as_ref(),
            item.mime_type.as_ref(),
            item.location_uri.as_ref(),
            item.standalone_download_bucket.as_ref(),
            item.uri_access.as_ref(),
        ] {
            if let Some(text) = text {
                out.extend(i32::try_from(text.len()).ok()?.to_le_bytes());
                out.extend_from_slice(text.as_bytes());
            } else {
                out.extend((-1_i32).to_le_bytes());
            }
        }
    }
    i32::try_from(out.len()).ok()?;
    Some(out)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_historyDecode(
    mut env: JNIEnv,
    _: JObject,
    data: JObjectArray,
) -> jobjectArray {
    (|| {
        let count = env.get_array_length(&data).ok()?;
        let result = env.new_object_array(count, "[B", JObject::null()).ok()?;
        for i in 0..count {
            env.with_local_frame(4, |frame| -> jni::errors::Result<()> {
                let raw = JByteArray::from(frame.get_object_array_element(&data, i)?);
                // Malformed legacy JSON invalidates only this row, never its neighbours.
                if let Some(row) = decode(&frame.convert_byte_array(raw)?)
                    && let Some(bytes) = packet(&row)
                {
                    let value = frame.byte_array_from_slice(&bytes)?;
                    frame.set_object_array_element(&result, i, value)?;
                }
                Ok(())
            })
            .ok()?;
        }
        Some(result.into_raw())
    })()
    .unwrap_or(ptr::null_mut())
}

fn append(text: &mut String, left: &mut usize, fragment: &str) {
    for c in fragment.chars() {
        if *left < c.len_utf16() {
            *left = 0;
            break;
        }
        *left -= c.len_utf16();
        text.push(c);
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_historySearch(
    mut env: JNIEnv,
    _: JObject,
    paths: JObjectArray,
    peer: JString,
) -> jstring {
    (|| {
        let n = env.get_array_length(&paths).ok()?;
        if n % 2 != 0 {
            return None;
        }
        let peer = String::from(env.get_string(&peer).ok()?);
        let mut text = String::new();
        let mut left = MAX_SEARCH;
        if !blank(&peer) {
            append(&mut text, &mut left, &peer)
        }
        for i in (0..n).step_by(2) {
            if left == 0 {
                break;
            }
            let name = read(&mut env, &paths, i)?;
            let path = read(&mut env, &paths, i + 1)?;
            if !text.is_empty() {
                append(&mut text, &mut left, "\n")
            }
            append(&mut text, &mut left, &name);
            if !blank(&path) && path != name {
                append(&mut text, &mut left, " ");
                append(&mut text, &mut left, &path);
            }
        }
        Some(env.new_string(text).ok()?.into_raw())
    })()
    .unwrap_or(ptr::null_mut())
}

fn escape(raw: &str) -> String {
    let mut text = String::new();
    for c in raw.chars() {
        if matches!(c, '\\' | '%' | '_') {
            text.push('\\')
        }
        text.push(c)
    }
    text
}
fn page(
    tab: i32,
    direction: i32,
    peer: &str,
    search: &str,
    limit: i32,
    offset: i32,
) -> Vec<String> {
    if tab == -1 {
        return vec![escape(search)];
    }
    let mut args = vec![String::new()];
    let mut filters = Vec::new();
    match tab {
        1 => {
            filters.push("content_type = ?");
            args.push("0".into())
        }
        2 => {
            filters.push("content_type IN (?, ?, ?)");
            args.extend(["1".into(), "2".into(), "3".into()])
        }
        _ => {}
    }
    if matches!(direction, 0 | 1) {
        filters.push("direction = ?");
        args.push(direction.to_string())
    }
    if !blank(peer) {
        filters.push("peer_device_id = ?");
        args.push(peer.into())
    }
    let q = search.trim_matches(space);
    if !q.is_empty() {
        filters.push("search_text LIKE ? ESCAPE '\\'");
        args.push(format!("%{}%", escape(q)))
    }
    let prefix = if filters.is_empty() {
        String::new()
    } else {
        format!("WHERE {} ", filters.join(" AND "))
    };
    args[0] = format!(
        "{prefix}ORDER BY is_pinned DESC, pin_order DESC, created_at_ms DESC, id DESC LIMIT ? OFFSET ?"
    );
    args.push((i64::from(limit.max(1)) + 1).to_string());
    args.push(offset.max(0).to_string());
    args
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_historyPage(
    mut env: JNIEnv,
    _: JObject,
    tab: jint,
    direction: jint,
    peer: JString,
    search: JString,
    limit: jint,
    offset: jint,
) -> jobjectArray {
    (|| {
        let peer = String::from(env.get_string(&peer).ok()?);
        let query = String::from(env.get_string(&search).ok()?);
        strings(
            &mut env,
            &page(tab, direction, &peer, &query, limit, offset),
        )
    })()
    .unwrap_or(ptr::null_mut())
}

// Work in UTF-16 indices for String.substring on Android. A spill is limited
// in UTF-8 bytes, whereas previews and search snippets are limited in chars.
fn cuts(data: &[u8], max_bytes: usize, preview: usize, search: usize) -> [i32; 3] {
    let text = std::str::from_utf8(data)
        .unwrap_or_else(|err| std::str::from_utf8(&data[..err.valid_up_to()]).unwrap_or_default());
    let mut end = [0; 3];
    let mut units = 0;
    for (index, c) in text.char_indices() {
        units += c.len_utf16();
        if index + c.len_utf8() <= max_bytes {
            end[0] = units as i32
        }
        if units <= preview {
            end[1] = units as i32
        }
        if units <= search {
            end[2] = units as i32
        }
    }
    end
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_historyText(
    env: JNIEnv,
    _: JObject,
    data: JByteArray,
    limits: JIntArray,
) -> jboolean {
    (|| {
        let mut limits_in = [0; 4];
        env.get_int_array_region(&limits, 0, &mut limits_in).ok()?;
        let [inline, stored, preview, search] = limits_in.map(|n| n.max(0) as usize);
        let n = env.get_array_length(&data).ok()? as usize;
        let spill = if n > inline { stored } else { 0 };
        let length = n.min(spill.max(preview.max(search).saturating_mul(3)));
        let mut bytes = Zeroizing::new(vec![0i8; length]);
        if length != 0 {
            env.get_byte_array_region(data, 0, &mut bytes).ok()?
        }
        // SAFETY: JNI jbyte is i8. The entire buffer is initialized and
        // immutable for this borrow. u8 has the same size/alignment and no invalid bits.
        let view = unsafe { std::slice::from_raw_parts(bytes.as_ptr().cast::<u8>(), bytes.len()) };
        let cut = cuts(view, spill, preview, search);
        env.set_int_array_region(
            limits,
            0,
            &[if n <= inline { -1 } else { cut[0] }, cut[1], cut[2]],
        )
        .ok()
    })()
    .is_some()
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_verified_full_body_is_copyable() {
        assert_eq!(readable(0, 4, 1, 4), 1);
        assert_eq!(readable(0, 3, 1, 4), 2);
        assert_eq!(readable(0, 3, 4, 8), 3);
        assert_eq!(readable(0, 0, 0, 0), 0);
        assert_eq!(readable(1, 4, 1, 4), 0);
        assert_eq!(readable(0, 4, 1, -1), 2);
    }
    #[test]
    fn legacy_rows_recover_missing_counts_and_unknown_keys() {
        let payload=decode(r#"{"items":[{"name":"图.png","sizeBytes":"6","v":2},{"name":"目录","isDirectory":true},{"name":""},null]}"#.as_bytes()).unwrap();
        assert_eq!(
            [
                payload.total_bytes,
                payload.total_file_count,
                payload.total_directory_count
            ],
            [6, 1, 1]
        );
        assert_eq!(payload.items[0].name, "图.png");
        assert_eq!(payload.items[0].relative_path, None); // default is the name
        assert_eq!(payload.items[0].standalone_download_bucket, None);
        assert!(decode(b"broken").is_none());
    }
    #[test]
    fn page_packet_indexes_valid_items_and_summarizes_all_images() {
        let row = decode(r#"{"items":[{"name":"前.PNG","sizeBytes":"9"},null,{},{"name":"next","mimeType":"IMAGE/JPEG"}]}"#.as_bytes()).unwrap();
        let bytes = packet(&row).unwrap();
        let number = |i| i32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
        assert_eq!(number(8), 2);
        assert_eq!(number(16), 2);
        assert_eq!(number(20), 1);
        assert_eq!(number(24), 32);
        let next = number(28) as usize;
        assert_eq!(number(next + 9), 4);
        assert_eq!(&bytes[next + 13..next + 17], b"next");
        for json in [
            r#"{}"#,
            r#"{"items":[{"name":"image.png","isDirectory":true}]}"#,
            r#"{"totalDirectoryCount":1,"items":[{"name":"image.png"}]}"#,
        ] {
            let bytes = packet(&decode(json.as_bytes()).unwrap()).unwrap();
            assert_eq!(&bytes[20..24], [0; 4]);
        }
    }
    #[test]
    fn search_inputs_never_enter_sql_and_order_is_stable() {
        let p = page(2, 1, "' OR 1=1 --", r" 目录\%_ ", i32::MAX, -42);
        assert!(!p[0].contains("OR 1=1"));
        assert!(p[0].contains("created_at_ms DESC, id DESC"));
        assert_eq!(
            &p[1..],
            &[
                "1",
                "2",
                "3",
                "1",
                "' OR 1=1 --",
                r"%目录\\\%\_%",
                "2147483648",
                "0"
            ]
        );
        assert_eq!(&page(0, -1, "", " ", 0, 0)[1..], &["2", "0"]);
    }
    #[test]
    fn never_split_a_surrogate_or_a_utf8_sequence() {
        let bytes = "甲🦊乙".as_bytes();
        assert_eq!(cuts(bytes, 6, 2, 3), [1, 1, 3]);
        assert_eq!(cuts(&bytes[..6], 6, 4, 4), [1, 1, 1]);
        assert_eq!(cuts(bytes, 7, 3, 4), [3, 3, 4]);
    }
}

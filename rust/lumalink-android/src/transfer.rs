//! WindSend file transfer. Never resolve a remote path as a local path.
use jni::{
    JNIEnv,
    objects::{JByteArray, JLongArray, JObject},
    sys::{jboolean, jbyteArray, jfloat, jint, jlong, jlongArray},
};
use std::ptr;

pub(super) fn parts(size: i64, random: bool, concurrency: i32, minimum: i64) -> i32 {
    if !random || minimum <= 0 {
        return 1;
    }
    (size / minimum).min(i64::from(concurrency)).max(1) as i32
}

pub(super) fn boundary(size: i64, count: i64, index: i64) -> i64 {
    if index == count {
        size
    } else {
        index * (size / count)
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_chunks(
    env: JNIEnv,
    _: JObject,
    size: jlong,
    random: jboolean,
    concurrency: jint,
    minimum: jlong,
) -> jlongArray {
    let count = parts(size, random != 0, concurrency, minimum);
    let Ok(out) = env.new_long_array(count) else {
        return ptr::null_mut();
    };
    // Last range absorbs the remainder; never multiply the minimum by two
    // or truncate a large file size to a 32-bit word on armv7.
    for i in 0..count {
        let end = boundary(size, i64::from(count), i64::from(i + 1));
        if env.set_long_array_region(&out, i, &[end]).is_err() {
            return ptr::null_mut();
        }
    }
    out.into_raw()
}

fn speed(elapsed: i64, delta: i64) -> i64 {
    if elapsed < 20_000_000 || delta <= 0 {
        return 0;
    }
    (delta as f64 / (elapsed as f64 / 1e9)).round() as i64
}

// A JVM-owned ring stores (timestamp, bytes) pairs after the five-word
// header. Read just the current anchor and expired samples per chunk, never
// copy the entire speed window or keep a native pointer across cancellation.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_progress(
    env: JNIEnv,
    _: JObject,
    samples: JLongArray,
    now: jlong,
    bytes: jlong,
    force: jboolean,
    interval_ms: jlong,
    window_ms: jlong,
) -> jlong {
    let Some([mut first, mut len, mut last_emit, mut emitted, mut previous]) =
        super::protocol::snapshot(&env, &samples)
    else {
        return -1;
    };
    let Ok(words) = env.get_array_length(&samples) else {
        return -1;
    };
    let capacity = (i64::from(words) - 5) / 2;
    if !(0..capacity).contains(&first) || !(0..=capacity).contains(&len) {
        return -1;
    }
    let offset = |i: i64| (5 + (i % capacity) * 2) as i32;
    if len == 0 || bytes != previous || force != 0 {
        if len == capacity {
            return -2;
        } // request growth before mutating the ring
        if env
            .set_long_array_region(&samples, offset(first + len), &[now, bytes])
            .is_err()
        {
            return -1;
        }
        len += 1;
        previous = bytes;
    }
    let mut anchor = [0, 0];
    loop {
        if env
            .get_long_array_region(&samples, offset(first), &mut anchor)
            .is_err()
        {
            return -1;
        }
        if len <= 2 || now.wrapping_sub(anchor[0]) <= window_ms.saturating_mul(1_000_000) {
            break;
        }
        first = (first + 1) % capacity;
        len -= 1;
    }
    let result = if force == 0
        && emitted != 0
        && now.wrapping_sub(last_emit).max(0) / 1_000_000 < interval_ms
    {
        -1
    } else {
        emitted = 1;
        last_emit = now;
        speed(now.wrapping_sub(anchor[0]), bytes.saturating_sub(anchor[1]))
    };
    if env
        .set_long_array_region(samples, 0, &[first, len, last_emit, emitted, previous])
        .is_err()
    {
        return -1;
    }
    result
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_fraction(
    _: JNIEnv,
    _: JObject,
    bytes: jlong,
    total: jlong,
    done: jint,
    count: jint,
) -> jfloat {
    if total > 0 {
        (bytes as f64 / total as f64) as f32
    } else if count > 0 {
        done as f32 / count as f32
    } else {
        1.0
    }
    .clamp(0.0, 1.0)
}

pub(super) fn space(c: char) -> bool {
    // Kotlin Char.isWhitespace = Character.isWhitespace || isSpaceChar.
    (c.is_whitespace() && c != '\u{85}') || matches!(c, '\u{1c}'..='\u{1f}')
}

fn segment(raw: &str) -> String {
    let clean = raw
        .trim_matches(space)
        .replace(|c: char| c < ' ' || "\\/:*?\"<>|".contains(c), "_");
    let candidate = clean.trim_end_matches(['.', ' ']).trim_matches(space);
    if matches!(candidate, "." | "..") {
        String::new()
    } else {
        candidate.to_owned()
    }
}

pub(super) fn path(mode: i32, raw: &str) -> String {
    match mode {
        1 => segment(raw),
        2 => raw
            .split(['/', '\\'])
            .map(segment)
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("/"),
        3 => segment(
            raw.rsplit(['/', '\\'])
                .find(|s| !s.is_empty())
                .unwrap_or(""),
        ),
        _ => String::new(),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_path(
    env: JNIEnv,
    _: JObject,
    mode: jint,
    raw: JByteArray,
) -> jbyteArray {
    let Ok(bytes) = env.convert_byte_array(raw) else {
        return ptr::null_mut();
    };
    let Ok(text) = str::from_utf8(&bytes) else {
        return ptr::null_mut();
    };
    env.byte_array_from_slice(path(mode, text).as_bytes())
        .map_or(ptr::null_mut(), JByteArray::into_raw)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_media(
    env: JNIEnv,
    _: JObject,
    raw: JByteArray,
) -> jint {
    let Ok(bytes) = env.convert_byte_array(raw) else {
        return 0;
    };
    let Ok(name) = str::from_utf8(&bytes) else {
        return 0;
    };
    media(name)
}

pub(super) fn media(name: &str) -> i32 {
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return 0;
    };
    if stem.is_empty() {
        return 0;
    }
    match ext.to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "svg" | "ico" | "tif" | "tiff"
        | "heic" | "heif" | "avif" => 1,
        "mp4" | "mov" | "m4v" | "avi" | "mpeg" | "mpg" | "webm" | "ogg" | "wmv" | "flv" | "mkv"
        | "ts" => 2,
        _ => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_preferRelay(
    _: JNIEnv,
    _: JObject,
    generation: jlong,
    network: jlong,
    relay_ok: jboolean,
    direct_failed: jboolean,
    checked: jlong,
    now: jlong,
    ttl: jlong,
) -> jboolean {
    (generation == network
        && relay_ok != 0
        && direct_failed != 0
        && now
            .checked_sub(checked)
            .is_some_and(|age| (0..=ttl).contains(&age)))
    .into()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_route(
    _: JNIEnv,
    _: JObject,
    can_relay: jboolean,
    only: jboolean,
    lan: jboolean,
    private: jboolean,
    force_direct: jboolean,
    recent_failure: jboolean,
) -> jint {
    if can_relay == 0 {
        0
    } else if only != 0 {
        1
    } else if lan == 0 && private != 0 {
        2
    } else if force_direct == 0 && recent_failure != 0 {
        3
    } else {
        4
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn remote_paths_are_relative_and_extensions_preserved() {
        assert_eq!(path(2, r"..\手机\.\./../📂/a:b.txt."), "手机/📂/a_b.txt");
        assert_eq!(path(3, "C:\\temp\\.gitignore/"), ".gitignore");
        assert_eq!(path(1, " ... "), "");
        assert_eq!(path(1, "a/b\\c\u{0}"), "a_b_c_");
    }
    #[test]
    fn sequential_files_never_split_and_speed_is_stable() {
        assert_eq!(parts(i64::MAX, false, 10, 1), 1);
        assert_eq!(parts(i64::MAX, true, 10, 1), 10);
        assert_eq!(parts(19, true, 10, 10), 1);
        assert_eq!(parts(20, true, 10, 10), 2);
        assert_eq!(speed(19_999_999, 1000), 0);
        assert_eq!(speed(20_000_000, 1000), 50_000);
    }
}

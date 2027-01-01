//! Stateless request planning and ordered writes. TLS streams and payloads
//! remain JVM-owned. JNI borrows the original byte arrays without copying them.
use crate::{protocol::snapshot, transfer::space};
use jni::{
    JNIEnv,
    objects::{JByteArray, JLongArray, JObject, JString, JValue},
    sys::{jboolean, jbyteArray, jint, jlong},
};
use serde::Serialize;
use std::ptr;
use zeroize::Zeroizing;

// Stable operation identifiers in client/Rpc.kt. Splitting upload and sync
// variants here keeps their distinct dataLen, uploadType and delivery rules.
const PING: i32 = 1;
const COPY: i32 = 2;
const PASTE: i32 = 3;
const SYNC_TEXT: i32 = 4;
const SYNC_IMAGE: i32 = 5;
const UPLOAD_INFO: i32 = 6;
const UPLOAD: i32 = 7;
const DOWNLOAD: i32 = 8;
const RELAY: i32 = 9;
const SUBSCRIBE: i32 = 10;
const END: i32 = 11;
const PAIR: i32 = 12;
const CONTROL: i64 = 64 * 1024;
const DATA: i64 = 64 * 1024 * 1024;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Request<'a> {
    action: &'static str,
    device_name: &'a str,
    time_ip: &'a str,
    aad: &'a str,
    #[serde(rename = "fileID")]
    file_id: i64,
    file_size: i64,
    path: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    upload_type: Option<&'static str>,
    start: i64,
    end: i64,
    data_len: i64,
    #[serde(rename = "opID")]
    op_id: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    sync_data_type: Option<&'static str>,
}

struct Plan<'a> {
    head: Request<'a>,
    limit: i64,
    uncertain: i64,
    range_len: i64,
}

fn plan<'a>(
    kind: i32,
    [device_name, time_ip, aad, path]: [&'a str; 4],
    [length, op, file, size, start, end]: [i64; 6],
) -> Result<Plan<'a>, i64> {
    let mut head = Request {
        action: "",
        device_name,
        time_ip,
        aad,
        file_id: 0,
        file_size: 0,
        path: "",
        upload_type: None,
        start: 0,
        end: 0,
        data_len: length,
        op_id: 0,
        sync_data_type: None,
    };
    let mut uncertain = 0;
    let mut limit = CONTROL;
    let mut range_len = 0;
    if length < 0
        || (length != 0 && !matches!(kind, PASTE | SYNC_TEXT | SYNC_IMAGE | UPLOAD_INFO | RELAY))
    {
        return Err(-6);
    }
    if matches!(kind, UPLOAD | UPLOAD_INFO) {
        if !(1..=u32::MAX as i64).contains(&op) {
            return Err(-1);
        }
        head.op_id = op;
    }
    if matches!(kind, UPLOAD | DOWNLOAD) {
        if kind == UPLOAD && !(1..=u32::MAX as i64).contains(&file) {
            return Err(-2);
        }
        if path.chars().all(space) {
            return Err(-3);
        }
        if kind == UPLOAD && size < 0 {
            return Err(-4);
        }
        if start < 0 || end < start || (kind == UPLOAD && end > size) {
            return Err(-5);
        }
        head.path = path;
        head.start = start;
        head.end = end;
        range_len = end - start;
    }
    head.action = match kind {
        PING => "ping",
        COPY => {
            limit = DATA;
            "copy"
        }
        PASTE => {
            uncertain = 1;
            "pasteText"
        }
        SYNC_TEXT | SYNC_IMAGE => {
            limit = DATA;
            // An empty swap just requests a snapshot, even on write failure.
            if length > 0 {
                uncertain = 2
            }
            head.sync_data_type = Some(if kind == SYNC_IMAGE {
                "clip-image"
            } else {
                "text"
            });
            "syncText"
        }
        UPLOAD_INFO => {
            head.upload_type = Some("uploadInfo");
            "pasteFile"
        }
        UPLOAD => {
            head.upload_type = Some("file");
            head.file_id = file;
            head.file_size = size;
            head.data_len = range_len;
            "pasteFile"
        }
        DOWNLOAD => "download",
        RELAY => "setRelayServer",
        SUBSCRIBE => "subscribeClipboard",
        END => {
            limit = 0;
            "endConnection"
        }
        PAIR => {
            head.time_ip = "no need";
            head.aad = "";
            "match"
        }
        _ => return Err(-6),
    };
    Ok(Plan {
        head,
        limit,
        uncertain,
        range_len,
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_request(
    env: JNIEnv,
    _: JObject,
    kind: jint,
    device: JByteArray,
    time_ip: JByteArray,
    aad: JByteArray,
    path: JByteArray,
    meta: JLongArray,
) -> jbyteArray {
    (|| {
        let read = |s| {
            String::from_utf8(env.convert_byte_array(s).ok()?)
                .ok()
                .map(Zeroizing::new)
        };
        let (name, time, aad, path) = (read(device)?, read(time_ip)?, read(aad)?, read(path)?);
        let result = plan(kind, [&name, &time, &aad, &path], snapshot(&env, &meta)?);
        let plan = match result {
            Ok(plan) => plan,
            Err(code) => {
                env.set_long_array_region(&meta, 0, &[code]).ok()?;
                return None;
            }
        };
        let bytes = Zeroizing::new(serde_json::to_vec(&plan.head).ok()?);
        env.set_long_array_region(&meta, 0, &[plan.limit, plan.uncertain, plan.range_len])
            .ok()?;
        Some(env.byte_array_from_slice(&bytes).ok()?.into_raw())
    })()
    .unwrap_or(ptr::null_mut())
}

// Only complete frames come here. A rejection after a write has a definite
// outcome, unlike an interrupted read of the response.
fn reply(kind: i32, code: i32, data: &str, len: i64) -> i32 {
    if code != 200 {
        return match (kind, code) {
            (PAIR, 401) => -3,
            (PAIR, _) => -4,
            (_, 401) => -1,
            _ => -2,
        };
    }
    match kind {
        COPY | SYNC_TEXT | SYNC_IMAGE => match data {
            "clip-image" => 2,
            "files" if kind == COPY => 3,
            "binary" if kind == COPY => -5,
            "files" | "binary" => -6,
            _ => 1, // unknown future types retain the text fallback
        },
        SUBSCRIBE if len != 0 => -7,
        _ => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_reply(
    mut env: JNIEnv,
    _: JObject,
    kind: jint,
    code: jint,
    data: JString,
    len: jlong,
) -> jint {
    let Ok(data) = env.get_string(&data) else {
        return -8;
    };
    reply(kind, code, &String::from(data), len)
}

// A failed write or flush is still an uncertain delivery. Stop at the first
// exception and propagate the pending JVM exception without any further I/O.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_sendRpc(
    mut env: JNIEnv,
    _: JObject,
    output: JObject,
    header: JByteArray,
    body: JByteArray,
) -> jboolean {
    (|| {
        let count = env.get_array_length(&body).ok()?;
        let mut write = |bytes: &JByteArray| {
            env.call_method(&output, "write", "([B)V", &[JValue::Object(bytes)])
                .ok()
        };
        write(&header)?;
        if count != 0 {
            write(&body)?;
        }
        env.call_method(output, "flush", "()V", &[]).ok()
    })()
    .is_some()
    .into()
}

// A fixed route never consults network state. -1 asks for a snapshot only
// when auto-routing has two viable candidates. Expansion bypasses fallback.
fn initial_route(preference: i32, can_relay: bool, relay_only: bool) -> i32 {
    match preference {
        -1 => 5,
        1 => 0,
        2 => 1,
        0 if !can_relay => 0,
        0 if relay_only => 1,
        0 => -1,
        _ => -2,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_initialRoute(
    _: JNIEnv,
    _: JObject,
    preference: jint,
    can_relay: jboolean,
    only: jboolean,
) -> jint {
    initial_route(preference, can_relay != 0, only != 0)
}

// 1 direct / 2 relay / 3 relay + schedule LAN rediscovery / 4 expand relay.
// Negative values select the error to surface if no more attempts remain.
fn next_route(
    route: i32,
    direct_failed: bool,
    relay_failed: bool,
    relay_auth: bool,
    recoverable: bool,
) -> i32 {
    match route {
        0 if direct_failed => -1,
        0 => 1,
        1 | 2 if relay_failed => -2,
        1 | 2 => 2,
        3 if !relay_failed => 2,
        3 if relay_auth => -2,
        3 if direct_failed => -1,
        3 => 1,
        5 => 4,
        4 if !direct_failed => 1,
        4 if relay_failed => {
            if recoverable && !relay_auth {
                -1
            } else {
                -2
            }
        }
        4 if recoverable => 3,
        4 => 2,
        _ => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_nextRoute(
    _: JNIEnv,
    _: JObject,
    route: jint,
    direct: jboolean,
    relay: jboolean,
    auth: jboolean,
    lan: jboolean,
    auto: jboolean,
    trigger: jboolean,
) -> jint {
    next_route(
        route,
        direct != 0,
        relay != 0,
        auth != 0,
        lan != 0 && auto != 0 && trigger != 0,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn forced_routes_never_fall_back_or_consult_network() {
        for can_relay in [false, true] {
            for only in [false, true] {
                for (preference, dial, failure) in [(1, 1, -1), (2, 2, -2)] {
                    let route = initial_route(preference, can_relay, only);
                    assert_eq!(next_route(route, false, false, false, true), dial);
                    assert_eq!(
                        next_route(route, dial == 1, dial == 2, false, true),
                        failure
                    );
                }
                assert_eq!(
                    next_route(
                        initial_route(-1, can_relay, only),
                        false,
                        false,
                        false,
                        false
                    ),
                    4
                );
            }
        }
        assert_eq!(initial_route(0, true, false), -1);
        assert_eq!(initial_route(0, true, true), 1);
        assert_eq!(initial_route(0, false, true), 0);
    }
    const TEXT: [&str; 4] = ["设备", "stamp", "aad", r"C:\项目\空.png"];
    #[test]
    fn metadata_distinguishes_stream_lengths_and_preserves_windows_path() {
        let args = [0, u32::MAX as i64, 1, i64::MAX, 1, i64::MAX];
        let get = plan(DOWNLOAD, TEXT, args).unwrap();
        assert_eq!(get.head.data_len, 0);
        assert_eq!(get.range_len, i64::MAX - 1);
        assert_eq!(get.head.path, TEXT[3]);
        let put = plan(UPLOAD, TEXT, args).unwrap();
        assert_eq!(put.head.data_len, get.range_len);
        assert_eq!(put.head.op_id, args[1]);
        assert_eq!(put.head.upload_type, Some("file"));
        assert_eq!(
            plan(UPLOAD, TEXT, [0, 1, 1, 0, 0, 0])
                .unwrap()
                .head
                .data_len,
            0
        );
    }
    #[test]
    fn bad_ids_paths_and_ranges_rejected_before_io() {
        for id in [i64::MIN, -1, 0, 1 << 32] {
            assert_eq!(plan(UPLOAD_INFO, TEXT, [0, id, 0, 0, 0, 0]).err(), Some(-1));
            assert_eq!(plan(UPLOAD, TEXT, [0, 1, id, 0, 0, 0]).err(), Some(-2));
        }
        for (size, start, end) in [
            (0, 0, 1),
            (1, -1, 0),
            (1, 1, 0),
            (1, 0, i64::MAX),
            (-1, 0, 0),
        ] {
            assert!(plan(UPLOAD, TEXT, [0, 1, 1, size, start, end]).is_err());
        }
        assert_eq!(
            plan(DOWNLOAD, ["", "", "", "\u{1c}\u{3000}"], [0; 6]).err(),
            Some(-3)
        );
        assert!(plan(DOWNLOAD, TEXT, [0, 0, 0, 0, i64::MIN, i64::MAX]).is_err());
    }
    #[test]
    fn delivery_and_response_policy() {
        for (kind, empty, nonempty) in [
            (PASTE, 1, 1),
            (SYNC_TEXT, 0, 2),
            (SYNC_IMAGE, 0, 2),
            (RELAY, 0, 0),
        ] {
            assert_eq!(plan(kind, TEXT, [0; 6]).unwrap().uncertain, empty);
            assert_eq!(
                plan(kind, TEXT, [1, 0, 0, 0, 0, 0]).unwrap().uncertain,
                nonempty
            );
        }
        for kind in [COPY, SYNC_TEXT, SYNC_IMAGE] {
            assert_eq!(reply(kind, 200, "future", 0), 1);
            assert_eq!(reply(kind, 200, "clip-image", 0), 2);
            assert_eq!(
                reply(kind, 200, "files", 0),
                if kind == COPY { 3 } else { -6 }
            );
            assert!(reply(kind, 200, "binary", 0) < 0);
            assert_eq!(reply(kind, 401, "binary", 1), -1);
        }
        assert_eq!(reply(PAIR, 401, "text", 0), -3);
        assert_eq!(reply(SUBSCRIBE, 200, "text", 1), -7);
        assert_eq!(reply(SUBSCRIBE, 400, "text", 1), -2);
    }
    #[test]
    fn auth_rejection_and_rediscovery_priority() {
        for route in 0..=4 {
            for recoverable in [true, false] {
                let first = next_route(route, false, false, false, recoverable);
                let second = next_route(route, first == 1, first == 2, first == 2, recoverable);
                assert_eq!(first, if matches!(route, 0 | 4) { 1 } else { 2 });
                if first == 2 {
                    assert_eq!(second, -2)
                }
                if route == 4 {
                    assert_eq!(second, if recoverable { 3 } else { 2 })
                }
            }
        }
        assert_eq!(next_route(3, false, true, false, false), 1);
        assert_eq!(next_route(3, true, true, false, false), -1);
        assert_eq!(next_route(4, true, true, true, true), -2);
        assert_eq!(next_route(4, true, true, false, true), -1);
        assert_eq!(next_route(4, true, true, false, false), -2);
    }
}

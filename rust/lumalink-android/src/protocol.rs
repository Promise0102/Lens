//! WindSend subscribeClipboard v1. The JVM owns payloads and cancellable I/O.
//! The metadata arrays belong to one queue or attach and carry no JNI references.
//! Their owners serialize dispatch under a JVM monitor. No global session handles.

use jni::{
    JNIEnv,
    objects::{JLongArray, JObject, JString},
    sys::{jboolean, jdouble, jint, jlong},
};

pub(crate) fn snapshot<const N: usize>(
    env: &JNIEnv<'_>,
    state: &JLongArray<'_>,
) -> Option<[i64; N]> {
    let mut data = [0; N];
    env.get_long_array_region(state, 0, &mut data).ok()?;
    Some(data)
}

const NO_PROBE: i64 = i64::MIN;
const WAIT: i64 = 0;
const SEND_ACK: i64 = 1;
const SEND_PONG: i64 = 2;
const SEND_EVENT: i64 = 3;
const SEND_PING: i64 = 4;

// Attach-local events. For POLL, reserve an ACK before unlocking. If the wire
// write fails the entire attach is discarded and resume advertises the durable
// inbound watermark, never this transient reservation.
fn dispatch(state: &mut [i64; 8], event: i32, now: i64, a: i64, b: i64, c: i64) -> i64 {
    let [
        peer,
        activity,
        pong,
        probe,
        owe_pong,
        ping_due,
        ack_sent,
        sent,
    ] = state;
    match event {
        0 => {
            // INIT, a = last received, b = acknowledged by remote
            *state = [now, now, now, NO_PROBE, 0, 0, a, b];
        }
        1 => {
            // POLL, a = last received, b = next pending event or zero
            if a > *ack_sent {
                *ack_sent = a;
                return SEND_ACK;
            }
            if std::mem::take(owe_pong) != 0 {
                return SEND_PONG;
            }
            if b > *sent {
                *sent = b;
                return SEND_EVENT;
            }
            if std::mem::take(ping_due) != 0 {
                return SEND_PING;
            }
        }
        2 => {
            // TICK, a = silence threshold, b = probe timeout, c = idle threshold
            if now.wrapping_sub(*peer) >= a {
                return -1;
            }
            if *probe != NO_PROBE {
                if now.wrapping_sub(*probe) >= b {
                    return -2;
                }
            } else if *ping_due == 0
                && now.wrapping_sub(*activity) >= c
                && now.wrapping_sub(*pong) >= c
            {
                *ping_due = 1;
                return 1;
            }
        }
        3 => *peer = now,     // any inbound chunk
        4 => *activity = now, // non-heartbeat frame
        5 => *owe_pong = 1,
        6 => {
            if std::mem::replace(probe, NO_PROBE) != NO_PROBE {
                *pong = now;
            }
        }
        7 => *probe = now,
        8 => {
            // EVENT, a = event ID, b = last received, c = payload status
            *activity = now;
            if c != 0 {
                return c;
            }
            if a <= b {
                *ack_sent = (*ack_sent).min(b.saturating_sub(1));
                return 1; // replay the cumulative ACK, never apply twice
            }
            if b.checked_add(1) != Some(a) {
                return -3;
            }
        }
        _ => return i64::MIN,
    }
    WAIT
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_attach(
    env: JNIEnv,
    _: JObject,
    state: JLongArray,
    event: jint,
    now: jlong,
    a: jlong,
    b: jlong,
    c: jlong,
) -> jlong {
    let Some(mut data) = snapshot(&env, &state) else {
        return i64::MIN;
    };
    let action = dispatch(&mut data, event, now, a, b, c);
    if env.set_long_array_region(state, 0, &data).is_err() {
        return i64::MIN;
    }
    action
}

// Queue accounting is prospective. Publish the returned snapshot only after
// the JVM payload is enqueued. This also keeps admission atomic on allocation
// failure. Rejections preserve both watermarks and the byte budget.
fn enqueue(queue: &mut [i64; 4], length: i64, image: bool, body: i64, limits: [i64; 3]) -> i64 {
    let [assigned, acked, total, images] = *queue;
    if length < 0 || length > body {
        return -2;
    }
    if assigned - acked >= limits[0] || assigned == i64::MAX {
        return -3;
    }
    if total + length > limits[1] {
        return -4;
    }
    let images = images + if image { length } else { 0 };
    if images > limits[2] {
        return -5;
    }
    *queue = [assigned + 1, acked, total + length, images];
    assigned + 1
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_enqueue(
    env: JNIEnv,
    _: JObject,
    queue: JLongArray,
    length: jint,
    image: jboolean,
    body: jint,
    events: jint,
    bytes: jint,
    images: jint,
) -> jlong {
    let Some(mut data) = snapshot(&env, &queue) else {
        return -3;
    };
    let result = enqueue(
        &mut data,
        length.into(),
        image != 0,
        body.into(),
        [events.into(), bytes.into(), images.into()],
    );
    if result > 0 && env.set_long_array_region(queue, 0, &data).is_err() {
        return -3;
    }
    result
}

fn prune(queue: &mut [i64; 4], ack: i64, sizes: &[i64]) -> i32 {
    let [assigned, acked, total, images] = queue;
    if ack > *assigned {
        return -1;
    }
    if ack <= *acked {
        return 0;
    }
    if ack - *acked > sizes.len() as i64 {
        return -1;
    }
    let count = (ack - *acked) as usize;
    for &size in &sizes[..count] {
        *total -= size.abs();
        if size < 0 {
            *images += size;
        }
    }
    *acked = ack;
    count as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_prune(
    env: JNIEnv,
    _: JObject,
    queue: JLongArray,
    ack: jlong,
    sizes: JLongArray,
) -> jint {
    let Some(mut data) = snapshot(&env, &queue) else {
        return -1;
    };
    let Ok(len) = env.get_array_length(&sizes) else {
        return -1;
    };
    let mut bytes = vec![0; len as usize];
    if env.get_long_array_region(sizes, 0, &mut bytes).is_err() {
        return -1;
    }
    let result = prune(&mut data, ack, &bytes);
    if result > 0 && env.set_long_array_region(queue, 0, &data).is_err() {
        return -1;
    }
    result
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_handshake(
    _: JNIEnv,
    _: JObject,
    version: jint,
    expected: jint,
    same_session: jboolean,
    text: jboolean,
    resume: jboolean,
    replay: jboolean,
) -> jint {
    if version != expected {
        1
    } else if same_session == 0 {
        2
    } else if text == 0 {
        3
    } else if resume == 0 && replay == 0 {
        4
    } else {
        0
    }
}

// A normal disconnect can resume. Expired/rejected resumes must create a
// fresh session. Protocol failures stop both automatic paths.
fn close_policy(code: &str) -> i32 {
    const STOP: i32 = 1;
    const FRESH: i32 = 2;
    const FRAMING: i32 = 4;
    match code {
        "normal" | "sessionReplaced" | "serverShutdown" => 0,
        "sessionExpired" | "resumeRejected" => STOP | FRESH,
        "protocolError" | "unsupportedVersion" | "unsupportedCapabilities" => STOP | FRAMING,
        _ => STOP,
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_closePolicy(
    mut env: JNIEnv,
    _: JObject,
    code: JString,
) -> jint {
    env.get_string(&code)
        .map_or(1, |s| close_policy(&String::from(s)))
}

fn fatal(kind: &str, rejected: bool, unconfirmed: bool) -> bool {
    !unconfirmed
        && (rejected
            || matches!(
                kind,
                "AUTH_UNAUTHORIZED"
                    | "TLS_HANDSHAKE"
                    | "RELAY_AUTH_FAILED"
                    | "PAIRING_REJECTED"
                    | "CRYPTO_FAILURE"
            ))
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_fatalConnect(
    mut env: JNIEnv,
    _: JObject,
    kind: JString,
    rejected: jboolean,
    unconfirmed: jboolean,
) -> jboolean {
    env.get_string(&kind)
        .map_or(true, |s| {
            fatal(&String::from(s), rejected != 0, unconfirmed != 0)
        })
        .into()
}

// ClipboardSyncStatus ordinals in the low bits. The resume bit requests a
// Resume frame on connection or acknowledgement pruning on activation. No
// session token, credentials or clipboard content cross this boundary.
const RESUME: i32 = 8;
fn session_step(status: i32, event: i32, resume: bool) -> i32 {
    let replay = if resume { RESUME } else { 0 };
    match (status, event) {
        (0 | 3, 0) => 0,      // dial from initial state or backoff
        (0, 1) => 1 | replay, // connected
        (1, 2) => 2 | replay, // accepted
        (0..=2, 3) => 3,      // retryable outcome
        (0..=2, 4) => 5,      // fatal outcome
        (0..=3, 5) => 4,      // local close preempts any in-flight attach
        (4, 6) => 5,          // local flush and join completed
        _ => -1,              // stale event; never resurrect a closed session
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_sessionStep(
    _: JNIEnv,
    _: JObject,
    status: jint,
    event: jint,
    resume: jboolean,
) -> jint {
    session_step(status, event, resume != 0)
}

fn retry(previous: i32, was_active: bool, woken: bool, steps: i32) -> (i32, Option<i32>) {
    let failed = if was_active || woken { 0 } else { previous };
    let index = (steps > 0).then(|| failed.clamp(0, steps - 1));
    (failed.wrapping_add(1), index)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_retrySchedule(
    env: JNIEnv,
    _: JObject,
    state: JLongArray,
    was_active: jboolean,
    woken: jboolean,
    steps: JLongArray,
) -> jboolean {
    (|| {
        let [previous, _] = snapshot(&env, &state)?;
        let (attempt, index) = retry(
            previous as i32,
            was_active != 0,
            woken != 0,
            env.get_array_length(&steps).ok()?,
        );
        let mut base = [0];
        if let Some(i) = index {
            env.get_long_array_region(&steps, i, &mut base).ok()?;
        }
        env.set_long_array_region(state, 0, &[i64::from(attempt), base[0]])
            .ok()
    })()
    .is_some()
    .into()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_backoff(
    _: JNIEnv,
    _: JObject,
    base: jlong,
    jitter: jdouble,
    sample: jdouble,
) -> jlong {
    if base <= 0 || jitter <= 0.0 {
        return base;
    }
    ((base as f64 * (1.0 + (sample * 2.0 - 1.0) * jitter)).round() as i64).max(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn session_negotiates_replays_and_ignores_late_events_after_local_close() {
        for resume in [false, true] {
            let flag = if resume { RESUME } else { 0 };
            assert_eq!(session_step(0, 0, resume), 0);
            assert_eq!(session_step(0, 1, resume), 1 | flag);
            assert_eq!(session_step(1, 2, resume), 2 | flag);
            assert_eq!(session_step(3, 0, resume), 0);
            for state in 0..=2 {
                assert_eq!(session_step(state, 3, resume), 3);
                assert_eq!(session_step(state, 4, resume), 5);
            }
            for state in 0..=3 {
                assert_eq!(session_step(state, 5, resume), 4);
            }
            for event in 0..=6 {
                assert_eq!(
                    session_step(4, event, resume),
                    if event == 6 { 5 } else { -1 }
                );
                assert_eq!(session_step(5, event, resume), -1);
            }
        }
    }

    #[test]
    fn retry_resets_after_activity_or_early_wake_and_caps_the_schedule() {
        assert_eq!(retry(5, false, false, 2), (6, Some(1)));
        assert_eq!(retry(5, true, false, 2), (1, Some(0)));
        assert_eq!(retry(5, false, true, 2), (1, Some(0)));
        assert_eq!(retry(5, false, false, 0), (6, None));
    }
    #[test]
    fn only_expired_or_rejected_resume_allows_a_fresh_session() {
        for code in ["sessionExpired", "resumeRejected"] {
            assert_eq!(close_policy(code), 3);
        }
        for code in [
            "protocolError",
            "unsupportedVersion",
            "unsupportedCapabilities",
        ] {
            assert_eq!(close_policy(code), 5);
        }
        assert_eq!(close_policy("userStopped"), 1);
        assert_eq!(close_policy("future"), 1);
        assert_eq!(close_policy("serverShutdown"), 0);
        assert!(fatal("UNKNOWN", true, false));
        assert!(fatal("TLS_HANDSHAKE", false, false));
        assert!(!fatal("AUTH_UNAUTHORIZED", false, true));
        assert!(!fatal("TIMEOUT", false, false));
    }
    #[test]
    fn attach_orders_ack_pong_event_ping_and_replays_only_ack() {
        let mut state = [0; 8];
        let mut run = |event, now, a, b, c| dispatch(&mut state, event, now, a, b, c);
        run(0, 1, 5, 3, 0);
        assert_eq!(run(2, 11, 100, 20, 10), 1);
        run(5, 11, 0, 0, 0);
        for expected in [SEND_ACK, SEND_PONG, SEND_EVENT, SEND_PING, WAIT] {
            assert_eq!(run(1, 11, 6, 4, 0), expected);
        }
        run(7, 12, 0, 0, 0);
        assert_eq!(run(2, 32, 100, 20, 10), -2);
        run(6, 32, 0, 0, 0);
        assert_eq!(run(2, 33, 100, 20, 10), 0);
        assert_eq!(run(8, 40, 6, 6, 0), 1);
        assert_eq!(run(1, 41, 6, 4, 0), SEND_ACK);
        assert_eq!(run(8, 42, 8, 6, 0), -3);
        assert_eq!(run(8, 43, 7, 6, 0), 0);
        assert_eq!(run(2, 101, 100, 20, 10), -1);
    }
    #[test]
    fn queue_limits_and_out_of_range_ack_are_transactional() {
        let mut queue = [0; 4];
        let limits = [3, 10, 5];
        assert_eq!(enqueue(&mut queue, 5, true, 8, limits), 1);
        assert_eq!(enqueue(&mut queue, 1, true, 8, limits), -5);
        assert_eq!(enqueue(&mut queue, 6, false, 8, limits), -4);
        assert_eq!(enqueue(&mut queue, 5, false, 8, limits), 2);
        assert_eq!(prune(&mut queue, 3, &[-5, 5]), -1);
        assert_eq!(queue, [2, 0, 10, 5]);
        assert_eq!(prune(&mut queue, 1, &[-5, 5]), 1);
        assert_eq!(prune(&mut queue, 1, &[5]), 0);
        assert_eq!(queue, [2, 1, 5, 0]);
    }
}

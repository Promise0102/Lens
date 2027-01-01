//! Android session ownership, clipboard publication, history and completion
//! routing. JVM callbacks perform system work only after these decisions.
use jni::{
    JNIEnv,
    objects::{JByteArray, JIntArray, JLongArray, JObject},
    sys::{jboolean, jbyteArray, jint, jlong},
};
use std::ptr;
use zeroize::Zeroizing;

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_inbox(
    _: JNIEnv,
    _: JObject,
    service: jboolean,
    target: jboolean,
    same: jboolean,
    active: jboolean,
    force: jboolean,
) -> jint {
    if service != 0 {
        1
    }
    // retire foreground receiver, service owns the status
    else if target == 0 {
        2
    }
    // retire and clear the status
    else if force == 0 && same != 0 && active != 0 {
        0
    } else {
        3
    }
}

// A covered destination retires its access, but never revokes an explicit
// service owner merely because a transient Android window obscured it.
fn present(background: bool, destination: bool, same: bool, current: bool) -> i32 {
    if background && (!destination || same) {
        return if current { 0 } else { 1 };
    }
    if !destination {
        return 2;
    }
    match (same, current) {
        (true, true) => 3,
        (true, false) => 4,
        (false, true) => 5,
        (false, false) => 6,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_present(
    _: JNIEnv,
    _: JObject,
    background: jboolean,
    destination: jboolean,
    same: jboolean,
    current: jboolean,
) -> jint {
    present(background != 0, destination != 0, same != 0, current != 0)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_session(
    _: JNIEnv,
    _: JObject,
    exists: jboolean,
    closed: jboolean,
    recoverable: jboolean,
    manual: jboolean,
) -> jint {
    if exists == 0 {
        1
    } else if closed != 0 && (recoverable != 0 || manual != 0) {
        2
    } else if manual != 0 {
        3
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_access(
    _: JNIEnv,
    _: JObject,
    same: jboolean,
    disposed: jboolean,
    paused: jboolean,
    background: jboolean,
    unlocked: jboolean,
    visit: jboolean,
) -> jboolean {
    (same != 0 && disposed == 0 && paused == 0 && visit != 0 && (background == 0 || unlocked != 0))
        .into()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_receipt(
    _: JNIEnv,
    _: JObject,
    catchup: jboolean,
    same: jboolean,
    event: jlong,
    ack: jlong,
    running: jboolean,
) -> jint {
    receipt(catchup != 0, same != 0, event, ack, running != 0)
}

pub(crate) fn receipt(catchup: bool, same: bool, event: i64, ack: i64, running: bool) -> i32 {
    if !catchup || !same {
        0
    } else if event <= ack {
        1
    } else if running {
        2
    } else {
        3
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_record(
    _: JNIEnv,
    _: JObject,
    background: jboolean,
    visible: jboolean,
    failed: jboolean,
    skipped: jboolean,
    image: jboolean,
) -> jint {
    // The controller checks again at each side effect. Do not persist any
    // background events, including those received while the page is visible.
    let timeline = background == 0 || visible != 0;
    let history = background == 0 && failed == 0 && (skipped == 0 || image == 0);
    i32::from(timeline) | (i32::from(history) << 1)
}

// The newest item is always kept, even if its image alone exceeds budget.
// Flag -1 drops a row entirely, 0 retains it, 1 keeps metadata only.
fn trim(items: &mut [i32], keep: i32, budget: i32) {
    let first = items.len().saturating_sub(keep.max(1) as usize);
    let mut bytes: i64 = items[first..].iter().map(|&v| i64::from(v.max(0))).sum();
    let newest = items.len().saturating_sub(1);
    for (i, v) in items.iter_mut().enumerate() {
        *v = if i < first {
            -1
        } else if i < newest && *v >= 0 && bytes > i64::from(budget) {
            bytes -= i64::from(*v);
            1
        } else {
            0
        };
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_timeline(
    env: JNIEnv,
    _: JObject,
    sizes: JIntArray,
    keep: jint,
    budget: jint,
) {
    let Ok(count) = env.get_array_length(&sizes) else {
        return;
    };
    let mut items = vec![0; count as usize];
    if env.get_int_array_region(&sizes, 0, &mut items).is_err() {
        return;
    }
    trim(&mut items, keep, budget);
    let _ = env.set_int_array_region(sizes, 0, &items);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_pull(
    env: JNIEnv,
    _: JObject,
    policy: JByteArray,
    missing: jboolean,
    valid: jboolean,
) -> jint {
    let Ok(bytes) = env.convert_byte_array(policy) else {
        return 0;
    };
    match bytes.as_slice() {
        b"FIRST_DEVICE" if missing != 0 => 1,
        b"SPECIFIC_DEVICE" if valid != 0 && missing == 0 => 2,
        _ => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_publication(
    _: JNIEnv,
    _: JObject,
    empty: jboolean,
    verified: jboolean,
    timestamp: jlong,
    requested: jlong,
) -> jint {
    if empty != 0 {
        1
    } else if verified == 0 {
        0
    } else if timestamp > requested {
        2
    } else {
        1
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_standalone(
    _: JNIEnv,
    _: JObject,
    dirs: jint,
    files: jint,
    root: jboolean,
    committed: jint,
) -> jboolean {
    (dirs == 0 && files == 1 && root != 0 && committed == 1).into()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_inlineLength(
    env: JNIEnv,
    _: JObject,
    mime: JByteArray,
    size: jlong,
    limit: jint,
) -> jint {
    if !(1..=i64::from(limit)).contains(&size) {
        return 0;
    }
    let Ok(bytes) = env.convert_byte_array(mime) else {
        return 0;
    };
    let Ok(mime) = str::from_utf8(&bytes) else {
        return 0;
    };
    let primary = mime.split(';').next().unwrap_or("").trim();
    if primary.eq_ignore_ascii_case("text/plain") || primary.eq_ignore_ascii_case("text/html") {
        size as i32
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_inlineText(
    env: JNIEnv,
    _: JObject,
    bytes: JByteArray,
) -> jbyteArray {
    let Ok(raw) = env.convert_byte_array(bytes) else {
        return ptr::null_mut();
    };
    let raw = Zeroizing::new(raw);
    let Ok(text) = str::from_utf8(&raw) else {
        return ptr::null_mut();
    };
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if text.is_empty() || text.contains('\0') {
        return ptr::null_mut();
    }
    env.byte_array_from_slice(text.as_bytes())
        .map_or(ptr::null_mut(), JByteArray::into_raw)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_completion(
    _: JNIEnv,
    _: JObject,
    resumed: jboolean,
    revoked: jboolean,
    cancelled: jboolean,
    copy: jboolean,
) -> jint {
    if revoked != 0 {
        0
    } else if resumed != 0 {
        1
    } else if cancelled != 0 {
        2
    } else if copy != 0 {
        3
    } else {
        4
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_evict(
    env: JNIEnv,
    _: JObject,
    copies: JByteArray,
    capacity: jint,
) -> jint {
    let Ok(len) = env.get_array_length(&copies) else {
        return -1;
    };
    if len < capacity || len == 0 {
        return -1;
    }
    let Ok(bytes) = env.convert_byte_array(copies) else {
        return -1;
    };
    bytes.iter().position(|&b| b == 0).unwrap_or(0) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_historyKind(
    _: JNIEnv,
    _: JObject,
    count: jint,
    dirs: jint,
    single_file: jboolean,
    image: jboolean,
) -> jint {
    if count != 1 || dirs != 0 || single_file == 0 {
        3
    } else if image != 0 {
        2
    } else {
        1
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_tighter(
    _: JNIEnv,
    _: JObject,
    days: jint,
    count: jint,
    old_days: jint,
    old_count: jint,
) -> jboolean {
    let tighter = |n, old| n > 0 && (old <= 0 || n < old);
    (tighter(days, old_days) || tighter(count, old_count)).into()
}

// Check quotas on the same serialized dispatcher as the SQLite write.
// A manual cleanup resets the timer only after the transaction succeeds.
fn due(state: &mut [i64; 2], write: bool, now: i64, every: i64, interval: i64) -> bool {
    let [writes, last] = state;
    if write {
        *writes = writes.saturating_add(1);
    }
    let elapsed = if *last == 0 {
        true
    } else if now < *last {
        *last = now;
        false
    } else {
        now.saturating_sub(*last) >= interval
    };
    elapsed || (write && *writes >= every)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_cleanupDue(
    env: JNIEnv,
    _: JObject,
    state: JLongArray,
    write: jboolean,
    now: jlong,
    every: jint,
    interval: jlong,
) -> jboolean {
    let Some(mut data) = super::protocol::snapshot(&env, &state) else {
        return 0;
    };
    let result = due(&mut data, write != 0, now, i64::from(every), interval);
    if env.set_long_array_region(state, 0, &data).is_err() {
        return 0;
    }
    result.into()
}

// Keep grant refresh distinct from a new promotion. Repeated membership
// changes while waiting must not re-arm an existing grace timer.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_promotion(
    env: JNIEnv,
    _: JObject,
    requested: jboolean,
    waiting: jboolean,
    leaving: jboolean,
    entries: JLongArray,
    byte_limit: jlong,
    file_limit: jint,
) -> jint {
    if requested != 0 {
        return 1;
    }
    if leaving != 0 {
        return 2;
    }
    let Ok(len) = env.get_array_length(&entries) else {
        return 0;
    };
    let mut data = vec![0; len as usize];
    if env.get_long_array_region(entries, 0, &mut data).is_err() {
        return 0;
    }
    if data
        .chunks_exact(3)
        .any(|row| row[0] != 0 || row[1] >= byte_limit || row[2] >= i64::from(file_limit))
    {
        2
    } else if waiting == 0 {
        3
    } else {
        0
    }
}

// ClipboardSyncStatus -> [ClipboardSyncUiPhase, SyncStatusNoticeKind].
// Pausing masks transport churn; ACK-only updates do not append notices.
fn sync_transition(previous: i32, next: i32, paused: bool, relay: bool) -> [i32; 2] {
    if paused {
        return [4, -1];
    }
    let phase = match next {
        0..=3 => next,
        4 => 5,
        _ => 6,
    };
    let notice = match next {
        _ if previous == next => -1,
        2 if relay => 3,
        2 => 2,
        3 => 4,
        5 => 7,
        _ => -1,
    };
    [phase, notice]
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_syncTransition(
    env: JNIEnv,
    _: JObject,
    previous: jint,
    next: jint,
    paused: jboolean,
    relay: jboolean,
) -> jni::sys::jintArray {
    crate::lifecycle::ints(
        &env,
        &sync_transition(previous, next, paused != 0, relay != 0),
    )
}

// PRIME is sticky across focus changes until a baseline was actually read.
// Leaving READY arms a single catch-up, consumed only after renewed access.
fn focus(state: i32, event: i32) -> i32 {
    match (state, event) {
        (_, 0) => 0,          // pause or an explicit restart
        (0, 1) | (2, 3) => 1, // baseline primed or catch-up consumed
        (1, 2) => 2,          // focus lost
        _ => state,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_focus(
    _: JNIEnv,
    _: JObject,
    state: jint,
    event: jint,
) -> jint {
    focus(state, event)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn status_notices_are_edge_triggered_and_pause_masks_transport_changes() {
        for status in 0..6 {
            assert_eq!(sync_transition(-1, status, true, true), [4, -1]);
            assert_eq!(sync_transition(status, status, false, false)[1], -1);
        }
        assert_eq!(sync_transition(1, 2, false, true), [2, 3]);
        assert_eq!(sync_transition(1, 2, false, false), [2, 2]);
        assert_eq!(sync_transition(2, 3, false, false), [3, 4]);
        assert_eq!(sync_transition(2, 5, false, false), [6, 7]);
    }
    #[test]
    fn focus_never_sends_before_priming_or_twice_for_one_visit() {
        assert_eq!(focus(0, 2), 0);
        assert_eq!(focus(0, 3), 0);
        assert_eq!(focus(0, 1), 1);
        assert_eq!(focus(1, 2), 2);
        assert_eq!(focus(2, 2), 2);
        assert_eq!(focus(2, 3), 1);
        assert_eq!(focus(1, 3), 1);
        assert_eq!(focus(2, 0), 0);
    }
    #[test]
    fn covered_service_retains_owner_but_another_device_replaces_it() {
        assert_eq!(present(true, false, false, false), 1);
        assert_eq!(present(true, true, true, false), 1);
        assert_eq!(present(true, true, false, true), 5);
        assert_eq!(present(false, false, false, false), 2);
    }
    #[test]
    fn cards_and_images_have_independent_limits() {
        let mut bytes = [1, -1, i32::MAX, i32::MAX, 30];
        trim(&mut bytes, 4, 20);
        assert_eq!(bytes, [-1, 0, 1, 1, 0]);
    }
    #[test]
    fn backward_clock_jump_rebases_without_purging() {
        let mut state = [0, 500];
        assert!(!due(&mut state, false, 300, 2, 100));
        assert!(!due(&mut state, true, 350, 2, 100));
        assert!(due(&mut state, true, 350, 2, 100));
        assert!(due(&mut state, false, 400, 2, 100));
    }
}

//! Android transfer orchestration. The JVM owns locks, coroutine jobs, URI grants and sockets.
//! Metadata is scoped to a single transfer or service instance. No process-global handles.
use crate::protocol::snapshot;
use jni::{
    JNIEnv,
    objects::{JLongArray, JObject, JObjectArray, JString},
    sys::{jboolean, jint, jintArray, jlong},
};
use std::{collections::HashMap, ptr};

pub(super) fn ints(env: &JNIEnv, data: &[i32]) -> jintArray {
    let Ok(n) = i32::try_from(data.len()) else {
        return ptr::null_mut();
    };
    let Ok(out) = env.new_int_array(n) else {
        return ptr::null_mut();
    };
    if !data.is_empty() && env.set_int_array_region(&out, 0, data).is_err() {
        return ptr::null_mut();
    }
    out.into_raw()
}

// Signed one-based indices: negative reserves the first worker before opening
// a shared descriptor. Element zero is the boundary before empty downloads.
// Sequential sources carry a negative size and cannot reserve multiple workers.
fn batch(sizes: &[i64], concurrency: i32, minimum: i64, download: bool) -> Vec<i32> {
    let mut plan = Vec::with_capacity(sizes.len() + 1);
    plan.push(0);
    for (index, &size) in sizes.iter().enumerate() {
        if download && size == 0 {
            continue;
        }
        let entry = index as i32 + 1;
        let split = concurrency > 1 && minimum > 0 && size / minimum >= 2;
        plan.push(if split { -entry } else { entry });
    }
    plan[0] = (plan.len() - 1) as i32;
    if download {
        for (index, &size) in sizes.iter().enumerate() {
            if size == 0 {
                plan.push(index as i32 + 1);
            }
        }
    }
    plan
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_batch(
    env: JNIEnv,
    _: JObject,
    sizes: JLongArray,
    concurrency: jint,
    minimum: jlong,
    download: jboolean,
) -> jintArray {
    let Ok(len) = env.get_array_length(&sizes) else {
        return ptr::null_mut();
    };
    let mut data = vec![0; len as usize];
    if len > 0 && env.get_long_array_region(sizes, 0, &mut data).is_err() {
        return ptr::null_mut();
    }
    ints(&env, &batch(&data, concurrency, minimum, download != 0))
}

fn rediscover(
    attempt: i32,
    uncertain: bool,
    trigger: bool,
    auto: bool,
    relay_only: bool,
    lan: bool,
) -> bool {
    attempt == 0 && !uncertain && trigger && auto && !relay_only && lan
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_rediscover(
    _: JNIEnv,
    _: JObject,
    attempt: jint,
    uncertain: jboolean,
    trigger: jboolean,
    auto: jboolean,
    relay_only: jboolean,
    lan: jboolean,
) -> jboolean {
    rediscover(
        attempt,
        uncertain != 0,
        trigger != 0,
        auto != 0,
        relay_only != 0,
        lan != 0,
    )
    .into()
}

// PHYSICAL = 0, SYSTEM = 1, no hint/preference = -1. Both cache
// entries expire in 30s, but only fresh physical success slides the window.
fn fresh(path: i32, age: i64) -> bool {
    matches!(path, 0 | 1) && age < 30_000_000_000
}
fn tcp_plan(hint: i32, previous: i32, age: i64) -> [i32; 4] {
    let cached = fresh(previous, age);
    let (first, source) = if matches!(hint, 0 | 1) {
        (hint, 0)
    } else if cached {
        (previous, 1)
    } else {
        (0, 2)
    };
    [
        first,
        i32::from(cached && first == previous),
        source,
        1 - first,
    ]
}
fn tcp_record(path: i32, failed: bool, previous: i32, age: i64) -> i32 {
    if failed {
        return if previous == path { -1 } else { 0 };
    }
    if path == 1 && previous == 1 && fresh(previous, age) {
        0
    } else {
        1
    }
}
fn lead(verified: bool, relay: bool, remaining: i32) -> i64 {
    let remaining = i64::from(remaining);
    if !verified {
        250.min(remaining / 2)
    } else {
        (if relay { 1000 } else { 500 }).min(remaining * 3 / 4)
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_tcpPlan(
    env: JNIEnv,
    _: JObject,
    hint: jint,
    previous: jint,
    elapsed: jlong,
) -> jintArray {
    ints(&env, &tcp_plan(hint, previous, elapsed))
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_tcpRecord(
    _: JNIEnv,
    _: JObject,
    path: jint,
    failed: jboolean,
    previous: jint,
    elapsed: jlong,
) -> jint {
    tcp_record(path, failed != 0, previous, elapsed)
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_tcpLead(
    _: JNIEnv,
    _: JObject,
    verified: jboolean,
    relay: jboolean,
    remaining: jint,
) -> jlong {
    lead(verified != 0, relay != 0, remaining)
}

// Slot 0 is the end of the head start. The first completed dial wins only on
// success. On failure, await the other slot, preserving its error if both fail.
// Network revalidation remains in the host and runs only for a possible fallback.
#[derive(Debug, PartialEq, Eq)]
#[repr(i32)]
enum Dial {
    Race,
    First,
    Second,
    Revalidate,
}

fn choose_dial(slot: i32, success: bool, remaining: i32, system_first: bool) -> Dial {
    use Dial::*;
    match slot {
        0 if success || remaining <= 0 => First,
        0 if system_first => Revalidate,
        0 => Race,
        1 if !success => Second,
        2 if success => Second,
        3 if success => Race,
        _ => First,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_tcpRace(
    _: JNIEnv,
    _: JObject,
    slot: jint,
    success: jboolean,
    remaining: jint,
    system_first: jboolean,
) -> jint {
    choose_dial(slot, success != 0, remaining, system_first != 0) as jint
}

fn release_dials(winner: i32) -> i32 {
    // Bit 0 owns the first socket, bit 1 owns the fallback. Failed publication
    // or cancellation after joining revokes both slots, including the winner.
    match winner {
        1 => 2,
        2 => 1,
        _ => 3,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_tcpRelease(
    _: JNIEnv,
    _: JObject,
    winner: jint,
) -> jint {
    release_dials(winner)
}

// An operation can only publish once. The JVM holds the typed value and
// serializes publication. A cancelled worker must not deliver a late result.
// A timed-out producer may already have delivered work to a live consumer.
fn completion(event: i32, active: bool, published: bool, value: bool) -> i32 {
    match event {
        0 if active && !published => 1,          // continue
        1 if active && !published && value => 2, // commit and cancel siblings
        2 if value && !published => 3,           // parent timed out before a result
        3 if value => 3,                         // only the producer timed out
        _ => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_completion(
    _: JNIEnv,
    _: JObject,
    event: jint,
    active: jboolean,
    published: jboolean,
    value: jboolean,
) -> jint {
    completion(event, active != 0, published != 0, value != 0)
}

// An update on a newer network clears both cached routes. Late observations
// and older scans on the same network may never replace newer evidence.
fn observation(current: i64, generation: i64, last_scan: Option<i64>, scan: Option<i64>) -> i32 {
    if generation > current {
        2
    } else if generation < current || last_scan.zip(scan).is_some_and(|(last, next)| last > next) {
        0
    } else {
        1
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_observeNetwork(
    _: JNIEnv,
    _: JObject,
    current: jlong,
    generation: jlong,
    has_scan: jboolean,
    last: jlong,
    rediscovery: jboolean,
    scan: jlong,
) -> jint {
    observation(
        current,
        generation,
        (has_scan != 0).then_some(last),
        (rediscovery != 0).then_some(scan),
    )
}

// Monotonic nanoTime is allowed to wrap. Round a fractional millisecond up,
// since asking a socket for zero means waiting forever.
fn remaining(expires: i64, now: i64) -> i32 {
    let nanos = expires.wrapping_sub(now);
    if nanos <= 0 {
        0
    } else {
        ((nanos - 1) / 1_000_000 + 1).min(i64::from(i32::MAX)) as i32
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_remainingMillis(
    _: JNIEnv,
    _: JObject,
    expires: jlong,
    now: jlong,
) -> jint {
    remaining(expires, now)
}

fn relay_budget(mode: i32, attempt: i64, elapsed: i64, remaining: i64) -> i64 {
    let total = attempt.saturating_add(attempt.min(3_000_000_000));
    let request = match mode {
        0 => return total,
        1 => attempt,
        // Only an in-time bridge reply may buy a minimum TLS window.
        2 if remaining <= 0 => return -1,
        2 => remaining.max(attempt.min(2_000_000_000)),
        _ => return -2,
    };
    let left = total.wrapping_sub(elapsed);
    if left <= 0 { -2 } else { left.min(request) }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_relayBudget(
    _: JNIEnv,
    _: JObject,
    mode: jint,
    attempt: jlong,
    elapsed: jlong,
    remaining: jlong,
) -> jlong {
    relay_budget(mode, attempt, elapsed, remaining)
}

// Only a required bridge may retry DEVICE_BUSY. Include previous dial time in
// the desktop's 3s reconnect window and leave time for the next attempt.
fn busy_delay(expansion: bool, retries: i32, elapsed: i64, budget: i64) -> i64 {
    if expansion {
        return 0;
    }
    let ms = match retries {
        0 | 1 => 500,
        2 => 3000 - elapsed / 1_000_000,
        _ => 0,
    };
    if ms > 0 && ms.saturating_mul(1_000_000) < budget.saturating_sub(elapsed) {
        ms
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_busyDelay(
    _: JNIEnv,
    _: JObject,
    expansion: jboolean,
    retries: jint,
    elapsed: jlong,
    budget: jlong,
) -> jlong {
    busy_delay(expansion != 0, retries, elapsed, budget)
}

// State: 0 pending store, 1 preparing, 2 repeatable, 3 accepted on wire,
// 4 finalized. A late cancellation must not publish a second completion.
fn transfer(state: &mut [i64; 1], event: i32, a: i64, b: i64) -> i32 {
    let [phase] = state;
    if *phase == 4 {
        return 0;
    }
    match event {
        0 => match (a, b) {
            // store status, profile exists
            (-1, _) => -1,
            (0, _) => 0,
            (_, 0) => -2,
            _ => {
                *phase = 1;
                1
            }
        },
        1 if *phase == 1 => {
            // plan size (-1 for empty), direct threshold
            if a < 0 {
                return 0;
            }
            *phase = 2;
            if a > b { 2 } else { 1 }
        }
        2 if *phase == 2 => {
            *phase = 3;
            1
        } // wire accepted
        3 => i32::from(*phase == 2), // rediscovery allowed before acceptance
        4 => {
            *phase = 4;
            1
        } // complete once, also for lazy cancellation
        5 => 1,                      // may notify a new job
        _ => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_transfer(
    env: JNIEnv,
    _: JObject,
    state: JLongArray,
    event: jint,
    a: jlong,
    b: jlong,
) -> jint {
    let Some(mut data) = snapshot(&env, &state) else {
        return 0;
    };
    let action = transfer(&mut data, event, a, b);
    if env.set_long_array_region(state, 0, &data).is_err() {
        return 0;
    }
    action
}

// A refresh supersedes the old start even when Android refuses promotion.
// Only the current observer may retire itself or cancel a session on timeout.
fn service(state: &mut [i64; 3], event: i32, start: i32, now: i64, flag: bool, count: i32) -> i32 {
    let [active, id, last] = state;
    if event == 0 {
        *id = start.into();
        *last = now;
        *active = i64::from(flag && count > 0);
        return if *active == 1 { 1 } else { 2 };
    }
    if *active == 0 || *id != i64::from(start) {
        return 0;
    }
    match event {
        1 if count == 0 => {
            *active = 0;
            2
        } // drained
        1 if flag || now.wrapping_sub(*last) >= 350 => {
            *last = now;
            3
        } // publish
        2 => {
            *active = 0;
            4
        } // timeout
        _ => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_service(
    env: JNIEnv,
    _: JObject,
    state: JLongArray,
    event: jint,
    start: jint,
    now: jlong,
    flag: jboolean,
    count: jint,
) -> jint {
    let Some(mut data) = snapshot(&env, &state) else {
        return 0;
    };
    let action = service(&mut data, event, start, now, flag != 0, count);
    if env.set_long_array_region(state, 0, &data).is_err() {
        return 0;
    }
    action
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_serviceStart(
    _: JNIEnv,
    _: JObject,
    session: jboolean,
    redelivered: jboolean,
    grants: jboolean,
) -> jint {
    if session == 0 || redelivered != 0 {
        0
    } else if grants != 0 {
        2
    } else {
        1
    }
}

// Keep exact modified UTF-8 bytes: malformed UTF-16 must never alias an ID.
// Transfer cancellation preserves request order. Device cancellation can
// select both a file and a pending clipboard request for that device.
fn ids(env: &mut JNIEnv, list: &JObjectArray) -> Option<Vec<Vec<u8>>> {
    let n = env.get_array_length(list).ok()?;
    let mut out = Vec::with_capacity(n as usize);
    for i in 0..n {
        let object = env.get_object_array_element(list, i).ok()?;
        let value = env.auto_local(JString::from(object));
        out.push(env.get_string(&value).ok()?.to_bytes().to_vec());
    }
    Some(out)
}

fn cancel_plan(available: &[Vec<u8>], targets: &[Vec<u8>], device: bool) -> Vec<i32> {
    if device {
        return available
            .iter()
            .enumerate()
            .filter(|(_, id)| targets.first() == Some(*id))
            .map(|(i, _)| i as i32)
            .collect();
    }
    let mut positions: HashMap<_, _> = available
        .iter()
        .enumerate()
        .map(|(i, id)| (id, i as i32))
        .collect();
    targets
        .iter()
        .filter_map(|id| positions.remove(id))
        .collect()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_cancelPlan(
    mut env: JNIEnv,
    _: JObject,
    available: JObjectArray,
    targets: JObjectArray,
    device: jboolean,
    same_session: jboolean,
) -> jintArray {
    if same_session == 0 {
        return ints(&env, &[]);
    }
    let Some(available) = ids(&mut env, &available) else {
        return ptr::null_mut();
    };
    let Some(targets) = ids(&mut env, &targets) else {
        return ptr::null_mut();
    };
    ints(&env, &cancel_plan(&available, &targets, device != 0))
}

#[cfg(test)]
mod tests {
    #[test]
    fn dial_gate_winner_and_revocation_are_independent_of_route_order() {
        use super::{Dial::*, choose_dial, release_dials};
        for system in [false, true] {
            assert_eq!(choose_dial(0, true, 0, system), First);
            assert_eq!(choose_dial(0, false, 0, system), First);
            assert_eq!(
                choose_dial(0, false, 1, system),
                if system { Revalidate } else { Race }
            );
            for success in [false, true] {
                assert_eq!(
                    choose_dial(3, success, 0, system),
                    if success { Race } else { First }
                );
                let one = choose_dial(1, success, 0, system);
                let two = choose_dial(2, success, 0, system);
                assert_eq!(release_dials(one as i32), if success { 2 } else { 1 });
                assert_eq!(release_dials(two as i32), if success { 1 } else { 2 });
            }
        }
        assert_eq!(release_dials(0), 3);
    }

    use super::*;
    #[test]
    fn physical_success_slides_but_system_fallback_expires() {
        assert_eq!(tcp_plan(-1, 1, 29_999_999_999), [1, 1, 1, 0]);
        assert_eq!(tcp_plan(-1, 1, 30_000_000_000), [0, 0, 2, 1]);
        assert_eq!(tcp_plan(0, 1, 1), [0, 0, 0, 1]);
        assert_eq!(tcp_record(0, false, 0, 1), 1);
        assert_eq!(tcp_record(1, false, 1, 1), 0);
        assert_eq!(tcp_record(1, true, 1, 1), -1);
        assert_eq!(tcp_record(1, true, 0, 1), 0);
        assert_eq!(lead(true, true, 2000), 1000);
        assert_eq!(lead(true, false, 2000), 500);
        assert_eq!(lead(false, true, 2000), 250);
        assert_eq!(lead(true, true, 39), 29);
    }
    #[test]
    fn only_new_networks_invalidate_both_cached_routes() {
        assert_eq!(observation(5, 4, None, None), 0);
        assert_eq!(observation(5, 5, Some(8), None), 1);
        assert_eq!(observation(5, 5, Some(8), Some(7)), 0);
        assert_eq!(observation(5, 5, Some(8), Some(8)), 1);
        assert_eq!(observation(5, 6, Some(8), Some(7)), 2);
    }
    #[test]
    fn monotonic_deadlines_round_up_wrap_and_saturate() {
        assert_eq!(remaining(10, 10), 0);
        assert_eq!(remaining(1_000_001, 0), 2);
        assert_eq!(remaining(i64::MIN, i64::MAX), 1);
        assert_eq!(remaining(i64::MAX, 0), i32::MAX);
    }
    #[test]
    fn tls_cannot_revive_a_timed_out_bridge_or_exceed_the_total_budget() {
        let attempt = 5_000_000_000;
        assert_eq!(relay_budget(0, attempt, 0, 0), 8_000_000_000);
        assert_eq!(relay_budget(1, attempt, 7_999_999_999, 0), 1);
        assert_eq!(relay_budget(2, attempt, 5_000_000_000, 0), -1);
        assert_eq!(relay_budget(2, attempt, 4_999_999_999, 1), 2_000_000_000);
        assert_eq!(relay_budget(2, attempt, 7_999_999_999, 1), 1);
        assert_eq!(relay_budget(2, attempt, 8_000_000_000, 1), -2);
    }
    #[test]
    fn empty_downloads_wait_for_network_and_sequential_uploads_never_split() {
        assert_eq!(batch(&[0, 1, 20, 0, 19], 2, 10, true), [3, 2, -3, 5, 1, 4]);
        assert_eq!(batch(&[-1, 20, 0], 2, 10, false), [3, 1, -2, 3]);
        assert_eq!(batch(&[i64::MAX], 2, i64::MAX, false), [1, 1]);
        assert_eq!(batch(&[i64::MAX], 1, 1, true), [1, 1]);
    }
    #[test]
    fn rediscovery_requires_all_gates() {
        for m in 0..64 {
            assert_eq!(
                rediscover(
                    m & 1,
                    m & 2 != 0,
                    m & 4 != 0,
                    m & 8 != 0,
                    m & 16 != 0,
                    m & 32 != 0
                ),
                m == 44
            );
        }
    }
    #[test]
    fn busy_retry_does_not_extend_recovery() {
        assert_eq!(busy_delay(true, 0, 0, 8_000_000_000), 0);
        assert_eq!(busy_delay(false, 0, 7_500_000_000, 8_000_000_000), 0);
        assert_eq!(busy_delay(false, 1, 7_499_999_999, 8_000_000_000), 500);
        assert_eq!(busy_delay(false, 2, 1_200_000_000, 8_000_000_000), 1800);
        assert_eq!(busy_delay(false, 3, 1_200_000_000, 8_000_000_000), 0);
    }
    #[test]
    fn admission_restart_and_finalization_are_ordered() {
        let mut s = [0];
        assert_eq!(transfer(&mut s, 0, -1, 0), -1);
        assert_eq!(transfer(&mut s, 0, 0, 0), 0);
        assert_eq!(transfer(&mut s, 0, 1, 0), -2);
        assert_eq!(transfer(&mut s, 0, 1, 1), 1);
        assert_eq!(transfer(&mut s, 1, -1, 9), 0);
        assert_eq!(transfer(&mut s, 1, 10, 9), 2);
        assert_eq!(transfer(&mut s, 3, 0, 0), 1);
        assert_eq!(transfer(&mut s, 2, 0, 0), 1);
        assert_eq!(transfer(&mut s, 3, 0, 0), 0);
        assert_eq!(transfer(&mut s, 4, 0, 0), 1);
        assert_eq!(transfer(&mut s, 4, 0, 0), 0);
        assert_eq!(transfer(&mut s, 5, 0, 0), 0);
    }
    #[test]
    fn completion_stops_on_cancellation_and_distinguishes_producer_timeout() {
        for active in [false, true] {
            for published in [false, true] {
                assert_eq!(
                    completion(0, active, published, false) == 1,
                    active && !published
                );
                assert_eq!(completion(1, active, published, false), 0);
                assert_eq!(
                    completion(1, active, published, true) == 2,
                    active && !published
                );
                assert_eq!(completion(2, active, published, true) == 3, !published);
                assert_eq!(completion(3, active, published, true), 3);
                for event in [2, 3, 4] {
                    assert_eq!(completion(event, active, published, false), 0);
                }
            }
        }
    }

    #[test]
    fn stale_observer_cannot_stop_a_successor() {
        let mut s = [0; 3];
        assert_eq!(service(&mut s, 0, 1, 0, true, 1), 1);
        assert_eq!(service(&mut s, 1, 1, 349, false, 1), 0);
        assert_eq!(service(&mut s, 1, 1, 350, false, 1), 3);
        assert_eq!(service(&mut s, 1, 1, 351, true, 2), 3);
        assert_eq!(service(&mut s, 0, 2, 352, true, 2), 1);
        assert_eq!(service(&mut s, 1, 1, 353, false, 0), 0);
        assert_eq!(service(&mut s, 2, 1, 354, false, 0), 0);
        assert_eq!(service(&mut s, 2, 2, 355, false, 0), 4);
        assert_eq!(service(&mut s, 2, 2, 356, false, 0), 0);
        assert_eq!(service(&mut s, 0, 3, 357, false, 1), 2);
        assert_eq!(service(&mut s, 0, 4, 358, true, 0), 2);
    }
    #[test]
    fn cancellation_never_selects_replacements_or_duplicates() {
        let a = [vec![1], vec![2], vec![3]];
        assert_eq!(
            cancel_plan(&a, &[vec![4], vec![3], vec![1], vec![1]], false),
            [2, 0]
        );
        assert_eq!(
            cancel_plan(&[vec![5], vec![2], vec![5]], &[vec![5]], true),
            [0, 2]
        );
    }
}

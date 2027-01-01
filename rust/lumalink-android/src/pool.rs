//! Per-transfer session scheduling. The Kotlin mutex protects these words and the
//! corresponding JVM socket/deferred objects together. Never hold JNI refs across a dial.
use crate::protocol::snapshot;
use jni::{
    JNIEnv,
    objects::{JLongArray, JObject},
    sys::jint,
};

const DIRECT: i64 = 1;
const RELAY: i64 = 2;

// Event numbers and actions match SessionPool. State stores limits, mode, in-flight
// reservations and counters. A reservation is not a connection or evidence that a
// relay is still usable.
type State = [i64; 10];

#[derive(Debug, PartialEq, Eq)]
#[repr(i32)]
enum Action {
    None = 0,
    Closed,
    Evict,
    Take,
    Probe,
    Follow,
    Direct,
    Relay,
    Wait,
    Expand,
    Accept,
    Wake,
    WakeTwo,
    FailAll,
    Raise,
    Retry,
    Limit,
    Return,
    Close,
    Drain,
    Discard,
}

fn step(state: &mut State, event: i32, arg: i64, size: i64, healthy: i64, waiting: i32) -> Action {
    use Action::*;
    let [
        direct_limit,
        relay_limit,
        mode,
        closed,
        probing,
        opening,
        expanding,
        peak,
        total,
        reused,
    ] = state;
    let live = *closed == 0;
    match event {
        0 => {
            // ACQUIRE: the most recently returned session is tried first.
            if !live {
                return Closed;
            }
            match arg {
                3 => return Evict,
                2 => {
                    *reused = reused.saturating_add(1);
                    return Take;
                }
                1 => return Take,
                _ => {}
            }
            match *mode {
                0 if *probing != 0 => Follow,
                0 => {
                    *probing = 1;
                    Probe
                }
                DIRECT if size.saturating_add(*opening) < *direct_limit => {
                    *opening = opening.saturating_add(1);
                    Direct
                }
                RELAY if *opening == 0 && *expanding == 0 && size < *relay_limit => {
                    if healthy == 0 {
                        *opening = 1;
                        Relay
                    } else {
                        *expanding = 1;
                        Expand
                    }
                }
                _ => Wait,
            }
        }
        1..=3 => {
            // PROBED / CONNECTED / EXPANDED
            match event {
                1 => *probing = 0,
                2 => *opening = opening.saturating_sub(1),
                _ => *expanding = 0,
            }
            if !live {
                return Close;
            }
            if event == 1 {
                *mode = arg;
            }
            let next = size.saturating_add(1);
            *peak = (*peak).max(next);
            *total = total.saturating_add(1);
            match event {
                2 if arg == RELAY => Wake,
                // One waiter takes the fresh connection, another may reserve the next bridge.
                3 if next < *relay_limit => WakeTwo,
                3 => Wake,
                _ => Accept,
            }
        }
        4 => {
            // PROBE_FAILED: cancellation transfers leadership instead of poisoning followers.
            *probing = 0;
            if arg == 1 { Wake } else { FailAll }
        }
        5 => {
            // CONNECT_FAILED: only a non-cancelled, indispensable relay failure fans out.
            *opening = opening.saturating_sub(1);
            if *mode == RELAY && arg == 0 {
                FailAll
            } else {
                Wake
            }
        }
        6 | 8 => {
            // EXPAND_CHECK / EXPAND_AFTER_DELAY
            if event == 8 && live && healthy == 0 {
                return Raise;
            }
            if live && healthy != 0 && waiting > 0 {
                return Expand;
            }
            *expanding = 0;
            Wake
        }
        7 => {
            // EXPAND_BUSY: only the first busy response may ask for replenishment.
            if live && healthy > 0 { Retry } else { Raise }
        }
        9 => {
            // EXPAND_FAILED: only busy/timeout may degrade to reuse of healthy sessions.
            *expanding = 0;
            if !live {
                return None;
            }
            if arg == 1 && healthy > 0 {
                *relay_limit = healthy;
                Limit
            } else if waiting == 0 {
                Raise
            } else {
                FailAll
            }
        }
        10 => {
            if arg == 2 {
                Discard
            } else if live && arg == 0 {
                Return
            } else {
                Close
            }
        } // RELEASE
        11 => {
            if live && arg == 0 {
                Wake
            } else {
                None
            }
        } // CANCEL_WAIT after handoff
        12 if live => {
            *closed = 1;
            Drain
        }
        _ => None,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_pool(
    env: JNIEnv,
    _: JObject,
    state: JLongArray,
    event: jint,
    arg: jint,
    size: jint,
    healthy: jint,
    waiting: jint,
) -> jint {
    let Some(mut data) = snapshot(&env, &state) else {
        return -1;
    };
    let action = step(
        &mut data,
        event,
        arg.into(),
        size.into(),
        healthy.into(),
        waiting,
    );
    if env.set_long_array_region(state, 0, &data).is_err() {
        return -1;
    }
    action as jint
}

#[cfg(test)]
mod tests {
    use super::{Action::*, *};

    fn state() -> State {
        [3, 2, 0, 0, 0, 0, 0, 0, 0, 0]
    }

    #[test]
    fn leader_handoff_and_dial_reservations() {
        let mut s = state();
        let mut dispatch = |event, arg| step(&mut s, event, arg, 0, 0, 0);
        assert_eq!(dispatch(0, 0), Probe);
        assert_eq!(dispatch(0, 0), Follow);
        assert_eq!(dispatch(4, 1), Wake);
        assert_eq!(dispatch(0, 0), Probe);
        assert_eq!(dispatch(1, DIRECT), Accept);
        assert_eq!(step(&mut s, 0, 0, 1, 1, 0), Direct);
        assert_eq!(step(&mut s, 0, 0, 1, 1, 0), Direct);
        assert_eq!(step(&mut s, 0, 0, 1, 1, 0), Wait);
        assert_eq!(step(&mut s, 5, 0, 1, 1, 1), Wake);
        assert_eq!(step(&mut s, 2, DIRECT, 1, 1, 0), Accept);
        assert_eq!(step(&mut s, 0, 2, 2, 2, 0), Take);
        assert_eq!(&s[7..], &[2, 2, 1]);
    }

    #[test]
    fn relay_has_one_expansion_and_never_masks_a_lost_last_channel() {
        let mut s = state();
        assert_eq!(step(&mut s, 1, RELAY, 0, 0, 0), Accept);
        assert_eq!(step(&mut s, 0, 0, 1, 1, 0), Expand);
        assert_eq!(step(&mut s, 0, 0, 1, 1, 1), Wait);
        assert_eq!(step(&mut s, 6, 0, 1, 1, 2), Expand);
        assert_eq!(step(&mut s, 7, 0, 1, 1, 2), Retry);
        assert_eq!(step(&mut s, 8, 0, 0, 0, 2), Raise);
        assert_eq!(step(&mut s, 9, 1, 0, 0, 2), FailAll);
        assert_eq!(step(&mut s, 0, 0, 0, 0, 0), Relay);
        assert_eq!(step(&mut s, 5, 1, 0, 0, 1), Wake);
        assert_eq!(step(&mut s, 0, 0, 0, 0, 0), Relay);
        assert_eq!(step(&mut s, 5, 0, 0, 0, 1), FailAll);
    }

    #[test]
    fn cancelled_waiter_and_close_races() {
        let mut s = state();
        assert_eq!(step(&mut s, 11, 1, 1, 1, 2), None);
        assert_eq!(step(&mut s, 11, 0, 1, 1, 2), Wake);
        assert_eq!(step(&mut s, 10, 0, 1, 1, 0), Return);
        assert_eq!(step(&mut s, 10, 1, 1, 0, 0), Close);
        assert_eq!(step(&mut s, 10, 2, 1, 1, 0), Discard);
        assert_eq!(step(&mut s, 12, 0, 1, 1, 0), Drain);
        assert_eq!(step(&mut s, 10, 2, 1, 1, 0), Discard);
        assert_eq!(step(&mut s, 12, 0, 1, 1, 0), None);
        assert_eq!(step(&mut s, 1, RELAY, 1, 1, 0), Close);
        assert_eq!(step(&mut s, 10, 0, 1, 1, 0), Close);
        assert_eq!(step(&mut s, 0, 2, 1, 1, 0), Closed);
        assert_eq!(&s[7..], &[0, 0, 0]);
    }

    #[test]
    fn only_soft_failure_with_live_bridge_may_limit_concurrency() {
        let mut s = state();
        assert_eq!(step(&mut s, 9, 0, 1, 1, 0), Raise);
        assert_eq!(step(&mut s, 9, 0, 1, 1, 1), FailAll);
        assert_eq!(step(&mut s, 9, 1, 1, 1, 1), Limit);
        assert_eq!(s[1], 1);
        assert_eq!(step(&mut s, 9, 1, 1, 0, 0), Raise);
    }
}

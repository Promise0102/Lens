//! A single producer reserves a slot before opening a shared descriptor.
//! The JVM retains only live files, coroutine wakeups and worker buffers.
use crate::{
    protocol::snapshot,
    transfer::{boundary, parts},
};
use jni::{
    JNIEnv,
    objects::{JIntArray, JLongArray, JObject},
    sys::{jboolean, jint, jlong},
};

#[derive(Debug, PartialEq, Eq)]
#[repr(i32)]
enum Work {
    Done,
    Wait,
    Open,
    Single,
    Local,
    Range,
}

// Cursor, outstanding slots, file index, part count, next part, live size, range start/end.
type Batch = [i64; 8];

fn dispatch(
    state: &mut Batch,
    limit: i32,
    minimum: i64,
    network: i32,
    next: Option<i32>,
    returned: bool,
    opened: Option<(i64, bool)>,
) -> Option<Work> {
    let [cursor, busy, index, count, part, size, start, end] = state;
    let capacity = i64::from(limit);
    if limit <= 0 || minimum <= 0 || !(0..=capacity).contains(busy) || *cursor < 0 {
        return None;
    }
    if let Some((actual, seekable)) = opened {
        if *count != -1 || *busy == 0 || actual < 0 || returned {
            return None;
        }
        *size = actual;
        *count = i64::from(parts(actual, seekable, limit, minimum));
        *part = 0;
    } else {
        if *count < 0 {
            return None;
        }
        if returned {
            if *busy == 0 {
                return None;
            }
            *busy -= 1;
        }
        if *busy == capacity {
            return Some(Work::Wait);
        }
        if *part == *count {
            let Some(task) = next else {
                return Some(if *busy == 0 { Work::Done } else { Work::Wait });
            };
            // A stale network address must fail before any empty local files are created.
            if *cursor == i64::from(network) && *busy != 0 {
                return Some(Work::Wait);
            }
            if task == 0 {
                return None;
            }
            *busy += 1;
            *cursor += 1;
            *index = i64::from(task).abs() - 1;
            if task < 0 {
                *count = -1;
                return Some(Work::Open);
            }
            return Some(if *cursor > i64::from(network) {
                Work::Local
            } else {
                Work::Single
            });
        }
        *busy += 1;
    }
    if *part < 0 || *part >= *count || *count > capacity || *size < 0 {
        return None;
    }
    *start = boundary(*size, *count, *part);
    *part += 1;
    *end = boundary(*size, *count, *part);
    Some(Work::Range)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_work(
    env: JNIEnv,
    _: JObject,
    state: JLongArray,
    queue: JIntArray,
    limit: jint,
    minimum: jlong,
    returned: jboolean,
    actual: jlong,
    seekable: jboolean,
) -> jint {
    (|| {
        let mut words: Batch = snapshot(&env, &state)?;
        let len = env.get_array_length(&queue).ok()?;
        let cursor = i32::try_from(words[0]).ok()?;
        let mut network = [0];
        if !(0..len).contains(&cursor) {
            return None;
        }
        env.get_int_array_region(&queue, 0, &mut network).ok()?;
        if !(0..len).contains(&network[0]) {
            return None;
        }
        let next = if cursor + 1 < len {
            let mut task = [0];
            env.get_int_array_region(&queue, cursor + 1, &mut task)
                .ok()?;
            if task[0].unsigned_abs() >= len as u32 {
                return None;
            }
            Some(task[0])
        } else {
            None
        };
        let opened = (actual >= 0).then_some((actual, seekable != 0));
        let work = dispatch(
            &mut words,
            limit,
            minimum,
            network[0],
            next,
            returned != 0,
            opened,
        )?;
        env.set_long_array_region(state, 0, &words).ok()?;
        Some(work as jint)
    })()
    .unwrap_or(-1)
}

#[derive(Debug, PartialEq, Eq)]
#[repr(i32)]
enum Finish {
    Hold,
    Close,
    Commit,
    Abort,
    CommitShared,
}

// A failed batch drains only after all workers have joined. No descriptor can
// be closed under a sibling, and a failed range can never publish a partial sink.
fn finish(remaining: &mut i64, download: bool, drain: bool) -> Finish {
    if *remaining <= 0 {
        return Finish::Hold;
    }
    if drain {
        *remaining = 0;
    } else {
        *remaining -= 1;
    }
    match (*remaining, download, drain) {
        (0, false, _) => Finish::Close,
        (0, true, false) => Finish::Commit,
        (0, true, true) => Finish::Abort,
        _ => Finish::Hold,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_finishFile(
    env: JNIEnv,
    _: JObject,
    state: JLongArray,
    download: jboolean,
    drain: jboolean,
) -> jint {
    let Some([mut remaining, shared]) = snapshot(&env, &state) else {
        return -1;
    };
    let action = finish(&mut remaining, download != 0, drain != 0);
    if env.set_long_array_region(state, 0, &[remaining]).is_err() {
        return -1;
    }
    if action == Finish::Commit && shared != 0 {
        Finish::CommitShared as jint
    } else {
        action as jint
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reserve_before_open_and_join_before_local_files() {
        let mut state = [0; 8];
        let mut run = |expected, next, returned, opened| {
            assert_eq!(
                dispatch(&mut state, 2, 3, 2, next, returned, opened),
                Some(expected)
            );
            (state[1], state[2], state[6], state[7])
        };
        use Work::*;
        assert_eq!(run(Single, Some(1), false, None).0, 1);
        assert_eq!(run(Open, Some(-3), false, None).0, 2);
        assert_eq!(run(Range, Some(2), false, Some((9, true))), (2, 2, 0, 4));
        run(Wait, Some(2), false, None);
        assert_eq!(run(Range, Some(2), true, None), (2, 2, 4, 9));
        run(Wait, Some(2), true, None);
        assert_eq!(run(Local, Some(2), true, None).1, 1);
        run(Wait, None, false, None);
        run(Done, None, true, None);
    }

    #[test]
    fn live_size_and_stream_capability_override_planned_split() {
        for (actual, seekable) in [(0, true), (5, true), (i64::MAX, false)] {
            let mut state = [0; 8];
            assert_eq!(
                dispatch(&mut state, 4, 3, 1, Some(-1), false, None),
                Some(Work::Open)
            );
            assert_eq!(
                dispatch(&mut state, 4, 3, 1, None, false, Some((actual, seekable))),
                Some(Work::Range)
            );
            assert_eq!(&state[3..], &[1, 1, actual, 0, actual]);
            assert_eq!(
                dispatch(&mut state, 4, 3, 1, None, true, None),
                Some(Work::Done)
            );
        }
        assert_eq!(boundary(i64::MAX, 3, 3), i64::MAX);
    }

    #[test]
    fn last_success_or_joined_drain_takes_ownership_once() {
        for download in [false, true] {
            for drain in [false, true] {
                let mut count = 3;
                assert_eq!(finish(&mut count, download, false), Finish::Hold);
                if !drain {
                    assert_eq!(finish(&mut count, download, false), Finish::Hold);
                }
                let expected = if !download {
                    Finish::Close
                } else if drain {
                    Finish::Abort
                } else {
                    Finish::Commit
                };
                assert_eq!(finish(&mut count, download, drain), expected);
                assert_eq!(finish(&mut count, download, true), Finish::Hold);
            }
        }
    }
}

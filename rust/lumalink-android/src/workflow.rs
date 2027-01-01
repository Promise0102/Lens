//! UI decisions over anonymous metadata. No paths, buffers, message text or device IDs cross here.
use crate::{lifecycle::ints, protocol::snapshot};
use jni::{
    JNIEnv,
    objects::{JLongArray, JObject},
    sys::{jboolean, jint, jintArray},
};

#[derive(PartialEq, Debug)]
#[repr(i32)]
enum Save {
    Ignore,
    Allow,
    Discard,
    Late,
    Interrupted,
    Write,
    Unowned,
}

// One retained session owns [foreground, picker launched, callbacks still owed after cancellation].
// Step identity stays on the JVM. Losing foreground during an actual write never cancels that write.
fn backup(
    state: &mut [i64; 3],
    event: i32,
    active: bool,
    working: bool,
    pending: bool,
    flag: bool,
) -> Save {
    let [visible, launched, discarded] = state;
    let waiting = pending && !working;
    match event {
        0 if waiting => Save::Allow,
        1 if pending || working => Save::Allow,
        10 => {
            *launched = 0;
            *discarded = 0;
            if !working && flag {
                Save::Discard
            } else {
                Save::Ignore
            }
        }
        _ if !active => Save::Ignore,
        2 if waiting && flag && *visible == 1 && *launched == 0 => {
            *launched = 1;
            Save::Allow
        }
        3 | 4 => {
            if event == 3 {
                if *visible == i64::from(flag) {
                    return Save::Ignore;
                }
                *visible = i64::from(flag);
                if flag {
                    return Save::Ignore;
                }
            }
            if !waiting {
                return Save::Ignore;
            }
            *discarded = discarded.saturating_add(*launched);
            *launched = 0;
            Save::Discard
        }
        // A keyed CreateDocument result that does not own the active buffer must
        // never commit, cancel, or clear it. A stale URI can alias a newer export.
        12 => {
            if *discarded > 0 {
                *discarded -= 1;
            } else if !pending && !working && flag {
                // Process restart loses the in-memory owner. Never delete a URI
                // supplied by an unrecognised registration, even if it is empty.
                return Save::Unowned;
            }
            Save::Ignore
        }
        // Direct destinations and callbacks associated with the current owner.
        5 if pending && working => Save::Ignore,
        5 if pending && flag => Save::Write,
        5 if pending => {
            *launched = 0;
            Save::Discard
        }
        5 if *discarded > 0 => {
            *discarded -= 1;
            if flag { Save::Late } else { Save::Ignore }
        }
        5 if flag => Save::Interrupted,
        6 => {
            *launched = 0;
            if flag && *visible == 0 {
                Save::Discard
            } else {
                Save::Allow
            }
        }
        7 if pending && flag => {
            *launched = 0;
            Save::Discard
        }
        8 | 9 => {
            *launched = 0;
            if pending { Save::Discard } else { Save::Allow }
        }
        11 if !working => Save::Allow,
        _ => Save::Ignore,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_backupTransition(
    env: JNIEnv,
    _: JObject,
    state: JLongArray,
    event: jint,
    active: jboolean,
    working: jboolean,
    pending: jboolean,
    flag: jboolean,
) -> jint {
    let Some(mut data) = snapshot(&env, &state) else {
        return Save::Ignore as i32;
    };
    let previous = data;
    let action = backup(
        &mut data,
        event,
        active != 0,
        working != 0,
        pending != 0,
        flag != 0,
    );
    if data != previous && env.set_long_array_region(state, 0, &data).is_err() {
        return Save::Ignore as i32;
    }
    action as i32
}

// Ordinals match TransferFailureKind. Directory and stream reasons are passed independently,
// since a single error cannot be both a failed folder listing and a short read.
const UNREADABLE: i32 = 6;
const GENERIC: i32 = 11;
const IO_SOURCE: i32 = 12;
const FRAMING: i32 = 9;
const UNKNOWN: i32 = 15;
fn transfer_plan(event: i32, direction: i32, a: i32, b: i32, c: i32) -> [i32; 3] {
    let upload = direction == 0;
    match event {
        // Failed admission: failure, diagnostic category, event label.
        0 => match a {
            -1 => [1, IO_SOURCE, 1],
            -2 => [0, UNKNOWN, 0],
            _ => [2, UNKNOWN, 2],
        },
        // Display before the executor takes ownership. A missing file name can fall back
        // to the first directory. Downloads already published their totals on submission.
        1 if a == 0 && upload => [3, IO_SOURCE, 3],
        1 if a == 0 => [4, FRAMING, 4],
        1 => {
            let name = if b != 0 {
                1
            } else if c != 0 {
                2
            } else {
                0
            };
            [-1, name, upload.into()]
        }
        // Android supplies the raw protocol status for a RequestRejected event.
        // Unauthorized errors have their own recovery path and cannot be presented as a
        // public server rejection. Other events do not carry any server status.
        6 => transfer_plan(2, direction, a, b, (c != 401).into()),
        2 => {
            let kind = match (a, b, c) {
                (2 | 6, _, _) => 5,
                (8, _, _) => 7,
                (0.., _, _) => UNREADABLE,
                (_, 0 | 1, _) => 8,
                (_, 2, _) => 9,
                (_, _, 1) => 10,
                _ => GENERIC,
            };
            [kind, (kind == 10).into(), if upload { 5 } else { 6 }]
        }
        // Server feedback: public explanation, status only, generic error. Text stays local.
        3 if a != 0 && b == 0 => [1, 0, 0],
        3 if c != 0 => [2, 0, 0],
        3 => [0; 3],
        // Error resource roles and optional busy-device argument.
        4 => match a {
            0 => [1, 0, 0],
            1 => [2, 0, 0],
            2 => [3, if b == 0 { 1 } else { 2 }, 0],
            3..=9 => [a + 1, 0, 0],
            10 => [11, 0, 0],
            _ => [0; 3],
        },
        // A pending upload has no resolved totals yet. Device IDs are never display names.
        5 => [0, (!upload).into(), (a != 0).into()],
        _ => [-1; 3],
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_transferPlan(
    env: JNIEnv,
    _: JObject,
    event: jint,
    direction: jint,
    a: jint,
    b: jint,
    c: jint,
) -> jintArray {
    ints(&env, &transfer_plan(event, direction, a, b, c))
}

// BackupOperation and BackupFailure ordinals. Android only classifies a thrown exception,
// binds a localized string and carries out buffer cleanup for the matching owner.
fn backup_failure(operation: i32, cause: i32, same_owner: bool) -> Vec<i32> {
    let message = match (operation, cause) {
        (0, 1) => 0,     // export too large
        (0, _) => 1,     // prepare
        (1, _) => 2,     // write
        (2, 2) => 3,     // unsupported version
        (2 | 3, 1) => 4, // too large
        (2, 3) => 5,     // read failure
        (3, 4) => 7,     // may retry unlock
        (4, 5) => 8,     // reviewed device set changed
        (4, _) => 9,     // restore failure
        _ => 6,          // invalid archive
    };
    let cleanup = match (operation, same_owner, cause) {
        (1, true, _) => 1,           // failed write owns the prepared bytes
        (3, true, c) if c != 4 => 2, // terminal unlock failure
        _ => 0,
    };
    vec![message, cleanup]
}

// The low two bits mark a folder and the presence of a URI. Query the OS only
// for eligible files, then resolve a single, ordered set for the entire operation.
// Provider state and URI contents stay with Android, never with a preview cache.
fn history_files(resend: i32, resolved: bool, items: &[i32]) -> Vec<i32> {
    let mut result = vec![0];
    let mut matching = 0;
    for (index, &item) in items.iter().enumerate() {
        if item & 3 != 2 || (resolved && item & 4 == 0) {
            continue;
        }
        result.push(index as i32);
        let required = if resend == 0 { 8 } else { 16 };
        matching += i32::from(item & required != 0);
    }
    if resolved {
        result[0] = page(43, &[resend, 3, (result.len() - 1) as i32, matching])[0];
    }
    result
}

// Only state and bounded summary roles are exchanged. The Android host renders plural
// resources and resolves actual URI permissions before asking for a dispatch command.
// A batch is one transition. A withdrawn receipt is invisible; failures
// belong to the review list, other successes only count toward the total.
// IDs >=3 are anonymous operation handles scoped to this call. There is no
// need to copy a clipboard body, file name or durable operation ID over JNI.
fn feedback_batch(previous: i32, batch: &[i32]) -> Vec<i32> {
    let Some(latest) = batch.iter().rposition(|&role| role > 0) else {
        return vec![];
    };
    let current = batch[latest];
    let mut plan = vec![
        latest as i32,
        0,
        i32::from(previous >= 3 && previous != current),
    ];
    for (index, &role) in batch[..latest].iter().enumerate() {
        if role <= 0 {
            continue;
        }
        plan[1] += 1;
        if role == 2 {
            plan.push(-(index as i32) - 1);
        } else if role >= 3 && role != current {
            plan.push(index as i32);
        }
    }
    plan
}

// A retry belongs to its original bar. A user selection can survive a
// dismissal but must never inherit diagnostics from a different batch.
// A superseded callback can only defer a new recovery offer.
fn feedback_result(state: &[i32]) -> Vec<i32> {
    let [pending, selection, same, prior, total, failures] = *state else {
        return vec![];
    };
    let action = match (pending != 0, selection != 0, same != 0) {
        (false, _, _) => 0,        // late
        (true, false, true) => 1,  // refresh
        (true, false, false) => 2, // expired owner
        (true, true, false) => 3,  // independent selection
        (true, true, true) => 4,   // promote in place
    };
    let append = action == 4 && prior == 2;
    let count = if append {
        total.max(failures.saturating_add(1))
    } else {
        total
    };
    vec![
        action,
        i32::from(action == 4 && prior == 3),
        i32::from(append),
        count.max(0),
    ]
}

pub(crate) fn page(kind: i32, data: &[i32]) -> Vec<i32> {
    match (kind, data) {
        // Visible route, underlying page, pending crash, pending completions, resumed.
        (37, &[screen, base, crash, pending, resumed]) => vec![
            if base != 1 {
                0
            } else if screen == 1 {
                2
            } else {
                1
            },
            (screen != 0).into(),
            (screen != 2).into(),
            if crash == 0 {
                0
            } else if screen == 2 {
                1
            } else {
                2
            },
            (pending > 0 && resumed != 0).into(),
            (!matches!(screen, 0 | 3)).into(),
            (screen == 4).into(),
        ],
        // History intent handoff, search, pagination.
        (38, &[current, incoming, search, blank, ready, more]) => vec![
            if current == 0 {
                0
            } else if incoming != 0 {
                1
            } else {
                2
            },
            search,
            if blank != 0 { 0 } else { 250 },
            (ready != 0 && more != 0).into(),
        ],
        // Stale owner callbacks never send/delete or replace the new detail.
        (39, &[event, a, b, c]) => vec![match event {
            0 => (a == 0 || b != 0).into(), // open, with optional parent
            1 if a != 0 => {
                if b != 0 {
                    2
                } else {
                    1
                }
            } // dismiss to parent or list
            2 if a != 0 => 1,               // confirm, retire both
            3 if a != 0 => {
                if b != 0 {
                    1
                } else {
                    2
                }
            } // lookup completed
            4 => (a != 0 || b == 0).into(), // avoid overwriting a newer lookup
            5 if a != 0 => {
                if b == 0 {
                    1
                } else if c == 0 {
                    2
                } else {
                    3
                }
            }
            6 if a == 0 && b != 0 => 1, // inline text upgrade
            6 if c != 0 => 2,           // metadata-only update
            7 if a != 0 => 1,           // restore incoming
            7 if b != 0 => 2,           // restore by ID
            _ => 0,
        }],
        // Empty picker routes feedback to its owner. A single target requires confirmation.
        (40, &[devices, parent, content, has_file]) => {
            let summary = match content {
                0 => 1,
                1 | 2 if has_file != 0 => 2,
                3 => 3,
                _ => 0,
            };
            vec![if devices <= 0 { -parent } else { 1 }, summary, 120]
        }
        // Resource roles for a batch summary, preserving folder-first ordering.
        (41, &[empty, images, folders, files]) => match (empty, images, folders > 0, files > 0) {
            (1, _, _, _) => vec![0],
            (_, 1, _, _) => vec![1],
            (_, _, true, true) => vec![2, 3],
            (_, _, true, false) => vec![2],
            (_, _, false, true) => vec![3],
            _ => vec![0],
        },
        // Primary actions and file item activation.
        (42, &[content, file, usable, folder]) => vec![match content {
            0 => 1,
            1 if file != 0 => 2,
            2 if usable != 0 => 3,
            3 if folder != 0 => 4,
            3 => 5,
            _ => 0,
        }],
        (42, &[directory, image]) => vec![if directory != 0 {
            0
        } else if image != 0 {
            1
        } else {
            2
        }],
        // First phase selects text vs file resolution. Second phase uses only readable files.
        (43, &[_, 0, -1, _]) => vec![1],
        (43, &[_, _, -1, _]) => vec![2],
        (43, &[_, _, 0, _]) => vec![0],
        (43, &[0, _, 1, _]) => vec![3],
        (43, &[0, _, n, images]) => vec![if n == images { 4 } else { 5 }],
        (43, &[1, _, n, persistent]) => vec![if n == persistent { 6 } else { 7 }],
        // Explicit opt-out survives a temporarily empty device list.
        (44, &[available, selected]) => vec![(available != 0 && selected != 0).into()],
        (44, &[0, devices, settings]) => vec![
            match (devices != 0, settings != 0) {
                (true, true) => 1,
                (true, false) => 2,
                (false, true) => 3,
                _ => 0,
            },
            (devices != 0).into(),
        ],
        (44, &[1, unlocked, working]) => vec![(unlocked != 0 && working == 0).into()],
        (45, &[operation, cause, same]) => backup_failure(operation, cause, same != 0),
        // Restored notice: title, count summary, settings, warning. A partial
        // commit only applied devices. Locale refresh failure kept the settings.
        (46, &[warning, added, updated, skipped, settings]) => vec![
            match warning {
                0 => 1,
                1 => 2,
                _ => 0,
            },
            (added > 0 || updated > 0 || skipped > 0).into(),
            (settings != 0 && warning != 1).into(),
            (warning >= 0).into(),
        ],
        (47, &[resend, pass, ref items @ ..]) => history_files(resend, pass != 0, items),
        (48, &[complete, partial]) => vec![if complete != 0 {
            0
        } else if partial != 0 {
            1
        } else {
            2
        }],
        (48, &[protocol]) => vec![(protocol == 0).into()],
        (52, &[previous, ref batch @ ..]) => feedback_batch(previous, batch),
        (53, _) => feedback_result(data),
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feedback_batch_never_selects_withdrawn_receipts_or_reoffers_the_latest_operation() {
        assert!(page(52, &[3, 0, 0]).is_empty());
        assert_eq!(page(52, &[4, 3, 2, 0, 4, 1, 4, 0]), [5, 4, 0, 0, -2]);
        assert_eq!(page(52, &[3, 2, 0, 3, 5, 4]), [4, 3, 1, -1, 2, 3]);
        assert_eq!(page(52, &[5, 1]), [0, 0, 1]);
        assert_eq!(page(52, &[0, 1]), [0, 0, 0]);
    }

    #[test]
    fn late_feedback_cannot_displace_a_new_batch_or_steal_unrelated_failures() {
        assert_eq!(page(53, &[0, 1, 1, 2, 4, 4]), [0, 0, 0, 4]);
        assert_eq!(page(53, &[1, 0, 1, 2, 4, 4]), [1, 0, 0, 4]);
        assert_eq!(page(53, &[1, 0, 0, 3, 4, 4]), [2, 0, 0, 4]);
        assert_eq!(page(53, &[1, 1, 0, 2, 4, 4]), [3, 0, 0, 4]);
        assert_eq!(page(53, &[1, 1, 1, 2, 4, 4]), [4, 0, 1, 5]);
        assert_eq!(page(53, &[1, 1, 1, 3, 4, 3]), [4, 1, 0, 4]);
    }

    #[test]
    fn picker_ownership_survives_late_cancel_and_reused_destinations() {
        let mut state = [1, 1, 2];
        for has_uri in [true, false] {
            assert_eq!(
                backup(&mut state, 12, true, false, true, has_uri),
                Save::Ignore
            );
        }
        assert_eq!(state, [1, 1, 0]);
        assert_eq!(backup(&mut state, 12, true, true, true, true), Save::Ignore);
        assert_eq!(backup(&mut state, 5, true, false, true, true), Save::Write);
        assert_eq!(
            backup(&mut state, 12, true, false, false, true),
            Save::Unowned
        );
        assert_eq!(
            backup(&mut state, 12, false, false, false, true),
            Save::Ignore
        );
    }

    #[test]
    fn save_picker_survives_rotation_and_cleans_late_results_once() {
        let mut picker = [1, 0, 0];
        let mut step =
            |event, pending, flag| backup(&mut picker, event, true, false, pending, flag);
        assert_eq!(step(2, true, false), Save::Ignore);
        assert_eq!(step(2, true, true), Save::Allow);
        assert_eq!(step(2, true, true), Save::Ignore);
        assert_eq!(step(3, true, false), Save::Discard);
        assert_eq!(step(3, false, false), Save::Ignore);
        assert_eq!(step(6, false, true), Save::Discard);
        assert_eq!(step(2, true, true), Save::Ignore);
        assert_eq!(step(3, false, true), Save::Ignore);
        assert_eq!(step(5, false, true), Save::Late);
        assert_eq!(step(5, false, true), Save::Interrupted);
        assert_eq!(picker, [1, 0, 0]);
    }

    #[test]
    fn cancel_and_close_honor_actual_launch_and_in_flight_writes() {
        for active in [false, true] {
            for working in [false, true] {
                for launched in [0, 1] {
                    let mut state = [1, launched, 0];
                    let cancel = backup(&mut state, 4, active, working, true, false);
                    if active && !working {
                        assert_eq!(cancel, Save::Discard);
                        assert_eq!(state, [1, 0, launched]);
                        assert_eq!(
                            backup(&mut state, 5, true, false, false, false),
                            Save::Ignore
                        );
                        assert_eq!(state, [1, 0, 0]);
                    } else {
                        assert_eq!(cancel, Save::Ignore);
                        assert_eq!(state, [1, launched, 0]);
                        assert_eq!(
                            backup(&mut state, 5, active, working, true, true),
                            Save::Ignore
                        );
                    }
                    backup(&mut state, 10, false, working, true, true);
                    assert_eq!(state, [1, 0, 0]);
                }
            }
        }
        let mut state = [1, 1, 0];
        assert_eq!(backup(&mut state, 5, true, false, true, true), Save::Write);
        assert_eq!(backup(&mut state, 3, true, true, true, false), Save::Ignore);
        assert_eq!(backup(&mut state, 5, true, true, true, false), Save::Ignore);
        assert_eq!(backup(&mut state, 6, true, true, true, false), Save::Allow);
        assert_eq!(state, [0, 0, 0]);
    }

    #[test]
    fn directional_transfer_display_and_empty_plans() {
        assert_eq!(transfer_plan(0, 0, -1, 0, 0), [1, 12, 1]);
        assert_eq!(transfer_plan(0, 1, -2, 0, 0), [0, 15, 0]);
        assert_eq!(transfer_plan(0, 0, -3, 0, 0), [2, 15, 2]);
        assert_eq!(transfer_plan(1, 0, 0, 0, 0), [3, 12, 3]);
        assert_eq!(transfer_plan(1, 1, 0, 0, 0), [4, 9, 4]);
        assert_eq!(transfer_plan(1, 0, 2, 1, 1), [-1, 1, 1]);
        assert_eq!(transfer_plan(1, 1, 1, 0, 1), [-1, 2, 0]);
        assert_eq!(transfer_plan(1, 1, 1, 0, 0), [-1, 0, 0]);
        assert_eq!(transfer_plan(5, 0, 1, 0, 0), [0, 0, 1]);
        assert_eq!(transfer_plan(5, 1, 0, 0, 0), [0, 1, 0]);
    }

    #[test]
    fn backup_summary_and_terminal_failures_preserve_retryable_input() {
        assert_eq!(page(44, &[1, -1]), [1]);
        assert_eq!(page(44, &[0, 1]), [0]);
        assert_eq!(page(44, &[1, 0]), [0]);
        assert_eq!(page(44, &[0, 0, 1]), [3, 0]);
        assert_eq!(page(44, &[0, 1, 1]), [1, 1]);
        assert_eq!(page(44, &[1, 1, 1]), [0]);
        assert_eq!(page(44, &[1, 1, 0]), [1]);
        assert_eq!(page(46, &[0, 0, 2, 0, 1]), [1, 1, 1, 1]);
        assert_eq!(page(46, &[1, 1, 0, 0, 1]), [2, 1, 0, 1]);
        assert_eq!(page(46, &[-1, 0, 0, 0, 1]), [0, 0, 1, 0]);
        for owner in 0..=1 {
            assert_eq!(page(45, &[1, 3, owner]), [2, owner]);
            assert_eq!(page(45, &[3, 4, owner]), [7, 0]);
            assert_eq!(page(45, &[3, 1, owner]), [4, owner * 2]);
            assert_eq!(page(45, &[3, 0, owner]), [6, owner * 2]);
            assert_eq!(page(45, &[4, 5, owner]), [8, 0]);
        }
    }

    #[test]
    fn only_eligible_history_files_are_probed_and_unreadable_items_are_dropped() {
        assert_eq!(page(47, &[0, 0, 0, 3, 2, 2, 3, 2]), [0, 2, 3, 5]);
        assert_eq!(page(47, &[0, 1, 31, 30, 14, 2, 4]), [4, 1, 2]);
        assert_eq!(page(47, &[1, 1, 31, 30, 14, 2, 4]), [7, 1, 2]);
        assert_eq!(page(47, &[1, 1, 31, 30, 2, 22, 4]), [6, 1, 3]);
        assert_eq!(page(47, &[0, 1, 3, 2, 22]), [3, 2]);
        assert_eq!(page(47, &[1, 1]), [0]);
        assert_eq!(page(48, &[0, 1]), [1]);
        assert_eq!(page(48, &[1, 0]), [0]);
        assert_eq!(page(48, &[1]), [0]);
        assert_eq!(page(48, &[0]), [1]);
    }

    #[test]
    fn transfer_failure_and_feedback_precedence() {
        assert_eq!(transfer_plan(6, 0, -1, -1, 401), [11, 0, 5]);
        assert_eq!(transfer_plan(6, 1, -1, -1, 403), [10, 1, 6]);
        for (reason, kind) in [6, 6, 5, 6, 6, 6, 5, 6, 7, 6].into_iter().enumerate() {
            assert_eq!(transfer_plan(2, 0, reason as i32, -1, 0), [kind, 0, 5]);
        }
        for (reason, kind) in [8, 8, 9].into_iter().enumerate() {
            assert_eq!(transfer_plan(2, 0, -1, reason as i32, 0), [kind, 0, 5]);
        }
        assert_eq!(transfer_plan(2, 1, -1, -1, 1), [10, 1, 6]);
        assert_eq!(transfer_plan(2, 1, -1, -1, 0), [11, 0, 6]);
        assert_eq!(transfer_plan(3, 0, 1, 0, 1)[0], 1);
        assert_eq!(transfer_plan(3, 0, 1, 1, 1)[0], 2);
        assert_eq!(transfer_plan(3, 0, 1, 1, 0)[0], 0);
        assert_eq!(transfer_plan(4, 0, 2, 0, 0), [3, 1, 0]);
        assert_eq!(transfer_plan(4, 0, 2, 1, 0), [3, 2, 0]);
    }

    #[test]
    fn overlays_retain_backup_and_consume_intents_only_on_active_history() {
        assert_eq!(page(37, &[2, 1, 1, 2, 1]), [1, 1, 0, 1, 1, 1, 0]);
        assert_eq!(page(37, &[1, 1, 1, 2, 0]), [2, 1, 1, 2, 0, 1, 0]);
        assert_eq!(page(37, &[0, 0, 0, 0, 1]), [0, 0, 1, 0, 0, 0, 0]);
        assert_eq!(page(38, &[0, 1, 1, 0, 1, 1]), [0, 1, 250, 1]);
        assert_eq!(page(38, &[1, 1, 0, 1, 0, 1]), [1, 0, 0, 0]);
    }

    #[test]
    fn stale_history_events_never_dispatch_or_evict_a_newer_detail() {
        for event in [1, 2, 3, 5] {
            assert_eq!(page(39, &[event, 0, 1, 1]), [0]);
        }
        assert_eq!(page(39, &[1, 1, 1, 0]), [2]);
        assert_eq!(page(39, &[2, 1, 1, 0]), [1]);
        assert_eq!(page(39, &[4, 0, 1, 0]), [0]);
        assert_eq!(page(39, &[6, 1, 0, 1]), [2]);
        assert_eq!(page(39, &[6, 0, 1, 1]), [1]);
        assert_eq!(page(39, &[7, 1, 1, 0]), [1]);
    }

    #[test]
    fn resend_summary_and_batch_delivery() {
        assert_eq!(page(40, &[0, 1, 0, 0]), [-1, 1, 120]);
        assert_eq!(page(40, &[1, 0, 1, 0]), [1, 0, 120]);
        assert_eq!(page(40, &[2, 0, 2, 1]), [1, 2, 120]);
        assert_eq!(page(41, &[0, 0, 1, 1]), [2, 3]);
        assert_eq!(page(41, &[0, 1, 0, 4]), [1]);
        assert_eq!(page(42, &[2, 1, 0, 0]), [0]);
        assert_eq!(page(42, &[3, 1, 1, 0]), [5]);
        assert_eq!(page(43, &[1, 0, -1, 0]), [1]);
        assert_eq!(page(43, &[1, 3, -1, 0]), [2]);
        assert_eq!(page(43, &[1, 3, 0, 0]), [0]);
        assert_eq!(page(43, &[1, 3, 3, 3]), [6]);
        assert_eq!(page(43, &[1, 3, 3, 2]), [7]);
        assert_eq!(page(43, &[0, 3, 1, 1]), [3]);
        assert_eq!(page(43, &[0, 3, 2, 2]), [4]);
        assert_eq!(page(43, &[0, 3, 2, 1]), [5]);
    }
}

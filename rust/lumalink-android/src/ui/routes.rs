//! Android's SavedState owns device identifiers and pending requests. Only the
//! route kind crosses JNI. Opening one overlay replaces an existing instance and
//! never nests a second pair of history/diagnostics over the working screen.
use jni::{
    JNIEnv,
    objects::JObject,
    sys::{jfloat, jint},
};

// Shared with AppRoute.kt. The order is part of the wire format, not enum ordinals.
const PAGE: i32 = 0;
const BACKUP: i32 = 1;
const CERTIFICATE: i32 = 2;
const HISTORY: i32 = 3;
const DIAGNOSTICS: i32 = 4;
const BASE: i32 = 5;
const DEPTH: i32 = 7;
const BACK: i32 = 0;
const HOME: i32 = 0;
const RETURN: i32 = 1;
const SETTINGS: i32 = 2;
const DEVICE_SETTINGS: i32 = 3;
const COVER_HISTORY: i32 = 4;
const COVER_DIAGNOSTICS: i32 = 5;
const CURRENT: i32 = 6;

fn parent(source: i32, opening: i32) -> i32 {
    match (source, opening) {
        (BASE, DEPTH) => 0,
        (BACKUP | CERTIFICATE, DEPTH) => 2,
        (_, DEPTH) => 1,
        (BACKUP, BACK) => SETTINGS,
        (CERTIFICATE, BACK) => DEVICE_SETTINGS,
        (HISTORY, BACK | HISTORY) | (DIAGNOSTICS, BACK | DIAGNOSTICS) => RETURN,
        (HISTORY, DIAGNOSTICS) => COVER_HISTORY,
        (DIAGNOSTICS, HISTORY) => COVER_DIAGNOSTICS,
        (BASE | PAGE | BACKUP | CERTIFICATE, HISTORY | DIAGNOSTICS) => CURRENT,
        _ => HOME,
    }
}

// Saveable route tags occupy one nibble each, with the visible screen at
// the low end. Only the original working page and two overlays can coexist.
// JVM retains all identifiers, queries and saved-state values.
const STACK: i32 = 1 << 12;
const SETTINGS_PAGE: i32 = 1;
const BACKUP_FROM_HOME: i32 = 2;
const BACKUP_FROM_SETTINGS: i32 = 3;
const DEVICE: i32 = 5;
const DETAIL: i32 = 6;
const COMPOSE: i32 = 7;
const SYNC: i32 = 8;
const LOG: i32 = 9;
const DIAG: i32 = 10;

fn tag(page: i32) -> i32 {
    match page {
        HOME => BASE,
        BACKUP_FROM_SETTINGS => BACKUP,
        DETAIL => CERTIFICATE,
        LOG => HISTORY,
        DIAG => DIAGNOSTICS,
        _ => PAGE,
    }
}

fn working(mut path: i32) -> i32 {
    while matches!(path & 15, LOG | DIAG) {
        path >>= 4;
    }
    path & 15
}

fn transition(path: i32, opening: i32) -> i32 {
    let top = path & 15;
    if opening == DEPTH {
        let base = working(path);
        return parent(tag(base), DEPTH)
            + i32::from(matches!(top, LOG | DIAG))
            + i32::from(matches!((path >> 4) & 15, LOG | DIAG));
    }
    let owner = match parent(tag(top), opening) {
        RETURN => path >> 4,
        SETTINGS => SETTINGS_PAGE,
        DEVICE_SETTINGS => DEVICE,
        COVER_HISTORY => working(path) << 4 | LOG,
        COVER_DIAGNOSTICS => working(path) << 4 | DIAG,
        CURRENT => path,
        _ => HOME,
    };
    match opening {
        HISTORY => owner << 4 | LOG,
        DIAGNOSTICS => owner << 4 | DIAG,
        _ => owner,
    }
}

// Restore arbitrary-length legacy stacks in one pass. Unknown layers are
// ignored. Return only the index of the last live, unconsumed request.
pub(super) fn restore(keys: &[i32]) -> Vec<i32> {
    let mut path = keys
        .first()
        .copied()
        .filter(|key| (0..=SYNC).contains(key))
        .unwrap_or(HOME);
    let mut request = -1;
    for (index, &layer) in keys.iter().enumerate().skip(1) {
        if !matches!(layer, LOG | DIAG) {
            continue;
        }
        path = transition(path, tag(layer));
        request = index as i32;
    }
    vec![path, request]
}

pub(crate) fn screen(path: i32) -> (i32, i32) {
    let path = path & (STACK - 1);
    let kind = match path & 15 {
        HOME => 0,
        BACKUP_FROM_HOME | BACKUP_FROM_SETTINGS => 1,
        DIAG => 2,
        COMPOSE => 3,
        SYNC => 4,
        _ => 5,
    };
    (
        kind,
        i32::from(matches!(
            working(path),
            BACKUP_FROM_HOME | BACKUP_FROM_SETTINGS
        )),
    )
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_ui_rust_RustUi_navigate(
    _: JNIEnv,
    _: JObject,
    source: jint,
    opening: jint,
) -> jint {
    if (STACK..2 * STACK).contains(&source) {
        transition(source & (STACK - 1), opening)
    } else {
        parent(source, opening)
    }
}

#[test]
fn route_stack_preserves_only_the_visible_request_and_the_original_page() {
    for page in 0..=SYNC {
        let depth = transition(page, DEPTH);
        let mut keys = vec![page];
        for index in 1..=100 {
            keys.push(if index % 2 == 0 { DIAG } else { LOG });
            let plan = restore(&keys);
            assert_eq!(plan[1], index);
            assert_eq!(working(plan[0]), page);
            assert_eq!(transition(plan[0], DEPTH), depth + index.min(2));
            assert_eq!(
                transition(transition(plan[0], BACK), DEPTH),
                depth + index.min(2) - 1
            );
            assert_eq!(screen(plan[0]).1, i32::from(matches!(page, 2 | 3)));
        }
    }
    assert_eq!(restore(&[]), [HOME, -1]);
    assert_eq!(restore(&[-1, LOG, LOG, -1, 6]), [LOG, 2]);
    assert_eq!(transition(DETAIL, BACK), DEVICE);
    assert_eq!(transition(BACKUP_FROM_SETTINGS, BACK), SETTINGS_PAGE);
    assert_eq!(transition(BACKUP_FROM_HOME, BACK), HOME);
    assert_eq!(screen(SYNC), (4, 0));
    assert_eq!(screen(transition(SYNC, DIAGNOSTICS)), (2, 0));
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_ui_rust_RustUi_easing(
    _: JNIEnv,
    _: JObject,
    fraction: jfloat,
) -> jfloat {
    super::ease(fraction.clamp(0., 1.) * 210.)
}

#[test]
fn returning_and_replacing_overlays_never_replay_the_other_query() {
    for (tag, depth) in [
        (BASE, 0),
        (PAGE, 1),
        (BACKUP, 2),
        (CERTIFICATE, 2),
        (HISTORY, 1),
        (DIAGNOSTICS, 1),
    ] {
        assert_eq!(parent(tag, DEPTH), depth);
    }
    for page in [BASE, PAGE, BACKUP, CERTIFICATE] {
        assert_eq!(parent(page, HISTORY), CURRENT);
        assert_eq!(parent(page, DIAGNOSTICS), CURRENT);
    }
    for overlay in [HISTORY, DIAGNOSTICS] {
        assert_eq!(parent(overlay, BACK), RETURN);
        assert_eq!(parent(overlay, overlay), RETURN);
    }
    assert_eq!(parent(HISTORY, DIAGNOSTICS), COVER_HISTORY);
    assert_eq!(parent(DIAGNOSTICS, HISTORY), COVER_DIAGNOSTICS);
    assert_eq!(parent(BACKUP, BACK), SETTINGS);
    assert_eq!(parent(CERTIFICATE, BACK), DEVICE_SETTINGS);
    assert_eq!(parent(PAGE, BACK), HOME);
}

/// A route update, device-store transition or lifecycle event binds the whole
/// window at once. Transfer progress alone does not change this plan.
pub(super) fn window(input: &[i32]) -> Vec<i32> {
    let &[
        path,
        crash,
        pending,
        resumed,
        devices,
        sync_peer,
        first_frame,
    ] = input
    else {
        return vec![];
    };
    let (active, base) = screen(path);
    let mut plan = crate::workflow::page(37, &[active, base, crash, pending, resumed]);
    plan.push(match (active, devices) {
        (0, -1) => 0,         // waiting for the device store
        (0, n) if n > 0 => 1, // interactive home cards
        _ => 2,
    });
    plan.push(i32::from(active == 4 && sync_peer != 0 && devices > 0));
    // A covered backup still belongs to its original caller. A new backup
    // from the other entry point must not inherit its editor or picker.
    plan.push(if base != 0 { working(path) } else { 0 });
    plan.push(if first_frame == 0 {
        0
    } else if devices < 0 {
        1 // refresh translated system tiles only
    } else {
        2 // also reconcile launcher shortcuts, including a valid empty store
    });
    plan.push(if plan[6] != 0 { 76 } else { 0 });
    plan
}

/// Android's saved-state transaction is shared between all screens. Keep
/// active editors first and decline oversized drafts without truncating them.
/// No text, selection, device id or editor reference crosses JNI.
pub(super) fn drafts(lengths: &[i32]) -> Vec<i32> {
    let mut remaining = 128 * 1024;
    lengths
        .iter()
        .map(|&n| {
            if n <= 0 {
                0
            } else if n > remaining {
                -1
            } else {
                remaining -= n;
                1
            }
        })
        .collect()
}

#[test]
fn window_never_binds_a_covered_or_missing_clipboard_peer() {
    let sync = window(&[SYNC, 0, 4, 1, 2, 1, 1]);
    assert_eq!(&sync[4..], &[1, 1, 1, 2, 1, 0, 2, 76]);
    assert_eq!(window(&[SYNC, 0, 4, 0, 2, 1, 0])[4], 0);
    assert_eq!(window(&[SYNC, 0, 0, 1, 0, 1, 0])[8], 0);
    assert_eq!(window(&[SYNC, 0, 0, 1, 2, 0, 0])[8], 0);
    assert_eq!(
        window(&[transition(SYNC, DIAGNOSTICS), 1, 0, 1, 2, 1, 0])[8],
        0
    );
    assert_eq!(
        window(&[transition(BACKUP_FROM_SETTINGS, HISTORY), 0, 0, 1, 2, 1, 0])[0],
        1
    );
    for (count, expected) in [(-2, 2), (-1, 0), (0, 2), (1, 1)] {
        assert_eq!(window(&[HOME, 0, 0, 0, count, 0, 0])[7], expected);
    }
}

#[test]
fn backup_sessions_and_system_shortcuts_follow_their_own_lifetimes() {
    for page in 0..=SYNC {
        for path in [
            page,
            transition(page, HISTORY),
            transition(transition(page, DIAGNOSTICS), HISTORY),
        ] {
            let owner = if matches!(page, BACKUP_FROM_HOME | BACKUP_FROM_SETTINGS) {
                page
            } else {
                0
            };
            for (ready, size, effects) in [(0, 3, 0), (1, -2, 1), (1, -1, 1), (1, 0, 2), (1, 2, 2)]
            {
                let plan = window(&[path, 0, 0, 1, size, 0, ready]);
                assert_eq!(plan[9], owner);
                assert_eq!(plan[10], effects);
                assert_eq!(plan[11], if path == SYNC { 76 } else { 0 });
            }
        }
    }
}

#[test]
fn drafts_skip_large_payloads_without_splitting_utf16_units() {
    assert_eq!(
        drafts(&[0, 131073, 2, 131071, 131070, 1]),
        [0, -1, 1, -1, 1, -1]
    );
    assert_eq!(drafts(&[131072, 0, 1]), [1, 0, -1]);
}

/// Each launch gets its own ActivityResultRegistry key, including the fallback.
/// Persist only [last key, mode, attempt] with the recipient and diagnostic ids.
pub(super) fn home_picker(args: &[i32]) -> Vec<i32> {
    const IGNORE: i32 = 0;
    const LAUNCH: i32 = 1;
    const REBIND: i32 = 2;
    const FAILED: i32 = 3;
    const CANCEL: i32 = 4;
    const FILES: i32 = 5;
    const FOLDER: i32 = 6;
    let &[serial, mode, attempt, event, value] = args else {
        return vec![];
    };
    // Document, content, pinned package, photo, directory, media content.
    // Never fall back to another app for a pinned package.
    let contract = |mode, attempt| match (mode, attempt) {
        (0..=4, 0) => mode,
        (0, 1) => 1,
        (1, 1) => 0,
        (3, 1) => 5,
        _ => -1,
    };
    let current = contract(mode, attempt);
    let active = serial > 0 && current >= 0;
    let idle = |action| vec![serial.max(0), -1, 0, action, -1];
    let begin = |kind, retry| {
        let next = contract(kind, retry);
        match serial.checked_add(1) {
            Some(key) if key > 0 && next >= 0 => vec![key, kind, retry, LAUNCH, next],
            _ => idle(FAILED),
        }
    };
    match event {
        0 if active && value != 0 => vec![serial, mode, attempt, REBIND, current],
        0 => idle(IGNORE),
        1 if !active && (0..=4).contains(&value) => begin(value, 0),
        2 if active && serial == value && attempt == 0 => begin(mode, 1),
        2 if active && serial == value => idle(FAILED),
        3 if active && serial == value => idle(CANCEL),
        4 if active && serial == value => idle(if current == 4 { FOLDER } else { FILES }),
        _ if active => vec![serial, mode, attempt, IGNORE, current],
        _ => idle(IGNORE),
    }
}

#[test]
fn picker_ignores_out_of_order_results_across_recreation_fallback_and_cancellation() {
    for mode in 0..=4 {
        assert_eq!(home_picker(&[0, -1, 0, 1, mode]), [1, mode, 0, 1, mode]);
        assert_eq!(home_picker(&[1, mode, 0, 1, 1]), [1, mode, 0, 0, mode]);
        assert_eq!(home_picker(&[1, mode, 0, 0, 0]), [1, -1, 0, 0, -1]);
        assert_eq!(home_picker(&[1, mode, 0, 0, 1]), [1, mode, 0, 2, mode]);
        assert_eq!(home_picker(&[1, mode, 0, 3, 1]), [1, -1, 0, 4, -1]);
        assert_eq!(home_picker(&[1, -1, 0, 1, mode]), [2, mode, 0, 1, mode]);
        for event in 2..=4 {
            assert_eq!(home_picker(&[2, mode, 0, event, 1]), [2, mode, 0, 0, mode]);
        }
        assert_eq!(
            home_picker(&[2, mode, 0, 4, 2])[3],
            if mode == 4 { 6 } else { 5 }
        );
        assert_eq!(home_picker(&[2, -1, 0, 4, 2])[3], 0);
        let fallback = home_picker(&[1, mode, 0, 2, 1]);
        if matches!(mode, 2 | 4) {
            assert_eq!(fallback, [1, -1, 0, 3, -1]);
        } else {
            let target = [1, 0, -1, 5][mode as usize];
            assert_eq!(fallback, [2, mode, 1, 1, target]);
            assert_eq!(home_picker(&[2, mode, 1, 4, 1]), [2, mode, 1, 0, target]);
            assert_eq!(home_picker(&[2, mode, 1, 0, 1]), [2, mode, 1, 2, target]);
            assert_eq!(home_picker(&[2, mode, 1, 2, 2]), [2, -1, 0, 3, -1]);
        }
    }
    assert_eq!(home_picker(&[i32::MAX, -1, 0, 1, 1])[3], 3);
}

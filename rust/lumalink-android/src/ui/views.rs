//! The host binds localized resources and OS callbacks to the nodes below.
//! No device IDs, file names, clipboard contents or search strings cross here.
use jni::{
    JNIEnv,
    objects::{JIntArray, JObject},
    sys::{jint, jintArray},
};
use std::{collections::HashMap, ptr};

const LOADING: i32 = 0;
const FAILED: i32 = 1;
const EMPTY: i32 = 2;
const CONTENT: i32 = 3;

pub(super) fn home(input: &[i32]) -> Vec<i32> {
    if let [base @ .., seeds, selected, dynamic] = input
        && base.len() == 8
        && (1..=256).contains(seeds)
    {
        let mut nodes = home(base);
        nodes.insert(10, nodes.len() as i32 - 10);
        // -1 selects Android's palette. Update the selected marker and
        // disabled role together, including when system colors are active.
        if nodes[4] != 0 {
            nodes.extend([-1, i32::from(*dynamic != 0)]);
        }
        for seed in 0..*seeds {
            nodes.extend([seed, i32::from(*dynamic == 0 && seed == *selected)]);
        }
        return nodes;
    }
    let [
        devices,
        pending,
        width,
        scale,
        feedback,
        palette,
        canvas,
        sdk,
    ] = *input
    else {
        return vec![];
    };
    let body = match devices {
        -2 => FAILED,
        -1 => LOADING,
        0 => EMPTY,
        _ => CONTENT,
    };
    // The header actions and overflow entries are independent. A palette
    // already on screen keeps its anchor while a transfer ends.
    let direct = width as i64 * 1000 >= 276000 + 84 * i64::from(scale);
    let themes = feedback == 0 || palette != 0 || width >= 500;
    let panel = canvas != 0 && feedback == 0;
    let mut nodes = vec![
        body,
        i32::from(themes),
        i32::from(panel),
        i32::from(direct),
        i32::from(sdk >= 31),
        if devices >= 0 { 58 } else { 0 },
        12,
        8,
        88,
        12,
    ];
    nodes.push(0); // settings
    if devices > 1 {
        nodes.push(1); // sort
    }
    nodes.push(2); // history
    if pending > 0 {
        nodes.push(3); // pending copies
    }
    nodes.push(4); // about
    nodes
}

fn settings(input: &[i32]) -> Vec<i32> {
    let [sdk, notifications] = *input else {
        return vec![];
    };
    // SettingsSection and Setting order in SettingsScreen. Emit contiguous
    // [section, count, rows...] groups so hidden rows leave no divider.
    let mut tree = vec![16, 8];
    let mut group = |id, children: &[i32]| {
        tree.push(id);
        let begin = tree.len();
        tree.push(0);
        for &row in children {
            let visible = match row {
                9 => sdk >= 33 && notifications == 0, // notification permission
                12 => sdk >= 31,                      // dynamic palette
                _ => true,
            };
            if visible {
                tree.push(row);
                tree[begin] += 1;
            }
        }
    };
    group(0, &[0, 1]); // local identity and backup
    group(1, &[2, 3, 4]); // shortcuts, tiles and pull gesture
    group(2, &[5, 6, 7]); // save directories and picker
    group(3, &[8, 9]); // routing
    group(4, &[10, 11, 12]); // language and theme
    group(5, &[13, 14, 15]); // history and retention
    group(6, &[16, 17]); // log level and diagnostics
    tree
}

const PINNED: i32 = i32::MIN;
const LOADER: i32 = PINNED + 1;
const END: i32 = PINNED + 2;

fn history(input: &[i32]) -> Vec<i32> {
    let [loading, failed, expanded, more, fetching, dates @ ..] = input else {
        return vec![];
    };
    let mode = match (*loading != 0, *failed != 0, dates.is_empty()) {
        (true, _, _) => LOADING,
        (_, true, true) => FAILED,
        (_, _, true) => EMPTY,
        _ => CONTENT,
    };
    let mut nodes = vec![mode, 12, 8, 24, 10, 0];
    if mode != CONTENT {
        return nodes;
    }
    // Date IDs are assigned by Android's local calendar. Preserve encounter
    // order even when a paged append interleaves records. Negative IDs are
    // pinned. Collapse only removes those rows; their count remains stable.
    let mut by_date = HashMap::new();
    let mut sections = Vec::<Vec<i32>>::new();
    for (i, &bucket) in dates.iter().enumerate() {
        let row = i as i32;
        if bucket < 0 {
            if nodes[5] == 0 {
                nodes.push(PINNED)
            }
            nodes[5] += 1;
            if *expanded != 0 {
                nodes.push(row)
            }
        } else {
            let section = by_date.entry(bucket).or_insert_with(|| {
                sections.push(vec![!bucket]);
                sections.len() - 1
            });
            sections[*section].push(row);
        }
    }
    nodes.extend(sections.into_iter().flatten());
    if *fetching != 0 {
        nodes.push(LOADER)
    } else if *more == 0 {
        nodes.push(END)
    }
    nodes
}

pub(super) fn entry(input: &[i32]) -> Vec<i32> {
    let [kind, files, total, folder, share] = *input else {
        return vec![];
    };
    // Leading art, title lines, summary, disclosure and inline preview.
    // Text -> text preview. Image -> platform thumbnail. Batch -> file rows.
    let mut nodes = match kind {
        0 => vec![40, 22, 1, 0, 0, 3, 0, 0],
        1 => vec![52, 26, 2, 1, 0, 0, 0, 0],
        2 => vec![60, 26, 2, 1, 0, 0, 0, 0],
        3 => vec![48, 24, 1, 1, 1, 0, files.clamp(0, 5), i32::from(total > 5)],
        _ => return vec![],
    };
    // Popup actions. Batch already opens details as its primary item.
    nodes.push(0);
    if kind != 3 {
        nodes.push(1)
    }
    if folder != 0 {
        nodes.push(2)
    }
    if share != 0 {
        nodes.push(3)
    }
    nodes.extend([4, 5, 6, 7]); // resend, pin, divider, delete
    nodes
}

pub(super) fn device(input: &[i32]) -> Vec<i32> {
    let [
        busy,
        transferring,
        copy,
        paste,
        files,
        available,
        background,
        selected,
        retrying,
        connected,
    ] = *input
    else {
        return vec![];
    };
    let clipboard = busy == 0;
    let transfer = clipboard && transferring == 0;
    let state = match (available, selected, connected, retrying, background) {
        (0, ..) => 0,
        (_, 1, 1, ..) => 1,
        (_, 1, _, 1, _) => 2,
        (_, 1, ..) => 3,
        (_, _, _, _, 1) => 4,
        _ => 5,
    };
    let mut nodes = vec![
        i32::from(clipboard),
        i32::from(transfer),
        state,
        if state == 0 {
            0
        } else if background != 0 {
            4
        } else if selected != 0 && retrying != 0 {
            2
        } else {
            state
        },
    ];
    // Open, compose, menu, reconnect, connect, copy, push, choose files.
    nodes.extend([0, 1, 2]);
    if available != 0 && background == 0 {
        if selected != 0 && retrying != 0 {
            nodes.push(3);
        }
        nodes.push(4);
    }
    for (role, visible) in [(5, copy), (6, paste), (7, files)] {
        if visible != 0 {
            nodes.push(role)
        }
    }
    nodes
}

fn commands(input: &[i32]) -> Vec<i32> {
    let [has_files, clipboard, transfer] = *input else {
        return vec![];
    };
    // Dialog width, corner radius, minimum row height, then (role << 1 | enabled).
    // Native and accessible rendering must agree on every command.
    let mut menu = vec![360, 28, 52];
    for (role, enabled) in [
        (0, transfer),
        (1, transfer),
        (2, clipboard),
        (3, clipboard),
        (4, 1),
        (5, 1),
        (6, 1),
    ] {
        if role >= 2 || has_files != 0 {
            menu.push(role * 2 + i32::from(enabled != 0));
        }
    }
    menu
}

// Route 81 is shared by the header, Android input lane, permission sheet and
// native timeline. No peer ID, session key, draft, image or clipboard payload
// crosses JNI. A permission change may disarm a service, never start one.
fn sync_surface(input: &[i32]) -> Vec<i32> {
    let &[
        phase,
        current,
        background,
        connected,
        notify,
        pending,
        busy,
        diagnostic,
    ] = input
    else {
        return vec![];
    };
    if !(0..=6).contains(&phase) || input[1..].iter().any(|&v| !matches!(v, 0 | 1)) {
        return vec![];
    }
    let foreground = current != 0;
    let running = matches!(phase, 0..=3);
    let can_send = foreground && running && busy == 0;
    let can_stop = background != 0;
    let enabled = foreground && (can_stop || running && pending == 0);
    let revoked = can_stop && notify == 0;
    let tint = match phase {
        2 => 1,         // live
        0 | 1 | 3 => 2, // joining
        4 => 0,         // paused
        _ => 3,         // closed or closing
    };
    let link = match (can_stop, revoked, connected) {
        (_, true, _) => 3,
        (true, _, 1) => 2,
        (true, _, _) => 1,
        _ => 0,
    };
    let actions = i32::from(foreground && phase != 5)
        | (i32::from(foreground && diagnostic != 0) << 1)
        | (i32::from(foreground && running) << 2)
        | (i32::from(can_send) << 3)
        | (i32::from(enabled) << 4)
        | (i32::from(revoked) << 5);
    vec![1, tint, link, actions]
}

#[cfg(test)]
#[test]
fn sync_header_and_commands_follow_the_live_route_and_notification_access() {
    for phase in 0..=6 {
        for bits in 0..128 {
            let input = [
                phase,
                bits & 1,
                (bits >> 1) & 1,
                (bits >> 2) & 1,
                (bits >> 3) & 1,
                (bits >> 4) & 1,
                (bits >> 5) & 1,
                (bits >> 6) & 1,
            ];
            let result = sync_surface(&input);
            let mask = result[3];
            assert_eq!(result[0], 1);
            assert_eq!(mask & 8 != 0, phase < 4 && input[1] == 1 && input[6] == 0);
            assert_eq!(mask & 32 != 0, input[2] == 1 && input[4] == 0);
            assert_eq!(result[2] == 2, input[2..5] == [1, 1, 1]);
            if input[1] == 0 {
                assert_eq!(mask & 31, 0);
            }
            if input[2] == 0 && input[5] == 1 {
                assert_eq!(mask & 16, 0);
            }
        }
    }
    assert!(sync_surface(&[7, 0, 0, 0, 0, 0, 0, 0]).is_empty());
    assert!(sync_surface(&[2, 1, 1, 5, 0, 0, 0, 0]).is_empty());
    assert!(sync_surface(&[2]).is_empty());
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_ui_rust_RustUi_page(
    env: JNIEnv,
    _: JObject,
    kind: jint,
    state: JIntArray,
) -> jintArray {
    let Ok(n @ 0..=2_000_005) = env.get_array_length(&state) else {
        return ptr::null_mut();
    };
    let mut input = vec![0; n as usize];
    if env.get_int_array_region(&state, 0, &mut input).is_err() {
        return ptr::null_mut();
    }
    let nodes = match kind {
        0 => home(&input),
        1 => settings(&input),
        2 => history(&input),
        3 => entry(&input),
        4 => device(&input),
        6 => commands(&input),
        7..=23 => super::pages::build(kind, &input),
        24..=36 | 51 => super::sheets::build(kind, &input),
        37 if input.len() == 4 => {
            let (screen, base) = super::routes::screen(input[0]);
            crate::workflow::page(kind, &[screen, base, input[1], input[2], input[3]])
        }
        37..=48 | 52..=53 => crate::workflow::page(kind, &input),
        54 => super::routes::restore(&input),
        55 => super::home::scene(&input),
        56 => super::lists::cards(&input),
        57 => super::lists::timeline(&input),
        58 => super::overlays::shortcut(&input),
        59 => super::overlays::share(&input),
        60 => super::forms::settings(&input),
        61 => super::routes::home_picker(&input),
        62 => super::routes::window(&input),
        63 => super::routes::drafts(&input),
        64 => super::device::certificate(&input),
        65 => super::device::sort(&input),
        66 => super::lists::feed(&input),
        67 => super::overlays::history(&input),
        68 => super::lists::transcript(&input),
        69 => super::overlays::bubble(&input),
        70 => super::lists::composer(&input),
        71 => super::diagnostics::screen(&input),
        72 => super::backup::screen(&input),
        73 => super::home::transfers(&input),
        74 => super::device::draft(&input),
        75 => super::lists::details(&input),
        76 => super::forms::prompt(&input),
        77 => super::forms::editors(&input),
        78 => super::lists::history_controls(&input),
        79 => super::forms::preferences(&input),
        80 => super::widgets::home_frame(&input),
        81 => sync_surface(&input),
        49 => super::palette::scheme(&input),
        50 => super::palette::theme(&input),
        // Size and line height in sp, font weight, tracking in hundredths
        // of an sp. Android applies its nonlinear accessibility scale.
        5 => [
            [11, 16, 500, 35],
            [12, 16, 500, 30],
            [14, 20, 550, 12],
            [12, 17, 400, 25],
            [14, 21, 400, 16],
            [16, 24, 400, 20],
            [14, 20, 550, 8],
            [16, 24, 550, 10],
            [22, 28, 550, 0],
            [24, 32, 500, 0],
        ]
        .concat(),
        _ => return ptr::null_mut(),
    };
    let Ok(result) = env.new_int_array(nodes.len() as i32) else {
        return ptr::null_mut();
    };
    if env.set_int_array_region(&result, 0, &nodes).is_err() {
        return ptr::null_mut();
    }
    result.into_raw()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_menu_and_palette_share_one_snapshot_and_select_at_most_one_theme() {
        for sdk in [30, 31, 36] {
            for dynamic in [0, 1] {
                for selected in 0..18 {
                    let p = home(&[3, 1, 360, 1000, 1, 1, 1, sdk, 18, selected, dynamic]);
                    assert_eq!(&p[10..16], &[5, 0, 1, 2, 3, 4]);
                    let active: Vec<_> = p[16..]
                        .chunks_exact(2)
                        .filter(|row| row[1] != 0)
                        .map(|row| row[0])
                        .collect();
                    assert_eq!(
                        active,
                        if dynamic == 0 {
                            vec![selected]
                        } else if sdk >= 31 {
                            vec![-1]
                        } else {
                            vec![]
                        }
                    );
                }
            }
        }
    }

    #[test]
    fn home_header_keeps_more_and_live_palette_reachable() {
        for (devices, expected) in [
            (-2, FAILED),
            (-1, LOADING),
            (0, EMPTY),
            (1, CONTENT),
            (5, CONTENT),
        ] {
            for pending in [0, 2] {
                let p = home(&[devices, pending, 359, 1000, 0, 0, 1, 30]);
                assert_eq!(p[0], expected);
                assert_eq!(&p[1..5], &[1, 1, 0, 0]);
                assert_eq!(p[5] > 0, devices >= 0);
                assert_eq!(p[10..].contains(&1), devices > 1);
                assert_eq!(p[10..].contains(&3), pending > 0);
            }
        }
        assert_eq!(&home(&[1, 0, 360, 1000, 1, 0, 1, 31])[1..5], &[0, 0, 1, 1]);
        assert_eq!(&home(&[1, 0, 360, 1300, 1, 1, 1, 31])[1..5], &[1, 0, 0, 1]);
    }
    #[test]
    fn every_supported_setting_occurs_once_and_groups_stay_anchored() {
        for sdk in 26..=37 {
            for granted in [0, 1] {
                let tree = settings(&[sdk, granted]);
                let mut children = Vec::new();
                let mut i = 2;
                for section in 0..7 {
                    assert_eq!(tree[i], section);
                    let n = tree[i + 1] as usize;
                    assert!(n > 0);
                    children.extend_from_slice(&tree[i + 2..i + 2 + n]);
                    i += 2 + n;
                }
                assert_eq!(i, tree.len());
                assert_eq!(
                    children,
                    (0..18)
                        .filter(|&r| match r {
                            9 => sdk >= 33 && granted == 0,
                            12 => sdk >= 31,
                            _ => true,
                        })
                        .collect::<Vec<_>>()
                );
            }
        }
    }
    #[test]
    fn history_preserves_keys_through_collapse_and_interleaved_pages() {
        let full = history(&[0, 0, 1, 0, 0, 0, -1, 1, -1, 0, 2]);
        assert_eq!(&full[5..], &[2, PINNED, 1, 3, !0, 0, 4, !1, 2, !2, 5, END]);
        let collapsed = history(&[0, 0, 0, 1, 1, 0, -1, 1, -1, 0, 2]);
        assert_eq!(
            &collapsed[5..],
            &[2, PINNED, !0, 0, 4, !1, 2, !2, 5, LOADER]
        );
        assert_eq!(history(&[1, 1, 0, 1, 1])[0], LOADING);
        assert_eq!(history(&[0, 1, 0, 0, 0])[0], FAILED);
        assert_eq!(history(&[0, 0, 0, 0, 0])[0], EMPTY);
    }
    #[test]
    fn card_actions_cannot_duplicate_details_or_expose_unavailable_actions() {
        for kind in 0..4 {
            for folder in [0, 1] {
                for share in [0, 1] {
                    let p = entry(&[kind, 9, 12, folder, share]);
                    assert_eq!(p[6], if kind == 3 { 5 } else { 0 });
                    assert_eq!(p[8..].contains(&1), kind != 3);
                    assert_eq!(p[8..].contains(&2), folder == 1);
                    assert_eq!(p[8..].contains(&3), share == 1);
                    assert!(p.ends_with(&[4, 5, 6, 7]));
                }
            }
        }
    }
    #[test]
    fn menu_disables_only_conflicting_operations_and_keeps_delete_last() {
        assert_eq!(&commands(&[0, 1, 1])[3..], &[5, 7, 9, 11, 13]);
        assert_eq!(&commands(&[1, 1, 0])[3..], &[0, 2, 5, 7, 9, 11, 13]);
        assert_eq!(&commands(&[1, 0, 0])[3..], &[0, 2, 4, 6, 9, 11, 13]);
    }
    #[test]
    fn foreground_retry_and_clipboard_are_independent_of_active_file_transfer() {
        assert_eq!(
            device(&[0, 1, 1, 1, 1, 1, 0, 1, 1, 0]),
            [1, 0, 2, 2, 0, 1, 2, 3, 4, 5, 6, 7]
        );
        assert_eq!(
            device(&[1, 0, 0, 0, 0, 1, 1, 1, 0, 1]),
            [0, 0, 1, 4, 0, 1, 2]
        );
        assert_eq!(
            device(&[0, 0, 1, 0, 0, 0, 0, 0, 0, 0]),
            [1, 1, 0, 0, 0, 1, 2, 5]
        );
    }
}

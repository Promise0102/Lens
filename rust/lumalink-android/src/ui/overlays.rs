//! Standalone Activity trees. The Android window resolves only platform
//! strings, device identities, permissions and callbacks for emitted roles.
use super::pages;

const TITLE: i32 = 0;
const DETAIL: i32 = 1;
const FILLED: i32 = 2;
const OUTLINE: i32 = 3;
const DEVICE: i32 = 4;
const SPINNER: i32 = 5;
const ICON: i32 = 6;
const SUCCESS: i32 = 7;
const ERROR: i32 = 8;
const NOTICE: i32 = 9;
const METER: i32 = 10;
const HANDLE: i32 = 11;
const ERROR_TITLE: i32 = 12;

struct Overlay {
    rows: Vec<i32>,
}

impl Overlay {
    fn new(close_outside: i32, width: i32) -> Self {
        // Card width cap, margin, inner padding, gap and radius in dp.
        Self {
            rows: vec![close_outside, width, 24, 20, 24, 12, 28],
        }
    }

    fn item(&mut self, role: i32, index: i32, style: i32) {
        // role, index, render style, font size, minimum height and inset.
        let (sp, height, inset) = match style {
            TITLE | ERROR_TITLE => (22, 0, 0),
            FILLED | OUTLINE => (15, 48, 12),
            DEVICE => (16, 56, 12),
            SPINNER | ICON | SUCCESS | ERROR | NOTICE => (0, 64, 0),
            METER => (0, 5, 0),
            HANDLE => (0, 20, 0),
            _ => (16, 0, 0),
        };
        self.rows.extend([role, index, style, sp, height, inset]);
    }

    fn add(&mut self, role: i32, style: i32) {
        self.item(role, 0, style);
    }
}

/// Derive the menu from the same permissions as a history row. Menu labels
/// are localized only after the Android owner has been checked.
pub(super) fn history(input: &[i32]) -> Vec<i32> {
    let window = super::lists::cards(input);
    if input.len() != 4 || window.len() <= 9 {
        return vec![];
    }
    let mut view = Overlay {
        rows: vec![1, 344, 16, 8, 8, 2, 22],
    };
    for &row in &window[9..] {
        match row {
            6 => view.rows.extend([row, 0, 14, 0, 1, 0]), // divider
            7 => view.rows.extend([row, 0, 13, 16, 56, 12]), // destructive action
            _ => view.add(row, DEVICE),
        }
    }
    view.rows
}

#[test]
fn history_overlay_uses_only_actions_authorized_by_the_record() {
    for kind in 0..4 {
        for state in 0..4 {
            let metadata = [kind, 2, 7, state];
            let menu = history(&metadata);
            let card = super::lists::cards(&metadata);
            let rows = menu[7..]
                .chunks_exact(6)
                .map(|item| item[0])
                .collect::<Vec<_>>();
            assert_eq!(&card[9..], rows);
            assert_eq!(menu[menu.len() - 4], 13);
            assert_eq!(menu[menu.len() - 10], 14);
        }
    }
    assert!(history(&[3, 1, 2]).is_empty());
}

/// The caller presents the action IDs from the *current* timeline snapshot.
/// Never synthesize a copy or export command for an expired payload.
pub(super) fn bubble(actions: &[i32]) -> Vec<i32> {
    if !matches!(actions, [0, 1, 2] | [0, 2] | [2]) {
        return vec![];
    }
    let mut view = Overlay::new(1, 520);
    view.add(-1, HANDLE);
    for &action in actions {
        match action {
            0 => view.add(0, FILLED),
            1 => view.add(1, OUTLINE),
            _ => view.rows.extend([2, 0, 13, 16, 56, 12]),
        }
    }
    view.rows
}

#[test]
fn expired_bubble_has_no_copy_or_export_control() {
    for payload in 0..=2 {
        let commands = pages::build(8, &[payload]);
        let sheet = bubble(&commands);
        assert_eq!(
            sheet[13..]
                .chunks_exact(6)
                .map(|r| r[0])
                .collect::<Vec<_>>(),
            commands
        );
    }
    assert!(bubble(&[1, 0, 2]).is_empty());
}

pub(super) fn shortcut(input: &[i32]) -> Vec<i32> {
    let &[
        phase,
        status,
        active,
        files,
        actions,
        copy,
        share,
        count,
        transfer_label,
    ] = input
    else {
        return vec![];
    };
    if !(0..=100_000).contains(&count) {
        return vec![];
    }
    let tree = pages::build(14, &[phase, status, active, files, actions, copy]);
    let Some((&scrim, nodes)) = tree.split_first() else {
        return vec![];
    };
    let mut view = Overlay::new(scrim, 360);
    for &id in nodes {
        match id {
            0 => {
                view.add(0, if active == 0 { SPINNER } else { ICON });
                view.add(20, TITLE);
            }
            1 | 7 | 8 => view.add(id, DETAIL),
            2 => {
                view.add(2, DETAIL);
                view.add(21, METER);
                if transfer_label != 0 {
                    view.add(22, DETAIL);
                }
                view.add(10, OUTLINE);
            }
            3 => {
                view.add(3, TITLE);
                for i in 0..count {
                    view.item(19, i, DEVICE);
                }
            }
            4 => view.add(
                4,
                match status {
                    0 => SUCCESS,
                    1 => ERROR,
                    _ => NOTICE,
                },
            ),
            5 | 6 | 9 => view.add(id, TITLE),
            12 => {
                view.add(12, OUTLINE);
                if share != 0 {
                    view.add(18, OUTLINE);
                }
            }
            11 | 13 | 16 => view.add(id, FILLED),
            10 | 14 | 15 => view.add(id, OUTLINE),
            17 => {
                view.add(4, NOTICE);
                view.add(23, TITLE);
                view.add(17, DETAIL);
            }
            _ => return vec![],
        }
    }
    view.rows
}

/// Keep all share flow actions derived from the same policy as recovery.
/// A completed file batch may only offer the companion text action.
pub(super) fn share(input: &[i32]) -> Vec<i32> {
    let &[
        phase,
        files,
        unconfirmed,
        switch,
        trace,
        background,
        count,
        unavailable,
        subtitle,
        counts,
    ] = input
    else {
        return vec![];
    };
    if !(0..=7).contains(&phase) || !(0..=100_000).contains(&count) {
        return vec![];
    }
    let tree = pages::build(13, &[phase, files, unconfirmed, switch, trace, background]);
    let mut view = Overlay {
        rows: vec![tree[0], 600, 0, 20, 12, 12, 28],
    };
    view.add(8, HANDLE);
    match phase {
        0 => view.add(6, METER),
        3 => {
            view.add(0, TITLE);
            if unavailable != 0 {
                view.add(3, DETAIL);
            }
            view.add(4, DETAIL);
            for i in 0..count {
                view.item(2, i, DEVICE);
            }
        }
        4 => {
            view.add(0, TITLE);
            view.add(if subtitle == 0 { 4 } else { 5 }, DETAIL);
            view.add(6, METER);
            if counts != 0 {
                view.add(7, DETAIL);
            }
        }
        _ => {
            view.add(
                if tree[1] == 0 { 0 } else { 9 },
                if phase == 2 { TITLE } else { ERROR_TITLE },
            );
            view.add(1, DETAIL);
        }
    }
    for &command in &tree[2..] {
        let style = if matches!(command, 0 | 1 | 4 | 6) {
            OUTLINE
        } else {
            FILLED
        };
        view.add(10 + command, style);
    }
    view.rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_share_keeps_swipe_policy_and_never_resends_committed_files() {
        for phase in 0..=7 {
            for flags in 0..64 {
                let bit = |i| (flags >> i) & 1;
                let nodes = share(&[
                    phase,
                    bit(0),
                    bit(1),
                    bit(2),
                    bit(3),
                    bit(4),
                    4,
                    bit(5),
                    1,
                    1,
                ]);
                assert_eq!(nodes[0], i32::from(phase != 4));
                let rows = nodes[7..].chunks_exact(6).map(|r| r[0]).collect::<Vec<_>>();
                assert_eq!(
                    rows.iter().filter(|&&role| role == 2).count(),
                    if phase == 3 { 4 } else { 0 }
                );
                assert_eq!(rows.contains(&15), phase == 4 && bit(4) != 0);
                assert_eq!(rows.contains(&16), phase == 5 && bit(2) != 0);
                assert_eq!(rows.contains(&18), phase == 5 && flags & 3 == 3);
                assert_eq!(rows.contains(&20), phase == 7 && bit(1) == 0);
                if phase >= 6 {
                    assert!(!rows.iter().any(|id| matches!(id, 16..=18)));
                }
            }
        }
    }

    #[test]
    fn native_shortcut_preserves_active_and_completed_actions() {
        let roles = |phase, status, flags| {
            let bit = |i| (flags >> i) & 1;
            let spec = shortcut(&[
                phase,
                status,
                bit(0),
                bit(1),
                bit(2),
                bit(3),
                bit(4),
                3,
                bit(5),
            ]);
            assert_eq!(spec[0], i32::from(!matches!(phase, 1 | 2)));
            spec[7..].chunks_exact(6).map(|r| r[0]).collect::<Vec<_>>()
        };
        assert_eq!(roles(3, -1, 0), [3, 19, 19, 19, 10]);
        assert_eq!(roles(2, -1, 33), [0, 20, 1, 2, 21, 22, 10, 11]);
        assert_eq!(roles(1, -1, 0), [0, 20, 1, 10, 11]);
        assert_eq!(roles(7, -1, 0), [4, 23, 17, 15, 16]);
        for flags in 0..64 {
            for status in 0..=4 {
                let result = roles(4, status, flags);
                assert_eq!(result.contains(&18), flags & 20 == 20);
                assert_eq!(result.contains(&12), flags & 4 != 0);
                assert_eq!(result.contains(&13), flags & 8 != 0);
                assert_eq!(result.contains(&16), matches!(status, 1 | 2));
            }
        }
    }
}

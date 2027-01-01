//! Native device pages. Android binds local strings, existing trust inspector
//! results and OS controls. No certificate bytes, device identity or network
//! values are part of the presentation protocol.

use super::{Op, Panel, Rect};

/// Only send state and buffer availability cross this boundary. IME edits
/// and selections stay with the editor, including unsent large documents.
pub(super) fn draft(input: &[i32]) -> Vec<i32> {
    let &[width, height, scale, feedback, status @ 0..=3, content] = input else {
        return vec![];
    };
    let enabled = i32::from(content != 0 && status != 1);
    let mut plan = super::pages::build(
        20,
        &[
            width,
            height,
            scale,
            feedback,
            (status == 3).into(),
            enabled,
        ],
    );
    let subtitle = match (status, plan[0]) {
        (2, _) => 2, // sent
        (3, 1) => 3, // compact failure
        (_, 0) => 1, // destination
        _ => 0,
    };
    plan.splice(5..5, [subtitle, enabled]);
    plan
}

impl Panel<'_> {
    pub(super) fn draft_send(&mut self) {
        let Some(items) = self.data["actions"]
            .as_array()
            .filter(|items| items.len() == 2)
        else {
            return;
        };
        let labels = self.flag("open") && self.w >= 296. * self.scale.max(1.);
        let size = if labels {
            (self.w * 0.31).min(144.)
        } else {
            48.
        };
        let start = self.w - 2. * size - 8.;
        let mut height = self.height(0, 18.) + 12.;
        if labels {
            height = height.max(self.height(4, 18.).max(self.height(5, 18.)) + 10.);
        }
        height = height.max(48.);
        self.frame.height = height + 16.;
        self.rect(Rect(0., 0., self.w, 1.), 0., self.edge);
        let y = 8. + height * 0.5;
        self.local(
            0,
            self.label("title"),
            Rect(10., y, start - 14., 0.),
            12.,
            self.muted,
            8,
        );
        for (i, item) in items.iter().enumerate() {
            let Some(role) = item[0].as_str() else {
                continue;
            };
            let x = start + i as f32 * size;
            let r = Rect(x, 8., size, height);
            if i == 1 {
                self.rect(
                    r.inset(2.),
                    22.,
                    if item[2] == true {
                        self.accent
                    } else {
                        self.inner
                    },
                );
            }
            let Some((_, enabled)) = self.action_box(role, r) else {
                continue;
            };
            let tint = if !enabled {
                self.muted
            } else if i == 1 {
                self.on_accent()
            } else {
                self.accent
            };
            let left = if labels {
                x + 9.
            } else {
                x + (size - 20.) * 0.5
            };
            self.frame.ops.push(Op::Text(
                "",
                [left, y, 20., 20.],
                tint,
                0x20000 | (i as i32 + 1),
            ));
            if labels {
                self.local_action(role, Rect(x + 33., y, size - 40., 0.), 14., tint, 3);
            }
        }
        if self.flag("busy") {
            self.track(self.frame.height - 5.);
        }
    }
}

#[test]
fn quick_text_keeps_exactly_one_send_and_failure_action_during_ime_resize() {
    for status in 0..=3 {
        for content in 0..=1 {
            for height in [144, 319, 320, 780] {
                for width in [160, 330, 600] {
                    let plan = draft(&[width, height, 2000, 1, status, content]);
                    let compact = height < 320;
                    assert_eq!(plan[1] == 1, compact && width >= 600);
                    assert_eq!(plan[6] == 1, content == 1 && status != 1);
                    assert_eq!(plan[7..].contains(&1), plan[6] == 1);
                    assert_eq!(plan[7..].contains(&2), compact);
                    assert_eq!(plan[7..].contains(&3), compact);
                    assert_eq!(
                        plan[3] + i32::from(plan[7..].contains(&0)),
                        i32::from(status == 3)
                    );
                    assert_eq!(plan[5] == 2, status == 2);
                }
            }
        }
    }
}

fn chrome(save: bool) -> Vec<i32> {
    // Toolbar height, action target, title size, body limit, margin, save.
    vec![64, 48, 21, 600, 16, i32::from(save)]
}

// The certificate editor stays mounted while the trailing nodes change.
// Node: [role, resource slot, text size sp, horizontal dp, vertical dp].
pub(super) fn certificate(input: &[i32]) -> Vec<i32> {
    let &[state @ -1..=2, save, before, after, domains, selected] = input else {
        return vec![];
    };
    let parsed = state == 2;
    let mut page = chrome(state >= 0);
    let summary = super::pages::build(22, &[before, after, domains, selected]);
    page.extend([i32::from(parsed && save != 0), summary[0], 5, 10]);
    if state < 0 {
        page.extend([0, 0, 16, 8, 8]); // missing peer
        return page;
    }
    page.extend([1, 0, 16, 0, 0]); // title and explicit refresh
    page.extend([2, 0, 13, 12, 12]); // multiline PEM
    if state == 1 || (state == 0 && save != 0) {
        page.extend([3, i32::from(state == 0), 14, 12, 12]); // invalid / empty
    }
    if parsed {
        page.extend([4, 0, 16, 0, 12]); // metadata header
        for &slot in &summary[1..] {
            if slot != 0 && slot != 7 {
                page.extend([5, 0, 0, 0, 0]); // divider
            }
            if slot != 7 {
                page.extend([6, slot, 13, 0, 6]); // label
            }
            let (role, size) = match slot {
                3 | 4 => (8, 13), // monospace
                5 => (9, 14),     // selectable names, platform text shaping
                7 => (10, 12),    // selected name
                _ => (7, 14),
            };
            page.extend([role, slot, size, 0, 8]);
        }
    }
    page
}

// Pack one plan for all list items, including accessibility actions. Android
// maps slot numbers to stable IDs and retains the dragged ID across updates.
// A removed device can never redirect its drag to the next peer.
pub(super) fn sort(input: &[i32]) -> Vec<i32> {
    let [first, dragging, source, target, width, scale, order @ ..] = input else {
        return vec![];
    };
    let mut ids = super::pages::build(19, order);
    let mut location = vec![-1; ids.len()];
    for (index, &slot) in ids.iter().enumerate() {
        location[slot as usize] = index as i32;
    }
    let position = |key: i32| location.get(key as usize).copied().unwrap_or(-1);
    let from = position(*source);
    let active = position(*dragging);
    let moved = from >= 0
        && (*target as usize) < ids.len()
        && (active < 0 || active == from)
        && from.abs_diff(*target) == 1;
    if moved {
        ids.swap(from as usize, *target as usize);
    }
    let narrow = i64::from(*width) * 1000 < 360 * i64::from((*scale).max(1000));
    let mut page = chrome(active < 0);
    // Additional hint, stacked actions, divider, normal/raised depth, drag
    // scale, name/endpoint size, applied move, active row and row padding.
    let active = if moved && active >= 0 {
        *target
    } else {
        active
    };
    page.extend([
        i32::from(*first != 0),
        i32::from(narrow),
        8,
        1,
        10,
        1020,
        15,
        12,
        i32::from(moved),
        active,
        12,
        8,
    ]);
    for (i, &slot) in ids.iter().enumerate() {
        let up = active < 0 && i > 0;
        let down = active < 0 && i + 1 < ids.len();
        page.extend([slot, i32::from(up) | (i32::from(down) << 1)]);
    }
    page
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_clears_stale_metadata_and_only_saves_after_success() {
        let roles = |tree: &[i32]| tree[10..].chunks_exact(5).map(|r| r[0]).collect::<Vec<_>>();
        for state in -1..=2 {
            for save in 0..=1 {
                let tree = certificate(&[state, save, 0, 0, 3, 1]);
                let nodes = roles(&tree);
                assert_eq!(tree[5] != 0, state >= 0);
                assert_eq!(tree[6] != 0, state == 2 && save != 0);
                assert_eq!(nodes.contains(&2), state >= 0);
                assert_eq!(nodes.contains(&3), state == 1 || (state == 0 && save != 0));
                assert_eq!(nodes.contains(&4), state == 2);
                assert_eq!(nodes.contains(&9), state == 2);
                assert_eq!(nodes.contains(&10), state == 2);
            }
        }
        let no_names = certificate(&[2, 0, 1, 1, 0, 0]);
        assert_eq!(no_names[7], 2);
        assert!(!roles(&no_names).contains(&9));
        assert!(!roles(&no_names).contains(&10));
    }

    #[test]
    fn drag_and_keyboard_follow_the_same_adjacent_order() {
        let list = |drag, from, to| sort(&[1, drag, from, to, 400, 1300, 3, 2, 1, 0]);
        let idle = list(-1, -1, -1);
        assert_eq!(&idle[18..], [2, 2, 1, 3, 0, 1]);
        assert_eq!(&idle[6..8], [1, 1]);
        let dragged = list(2, 2, 1);
        assert_eq!(&dragged[18..], [1, 0, 2, 0, 0, 0]);
        assert_eq!(&dragged[14..16], [1, 1]);
        assert_eq!(dragged[5], 0);
        assert_eq!(&list(-1, 2, 1)[18..], [1, 2, 2, 3, 0, 1]);
        for (drag, from, to) in [(1, 2, 1), (2, 2, 2), (-1, 0, 3), (-1, -1, 0)] {
            assert_eq!(list(drag, from, to)[14], 0);
        }
    }

    #[test]
    fn deleted_drag_owner_and_stale_device_slots_do_not_reorder_peers() {
        let next = sort(&[0, -1, -1, 1, 640, 1000, 2, -1, 1, 1]);
        assert_eq!(&next[14..16], [0, -1]);
        assert_eq!(&next[18..], [1, 2, 0, 1]);
        assert_eq!(&next[6..8], [0, 0]);
        assert!(sort(&[1, 2, 3]).is_empty());
    }
}

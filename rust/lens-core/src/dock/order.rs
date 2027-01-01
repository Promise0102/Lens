//! Stable icon indices and drag decisions. The order array always indexes the
//! original snapshot, including while an item moves from running into pinned.
use super::layout::{Placement, Rect, Tile};
use super::{ABSENT, Kind, Plan, Row, Text, View};

#[repr(C)]
pub struct Item {
    kind: i32,
    index: usize,
    rank: usize,
    name: Text,
}

fn primary(kind: i32, running: bool) -> bool {
    if running {
        kind == 3
    } else {
        matches!(kind, 1 | 2)
    }
}

fn order(
    items: &[Item],
    current: &[usize],
    dragged: usize,
    slot: usize,
    pinning: bool,
) -> Vec<usize> {
    let mut result = Vec::with_capacity(items.len());
    let mut running = Vec::new();
    for (i, item) in items.iter().enumerate() {
        if item.kind == 2 && item.index == 0 && item.name.slice() == "切换网络".as_bytes() {
            result.insert(0, i);
        } else {
            result.push(i);
        }
        if item.kind == 3 {
            running.push(i);
        }
    }
    running.sort_by_key(|&i| items[i].rank);
    let mut sorted = running.into_iter();
    for i in &mut result {
        if items[*i].kind == 3 {
            *i = sorted.next().unwrap_or(*i);
        }
    }
    let Some(moving) = items.get(dragged) else {
        return result;
    };
    if !matches!(moving.kind, 1..=3) {
        return result;
    }
    let running = moving.kind == 3 && !pinning;
    let mut section: Vec<_> = current
        .iter()
        .copied()
        .filter(|&i| i != dragged && items.get(i).is_some_and(|t| primary(t.kind, running)))
        .collect();
    if pinning {
        result.retain(|&i| i != dragged);
        let before = if let Some(&target) = section.get(slot) {
            result.iter().position(|&i| i == target)
        } else {
            // A Dock with no pins may have only the trailing system divider.
            // Place the first new pin ahead of the running section in this case.
            result
                .iter()
                .position(|&i| matches!(items[i].kind, 3 | 4 | 6 | 7 | 9))
        };
        result.insert(before.unwrap_or(result.len()), dragged);
    } else {
        section.insert(slot.min(section.len()), dragged);
        let mut reordered = section.into_iter();
        for i in &mut result {
            if primary(items[*i].kind, running) {
                *i = reordered.next().unwrap_or(*i);
            }
        }
    }
    result
}

/// # Safety
/// The item descriptors, names and prior order are immutable for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_dock_order(
    items: View<Item>,
    current: View<usize>,
    dragged: usize,
    slot: usize,
    pinning: bool,
) -> Plan {
    order(items.slice(), current.slice(), dragged, slot, pinning)
        .into_iter()
        .map(|i| Row::at(Kind::Entry, i))
        .collect::<Vec<_>>()
        .into()
}

pub(super) fn section<'a>(
    tiles: &'a [Tile],
    current: &'a [usize],
    skip: usize,
    pinning: bool,
) -> impl Iterator<Item = usize> + 'a {
    let running = !pinning && tiles.get(skip).is_some_and(|t| t.kind == 3);
    current
        .iter()
        .copied()
        .filter(move |&i| i != skip && tiles.get(i).is_some_and(|t| primary(t.kind, running)))
}

/// # Safety
/// Slots and tiles are matching snapshots. Current contains original indices.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_dock_target(
    tiles: View<Tile>,
    slots: View<Rect>,
    current: View<usize>,
    skip: usize,
    pinning: bool,
    left: f32,
    x: f32,
) -> usize {
    section(tiles.slice(), current.slice(), skip, pinning)
        .filter(|&i| {
            slots
                .slice()
                .get(i)
                .is_some_and(|s| x >= left + s.x + 58. * tiles.slice()[i].scale / 2.)
        })
        .count()
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_movable(kind: i32) -> bool {
    matches!(kind, 1..=3 | 8)
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_removing(kind: i32, bar: Rect, x: f32, y: f32, shelf: bool) -> bool {
    !shelf
        && lens_dock_movable(kind)
        && (y < bar.y - 36.
            || y > bar.y + bar.h + 36.
            || x < bar.x - 36.
            || x > bar.x + bar.w + 36.)
}

#[repr(i32)]
#[derive(Debug, PartialEq)]
pub enum Target {
    Move,
    Collect,
    Discard,
    Hold,
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_destination(kind: i32, hit_kind: i32, bin: bool) -> Target {
    match (kind, hit_kind) {
        (2, 5) => Target::Collect,
        (1 | 2 | 8, 2) if bin => Target::Discard,
        (8, _) => Target::Hold,
        _ => Target::Move,
    }
}

/// # Safety
/// Resting slots and tiles are paired and readable for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_dock_pinning(
    tiles: View<Tile>,
    slots: View<Rect>,
    stacked: bool,
    left: f32,
    x: f32,
    y: f32,
) -> bool {
    if stacked {
        return y >= 72. + 88.;
    }
    // Only the leading edge of the running section begins pinning. A
    // separator after running apps belongs to the tray, not the pin area.
    tiles
        .slice()
        .iter()
        .position(|t| matches!(t.kind, 3 | 4 | 6))
        .and_then(|i| slots.slice().get(i))
        .is_some_and(|s| x < left + s.x)
}

/// # Safety
/// The original tile snapshot remains live for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_dock_changed(
    tiles: View<Tile>,
    from: usize,
    target: Placement,
    pinning: bool,
) -> bool {
    let Some(tile) = tiles.slice().get(from) else {
        return false;
    };
    let manager = tiles
        .slice()
        .iter()
        .find(|t| t.kind == 1)
        .map_or(ABSENT, |t| t.rank);
    match tile.kind {
        3 => pinning,
        1 => target.manager != manager,
        2 => target.pinned != tile.rank || target.manager != manager,
        _ => target.pinned != ABSENT,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trailing_separator_is_not_a_pinning_boundary() {
        let kinds = [3, 3, 3, 3, 4, 9, 7];
        let tiles = kinds.map(|kind| Tile {
            kind,
            scale: 1.,
            rank: 0,
        });
        let order_ids = [0, 1, 2, 3, 4, 5, 6];
        let mut slots = [Rect::default(); 7];
        let bar = super::super::layout::arrange(
            &tiles, &order_ids, &mut slots, 10., true, ABSENT, ABSENT, 0, 0.,
        );
        let input = View {
            data: tiles.as_ptr(),
            len: tiles.len(),
        };
        let positions = View {
            data: slots.as_ptr(),
            len: slots.len(),
        };
        // SAFETY: both lists point to live same-sized snapshots.
        unsafe {
            assert!(!lens_dock_pinning(
                input,
                positions,
                bar.stacked,
                0.,
                slots[2].x,
                50.
            ));
            assert!(lens_dock_pinning(
                input,
                positions,
                bar.stacked,
                0.,
                slots[0].x - 1.,
                50.
            ));
        }
        let items: Vec<_> = kinds
            .into_iter()
            .enumerate()
            .map(|(i, kind)| Item {
                kind,
                index: i,
                rank: i,
                name: Text {
                    data: std::ptr::null(),
                    len: 0,
                },
            })
            .collect();
        assert_eq!(order(&items, &order_ids, 2, 0, true), [2, 0, 1, 3, 4, 5, 6]);
        assert_eq!(
            order(&items, &order_ids, 2, 1, false),
            [0, 2, 1, 3, 4, 5, 6]
        );
    }
    #[test]
    fn custom_network_pin_and_running_drag_preserve_model_indices() {
        let name = "切换网络".as_bytes();
        let items = [0, 8, 1, 2, 2, 4, 3, 3, 9]
            .into_iter()
            .enumerate()
            .map(|(i, kind)| Item {
                kind,
                index: i.saturating_sub(3),
                rank: 9 - i,
                name: Text {
                    data: name.as_ptr(),
                    len: name.len(),
                },
            })
            .collect::<Vec<_>>();
        let rest = order(&items, &[], ABSENT, 0, false);
        assert_eq!(rest, [3, 0, 1, 2, 4, 5, 7, 6, 8]);
        assert_eq!(
            order(&items, &rest, 7, 1, false),
            [3, 0, 1, 2, 4, 5, 6, 7, 8]
        );
        assert_eq!(
            order(&items, &rest, 7, 1, true),
            [3, 0, 1, 7, 2, 4, 5, 6, 8]
        );
        assert_eq!(
            order(&items, &rest, 7, 3, true),
            [3, 0, 1, 2, 4, 7, 5, 6, 8]
        );
        assert_eq!(order(&items, &rest, 1, 2, false), rest);
        assert_eq!(lens_dock_destination(2, 5, false), Target::Collect);
        assert_eq!(lens_dock_destination(1, 2, true), Target::Discard);
        assert_eq!(lens_dock_destination(3, 2, true), Target::Move);
    }
}

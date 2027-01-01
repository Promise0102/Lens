//! Drag destination and collection transitions shared by capture, menus and
//! OLE. The host releases capture before invoking callbacks that refresh items.
use super::Rect;
mod launchpad;
pub(super) use launchpad::Gesture;

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq)]
enum Folder {
    Popup,
    Title,
    Close,
    Open,
    Clear,
    Replace,
}

#[unsafe(no_mangle)]
extern "C" fn lens_launchpad_folder(
    compact: bool,
    has_id: bool,
    same: bool,
    inside: bool,
    closing: bool,
    visible: bool,
) -> Folder {
    match () {
        _ if compact => Folder::Popup,
        _ if has_id && same && inside && !closing => Folder::Title,
        _ if !has_id && inside && visible => Folder::Close,
        _ if has_id && !inside => Folder::Open,
        _ if !has_id => Folder::Clear,
        _ => Folder::Replace,
    }
}

fn lens_launchpad_pick(pressed: i32, count: usize, dx: i32, dy: i32, dpi: u32) -> bool {
    let threshold = (6 * dpi as u64 + 48) / 96;
    (pressed as usize) < count && u64::from(dx.unsigned_abs().max(dy.unsigned_abs())) > threshold
}

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq)]
enum Crossing {
    Grid,
    Dock,
    Shell,
    LeaveCollection,
}

#[allow(clippy::too_many_arguments)]
fn lens_launchpad_crossing(
    compact: bool,
    collection: bool,
    closing: bool,
    inside: bool,
    over_dock: bool,
    above_bottom: bool,
    grid: Rect,
    x: f32,
    y: f32,
) -> Crossing {
    if !inside && over_dock {
        return Crossing::Dock;
    }
    if !compact {
        if !inside && above_bottom {
            return Crossing::Shell;
        }
        if inside && collection && !closing && !grid.inside(x, y) {
            return Crossing::LeaveCollection;
        }
    }
    Crossing::Grid
}

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq)]
enum End {
    Cancel,
    Reorder,
    Highlighted,
    UnderCursor,
}
#[repr(C)]
struct Commit {
    action: End,
    reorder: bool,
}
#[allow(clippy::too_many_arguments)]
fn lens_launchpad_commit(
    commit: bool,
    collection: bool,
    source_group: bool,
    can_collect: bool,
    highlighted: bool,
    under: bool,
    from: i32,
    to: i32,
) -> Commit {
    let group = commit && !collection && !source_group && can_collect;
    let reorder = commit && to >= 0 && from != to;
    let action = match () {
        _ if group && highlighted => End::Highlighted,
        _ if group && under => End::UnderCursor,
        _ if reorder => End::Reorder,
        _ => End::Cancel,
    };
    Commit { action, reorder }
}

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq)]
enum External {
    Pin,
    Group,
    Recycle,
}
#[unsafe(no_mangle)]
extern "C" fn lens_dock_external(kind: i32, accepts: bool, shell_location: bool) -> External {
    match kind {
        2 if accepts && !shell_location => External::Recycle,
        5 => External::Group,
        _ => External::Pin,
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_dock_shelf(kind: i32, has_path: bool) -> bool {
    has_path && matches!(kind, 2 | 3)
}

#[repr(C)]
struct BarDrop {
    kind: i32,
    commit: bool,
    bin: bool,
    removed: bool,
    group: bool,
    pinning: bool,
    changed: bool,
    recycle: bool,
    discard: bool,
    collect: bool,
    place: bool,
}
#[repr(i32)]
#[derive(Debug, PartialEq)]
enum Destination {
    None,
    Recycle,
    Discard,
    Collect,
    Place,
}
#[repr(C)]
struct Release {
    action: Destination,
    running_order: bool,
    commit_order: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_dock_commit(input: &BarDrop) -> Release {
    let discard = input.bin || input.removed;
    let reorder = input.commit && !discard && !input.pinning;
    let action = match () {
        _ if !input.commit => Destination::None,
        _ if input.bin && input.recycle => Destination::Recycle,
        _ if discard && input.discard => Destination::Discard,
        _ if input.group && input.collect => Destination::Collect,
        _ if input.changed && input.place => Destination::Place,
        _ => Destination::None,
    };
    Release {
        action,
        running_order: reorder && input.kind == 3,
        commit_order: reorder && !input.group,
    }
}
const _: () = {
    use std::mem::size_of;
    assert!(size_of::<BarDrop>() == 16 && size_of::<Release>() == 8 && size_of::<Commit>() == 8);
};

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn launchpad_commit_preserves_highlight_priority_and_failed_hit_fallback() {
        for mask in 0_u16..128 {
            let bit = |i| mask & (1u16 << i) != 0u16;
            let v = lens_launchpad_commit(
                bit(0),
                bit(1),
                bit(2),
                bit(3),
                bit(4),
                bit(5),
                2,
                if bit(6) { 1 } else { 2 },
            );
            let collect = bit(0) && !bit(1) && !bit(2) && bit(3);
            assert_eq!(v.action == End::Highlighted, collect && bit(4));
            assert_eq!(v.action == End::UnderCursor, collect && !bit(4) && bit(5));
            assert_eq!(v.reorder, bit(0) && bit(6));
        }
    }
    #[test]
    fn managed_links_do_not_recycle_and_internal_drops_use_only_enabled_ports() {
        assert_eq!(lens_dock_external(2, true, true), External::Pin);
        assert_eq!(lens_dock_external(2, true, false), External::Recycle);
        assert_eq!(lens_dock_external(5, false, true), External::Group);
        for mask in 0_u16..1024 {
            let bit = |i| mask & (1u16 << i) != 0u16;
            let input = BarDrop {
                kind: 3,
                commit: bit(0),
                bin: bit(1),
                removed: bit(2),
                group: bit(3),
                pinning: bit(4),
                changed: bit(5),
                recycle: bit(6),
                discard: bit(7),
                collect: bit(8),
                place: bit(9),
            };
            let v = lens_dock_commit(&input);
            let discard = bit(1) || bit(2);
            assert_eq!(v.commit_order, bit(0) && !discard && !bit(4) && !bit(3));
            assert_eq!(v.running_order, bit(0) && !discard && !bit(4));
            assert_eq!(v.action == Destination::Recycle, bit(0) && bit(1) && bit(6));
            assert_eq!(
                v.action == Destination::Discard,
                bit(0) && !(bit(1) && bit(6)) && discard && bit(7)
            );
        }
    }
    #[test]
    fn cursor_threshold_and_crossings_respect_capture_and_compact_popups() {
        assert!(!lens_launchpad_pick(1, 1, 50, 0, 96));
        assert!(!lens_launchpad_pick(1, 2, 9, 0, 144));
        assert!(lens_launchpad_pick(1, 2, -10, 0, 144));
        let route = |compact, inside, dock, above| {
            lens_launchpad_crossing(
                compact,
                true,
                false,
                inside,
                dock,
                above,
                Rect::default(),
                0.,
                0.,
            )
        };
        assert_eq!(route(false, true, false, true), Crossing::LeaveCollection);
        assert_eq!(route(false, false, false, true), Crossing::Shell);
        assert_eq!(route(true, false, false, true), Crossing::Grid);
        assert_eq!(route(true, false, true, true), Crossing::Dock);
        assert_eq!(route(false, false, false, false), Crossing::Grid);
    }
}

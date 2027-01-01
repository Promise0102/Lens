//! Launchpad pointer ownership. All transitions complete before the host can
//! trigger nested messages by moving capture or persisting a collection.
use super::{Crossing, End, lens_launchpad_commit, lens_launchpad_crossing, lens_launchpad_pick};
use crate::dock::{
    Text,
    interaction::{lens_launchpad_drop, lens_launchpad_edge, lens_launchpad_page},
    launch::{Action, Launch, lens_launchpad_land, lens_launchpad_release},
    layout::{Grid, Hit, Rect, lens_launchpad_cell, lens_launchpad_hit},
};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Drag {
    pressed: i32,
    dragged: i32,
    drop: i32,
    collection: i32,
    left: f32,
    top: f32,
    outside: bool,
}
impl Default for Drag {
    fn default() -> Self {
        Self {
            pressed: -1,
            dragged: -1,
            drop: -1,
            collection: -1,
            left: 0.,
            top: 0.,
            outside: false,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Pointer {
    drag: Drag,
    down: [i32; 2],
    x: f32,
    y: f32,
    grab_x: f32,
    grab_y: f32,
    direction: i32,
    since: u64,
}
#[derive(Default)]
pub(crate) struct Gesture {
    active: Pointer,
    // Indices cannot remain live across a remove-from-collection callback.
    suspended: Option<(Pointer, Rect)>,
    revision: u64,
}
impl Gesture {
    pub(crate) fn replaced(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        // While dragging, the host defers refresh. If the catalog changes
        // between a click and its release, don't launch a different item.
        self.active = Pointer::default();
        if let Some((p, _)) = &mut self.suspended {
            p.drag.dragged = -1;
        }
    }
    fn clear(&mut self) -> Pointer {
        self.suspended = None;
        std::mem::take(&mut self.active)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_drag_status(a: &Launch) -> Drag {
    a.gesture.active.drag
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_drag_reset(a: &mut Launch) -> bool {
    a.gesture.clear().drag.outside
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_press(
    a: &mut Launch,
    grid: &Grid,
    hit: Hit,
    page: i32,
    x: i32,
    y: i32,
) -> bool {
    let p = lens_launchpad_page(grid, a.catalog.flags.len(), page);
    if a.gesture.active.drag.dragged >= 0 {
        return false;
    }
    a.gesture.clear();
    if hit.kind != 1 || hit.index as usize >= p.count {
        return false;
    }
    let pointer = &mut a.gesture.active;
    pointer.drag.pressed = (p.start + hit.index as usize) as i32;
    pointer.down = [x, y];
    true
}
#[repr(i32)]
#[derive(Debug, PartialEq)]
pub enum Movement {
    Waiting,
    Begin,
    Moving,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_drag_move(
    a: &mut Launch,
    grid: &Grid,
    key: Text,
    px: i32,
    py: i32,
    x: f32,
    y: f32,
    dpi: u32,
) -> Movement {
    let mut p = a.gesture.active;
    let mut movement = Movement::Moving;
    if p.drag.dragged < 0 {
        if !lens_launchpad_pick(
            p.drag.pressed,
            a.catalog.flags.len(),
            px.saturating_sub(p.down[0]),
            py.saturating_sub(p.down[1]),
            dpi,
        ) {
            return Movement::Waiting;
        }
        p.drag.dragged = p.drag.pressed;
        p.drag.drop = p.drag.pressed;
        let size = grid.columns.saturating_mul(grid.rows).max(1);
        let cell = lens_launchpad_cell(grid, p.drag.pressed % size);
        let (left, top, _) = a.tile(key.slice(), cell);
        p.grab_x = x - left;
        p.grab_y = y - top;
        movement = Movement::Begin;
    }
    p.x = x;
    p.y = y;
    p.drag.left = x - p.grab_x;
    p.drag.top = y - p.grab_y;
    a.gesture.active = p;
    movement
}
#[repr(C)]
pub struct Route {
    crossing: Crossing,
    enter: bool,
    leave: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_route(
    a: &mut Launch,
    grid: &Grid,
    compact: bool,
    collection: bool,
    closing: bool,
    inside: bool,
    over_dock: bool,
    above_bottom: bool,
) -> Route {
    let p = &mut a.gesture.active;
    let crossing = lens_launchpad_crossing(
        compact,
        collection,
        closing,
        inside,
        over_dock,
        above_bottom,
        grid.grid,
        p.x,
        p.y,
    );
    let outside = crossing == Crossing::Dock;
    let enter = outside && !p.drag.outside;
    let leave = !outside && p.drag.outside;
    if enter {
        p.drag.drop = p.drag.dragged;
        p.drag.collection = -1;
        p.direction = 0;
    }
    p.drag.outside = outside;
    Route {
        crossing,
        enter,
        leave,
    }
}

#[repr(C)]
pub struct Feedback {
    changes: u32,
    animate: bool,
    paint: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_feedback(
    a: &mut Launch,
    grid: &Grid,
    page: i32,
    inside: bool,
) -> Feedback {
    let p = a.gesture.active;
    if p.drag.dragged < 0 || p.drag.outside {
        return Feedback {
            changes: 0,
            animate: false,
            paint: false,
        };
    }
    let target = lens_launchpad_drop(a, grid, p.drag.dragged, page, p.x, p.y, inside);
    let drag = &mut a.gesture.active.drag;
    let collection = drag.collection != target.collection;
    let slot = drag.drop != target.slot;
    drag.drop = target.slot;
    drag.collection = target.collection;
    if target.collection >= 0 {
        let changed = collection || slot;
        Feedback {
            changes: changed as u32,
            animate: changed,
            paint: changed,
        }
    } else {
        Feedback {
            changes: collection as u32 + slot as u32,
            animate: slot,
            paint: collection,
        }
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_drag_edge(a: &mut Launch, grid: Rect, now: u64) -> i32 {
    let p = &mut a.gesture.active;
    if p.drag.dragged < 0 || p.drag.outside {
        return 0;
    }
    lens_launchpad_edge(grid, p.x, now, &mut p.direction, &mut p.since)
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_suspend_drag(a: &mut Launch, grid: &Grid) {
    let p = a.gesture.clear();
    let size = grid.columns.saturating_mul(grid.rows).max(1);
    let cell = lens_launchpad_cell(grid, p.drag.dragged % size);
    a.gesture.suspended = Some((p, cell));
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_restore_drag(
    a: &mut Launch,
    grid: &Grid,
    removed: bool,
    found: i32,
) -> i32 {
    // -1 means cancelled. -2 resumes the original collection's drag.
    let Some((mut p, old)) = a.gesture.suspended.take() else {
        return -1;
    };
    if !removed {
        if p.drag.dragged < 0 {
            return -1;
        }
        a.gesture.active = p;
        return -2;
    }
    if found as usize >= a.catalog.flags.len() {
        return -1;
    }
    let size = grid.columns.saturating_mul(grid.rows).max(1);
    let cell = lens_launchpad_cell(grid, found % size);
    p.drag.left += (old.w - cell.w) / 2.;
    p.drag.top += (old.h - cell.h) / 2.;
    p.grab_x = p.x - p.drag.left;
    p.grab_y = p.y - p.drag.top;
    p.drag.pressed = found;
    p.drag.dragged = found;
    p.drag.drop = found;
    p.drag.collection = -1;
    p.direction = 0;
    a.gesture.active = p;
    found / size
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_pointer_up(
    a: &mut Launch,
    grid: &Grid,
    hit: Hit,
    page: i32,
    x: f32,
    y: f32,
    expanded: bool,
    back: bool,
    remove: bool,
) -> Action {
    let p = &mut a.gesture.active;
    let pressed = std::mem::replace(&mut p.drag.pressed, -1);
    let active = p.drag.dragged >= 0;
    let (x, y) = if active { (p.x, p.y) } else { (x, y) };
    lens_launchpad_release(
        grid,
        hit.kind,
        hit.index,
        page,
        pressed,
        x,
        y,
        expanded,
        back,
        active,
        p.drag.outside,
        remove,
    )
}
#[repr(C)]
pub struct Landing {
    revision: u64,
    from: i32,
    to: i32,
    collection: i32,
    action: End,
    reorder: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_land_drag(
    a: &mut Launch,
    grid: &Grid,
    page: i32,
    key: Text,
    commit: bool,
    inside: bool,
    can_collect: bool,
) -> Landing {
    let p = a.gesture.clear();
    let drag = p.drag;
    let from = drag.dragged;
    let to = drag.drop;
    lens_launchpad_land(a, key, drag.left, drag.top);
    let flags = &a.catalog.flags;
    let range = lens_launchpad_page(grid, flags.len(), page);
    let hit = lens_launchpad_hit(grid, range.count, page, range.pages, p.x, p.y, false);
    let target = (hit.kind == 1 && (hit.index as usize) < range.count)
        .then(|| range.start + hit.index as usize)
        .filter(|&i| flags[i] != 0);
    let valid = flags.get(from as usize);
    let decision = lens_launchpad_commit(
        commit && valid.is_some(),
        inside,
        valid != Some(&0),
        can_collect,
        drag.collection >= 0,
        target.is_some(),
        from,
        to,
    );
    let collection = match decision.action {
        End::Highlighted => drag.collection,
        End::UnderCursor => target.unwrap_or(usize::MAX) as i32,
        _ => -1,
    };
    Landing {
        revision: a.gesture.revision,
        from,
        to,
        collection,
        action: decision.action,
        reorder: decision.reorder && decision.action != End::Highlighted,
    }
}

// An unsuccessful collection callback may refresh the catalog. Never apply a
// permutation computed for the previous inventory to the new one.
/// # Safety
/// As for lens_launchpad_preview, dest must hold capacity writable indices.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_launchpad_projection(
    a: &Launch,
    landing: Option<&Landing>,
    inside: bool,
    start: usize,
    dest: *mut usize,
    capacity: usize,
) -> usize {
    let (from, to) = if let Some(plan) = landing {
        if !plan.reorder || plan.revision != a.gesture.revision {
            return 0;
        }
        (plan.from, plan.to)
    } else {
        let drag = a.gesture.active.drag;
        (drag.dragged, drag.drop)
    };
    // SAFETY: the host provides a distinct writable buffer for this synchronous call.
    unsafe {
        crate::dock::interaction::lens_launchpad_preview(a, from, to, inside, start, dest, capacity)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dock::{View, interaction::lens_launchpad_catalog, layout::lens_launchpad_grid};
    fn replace(a: &mut Launch, flags: &[u8]) {
        // SAFETY: flags remain available until the call returns.
        unsafe {
            lens_launchpad_catalog(
                a,
                View {
                    data: flags.as_ptr(),
                    len: flags.len(),
                },
            )
        }
    }
    fn setup() -> (Launch, Grid) {
        let mut a = Launch::default();
        replace(&mut a, &[0, 2, 0, 1, 0]);
        (
            a,
            lens_launchpad_grid(900., 540., false, 100, false, false, true),
        )
    }
    fn item(index: i32) -> Hit {
        Hit { kind: 1, index }
    }
    fn key() -> Text {
        Text {
            data: b"file".as_ptr(),
            len: 4,
        }
    }
    fn drag(a: &mut Launch, g: &Grid, i: i32) -> Movement {
        let cell = lens_launchpad_cell(g, i);
        lens_launchpad_drag_move(a, g, key(), 151, 40, cell.x + 12., cell.y + 12., 144)
    }
    fn start(a: &mut Launch, g: &Grid) {
        assert!(lens_launchpad_press(a, g, item(0), 0, 100, 40));
        assert_eq!(drag(a, g, 0), Movement::Begin);
    }
    fn drop_at(a: &mut Launch, g: &Grid, i: i32) -> Feedback {
        assert_eq!(drag(a, g, i), Movement::Moving);
        lens_launchpad_feedback(a, g, 0, false)
    }
    fn release(a: &mut Launch, g: &Grid) -> Action {
        lens_launchpad_pointer_up(a, g, item(0), 0, 0., 0., false, false, true)
    }
    fn order(a: &Launch, landing: Option<&Landing>) -> Vec<usize> {
        let mut dest = [99; 6];
        // SAFETY: the six-element output is distinct and writable.
        let n = unsafe {
            lens_launchpad_projection(a, landing, false, 0, dest.as_mut_ptr(), dest.len())
        };
        assert_eq!(dest[n], 99);
        dest[..n].to_vec()
    }

    #[test]
    fn click_tolerance_and_catalog_invalidation_prevent_stale_launch() {
        let (mut a, g) = setup();
        assert!(!lens_launchpad_press(&mut a, &g, item(5), 0, 0, 0));
        assert!(lens_launchpad_press(&mut a, &g, item(0), 0, 100, 40));
        assert_eq!(
            lens_launchpad_drag_move(&mut a, &g, key(), 109, 40, 1., 1., 144),
            Movement::Waiting
        );
        assert_eq!(release(&mut a, &g), Action::Open);
        assert!(lens_launchpad_press(&mut a, &g, item(0), 0, 100, 40));
        replace(&mut a, &[2, 0]);
        assert_eq!(release(&mut a, &g), Action::Ignore);
        assert_eq!(drag(&mut a, &g, 0), Movement::Waiting);
    }

    #[test]
    fn collection_highlight_and_projection_follow_the_same_drag() {
        let (mut a, g) = setup();
        start(&mut a, &g);
        let f = drop_at(&mut a, &g, 1);
        assert!(f.paint && f.animate && f.changes == 1);
        assert_eq!(drop_at(&mut a, &g, 1).changes, 0);
        assert_eq!(lens_launchpad_drag_status(&a).collection, 1);
        assert_eq!(order(&a, None), [0, 1, 2, 3, 4]);
        assert_eq!(drop_at(&mut a, &g, 4).changes, 2);
        assert_eq!(order(&a, None), [2, 1, 4, 3, 0]);
        assert_eq!(release(&mut a, &g), Action::DropHere);
        let plan = lens_launchpad_land_drag(&mut a, &g, 0, key(), true, false, true);
        assert_eq!(plan.action, End::Reorder);
        assert_eq!(lens_launchpad_drag_status(&a).dragged, -1);
        assert_eq!(order(&a, Some(&plan)), [2, 1, 4, 3, 0]);
        assert_eq!(order(&a, None), [0, 1, 2, 3, 4]);
        start(&mut a, &g);
        drop_at(&mut a, &g, 1);
        let plan = lens_launchpad_land_drag(&mut a, &g, 0, key(), true, false, true);
        assert_eq!((plan.action, plan.collection), (End::Highlighted, 1));
        assert!(order(&a, Some(&plan)).is_empty());
    }
    #[test]
    fn failed_collection_callback_cannot_reorder_a_new_catalog() {
        let (mut a, g) = setup();
        start(&mut a, &g);
        drop_at(&mut a, &g, 3);
        let plan = lens_launchpad_land_drag(&mut a, &g, 0, key(), true, false, true);
        assert_eq!((plan.action, plan.collection), (End::UnderCursor, 3));
        assert_eq!(order(&a, Some(&plan)), [2, 1, 0, 3, 4]);
        replace(&mut a, &[0, 0, 2, 1, 0]);
        assert!(order(&a, Some(&plan)).is_empty());
        start(&mut a, &g);
        drop_at(&mut a, &g, 4);
        let plan = lens_launchpad_land_drag(&mut a, &g, 0, key(), false, false, true);
        assert_eq!(plan.action, End::Cancel);
        assert!(order(&a, Some(&plan)).is_empty());
    }
    #[test]
    fn dock_takes_gap_and_edge_timer_until_pointer_returns() {
        let (mut a, g) = setup();
        start(&mut a, &g);
        assert_eq!(lens_launchpad_drag_edge(&mut a, g.grid, 10), 0);
        assert_eq!(lens_launchpad_drag_edge(&mut a, g.grid, 559), 0);
        assert_eq!(lens_launchpad_drag_edge(&mut a, g.grid, 560), -1);
        drop_at(&mut a, &g, 4);
        let dock = lens_launchpad_route(&mut a, &g, false, false, false, false, true, false);
        assert!(dock.enter && !dock.leave && dock.crossing == Crossing::Dock);
        assert_eq!(order(&a, None), [0, 1, 2, 3, 4]);
        assert_eq!(lens_launchpad_drag_edge(&mut a, g.grid, 2000), 0);
        let shell = lens_launchpad_route(&mut a, &g, false, false, false, false, false, true);
        assert!(shell.leave && !shell.enter && shell.crossing == Crossing::Shell);
        lens_launchpad_route(&mut a, &g, false, false, false, false, true, false);
        assert_eq!(release(&mut a, &g), Action::DropDock);
        assert!(lens_launchpad_drag_reset(&mut a));
        assert!(!lens_launchpad_drag_reset(&mut a));
    }
    #[test]
    fn collection_transfer_rebases_or_aborts_after_reentrant_callbacks() {
        let (mut a, g) = setup();
        start(&mut a, &g);
        let old = lens_launchpad_drag_status(&a);
        lens_launchpad_suspend_drag(&mut a, &g);
        assert_eq!(lens_launchpad_drag_status(&a).dragged, -1);
        assert_eq!(lens_launchpad_restore_drag(&mut a, &g, false, -1), -2);
        assert_eq!(lens_launchpad_drag_status(&a).dragged, 0);
        lens_launchpad_suspend_drag(&mut a, &g);
        replace(&mut a, &[2, 0]);
        let grid = lens_launchpad_grid(1050., 660., false, 100, false, false, true);
        assert_eq!(lens_launchpad_restore_drag(&mut a, &grid, true, 1), 0);
        let new = lens_launchpad_drag_status(&a);
        assert_eq!((new.dragged, new.pressed, new.drop), (1, 1, 1));
        let center = |x: f32, grid: &Grid| x + lens_launchpad_cell(grid, 0).w / 2.;
        assert!((center(old.left, &g) - center(new.left, &grid)).abs() < 0.001);
        lens_launchpad_suspend_drag(&mut a, &grid);
        replace(&mut a, &[0, 0]);
        assert_eq!(lens_launchpad_restore_drag(&mut a, &grid, false, -1), -1);
        start(&mut a, &grid);
        lens_launchpad_suspend_drag(&mut a, &grid);
        lens_launchpad_drag_reset(&mut a);
        assert_eq!(lens_launchpad_restore_drag(&mut a, &grid, true, 0), -1);
    }
}

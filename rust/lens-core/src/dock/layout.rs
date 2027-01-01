//! Logical DIPs, indexed by original model index even while dragging.
use super::{ABSENT, View};
#[repr(C)]
#[derive(Copy, Clone, Default, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}
impl Rect {
    pub fn inside(self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
    pub fn pad(self, p: f32) -> Self {
        rect(self.x - p, self.y - p, self.w + p * 2., self.h + p * 2.)
    }
}
pub(super) const PITCH: f32 = 88.;
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Tile {
    pub(super) kind: i32,
    pub(super) scale: f32,
    pub(super) rank: usize,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Bar {
    pub(super) width: f32,
    pub(super) stacked: bool,
}
pub(super) fn same_row(stacked: bool, s: Rect, y: f32) -> bool {
    !stacked || (s.y < PITCH) == (y < PITCH)
}
/// # Safety
/// Items and order are immutable for this call. Slots are a disjoint array of items.len entries.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_dock_layout(
    items: View<Tile>,
    order: View<usize>,
    slots: *mut Rect,
    spacing: f32,
    bottom: bool,
    pinning: usize,
    removing: usize,
    gap_slot: usize,
    gap: f32,
) -> Bar {
    let slots = if items.len == 0 {
        &mut [] as &mut [Rect]
    } else {
        // SAFETY: caller reserves exactly one output per model item.
        unsafe { std::slice::from_raw_parts_mut(slots, items.len) }
    };
    arrange(
        items.slice(),
        order.slice(),
        slots,
        spacing,
        bottom,
        pinning,
        removing,
        gap_slot,
        gap,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn arrange(
    items: &[Tile],
    order: &[usize],
    slots: &mut [Rect],
    spacing: f32,
    _bottom: bool,
    _pinning: usize,
    removing: usize,
    gap_slot: usize,
    mut gap: f32,
) -> Bar {
    // All four edges have the same logical axis. Keep the largest running
    // section and both trailing controls on that axis, including mid-drag.
    // lens_dock_stage fits the resulting width to the monitor work area.
    if items.is_empty() {
        return Bar {
            width: 48.,
            stacked: false,
        };
    }
    let (mut x, mut pinned) = (24f32, 0);
    for &i in order {
        let Some(t) = items.get(i) else { continue };
        let k = t.kind;
        if gap > 0.
            && ((k == 2 && pinned == gap_slot)
                || (k == 1 && t.rank == gap_slot)
                || matches!(k, 3 | 4 | 6 | 7 | 9))
        {
            x += gap;
            gap = 0.;
        }
        if k == 2 {
            pinned += 1;
        }
        let w = if k == 4 { 1. } else { 58. * t.scale };
        slots[i] = rect(x, 21., w, 58.);
        x += w + if i == removing {
            spacing * t.scale.min(1.)
        } else {
            spacing
        };
    }
    Bar {
        width: 48f32.max(x + gap - spacing + 24.),
        stacked: false,
    }
}
/// # Safety
/// All spans must be readable through this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_dock_slot(
    tiles: View<Tile>,
    slots: View<Rect>,
    x: f32,
    skip: usize,
) -> usize {
    tiles
        .slice()
        .iter()
        .zip(slots.slice())
        .enumerate()
        .filter(|(i, (t, s))| *i != skip && t.kind == 2 && s.x + s.w / 2. < x)
        .count()
}
/// # Safety
/// Each offset, if supplied, uses the same index as the corresponding slot.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_dock_hit(
    tiles: View<Tile>,
    slots: View<Rect>,
    order: View<usize>,
    offsets: View<f32>,
    x: f32,
    y: f32,
    spacing: f32,
    stacked: bool,
) -> usize {
    hit(tiles, slots, order, x, y, spacing, stacked, |i| {
        offsets.slice().get(i).copied().unwrap_or_default()
    })
}
#[allow(clippy::too_many_arguments)]
pub(super) fn hit(
    tiles: View<Tile>,
    slots: View<Rect>,
    order: View<usize>,
    x: f32,
    y: f32,
    spacing: f32,
    stacked: bool,
    offset: impl Fn(usize) -> f32,
) -> usize {
    let test = |i: usize| {
        let Some(t) = tiles.slice().get(i) else {
            return false;
        };
        let Some(s) = slots.slice().get(i) else {
            return false;
        };
        let left = s.x + offset(i);
        t.kind != 4
            && same_row(stacked, *s, y)
            && x >= left - spacing / 2.
            && x < left + s.w + spacing / 2.
    };
    if order.len == 0 {
        if y < 0. || y >= if stacked { 188. } else { 100. } {
            return ABSENT;
        }
        (0..tiles.len).find(|&i| test(i)).unwrap_or(ABSENT)
    } else {
        order
            .slice()
            .iter()
            .copied()
            .find(|&i| test(i))
            .unwrap_or(ABSENT)
    }
}
/// # Safety
/// The order, current and resting positions belong to the same snapshot.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_dock_rest(
    current: View<Rect>,
    rest: View<Rect>,
    order: View<usize>,
    x: f32,
    y: f32,
    spacing: f32,
    stacked: bool,
) -> f32 {
    let mut mapped = x;
    for &i in order.slice() {
        let (Some(c), Some(f)) = (current.slice().get(i), rest.slice().get(i)) else {
            continue;
        };
        if !same_row(stacked, *c, y) || c.w == 0. {
            continue;
        }
        if x < c.x {
            return f.x - (c.x - x);
        }
        mapped = f.x + (x - c.x) / (c.w + spacing) * (f.w + spacing);
        if x < c.x + c.w + spacing {
            break;
        }
    }
    mapped
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_magnification(distance: f32, spacing: f32) -> f32 {
    let t = distance / (58. + spacing) / 2.8;
    if t >= 1. {
        return 1.;
    }
    let falloff = (1. - t * t) * (1. - t * t);
    1. + 0.5 * falloff
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_anchor(width: f32, bar: f32, mode: i32, offset: i32) -> f32 {
    let edge = (width - bar).max(0.);
    let toward_center = edge / 2. * (offset.clamp(0, 50) as f32 / 50.);
    match mode {
        1 => toward_center,
        2 => edge - toward_center,
        _ => edge / 2.,
    }
}
#[repr(C)]
pub struct Placement {
    pub(super) pinned: usize,
    pub(super) manager: usize,
}
/// # Safety
/// The two spans are synchronous views into the current drag snapshot.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_dock_place(
    tiles: View<Tile>,
    order: View<usize>,
    skip: usize,
    insertion: usize,
    pinning: bool,
) -> Placement {
    let primary: Vec<_> =
        super::order::section(tiles.slice(), order.slice(), skip, pinning).collect();
    let mut pinned = 0;
    let mut result = Placement {
        pinned: ABSENT,
        manager: ABSENT,
    };
    let (left, right) = primary.split_at(insertion.min(primary.len()));
    for &i in left.iter().chain(std::iter::once(&skip)).chain(right) {
        let Some(tile) = tiles.slice().get(i) else {
            continue;
        };
        if i == skip && matches!(tile.kind, 2 | 3) {
            result.pinned = pinned;
        }
        if tile.kind == 1 {
            result.manager = pinned;
        }
        if tile.kind == 2 || (i == skip && tile.kind == 3) {
            pinned += 1;
        }
    }
    result
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Grid {
    pub width: f32,
    pub height: f32,
    pub columns: i32,
    pub rows: i32,
    pub panel: Rect,
    pub search: Rect,
    pub add: Rect,
    pub grid: Rect,
    pub prev: Rect,
    pub next: Rect,
    pub page: Rect,
    pub back: Rect,
    pub maximize: Rect,
}
const _: () = assert!(std::mem::size_of::<Grid>() == 160);
#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_grid(
    w: f32,
    h: f32,
    collection: bool,
    icon_scale: i32,
    maximized: bool,
    compact: bool,
    show_max: bool,
) -> Grid {
    let hidden = rect(-1000., -1000., 0., 0.);
    let top = if maximized { 28. } else { 0. };
    let reserve = if show_max { 116. } else { 0. };
    let search_w = (w - 96. - 38. - 12. - reserve).clamp(160., if maximized { 520. } else { 640. });
    let left = (w - search_w - 12. - 38.) / 2.;
    let mut layout = Grid {
        width: w,
        height: h,
        columns: 7,
        rows: 3,
        panel: rect(0., 0., w, h),
        search: rect(left, 24. + top, search_w, 36.),
        add: rect(left + search_w + 12., 23. + top, 38., 38.),
        grid: rect(36., 80., w - 72., 60f32.max(h - 80. - 56.)),
        page: rect(w / 2. - 50., h - 46., 100., 30.),
        prev: rect(w / 2. - 96., h - 46., 30., 30.),
        next: rect(w / 2. + 66., h - 46., 30., 30.),
        back: rect(left, 23. + top, 38., 38.),
        maximize: if show_max {
            rect(w - 56., 25. + top, 34., 34.)
        } else {
            hidden
        },
    };
    let icon = 52. * icon_scale.clamp(50, 120) as f32 / 100.;
    let mut extra = 38.;
    if compact || collection {
        layout.add = hidden;
        layout.maximize = hidden;
        layout.columns = 3;
        if compact {
            layout.back = hidden;
            layout.search = rect(24., 16., w - 48., 32.);
            layout.grid = rect(18., 60., w - 36., h - 108.);
            layout.page = rect(w / 2. - 50., h - 40., 100., 28.);
            layout.prev = rect(layout.page.x - 46., layout.page.y, 30., 28.);
            layout.next = rect(layout.page.x + 116., layout.page.y, 30., 28.);
            return layout;
        }
        layout.back = rect(22., 20., 38., 38.);
        layout.search.x = left.max(76.);
        layout.search.w = search_w.min(w - layout.search.x - 36.);
        layout.grid = rect(w * 0.12, 74., w * 0.76, 120f32.max(h - 174.));
        layout.page = rect(w / 2. - 50., h - 82., 100., 28.);
        layout.prev = rect(layout.page.x - 46., layout.page.y - 1., 30., 30.);
        layout.next = rect(layout.page.x + 116., layout.page.y - 1., 30., 30.);
    } else if maximized {
        let side = 36f32.max(w * 0.07);
        layout.grid = rect(
            side,
            80. + top + 24.,
            w - 2. * side,
            60f32.max(h - 80. - top - 24. - 72.),
        );
        layout.page.y = h - 56.;
        layout.prev.y = h - 56.;
        layout.next.y = h - 56.;
        extra = 64.;
        layout.rows = 5;
    }
    layout.columns = ((layout.grid.w / (icon + 32.)) as i32).clamp(1, layout.columns);
    layout.rows = ((layout.grid.h / (icon + extra)) as i32).clamp(1, layout.rows);
    layout
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_cell(grid: &Grid, index: i32) -> Rect {
    let columns = grid.columns.max(1);
    let w = grid.grid.w / columns as f32;
    let h = grid.grid.h / grid.rows.max(1) as f32;
    rect(
        grid.grid.x + (index % columns) as f32 * w,
        grid.grid.y + (index / columns) as f32 * h,
        w,
        h,
    )
}
#[repr(C)]
pub struct Hit {
    pub(super) kind: i32,
    pub(super) index: i32,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_hit(
    g: &Grid,
    count: usize,
    page: i32,
    pages: i32,
    x: f32,
    y: f32,
    collection: bool,
) -> Hit {
    for (kind, visible, r) in [
        (5, collection, g.back),
        (2, !collection, g.add),
        (6, !collection, g.maximize),
        (3, pages > 1 && page > 0, g.prev),
        (4, pages > 1 && page.saturating_add(1) < pages, g.next),
    ] {
        if visible && r.inside(x, y) {
            return Hit { kind, index: -1 };
        }
    }
    for i in 0..count.min(i32::MAX as usize) as i32 {
        let cell = lens_launchpad_cell(g, i);
        if rect(cell.x + 6., cell.y + 4., cell.w - 12., cell.h - 8.).inside(x, y) {
            return Hit { kind: 1, index: i };
        }
    }
    Hit { kind: 0, index: -1 }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn span<T>(s: &[T]) -> View<T> {
        View {
            data: s.as_ptr(),
            len: s.len(),
        }
    }
    #[test]
    fn single_row_with_tray_and_manager_keeps_original_indices() {
        let tiles = [2, 0, 8, 1, 2, 4, 9, 7].map(|kind| Tile {
            kind,
            scale: 1.,
            rank: 0,
        });
        let order = [0, 1, 2, 3, 4, 5, 6, 7];
        let mut output = [Rect::default(); 8];
        // SAFETY: all descriptors point to live arrays, with 8 unique output slots.
        unsafe {
            let bar = lens_dock_layout(
                span(&tiles),
                span(&order),
                output.as_mut_ptr(),
                10.,
                true,
                ABSENT,
                ABSENT,
                0,
                0.,
            );
            assert!(!bar.stacked);
            assert_eq!(bar.width, 525.);
            for (i, s) in output.iter().enumerate() {
                assert_eq!(s.y, 21.);
                assert_eq!(
                    lens_dock_hit(
                        span(&tiles),
                        span(&output),
                        span(&[]),
                        span(&[]),
                        s.x + s.w / 2.,
                        50.,
                        10.,
                        false
                    ),
                    if i == 5 { ABSENT } else { i }
                );
            }
            assert_eq!(
                lens_dock_hit(
                    span(&tiles),
                    span(&output),
                    span(&[]),
                    span(&[]),
                    30.,
                    100.,
                    10.,
                    false
                ),
                ABSENT
            );
        }
    }
    #[test]
    fn running_apps_and_trailing_controls_remain_in_one_row() {
        for kinds in [&[3, 3, 3, 3, 4, 9, 7][..], &[2, 1, 4, 3, 6, 4, 9, 7][..]] {
            let mut tiles: Vec<_> = kinds
                .iter()
                .map(|&kind| Tile {
                    kind,
                    scale: 1.,
                    rank: 0,
                })
                .collect();
            let order: Vec<_> = (0..tiles.len()).collect();
            let mut slots = vec![Rect::default(); tiles.len()];
            for bottom in [false, true] {
                for zoom in [1., 1.5] {
                    tiles[0].scale = zoom;
                    let bar = arrange(
                        &tiles, &order, &mut slots, 10., bottom, ABSENT, ABSENT, 0, 0.,
                    );
                    assert!(!bar.stacked);
                    assert_eq!(
                        slots.last().unwrap().x + slots.last().unwrap().w + 24.,
                        bar.width
                    );
                    assert!(
                        slots
                            .windows(2)
                            .all(|pair| pair[0].x + pair[0].w + 10. == pair[1].x)
                    );
                    for (i, r) in slots.iter().enumerate() {
                        assert_eq!(r.y, 21.);
                        assert_eq!(
                            hit(
                                span(&tiles),
                                span(&slots),
                                span(&[]),
                                r.x + r.w / 2.,
                                50.,
                                10.,
                                bar.stacked,
                                |_| 0.
                            ),
                            if tiles[i].kind == 4 { ABSENT } else { i }
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn grid_resizes_and_hit_areas_follow_page() {
        for (w, h) in [(900., 540.), (480., 322.), (1920., 1080.)] {
            for kind in 0..4 {
                let g = lens_launchpad_grid(w, h, kind == 1, 100, kind == 2, kind == 3, false);
                for index in 0..g.rows * g.columns {
                    let cell = lens_launchpad_cell(&g, index);
                    let hit = lens_launchpad_hit(
                        &g,
                        (g.rows * g.columns) as usize,
                        0,
                        2,
                        cell.x + cell.w / 2.,
                        cell.y + cell.h / 2.,
                        kind == 1,
                    );
                    assert_eq!((hit.kind, hit.index), (1, index));
                }
            }
        }
    }
}

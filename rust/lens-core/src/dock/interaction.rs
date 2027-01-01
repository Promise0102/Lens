//! Pointer, preview and drag decisions. The host owns Win32 timers and capture.
use super::layout::{Grid, Rect, lens_launchpad_cell, lens_launchpad_hit};
use super::{ABSENT, View, launch::Launch};

#[repr(i32)]
#[derive(PartialEq, Debug)]
pub enum Hover {
    Idle,
    Keep,
    Leave,
    Hide,
    Schedule,
}

mod gallery;

fn lens_dock_hover(
    hover: usize,
    kind: i32,
    running: bool,
    dragging: bool,
    preview: usize,
    pending: usize,
) -> Hover {
    let valid =
        hover != ABSENT && !dragging && (matches!(kind, 3 | 6) || running && matches!(kind, 1 | 2));
    if valid {
        if hover == preview || hover == pending {
            Hover::Keep
        } else {
            Hover::Schedule
        }
    } else if hover == ABSENT && !dragging && preview != ABSENT {
        Hover::Leave
    } else if pending == ABSENT && preview == ABSENT {
        Hover::Idle
    } else {
        Hover::Hide
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_hovering(
    x: f32,
    y: f32,
    bar: Rect,
    dragging: bool,
    on_item: bool,
) -> bool {
    dragging
        || (y >= bar.y && y <= bar.y + bar.h && x >= bar.x && x <= bar.x + bar.w)
        || (on_item && y >= bar.y - 29.)
}

#[repr(C)]
#[derive(Debug, PartialEq)]
pub struct Page {
    pub(super) size: i32,
    pub(super) pages: i32,
    pub(super) start: usize,
    pub(super) count: usize,
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_page(grid: &Grid, total: usize, page: i32) -> Page {
    let size = grid.columns.saturating_mul(grid.rows).max(1);
    let pages = total.div_ceil(size as usize).clamp(1, i32::MAX as usize) as i32;
    let start = (page.max(0) as usize)
        .saturating_mul(size as usize)
        .min(total);
    Page {
        size,
        pages,
        start,
        count: (total - start).min(size as usize),
    }
}

/// Rebuilt only when the filtered inventory changes. Ordinary entries may
/// pass a folder while dragging but the folder itself must keep its slot.
#[derive(Default)]
pub(super) struct Catalog {
    pub(super) flags: Vec<u8>,
    // Number of ordinary entries strictly before each slot.
    rank: Vec<usize>,
    ordinary: Vec<usize>,
}
impl Catalog {
    fn rebuild(&mut self, flags: &[u8]) {
        self.flags.clear();
        self.flags.extend_from_slice(flags);
        self.rank.clear();
        self.ordinary.clear();
        self.rank.reserve(flags.len());
        self.ordinary.reserve(flags.len());
        for (i, &flag) in flags.iter().enumerate() {
            self.rank.push(self.ordinary.len());
            if flag == 0 {
                self.ordinary.push(i);
            }
        }
    }
    fn page(&self, from: i32, to: i32, inside: bool, start: usize, dest: &mut [usize]) {
        let from = if to < 0 { ABSENT } else { from as usize };
        let to = (to as usize).min(self.flags.len().saturating_sub(1));
        let active = from < self.flags.len() && from != to;
        let fixed = active && !inside && self.flags[from] == 0;
        let (first, last) = if fixed {
            // For a forward move onto a folder, insert after the last
            // ordinary slot before it. A backward move inserts before the next.
            (
                self.rank[from],
                self.rank[to] - usize::from(from < to && self.flags[to] != 0),
            )
        } else {
            (from, to)
        };
        let source = |i: usize| {
            if i == last {
                first
            } else if first <= i && i < last {
                i + 1
            } else if last < i && i <= first {
                i - 1
            } else {
                i
            }
        };
        for (offset, out) in dest.iter_mut().enumerate() {
            let i = start + offset;
            *out = if !active || fixed && self.flags[i] != 0 {
                i
            } else if fixed {
                self.ordinary[source(self.rank[i])]
            } else {
                source(i)
            };
        }
    }
}

/// # Safety
/// The marker slice remains readable for this call. No native data is retained.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_launchpad_catalog(a: &mut Launch, groups: View<u8>) {
    a.gesture.replaced();
    a.catalog.rebuild(groups.slice());
}

/// # Safety
/// The host supplies a distinct writable array of capacity slots. The requested
/// page (or the final committed permutation) is written without any allocation.
pub(super) unsafe fn lens_launchpad_preview(
    a: &Launch,
    from: i32,
    to: i32,
    inside: bool,
    start: usize,
    dest: *mut usize,
    capacity: usize,
) -> usize {
    let n = capacity.min(a.catalog.flags.len().saturating_sub(start));
    if n == 0 || dest.is_null() {
        return 0;
    }
    // SAFETY: n is bounded by the host-provided writable capacity.
    let slots = unsafe { std::slice::from_raw_parts_mut(dest, n) };
    a.catalog.page(from, to, inside, start, slots);
    n
}

#[repr(C)]
#[derive(Debug, PartialEq)]
pub struct Drop {
    pub(super) slot: i32,
    pub(super) collection: i32,
}

/// Markers are 0 for an ordinary entry, 1 for a folder without an ID and
/// 2 for a folder that can receive drops.
pub(super) fn lens_launchpad_drop(
    a: &Launch,
    grid: &Grid,
    dragged: i32,
    page: i32,
    x: f32,
    y: f32,
    inside: bool,
) -> Drop {
    let flags = &a.catalog.flags;
    let p = lens_launchpad_page(grid, flags.len(), page);
    if !inside && flags.get(dragged as usize) == Some(&0) {
        let hit = lens_launchpad_hit(grid, p.count, page, p.pages, x, y, false);
        if hit.kind == 1 && hit.index >= 0 {
            let index = p.start + hit.index as usize;
            if flags.get(index) == Some(&2) {
                return Drop {
                    slot: dragged,
                    collection: index as i32,
                };
            }
        }
    }
    let mut best = 0;
    let mut distance = 1e9f32;
    for i in 0..p.size {
        let cell = lens_launchpad_cell(grid, i);
        let dx = cell.x + cell.w / 2. - x;
        let dy = cell.y + cell.h / 2. - y;
        let d = dx * dx + dy * dy;
        if d < distance {
            best = i;
            distance = d;
        }
    }
    Drop {
        slot: (page * p.size + best).min(flags.len() as i32 - 1),
        collection: -1,
    }
}

pub(super) fn lens_launchpad_edge(
    grid: Rect,
    x: f32,
    now: u64,
    direction: &mut i32,
    since: &mut u64,
) -> i32 {
    let next = if x < grid.x + 32. {
        -1
    } else if x > grid.x + grid.w - 32. {
        1
    } else {
        0
    };
    if next != *direction {
        *direction = next;
        *since = now;
    } else if next != 0 && now.wrapping_sub(*since) >= 550 {
        *since = now;
        return next;
    }
    0
}

#[cfg(test)]
mod tests {
    use super::super::layout::lens_launchpad_grid;
    use super::*;
    #[test]
    fn hover_crosses_gap_or_sweeps_to_another_window() {
        assert_eq!(
            lens_dock_hover(1, 3, false, false, ABSENT, ABSENT),
            Hover::Schedule
        );
        assert_eq!(lens_dock_hover(1, 3, false, false, ABSENT, 1), Hover::Keep);
        assert_eq!(
            lens_dock_hover(2, 2, true, false, 1, ABSENT),
            Hover::Schedule
        );
        assert_eq!(lens_dock_hover(2, 2, false, false, 1, ABSENT), Hover::Hide);
        assert_eq!(
            lens_dock_hover(ABSENT, -1, false, false, 1, ABSENT),
            Hover::Leave
        );
        assert_eq!(lens_dock_hover(1, 6, false, true, 1, ABSENT), Hover::Hide);
        assert_eq!(
            lens_dock_hover(4, 9, false, false, ABSENT, ABSENT),
            Hover::Idle
        );
    }
    fn reference(flags: &[u8], from: usize, to: usize, inside: bool) -> Vec<usize> {
        let mut order: Vec<_> = (0..flags.len()).collect();
        let moved = order.remove(from);
        order.insert(to, moved);
        if !inside && flags[from] == 0 {
            let mut movable = order.iter().copied().filter(|&i| flags[i] == 0);
            (0..flags.len())
                .map(|i| {
                    if flags[i] != 0 {
                        i
                    } else {
                        movable.next().unwrap()
                    }
                })
                .collect()
        } else {
            order
        }
    }

    #[test]
    fn pages_match_committed_order_with_every_seven_slot_folder_mask() {
        let mut a = Launch::default();
        for mask in 0..128 {
            let flags: [u8; 7] = std::array::from_fn(|i| if mask & (1 << i) == 0 { 0 } else { 2 });
            a.catalog.rebuild(&flags);
            for inside in [true, false] {
                for from in 0..7 {
                    for to in 0..7 {
                        let expected = reference(&flags, from, to, inside);
                        let mut slots = [ABSENT; 7];
                        for (i, part) in slots.chunks_mut(3).enumerate() {
                            a.catalog.page(from as i32, to as i32, inside, i * 3, part);
                        }
                        assert_eq!(slots.as_slice(), expected);
                    }
                }
            }
        }
    }

    #[test]
    fn filtered_pages_reindex_same_length_changes_and_cross_page_drags() {
        let grid = lens_launchpad_grid(900., 540., false, 100, false, false, false);
        let mut a = Launch::default();
        let size = lens_launchpad_page(&grid, 200, 0).size as usize;
        let mut flags = vec![0; size * 3 + 5];
        flags[size + 2] = 2;
        flags[3] = 1;
        let load = |a: &mut Launch, flags: &[u8]| {
            // SAFETY: markers are copied during the synchronous call.
            unsafe {
                lens_launchpad_catalog(
                    a,
                    View {
                        data: flags.as_ptr(),
                        len: flags.len(),
                    },
                )
            }
        };
        load(&mut a, &flags);
        let c = lens_launchpad_cell(&grid, 2);
        let hit = |a: &Launch| {
            lens_launchpad_drop(a, &grid, 0, 1, c.x + 10., c.y + 10., false).collection
        };
        assert_eq!(hit(&a), (size + 2) as i32);
        let mut out = vec![ABSENT; size + 1];
        let mut page = |a: &Launch, from: i32, to: i32, number: i32| {
            let range = lens_launchpad_page(&grid, a.catalog.flags.len(), number);
            out.fill(ABSENT);
            // SAFETY: out holds size writable entries followed by a sentinel.
            let count = unsafe {
                lens_launchpad_preview(a, from, to, false, range.start, out.as_mut_ptr(), size)
            };
            assert_eq!(count, range.count);
            assert_eq!(out[count], ABSENT);
            out[..count].to_vec()
        };
        for (from, to) in [(0, size * 3 + 4), (size * 3 + 2, 0), (size + 1, size + 2)] {
            let actual: Vec<_> = (0..4)
                .flat_map(|n| page(&a, from as i32, to as i32, n))
                .collect();
            assert_eq!(actual, reference(&flags, from, to, false));
        }
        // Folder changed without a length change. Then filter to a short
        // page, clear everything, and restore the original unfiltered list.
        flags.swap(size + 2, size + 4);
        load(&mut a, &flags);
        assert_eq!(hit(&a), -1);
        load(&mut a, &[2, 0, 0]);
        assert_eq!(page(&a, 1, 2, 0), [0, 2, 1]);
        assert_eq!(page(&a, 1, -1, 0), [0, 1, 2]);
        assert_eq!(page(&a, 900, 0, 0), [0, 1, 2]);
        load(&mut a, &[]);
        assert!(page(&a, 0, 1, 0).is_empty());
        flags.swap(size + 2, size + 4);
        load(&mut a, &flags);
        assert_eq!(hit(&a), (size + 2) as i32);
    }

    #[test]
    fn launcher_drag_keeps_collection_stationary_and_times_page_turns() {
        let grid = lens_launchpad_grid(900., 540., false, 100, false, false, false);
        let flags = [0u8, 2, 0, 0];
        let groups = View {
            data: flags.as_ptr(),
            len: flags.len(),
        };
        let c = lens_launchpad_cell(&grid, 1);
        let mut a = Launch::default();
        let mut rows = [0; 4];
        // SAFETY: groups borrows local flags, rows is independent writable storage.
        unsafe {
            lens_launchpad_catalog(&mut a, groups);
            assert_eq!(
                lens_launchpad_preview(&a, 0, 3, false, 0, rows.as_mut_ptr(), rows.len()),
                4
            );
            assert_eq!(rows, [2, 1, 3, 0]);
            assert_eq!(
                lens_launchpad_drop(&a, &grid, 0, 0, c.x + 10., c.y + 10., false),
                Drop {
                    slot: 0,
                    collection: 1
                }
            );
            assert_eq!(
                lens_launchpad_drop(&a, &grid, 0, 0, 999., 999., false),
                Drop {
                    slot: 3,
                    collection: -1
                }
            );
        }
        let (mut dir, mut since) = (0, 0);
        let mut turn = |x, t| lens_launchpad_edge(c, x, t, &mut dir, &mut since);
        assert_eq!(turn(c.x, 100), 0);
        assert_eq!(turn(c.x, 649), 0);
        assert_eq!(turn(c.x, 650), -1);
        assert_eq!(turn(c.x + c.w, 660), 0);
        assert_eq!(turn(c.x + c.w, 1210), 1);
    }
}

#[repr(C)]
#[derive(Default)]
pub struct Press {
    body: u64,
    close: u64,
    middle: u64,
}
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ResultKind {
    None,
    Capture,
    Cancel,
    Close,
    Focus,
    Page,
}
#[repr(C)]
pub struct Decision {
    window: u64,
    page: usize,
    action: ResultKind,
}
#[allow(clippy::too_many_arguments)]
fn lens_dock_preview_input(
    p: &mut Press,
    event: u32,
    body: u64,
    button: u64,
    conflict: bool,
    can_close: bool,
    page: usize,
    size: usize,
    count: usize,
) -> Decision {
    use ResultKind::*;
    let mut result = Decision {
        window: 0,
        page,
        action: None,
    };
    match event {
        0 if p.close != 0 && p.close != button => {
            *p = Press::default();
            result.action = Cancel;
        }
        1 | 3 => {
            *p = Press::default();
            if !conflict {
                if event == 3 {
                    if can_close {
                        p.middle = body;
                    }
                } else if button != 0 {
                    p.close = button;
                    result.action = Capture;
                } else {
                    p.body = body;
                }
            }
        }
        2 | 4 => {
            let prev = std::mem::take(p);
            if !conflict {
                if event == 4 {
                    if can_close && body != 0 && prev.middle == body {
                        result.window = body;
                        result.action = Close;
                    }
                } else if prev.close != 0 || button != 0 {
                    if button != 0 && prev.close == button {
                        result.window = button;
                        result.action = Close;
                    }
                } else if body != 0 && prev.body == body {
                    result.window = body;
                    result.action = Focus;
                }
            }
        }
        5 | 6 => {
            *p = Press::default();
            let last = count.saturating_sub(1) / size.max(1);
            result.page = if event == 5 {
                page.saturating_sub(1)
            } else {
                page.saturating_add(1).min(last)
            };
            if result.page != page {
                result.action = Page;
            }
        }
        _ => {}
    }
    result
}

#[cfg(test)]
mod preview_tests {
    use super::*;
    use ResultKind::*;
    #[test]
    fn close_requires_the_same_button_and_capture() {
        let mut p = Press::default();
        let mut input = |event, body, button, conflict, can_close| {
            lens_dock_preview_input(&mut p, event, body, button, conflict, can_close, 0, 6, 7)
        };
        assert_eq!(input(1, 9, 9, false, true).action, Capture);
        assert_eq!(input(0, 9, 0, false, true).action, Cancel);
        assert_eq!(input(2, 9, 9, false, true).action, None);
        input(1, 9, 9, false, true);
        assert_eq!(input(2, 8, 8, false, true).action, None);
        input(1, 9, 9, false, true);
        assert_eq!(input(2, 9, 9, false, true).action, Close);
        input(1, 9, 0, false, true);
        assert_eq!(input(2, 9, 0, false, true).action, Focus);
        input(3, 9, 0, false, true);
        assert_eq!(input(4, 9, 0, false, false).action, None);
        input(3, 9, 0, false, true);
        assert_eq!(input(4, 9, 0, true, true).action, None);
        input(1, 9, 0, false, true);
        assert_eq!(input(6, 0, 0, false, true).page, 1);
        assert_eq!(input(2, 9, 0, false, true).action, None);
    }
}

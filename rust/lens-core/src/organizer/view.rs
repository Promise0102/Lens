//! Shared logical geometry for hit tests, painting, and marquee selection.
use super::ffi::View;
use crate::dock::{Rect, rect};
pub(super) type Wide = View<u16>;
pub(super) const NONE: usize = usize::MAX;
#[derive(Default, Debug, Copy, Clone)]
#[repr(C)]
pub(super) struct Point {
    pub x: f32,
    pub y: f32,
}
#[derive(Default, Debug, Copy, Clone)]
#[repr(C)]
pub(super) struct Cell {
    pub index: usize,
    pub bounds: Rect,
}
pub(super) fn intersects(a: Rect, b: Rect) -> bool {
    a.w > 0.
        && a.h > 0.
        && b.w > 0.
        && b.h > 0.
        && a.x < b.x + b.w
        && a.x + a.w > b.x
        && a.y < b.y + b.h
        && a.y + a.h > b.y
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_tab_width(label: Wide) -> f32 {
    let mut width = 0.;
    for &c in label.slice() {
        width += match c {
            0xdc00..=0xdfff => 0.,
            0x2e80.. => 13.,
            32 => 3.6,
            65..=90 => 8.4,
            _ => 7.,
        }
    }
    (24_f32 + width).max(56.)
}
#[repr(C)]
pub(super) struct Panel {
    pub title: Wide,
    pub tabs: View<Wide>,
    order: View<usize>,
    pub count: usize,
    pub active: usize,
    pub lifted: usize,
    pub width: f32,
    pub height: f32,
    scroll: f32,
    tab_scroll: f32,
    unfold: f32,
    scale: i32,
    pub spacing: i32,
    collapsed: bool,
    pub list: bool,
    pub search: bool,
    pub names: bool,
    pub filtered: bool,
}
#[repr(C)]
#[derive(Default)]
pub(super) struct Layout {
    pub title: Rect,
    pub header: Rect,
    pub strip: Rect,
    pub viewport: Rect,
    pub input: Rect,
    max_scroll: f32,
    max_tab_scroll: f32,
    pub collapsed: bool,
}
#[repr(C)]
pub(super) struct Material {
    area: Rect,
    radius: f32,
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_search_panel(
    input: Rect,
    collapsed: bool,
    unfold: f32,
    search: bool,
) -> Material {
    let area = if !collapsed && unfold > 0. && search {
        rect(input.x - 6., input.y - 2., input.w + 12., input.h + 4.)
    } else {
        Rect::default()
    };
    Material {
        area,
        radius: area.h / 2.,
    }
}
#[derive(Default)]
pub(super) struct Grid {
    pub layout: Layout,
    pub tabs: Vec<Rect>,
    pub count: usize,
    columns: usize,
    origin: Point,
    cell: Rect,
    gap: f32,
}
impl Panel {
    pub fn scale(&self) -> f32 {
        self.scale.clamp(50, 120) as f32 / 100.
    }
    fn explicit(&self) -> bool {
        self.filtered || !self.order.slice().is_empty()
    }
    pub fn geometry(&self) -> Grid {
        let mut g = Grid::default();
        let l = &mut g.layout;
        let y = if self.collapsed {
            (self.height - 22.) / 2.
        } else {
            8. + (1. - self.unfold) * 3.
        };
        let width = (self.width - 28.).max(0.);
        let title = rect(14., y, width, 22.);
        l.collapsed = self.collapsed;
        l.header = rect(
            0.,
            0.,
            self.width,
            if self.collapsed { self.height } else { 36. },
        );
        l.title = title;
        l.title.w = width.min(lens_organizer_tab_width(self.title));
        let tabs = self.tabs.slice();
        if tabs.len() > 1 {
            l.strip = title;
            if self.lifted != NONE {
                let mut x = 0.;
                g.tabs.reserve(tabs.len());
                for &name in tabs {
                    let w = width.min(lens_organizer_tab_width(name));
                    g.tabs.push(rect(14. + x, y, w, 22.));
                    x += w + 4.;
                }
                l.max_tab_scroll = (x - 4. - width).max(0.);
                let scroll = self.tab_scroll.clamp(0., l.max_tab_scroll);
                for tab in &mut g.tabs {
                    tab.x -= scroll;
                }
                if let Some(&r) = g.tabs.get(self.active) {
                    l.title = r;
                }
            } else {
                let active = self.active.min(tabs.len() - 1);
                l.title.w = width.min(lens_organizer_tab_width(tabs[active]));
                g.tabs.resize(tabs.len(), Rect::default());
                g.tabs[active] = l.title;
            }
        }
        if self.collapsed {
            return g;
        }
        let top = if self.search {
            l.input = rect(20., 39., (self.width - 40.).max(0.), 26.);
            74.
        } else {
            36.
        };
        let view = rect(
            12.,
            top,
            (self.width - 24.).max(0.),
            (self.height - top - 13.).max(0.),
        );
        l.viewport = view;
        let scale = self.scale();
        let w = if self.list {
            view.w
        } else {
            view.w.min(44. * scale)
        };
        let h = if self.list {
            42_f32.max(42. * scale)
        } else if self.names {
            52.5 * scale + 34.
        } else {
            44. * scale
        };
        let gap = self.spacing.max(0) as f32 * if self.list { 0.5 } else { 1. };
        let count = if self.explicit() {
            self.order.slice().len()
        } else {
            self.count
        };
        // Maintain the saved column count. Any horizontal slack is for labels.
        let columns = if self.list || w + gap <= 0. {
            1
        } else {
            (((self.width - 42.).max(0.) + gap) / (w + gap)).floor() as usize
        }
        .min(count)
        .max(1);
        let rows = count.div_ceil(columns);
        let content = if rows == 0 {
            0.
        } else {
            rows as f32 * (h + gap) - gap
        };
        l.max_scroll = (content + 6. - view.h).max(0.);
        let extent = columns as f32 * w + (columns - 1) as f32 * gap;
        g.origin = Point {
            x: view.x + ((view.w - extent) * 0.5).max(0.),
            y: top - self.scroll.clamp(0., l.max_scroll),
        };
        g.cell = rect(0., 0., w, h);
        g.gap = gap;
        g.columns = columns;
        g.count = count;
        g
    }
}
impl Grid {
    pub fn cell(&self, p: &Panel, i: usize) -> Cell {
        let x = self.origin.x + (i % self.columns) as f32 * (self.cell.w + self.gap);
        let y = self.origin.y + (i / self.columns) as f32 * (self.cell.h + self.gap);
        Cell {
            index: p.order.slice().get(i).copied().unwrap_or(i),
            bounds: rect(x, y, self.cell.w, self.cell.h),
        }
    }
}
/// # Safety
/// Caller owns writable space for the given number of cells and tab rectangles.
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_organizer_layout(
    panel: &Panel,
    cells: *mut Cell,
    tabs: *mut Rect,
) -> Layout {
    let g = panel.geometry();
    // SAFETY: each count is determined from the same immutable panel descriptors.
    unsafe {
        for i in 0..g.count {
            cells.add(i).write(g.cell(panel, i));
        }
        if !g.tabs.is_empty() {
            std::ptr::copy_nonoverlapping(g.tabs.as_ptr(), tabs, g.tabs.len());
        }
    }
    g.layout
}
#[derive(Default, Debug, PartialEq)]
#[repr(C)]
struct Hit {
    kind: i32,
    index: usize,
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_hit(p: &Panel, x: f32, y: f32) -> Hit {
    let g = p.geometry();
    let l = &g.layout;
    if g.tabs.is_empty() && l.title.inside(x, y) {
        return Hit { kind: 2, index: 0 };
    }
    if l.strip.inside(x, y) {
        if let Some(index) = g.tabs.iter().position(|t| t.inside(x, y)) {
            return Hit { kind: 4, index };
        }
        return Hit { kind: 5, index: 0 };
    }
    if l.header.inside(x, y) {
        return Hit { kind: 5, index: 0 };
    }
    if l.viewport.inside(x, y) && g.count > 0 && x >= g.origin.x && y >= g.origin.y {
        let col = ((x - g.origin.x) / (g.cell.w + g.gap)) as usize;
        let row = ((y - g.origin.y) / (g.cell.h + g.gap)) as usize;
        let idx = row.saturating_mul(g.columns).saturating_add(col);
        if col < g.columns && idx < g.count {
            let c = g.cell(p, idx);
            if c.bounds.inside(x, y) {
                return Hit {
                    kind: 1,
                    index: c.index,
                };
            }
        }
    }
    Hit::default()
}
const _: () = {
    use std::mem::size_of;
    assert!(size_of::<Layout>() == 92 && size_of::<Material>() == 20);
    #[cfg(target_pointer_width = "64")]
    assert!(size_of::<Panel>() == 112 && size_of::<Cell>() == 24 && size_of::<Hit>() == 16);
};

#[cfg(test)]
pub(super) fn sample(count: usize) -> Panel {
    Panel {
        title: View::new(&[65, 66]),
        tabs: View::new(&[]),
        order: View::new(&[]),
        count,
        active: 0,
        lifted: NONE,
        width: 400.,
        height: 270.,
        scroll: 0.,
        tab_scroll: 0.,
        unfold: 1.,
        scale: 70,
        spacing: 8,
        collapsed: false,
        list: false,
        search: false,
        names: true,
        filtered: false,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grid_list_filtered_and_folded_share_hit_geometry() {
        let mut p = sample(101);
        for scale in [50, 70, 100, 120] {
            for list in [false, true] {
                p.scale = scale;
                p.list = list;
                p.scroll = 23.;
                let g = p.geometry();
                for i in 0..g.count {
                    let r = g.cell(&p, i).bounds;
                    let (x, y) = (r.x + r.w / 2., r.y + r.h / 2.);
                    if g.layout.viewport.inside(x, y) {
                        assert_eq!(lens_organizer_hit(&p, x, y), Hit { kind: 1, index: i });
                    }
                }
                assert!(g.layout.max_scroll > 0.);
            }
        }
        p.search = true;
        p.filtered = true;
        p.order = View::new(&[72, 0, 20]);
        let g = p.geometry();
        assert_eq!(g.count, 3);
        assert_eq!(lens_organizer_hit(&p, 30., 80.).index, 72);
        assert_eq!(lens_organizer_hit(&p, 30., 48.), Hit::default());
        let tabs = [View::new(&[65]), View::new(&[66])];
        p.tabs = View::new(&tabs);
        p.active = 1;
        p.collapsed = true;
        p.height = 44.;
        assert_eq!(p.geometry().count, 0);
        assert_eq!(lens_organizer_hit(&p, 17., 20.), Hit { kind: 4, index: 1 });
        p.lifted = 1;
        assert_eq!(lens_organizer_hit(&p, 17., 20.), Hit { kind: 4, index: 0 });
        assert_eq!(lens_organizer_hit(&p, 386., 20.).kind, 5);
    }
}

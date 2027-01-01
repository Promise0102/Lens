//! File tray and clipboard. Only the visible rows borrow labels and bitmaps.
//! A drag addresses a frozen order of IDs; the host rechecks it before commit.
use super::{
    Text,
    paint::*,
    timing::{Hover, lens_island_highlight},
};
use std::ffi::c_void;
const GREEN: u32 = 0x30d158;
pub(super) const FILE: i32 = 3100;
pub(super) const CLIP: i32 = 10000;
pub(super) const DELETE: i32 = 12000;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Point {
    x: f32,
    y: f32,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Grid {
    count: usize,
    offset: usize,
    w: f32,
    h: f32,
    slide: f32,
    clipboard: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_file_columns(w: f32) -> usize {
    ((w - 36.) / 68.).floor().clamp(1., 32.) as usize
}
impl Grid {
    fn capacity(self) -> usize {
        if self.clipboard {
            5
        } else {
            lens_island_file_columns(self.w)
        }
    }
    fn limit(self) -> usize {
        self.count.saturating_sub(self.capacity())
    }
    fn visible(self) -> usize {
        self.count.saturating_sub(self.offset).min(self.capacity())
    }
    fn bounds(self, slot: usize) -> Rect {
        if self.clipboard {
            rect(14., 35. + slot as f32 * 24., self.w - 30., 22.)
        } else {
            let step = (self.w - 36.) / self.capacity() as f32;
            rect(18. + slot as f32 * step, 35., step - 4., 94.)
        }
    }
    fn contains(self, p: Point) -> bool {
        rect(14., 35., self.w - 28., self.h - 65.).contains(p.x, p.y)
    }
    fn first(self) -> i32 {
        if self.clipboard { CLIP } else { FILE }
    }
    fn auto_scroll(self, p: Point) -> i32 {
        let (back, forward) = if self.clipboard {
            if p.x < 14. || p.x > self.w - 14. {
                return 0;
            }
            (
                (30.0..47.0).contains(&p.y),
                p.y > 143. && p.y < self.h - 27.,
            )
        } else {
            if !(35.0..129.0).contains(&p.y) {
                return 0;
            }
            (
                (0.0..32.0).contains(&p.x),
                p.x > self.w - 32. && p.x < self.w,
            )
        };
        if back && self.offset > 0 {
            -1
        } else if forward && self.offset < self.limit() {
            1
        } else {
            0
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Drag {
    from: usize,
    to: usize,
    p: Point,
    grab: Point,
    scroll_at: f64,
}
impl Drag {
    fn original(self, i: usize) -> usize {
        if i == self.to {
            self.from
        } else if (self.from..self.to).contains(&i) {
            i + 1
        } else if self.to < i && i <= self.from {
            i - 1
        } else {
            i
        }
    }
    fn aim(&mut self, g: Grid) {
        if !g.contains(self.p) {
            return;
        }
        let p = self.p;
        let mut closest = f32::INFINITY;
        let mut before = g.offset + g.visible();
        let mut last = None;
        for slot in 0..g.visible() {
            let r = g.bounds(slot);
            let i = g.offset + slot;
            if i == self.from {
                if r.contains(p.x, p.y) {
                    return;
                }
                continue;
            }
            let dist = (p.x - r.x - r.w / 2.).powi(2) + (p.y - r.y - r.h / 2.).powi(2);
            if dist < closest {
                closest = dist;
                before = i;
            }
            last = Some(r);
        }
        // The first hidden cell follows the last visible one on a scrolled page.
        if last.is_some_and(|r| {
            if g.clipboard {
                p.y >= r.y + r.h
            } else {
                p.x >= r.x + r.w
            }
        }) {
            before = g.offset + g.visible();
        }
        self.to = before
            .saturating_sub(usize::from(before > self.from))
            .min(g.count.saturating_sub(1));
    }
}

#[derive(Clone, Copy, Default)]
struct Axis {
    value: f32,
    v: f32,
}
impl Axis {
    fn track(&mut self, t: f32, dt: f32) {
        self.v = if dt > 0. {
            ((t - self.value) / dt).clamp(-2400., 2400.)
        } else {
            0.
        };
        self.value = t;
    }
    fn step(&mut self, t: f32, dt: f32, epsilon: f32, snap: bool) -> bool {
        // Preserve release velocity using the organizer's damped spring.
        let d = self.value - t;
        if !snap && (d.abs() > epsilon || self.v.abs() > epsilon * 26.) {
            let decay = 0.78 * 26.;
            let f = 26. * (1. - 0.78_f32.powi(2)).sqrt();
            let att = (-decay * dt).exp();
            let (sin, cos) = (f * dt).sin_cos();
            self.value = t + att * (d * cos + (self.v + decay * d) * sin / f);
            self.v = att * (self.v * cos - (decay * self.v + 26. * 26. * d) * sin / f);
            if (self.value - t).abs() > epsilon || self.v.abs() > epsilon * 26. {
                return true;
            }
        }
        self.track(t, 0.);
        false
    }
}
#[derive(Default)]
struct Cell {
    index: usize,
    axes: [Axis; 6],
    held: bool,
    floating: bool,
}
impl Cell {
    fn update(&mut self, target: Rect, drag: Option<Drag>, dt: f32, snap: bool) -> bool {
        let old = self.held;
        let drag = drag.filter(|d| d.from == self.index);
        self.held = drag.is_some();
        let [x, y, w, h, scale, lift] = &mut self.axes;
        let mut moving = false;
        if let Some(d) = drag {
            let elapsed = if old && !snap { dt } else { 0. };
            x.track(d.p.x - d.grab.x, elapsed);
            y.track(d.p.y - d.grab.y, elapsed);
            w.track(target.w, 0.);
            h.track(target.h, 0.);
            self.floating = true;
        } else {
            moving |= x.step(target.x, dt, 0.02, snap);
            moving |= y.step(target.y, dt, 0.02, snap);
            moving |= w.step(target.w, dt, 0.02, snap);
            moving |= h.step(target.h, dt, 0.02, snap);
            if !moving {
                self.floating = false;
            }
        }
        moving |= scale.step(if self.held && !snap { 1.12 } else { 1. }, dt, 0.0002, snap);
        moving |= lift.step(if self.held && !snap { 5. } else { 0. }, dt, 0.01, snap);
        moving
    }
}
#[derive(Default)]
pub struct Tray {
    clipboard: bool,
    drag: Option<Drag>,
    cells: Vec<Cell>,
    hits: Vec<(Rect, i32)>,
    slot: Option<Rect>,
    feedback: Axis,
    at: f64,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_tray_new() -> *mut Tray {
    Box::into_raw(Box::default())
}
/// # Safety
/// Pass a live tray once, with no outstanding references.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_island_tray_drop(ptr: *mut Tray) {
    if !ptr.is_null() {
        drop(unsafe { Box::from_raw(ptr) });
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_tray_reset(t: &mut Tray) {
    *t = Tray::default();
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_tray_hit(t: &Tray, x: f32, y: f32) -> i32 {
    t.hits
        .iter()
        .rev()
        .find(|(r, _)| r.contains(x, y))
        .map_or(299, |(_, hit)| *hit)
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_tray_begin(
    t: &mut Tray,
    g: Grid,
    hit: i32,
    start: Point,
    p: Point,
    now: f64,
) -> bool {
    let from = hit.wrapping_sub(g.first()) as usize;
    if from >= g.count || t.clipboard != g.clipboard {
        return false;
    }
    let Some((r, _)) = t.hits.iter().find(|(_, h)| *h == hit) else {
        return false;
    };
    t.drag = Some(Drag {
        from,
        to: from,
        grab: Point {
            x: start.x - r.x + g.slide,
            y: start.y - r.y,
        },
        p,
        scroll_at: now,
    });
    true
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_tray_move(
    t: &mut Tray,
    mut g: Grid,
    p: Point,
    now: f64,
    scroll: bool,
) -> usize {
    if let Some(d) = &mut t.drag {
        if scroll {
            if now - d.scroll_at < 0.16 {
                return g.offset;
            }
            let dir = g.auto_scroll(d.p);
            if dir == 0 {
                return g.offset;
            }
            g.offset = g.offset.saturating_add_signed(dir as isize).min(g.limit());
            d.scroll_at = now;
        } else {
            d.p = p;
        }
        d.aim(g);
    }
    g.offset
}
#[repr(C)]
#[derive(Default, Debug, PartialEq)]
pub struct Reorder {
    from: usize,
    to: usize,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_tray_end(t: &mut Tray, g: Grid, commit: bool) -> Reorder {
    let Some(d) = t.drag.take().filter(|d| {
        commit && g.contains(d.p) && d.from != d.to && d.from < g.count && d.to < g.count
    }) else {
        return Reorder::default();
    };
    for cell in &mut t.cells {
        let i = cell.index;
        cell.index = if i == d.from {
            d.to
        } else if (d.to..d.from).contains(&i) {
            i + 1
        } else if d.from < i && i <= d.to {
            i - 1
        } else {
            i
        };
    }
    Reorder {
        from: d.from,
        to: d.to,
    }
}

#[repr(C)]
pub struct Item {
    label: Text,
    icon: *const c_void,
    kind: u32,
    width: u32,
    height: u32,
    arrival: i32,
}
#[repr(C)]
pub struct Frame {
    grid: Grid,
    now: f64,
    arrived: f64,
    ctx: *mut c_void,
    read: unsafe extern "C" fn(*mut c_void, usize) -> Item,
    hover: Hover,
    alpha: f32,
    copied: i32,
    staged: u32,
    en: bool,
    reduced: bool,
    over: bool,
}
const _: () = assert!(size_of::<Frame>() == 104 && size_of::<Item>() == 40);
fn trash(c: &Canvas, r: Rect, hot: f32, a: f32) {
    if hot > 0. {
        c.round(r, 5., WHITE, 0.085 * a * hot);
    }
    let x = r.x + r.w / 2.;
    let y = r.y + r.h / 2.;
    let ink = (0.38 + 0.54 * hot) * a;
    for (x1, y1, x2, y2) in [
        (-5., -3., 5., -3.),
        (-2., -5., 2., -5.),
        (-4., -1., -3.2, 5.),
        (4., -1., 3.2, 5.),
        (-3.2, 5., 3.2, 5.),
        (-1.3, -1., -1.3, 3.),
        (1.3, -1., 1.3, 3.),
    ] {
        c.line(
            x + x1,
            y + y1,
            x + x2,
            y + y2,
            WHITE,
            ink,
            if x1 == x2 { 0.8 } else { 1.1 },
        );
    }
}
impl Frame {
    fn hot(&self, id: i32) -> f32 {
        lens_island_highlight(&self.hover, id)
    }
    fn tr(&self, zh: &str, en: &str) -> Vec<u16> {
        wide(if self.en { en } else { zh })
    }
    fn paint_cell(&self, c: &Canvas, cell: &Cell, dragging: bool, hits: &mut Vec<(Rect, i32)>) {
        let g = self.grid;
        let a = self.alpha;
        let index = cell.index;
        let action = g.first() + index as i32;
        let [x, y, w, h, scale, lift] = cell.axes.map(|v| v.value);
        let r = rect(x, y, w, h);
        let mut hit = |r: Rect, id| {
            let right = (r.x + r.w).min(g.w - 14.);
            let bottom = (r.y + r.h).min(g.h - 30.);
            let x = r.x.max(14.);
            let y = r.y.max(32.);
            if right > x && bottom > y {
                hits.push((rect(x + g.slide, y, right - x, bottom - y), id));
            }
        };
        hit(r, action);
        // Scratch references stay live through this cell only.
        let item = unsafe { (self.read)(self.ctx, index) };
        if g.clipboard {
            if cell.held {
                c.round(r, 5., 0x1c1c1e, 0.96 * a);
            } else if self.hot(action) > 0. {
                c.round(r, 5., WHITE, 0.055 * a * self.hot(action));
            }
            let copied = self.copied == action;
            if copied {
                c.line(x + 7., y + 11., x + 10., y + 14., GREEN, a, 1.4);
                c.line(x + 10., y + 14., x + 16., y + 6., GREEN, a, 1.4);
            } else if item.kind == 2 && !item.icon.is_null() && item.width > 0 && item.height > 0 {
                let fit = 19. / item.width.max(item.height) as f32;
                let iw = item.width as f32 * fit;
                let ih = item.height as f32 * fit;
                c.image(
                    item.icon,
                    rect(x + 4. + (19. - iw) / 2., y + 1. + (19. - ih) / 2., iw, ih),
                    a,
                    0.,
                );
            } else if item.kind == 1 {
                c.round(rect(x + 5., y + 5., 16., 13.), 2., WHITE, 0.75 * a);
                c.line(x + 7., y + 3., x + 12., y + 3., WHITE, 0.75 * a, 2.);
            } else {
                c.resource(6211, rect(x + 7., y + 3., 13., 16.));
            }
            let label = if copied {
                self.tr("已拷贝", "Copied")
            } else {
                item.label
                    .view()
                    .iter()
                    .map(|&u| if matches!(u, 9 | 10 | 13) { 32 } else { u })
                    .collect()
            };
            c.fitted(
                &label,
                rect(x + 27., y, w - 65., 22.),
                11.5,
                if copied { GREEN } else { WHITE },
                if copied { a } else { 0.88 * a },
                NORMAL,
                LEFT,
            );
            if !cell.held {
                let b = rect(x + w - 24., y + 1., 22., 20.);
                let id = DELETE + index as i32;
                trash(c, b, self.hot(id), a);
                hit(b, id);
            }
        } else {
            let hot = self.hot(action).max(self.hot(action + 100));
            let reveal = if self.arrived < 0. || item.arrival < 0 || self.reduced {
                1.
            } else {
                let t = ((self.now - self.arrived - item.arrival as f64 * 0.025) / 0.28)
                    .clamp(0., 1.) as f32;
                1. - (1. - t).powi(3)
            };
            let dy = (1. - reveal) * 14.;
            let ink = a * reveal * if self.over { 0.23 } else { 1. };
            if hot > 0. && !cell.floating {
                c.round(r, 7., WHITE, 0.055 * a * hot);
            }
            let side = 40. * (0.8 + 0.2 * reveal) * scale;
            if !c.image(
                item.icon,
                rect(
                    x + (w - side) / 2.,
                    y + 11. + dy + (40. - side) / 2. - lift,
                    side,
                    side,
                ),
                ink,
                0.,
            ) {
                c.round(
                    rect(x + (w - 26.) / 2., y + 13. + dy - lift, 26., 33.),
                    3.,
                    0xcbd3e2,
                    0.85 * ink,
                );
            }
            c.fitted(
                item.label.view(),
                rect(x + 2., y + 62. + dy, w - 4., 20.),
                10.5,
                WHITE,
                0.9 * ink,
                NORMAL,
                CENTER,
            );
            if hot > 0. && !cell.floating {
                for d in [-2., 2.] {
                    c.line(
                        x + w - 10. + d,
                        y + 4.,
                        x + w - 10. - d,
                        y + 8.,
                        WHITE,
                        0.64 * a * hot,
                        1.,
                    );
                }
            }
            if !dragging {
                hit(rect(x + w - 20., y - 2., 20., 18.), action + 100);
            }
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_island_tray_draw(t: &mut Tray, c: Canvas, f: &Frame) -> bool {
    let g = f.grid;
    if g.clipboard != t.clipboard {
        lens_island_tray_reset(t);
        t.clipboard = g.clipboard;
    }
    t.hits.clear();
    let a = f.alpha;
    if a <= 0.01 {
        return false;
    }
    let w = g.w;
    let h = g.h;
    let dt = if t.at == 0. {
        0.016
    } else {
        (f.now - t.at).clamp(0., 0.05) as f32
    };
    t.at = f.now;
    let mut moving = t
        .feedback
        .step(if t.drag.is_some() { 1. } else { 0. }, dt, 0.001, f.reduced);
    if t.drag.is_some() || !moving {
        t.slot = None;
    }
    let mut cells = Vec::with_capacity(g.visible());
    for slot in 0..g.visible() {
        let i = slot + g.offset;
        let index = t.drag.map_or(i, |d| d.original(i));
        if index >= g.count {
            continue;
        }
        let r = g.bounds(slot);
        let mut cell = if let Some(k) = t.cells.iter().position(|x| x.index == index) {
            t.cells.swap_remove(k)
        } else {
            let mut new = Cell {
                index,
                ..Default::default()
            };
            new.update(r, None, 0., true);
            new
        };
        moving |= cell.update(r, t.drag, dt, f.reduced);
        if cell.held {
            t.slot = Some(r);
        }
        cells.push(cell);
    }
    cells.sort_by_key(|cell| (cell.floating, cell.held));
    t.cells = cells;
    let tr = |zh: &str, en: &str| f.tr(zh, en);
    if g.clipboard && g.count == 0 {
        c.label(
            &tr("还没有剪贴板记录", "No clipboard history"),
            rect(20., 82., w - 40., 22.),
            12.,
            WHITE,
            0.76 * a,
            MEDIUM,
            CENTER,
        );
        c.label(
            &tr(
                "复制的文字、图片和文件会显示在这里",
                "Text, images and files appear here",
            ),
            rect(20., 108., w - 40., 18.),
            10.5,
            WHITE,
            0.38 * a,
            NORMAL,
            CENTER,
        );
    }
    c.clip(rect(14., 32., w - 28., h - 62.), || {
        if let Some(r) = t.slot {
            let radius = if g.clipboard { 5. } else { 7. };
            c.round(r, radius, WHITE, 0.035 * a);
            c.dashed(
                rect(r.x + 0.5, r.y + 0.5, r.w - 1., r.h - 1.),
                radius,
                WHITE,
                0.22 * a,
                1.,
            );
        }
        for cell in &t.cells {
            f.paint_cell(&c, cell, t.drag.is_some(), &mut t.hits);
        }
    });
    if g.limit() != 0 {
        let (top, track) = if g.clipboard { (35., 117.) } else { (43., 80.) };
        let thumb = (track * g.capacity() as f32 / g.count as f32).max(12.);
        c.round(
            rect(
                w - 11.,
                top + g.offset as f32 / g.limit() as f32 * (track - thumb),
                2.,
                thumb,
            ),
            1.,
            WHITE,
            0.26 * a,
        );
    }
    if g.clipboard {
        c.label(
            &tr("剪贴板历史", "Clipboard history"),
            rect(18., h - 22., w - 90., 16.),
            9.,
            WHITE,
            0.36 * a,
            NORMAL,
            LEFT,
        );
    } else {
        if f.over || g.count == 0 {
            c.dashed(
                rect(14.5, 35.5, w - 29., h - 68.),
                12.,
                WHITE,
                if f.over { 0.66 * a } else { 0.28 * a },
                1.2,
            );
            c.resource(6212, rect(w / 2. - 13., 59., 26., 26.));
            c.label(
                &tr("松开即可暂存", "Release to stage files"),
                rect(24., 96., w - 48., 21.),
                12.,
                WHITE,
                0.94 * a,
                MEDIUM,
                CENTER,
            );
        } else if f.staged > 0 {
            c.label(
                &tr(&format!("已暂存 {} 个文件", f.staged), "Files ready"),
                rect(18., 137., w - 36., 17.),
                10.,
                GREEN,
                0.85 * a,
                NORMAL,
                CENTER,
            );
        }
        if g.count != 0 {
            let copied = f.copied == 204;
            let label = if copied {
                tr("已拷贝", "Copied")
            } else {
                tr("复制全部", "Copy all")
            };
            c.label(
                &label,
                rect(18., h - 22., w - 90., 16.),
                9.,
                if copied { GREEN } else { WHITE },
                if copied {
                    a
                } else {
                    (0.48 + 0.42 * f.hot(204)) * a
                },
                NORMAL,
                LEFT,
            );
            t.hits
                .insert(0, (rect(14. + g.slide, h - 26., 84., 24.), 204));
        }
    }
    let clear = if g.clipboard { 202 } else { 203 };
    c.label(
        &tr("清除", "Clear"),
        rect(w - 61., h - 23., 39., 18.),
        10.,
        WHITE,
        (0.48 + 0.42 * f.hot(clear)) * a,
        NORMAL,
        RIGHT,
    );
    t.hits
        .insert(0, (rect(w - 66. + g.slide, h - 27., 50., 24.), clear));
    moving || t.drag.is_some()
}

#[cfg(test)]
mod tests {
    use super::super::paint::probe::Probe;
    use super::*;
    fn frame() -> Frame {
        unsafe extern "C" fn read(_: *mut c_void, i: usize) -> Item {
            assert!(i < 10);
            let label = &[65u16, 10, 66];
            Item {
                label: Text {
                    ptr: label.as_ptr(),
                    size: 3,
                },
                kind: 0,
                icon: std::ptr::null(),
                width: 0,
                height: 0,
                arrival: -1,
            }
        }
        Frame {
            grid: Grid {
                count: 10,
                w: 360.,
                h: 184.,
                clipboard: true,
                ..Default::default()
            },
            now: 1.,
            arrived: -1.,
            ctx: std::ptr::null_mut(),
            read,
            hover: Hover::default(),
            alpha: 1.,
            copied: -1,
            staged: 0,
            en: false,
            reduced: false,
            over: false,
        }
    }
    #[test]
    fn rows_slide_and_delete_takes_priority_without_reading_hidden_text() {
        let mut t = Tray::default();
        let mut p = Probe::default();
        let mut f = frame();
        f.grid.slide = 8.;
        assert!(!lens_island_tray_draw(&mut t, p.canvas(), &f));
        assert_eq!(p.depth, 0);
        assert_eq!(p.labels.iter().filter(|s| *s == "A B").count(), 5);
        assert_eq!(lens_island_tray_hit(&t, 20., 40.), 299);
        assert_eq!(lens_island_tray_hit(&t, 24., 40.), CLIP);
        assert_eq!(lens_island_tray_hit(&t, 332., 40.), DELETE);
        assert_eq!(lens_island_tray_hit(&t, 55., 155.), 299);
        assert_eq!(lens_island_tray_hit(&t, 320., 165.), 202);
    }
    #[test]
    fn scrolled_preview_has_single_permutation_and_capture_loss_cancels() {
        let mut t = Tray::default();
        let mut p = Probe::default();
        let mut f = frame();
        f.grid.offset = 2;
        lens_island_tray_draw(&mut t, p.canvas(), &f);
        let a = Point { x: 20., y: 45. };
        let b = Point { x: 20., y: 153.5 };
        assert!(lens_island_tray_begin(&mut t, f.grid, CLIP + 2, a, b, 1.));
        lens_island_tray_move(&mut t, f.grid, b, 1.01, false);
        assert_eq!(t.drag.unwrap().to, 6);
        assert!(lens_island_tray_draw(&mut t, p.canvas(), &f));
        assert_eq!(lens_island_tray_move(&mut t, f.grid, b, 1.15, true), 2);
        assert_eq!(lens_island_tray_move(&mut t, f.grid, b, 1.20, true), 3);
        assert_eq!(
            lens_island_tray_end(&mut t, f.grid, false),
            Reorder::default()
        );
        for from in 0..10 {
            for to in 0..10 {
                let d = Drag {
                    from,
                    to,
                    ..Default::default()
                };
                let mut items = (0..10).collect::<Vec<_>>();
                items.remove(from);
                items.insert(to, from);
                assert_eq!(items, (0..10).map(|i| d.original(i)).collect::<Vec<_>>());
            }
        }
    }
    #[test]
    fn drag_commits_only_in_view_and_respects_reduced_motion() {
        let mut t = Tray::default();
        let mut p = Probe::default();
        let mut f = frame();
        f.grid.clipboard = false;
        f.reduced = true;
        lens_island_tray_draw(&mut t, p.canvas(), &f);
        let a = Point { x: 32., y: 60. };
        let b = Point { x: 345., y: 70. };
        assert!(lens_island_tray_begin(&mut t, f.grid, FILE, a, b, 1.));
        lens_island_tray_move(&mut t, f.grid, b, 1.01, false);
        assert_eq!(
            lens_island_tray_end(&mut t, f.grid, true),
            Reorder { from: 0, to: 3 }
        );
        assert!(!lens_island_tray_draw(&mut t, p.canvas(), &f));
        assert_eq!(lens_island_tray_hit(&t, 30., 60.), FILE);
        assert_eq!(lens_island_tray_hit(&t, 30., 166.), 204);
        assert!(lens_island_tray_begin(&mut t, f.grid, FILE, a, b, 1.));
        lens_island_tray_move(&mut t, f.grid, Point { x: 500., y: 10. }, 1.02, false);
        assert_eq!(
            lens_island_tray_end(&mut t, f.grid, true),
            Reorder::default()
        );
    }
}

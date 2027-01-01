//! Only visible rows are borrowed. The host resolves their stable ids again
//! against the task store before a click can mutate anything.
use super::{Text, paint::*};
use std::ffi::c_void;
const ROW: f32 = 24.;
const HEIGHT: f32 = 96.;
const GREEN: u32 = 0x30d158;
#[repr(C)]
pub struct Row {
    title: Text,
    time: Text,
    color: u32,
    completed: bool,
}
#[repr(C)]
pub struct TodoView {
    rows: *const c_void,
    count: usize,
    done: usize,
    read: unsafe extern "C" fn(*const c_void, usize) -> Row,
    scroll: f32,
    new_hot: f32,
    toggle: [f32; 6],
    edit: [f32; 6],
    writable: bool,
    english: bool,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Hit {
    area: Rect,
    id: i32,
    row: u32,
}
#[repr(C)]
#[derive(Default)]
pub struct Hits {
    values: [Hit; 13],
    count: u32,
}
impl Hits {
    fn push(&mut self, area: Rect, id: i32, row: u32) {
        self.values[self.count as usize] = Hit { area, id, row };
        self.count += 1;
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_island_todo_scroll(rows: usize, current: f32, delta: i32) -> f32 {
    (current - delta as f32 * 36. / 120.).clamp(0., (rows as f32 * ROW - HEIGHT).max(0.))
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_island_todos(c: Canvas, card: Rect, v: &TodoView, alpha: f32) -> Hits {
    let mut hits = Hits::default();
    let Rect { x, y, w, .. } = card;
    let title = wide(if v.english { "Today" } else { "今天" });
    let title_width = c.measure(&title, 13., SEMIBOLD);
    c.label(
        &title,
        rect(x, y, title_width + 2., 20.),
        13.,
        WHITE,
        alpha,
        SEMIBOLD,
        LEFT,
    );
    if v.count == 0 {
        c.arc(
            x + w / 2.,
            y + 58.,
            13.,
            14.5,
            0.,
            360.,
            WHITE,
            0.22 * alpha,
        );
        c.line(
            x + w / 2. - 5.,
            y + 58.,
            x + w / 2. - 1.5,
            y + 61.5,
            WHITE,
            0.45 * alpha,
            1.8,
        );
        c.line(
            x + w / 2. - 1.5,
            y + 61.5,
            x + w / 2. + 5.5,
            y + 54.5,
            WHITE,
            0.45 * alpha,
            1.8,
        );
        c.label(
            &wide(if v.english {
                "Nothing due today"
            } else {
                "今天没有待办"
            }),
            rect(x, y + 80., w, 18.),
            12.,
            WHITE,
            0.82 * alpha,
            MEDIUM,
            CENTER,
        );
    } else {
        let summary = format!(
            "{} {}",
            v.count.saturating_sub(v.done),
            if v.english { "open" } else { "项待办" }
        );
        c.label(
            &wide(&summary),
            rect(x + title_width + 8., y + 1., 100., 20.),
            10.5,
            WHITE,
            0.42 * alpha,
            MEDIUM,
            LEFT,
        );
        let rx = x + w - 9.;
        let ry = y + 10.;
        c.arc(rx, ry, 6.5, 8.5, 0., 360., WHITE, 0.12 * alpha);
        if v.done > 0 {
            c.arc(
                rx,
                ry,
                6.5,
                8.5,
                0.,
                360. * v.done as f32 / v.count as f32,
                GREEN,
                alpha,
            );
        }
    }
    let viewport = rect(x - 6., y + 28., w + 12., HEIGHT);
    c.clip(viewport, || {
        let end = viewport.y + viewport.h;
        let mut slot = 0;
        let scroll = lens_island_todo_scroll(v.count, v.scroll, 0);
        for row in (scroll / ROW) as usize..v.count {
            let top = viewport.y + row as f32 * ROW - scroll;
            if top >= end || slot >= v.toggle.len() {
                break;
            }
            if top + 22. <= viewport.y {
                continue;
            }
            // Index is bounded by count and the store is stable for this call.
            let task = unsafe { (v.read)(v.rows, row) };
            let hot = v.toggle[slot].max(v.edit[slot]);
            if hot > 0. {
                c.round(
                    rect(x - 6., top - 1., w + 12., 23.),
                    8.,
                    WHITE,
                    0.07 * alpha * hot,
                );
            }
            let ring = if task.color != 0 { task.color } else { WHITE };
            let cx = x + 7.;
            let cy = top + 10.5;
            if task.completed {
                c.arc(cx, cy, 0., 7., 0., 360., GREEN, alpha);
                c.line(cx - 3., cy, cx - 0.8, cy + 2.4, 0x0d2a1d, alpha, 1.6);
                c.line(cx - 0.8, cy + 2.4, cx + 3.4, cy - 2.6, 0x0d2a1d, alpha, 1.6);
            } else {
                c.arc(
                    cx,
                    cy,
                    5.6,
                    7.,
                    0.,
                    360.,
                    ring,
                    if task.color != 0 {
                        0.95 * alpha
                    } else {
                        0.5 * alpha
                    },
                );
                if v.toggle[slot] > 0. {
                    c.arc(cx, cy, 0., 3., 0., 360., ring, 0.6 * alpha * v.toggle[slot]);
                }
            }
            let time = task.time.view();
            let tw = if time.is_empty() {
                0.
            } else {
                c.measure(time, 10., MEDIUM) + 8.
            };
            let tx = x + 21.;
            let width = (w - 21. - tw).max(1.);
            let fitted = c.fit(task.title.view(), width, 11.5, MEDIUM);
            c.label(
                &fitted,
                rect(tx, top, width, 21.),
                11.5,
                WHITE,
                if task.completed {
                    0.36 * alpha
                } else {
                    0.95 * alpha
                },
                MEDIUM,
                LEFT,
            );
            if task.completed {
                let strike = width.min(c.measure(&fitted, 11.5, MEDIUM));
                c.line(
                    tx,
                    top + 11.,
                    tx + strike,
                    top + 11.,
                    WHITE,
                    0.36 * alpha,
                    1.,
                );
            }
            c.label(
                time,
                rect(x + w - tw, top, tw, 21.),
                10.,
                WHITE,
                if task.completed {
                    0.24 * alpha
                } else {
                    0.42 * alpha
                },
                MEDIUM,
                RIGHT,
            );
            if v.writable {
                let y0 = viewport.y.max(top - 1.);
                let y1 = end.min(top + 22.);
                if y1 > y0 {
                    hits.push(
                        rect(x - 6., y0, 22., y1 - y0),
                        800 + slot as i32,
                        row as u32,
                    );
                    hits.push(
                        rect(x + 16., y0, w - 10., y1 - y0),
                        810 + slot as i32,
                        row as u32,
                    );
                }
            }
            slot += 1;
        }
    });
    if v.writable {
        let add = wide(if v.english { "New" } else { "新待办" });
        let width = c.measure(&add, 10.5, SEMIBOLD) + 28.;
        let x = if v.count == 0 {
            x + (w - width) / 2.
        } else {
            x
        };
        let y = y + 124.;
        let area = rect(x, y, width, 20.);
        c.round(area, 10., 0x5b7bea, (0.22 + 0.12 * v.new_hot) * alpha);
        c.line(x + 10., y + 10., x + 16., y + 10., 0xaebfff, alpha, 1.5);
        c.line(x + 13., y + 7., x + 13., y + 13., 0xaebfff, alpha, 1.5);
        c.label(
            &add,
            rect(x + 20., y, width - 22., 20.),
            10.5,
            0xaebfff,
            alpha,
            SEMIBOLD,
            LEFT,
        );
        hits.push(area, 720, u32::MAX);
    }
    hits
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clips_scroll_and_disables_read_only_actions() {
        assert_eq!(std::mem::size_of::<TodoView>(), 96);
        assert_eq!(std::mem::size_of::<Hits>(), 316);
        let mut probe = probe::Probe::default();
        unsafe extern "C" fn read(_: *const c_void, index: usize) -> Row {
            let text = Text {
                ptr: std::ptr::null(),
                size: 0,
            };
            Row {
                title: text,
                time: text,
                color: 0,
                completed: index >= 4,
            }
        }
        let mut v = TodoView {
            rows: std::ptr::null(),
            count: 6,
            done: 2,
            read,
            scroll: lens_island_todo_scroll(6, 0., -120),
            new_hot: 0.,
            toggle: [0.; 6],
            edit: [0.; 6],
            writable: true,
            english: true,
        };
        assert_eq!(v.scroll, 36.);
        assert_eq!(lens_island_todo_scroll(6, v.scroll, -120), 48.);
        let card = rect(0., 0., 180., 144.);
        let hits = lens_island_todos(probe.canvas(), card, &v, 1.);
        assert_eq!(hits.count, 11);
        assert_eq!(hits.values[0].row, 1);
        assert_eq!(hits.values[9].row, 5);
        assert_eq!(hits.values[10].id, 720);
        assert!(
            hits.values[..10]
                .iter()
                .all(|hit| hit.area.y >= 28. && hit.area.y + hit.area.h <= 124.)
        );
        v.writable = false;
        assert_eq!(lens_island_todos(probe.canvas(), card, &v, 1.).count, 0);
        assert_eq!(probe.depth, 0);
    }
}

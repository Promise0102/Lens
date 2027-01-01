//! Picker model for native Rust hosts. Reuse the same geometry, drawing and
//! date rules as the calendar's ABI without dispatching through a window.
use super::*;
use crate::productivity::date::{Grid, lens_month_grid};

pub struct Popup {
    view: Picker,
    height: f32,
    days: Grid,
}
impl Popup {
    pub fn new(numeric: bool, options: i32) -> Self {
        Self {
            view: Picker {
                w: 304.,
                h: 306.,
                scroll: 0.,
                options,
                choice: options > 0,
                numeric,
                months: false,
            },
            height: 306.,
            days: [Default::default(); 42],
        }
    }

    pub fn layout(
        &mut self,
        host: Rect,
        anchor: Rect,
        date: Date,
        today: Date,
    ) -> (Rect, Vec<(i32, Rect, bool)>) {
        let weeks = layout::lens_calendar_weeks(date.year, date.month);
        let mut m = Metrics::default();
        popup_size(host, anchor, &self.view, weeks, &mut m);
        self.view.w = m.rect.w;
        self.view.h = m.content;
        self.view.scroll = m.scroll;
        self.height = m.rect.h;
        if !self.view.numeric && !self.view.choice {
            lens_month_grid(date.year, date.month, today, 0, &mut self.days);
        }
        let mut placements = Placements::default();
        popup_layout(&mut placements, &self.view, weeks);
        (m.rect, placements.0)
    }
    pub fn draw(&self, foreground: u32, error: &str, mut emit: impl FnMut(&Command) -> f32) {
        super::draw::with_canvas(&mut emit, |canvas| {
            popup_draw(canvas, &self.view, foreground, Span::new(error))
        });
    }
    pub fn day(&self, id: i32) -> Option<(Date, bool, bool, bool)> {
        let cell = self.days.get(id.checked_sub(300)? as usize)?;
        Some((cell.date, cell.selectable, cell.today, cell.current))
    }
    pub fn next(&self, date: Date, id: i32, key: u32) -> i32 {
        popup_key(
            &self.view,
            layout::lens_calendar_weeks(date.year, date.month),
            id,
            key,
        )
    }
    pub fn action(&mut self, id: i32, date: &mut Date) -> i32 {
        popup_action(id, date, &mut self.view.months, &self.days)
    }
    pub fn show_days(&mut self) {
        self.view.months = false;
    }
    pub fn scroll(&mut self, delta: f32) {
        self.view.scroll =
            (self.view.scroll + delta).clamp(0., (self.view.h - self.height).max(0.));
    }
    pub fn reveal(&mut self, top: f32, bottom: f32) -> bool {
        let before = self.view.scroll;
        if top < 0. {
            self.scroll(top);
        } else if bottom > self.height {
            self.scroll(bottom - self.height);
        }
        self.view.scroll != before
    }
}

#[derive(Default)]
struct Placements(Vec<(i32, Rect, bool)>);
impl Placements {
    fn put(&mut self, id: i32, bounds: Rect, visible: bool) {
        self.0.push((id, bounds, visible))
    }
}

struct Picker {
    w: f32,
    h: f32,
    scroll: f32,
    options: i32,
    choice: bool,
    numeric: bool,
    months: bool,
}
#[derive(Default)]
struct Metrics {
    rect: Rect,
    content: f32,
    scroll: f32,
}
fn popup_size(host: Rect, anchor: Rect, p: &Picker, weeks: i32, m: &mut Metrics) {
    m.content = if p.choice {
        16. + 34. * p.options as f32
    } else if p.numeric {
        147.
    } else if p.months {
        243.
    } else {
        161. + 29. * weeks as f32
    };
    let w = if p.numeric || p.choice {
        anchor.w.clamp(252., 304.)
    } else {
        304.
    };
    m.rect = layout::lens_calendar_popup(host, anchor, w, m.content);
    m.scroll = p.scroll.clamp(0., (m.content - m.rect.h).max(0.));
}
fn popup_layout(m: &mut Placements, p: &Picker, weeks: i32) {
    let w = p.w;
    let h = p.h;
    let place = |m: &mut Placements, id, x, y, width, height| {
        m.put(id, r(x, y - p.scroll, width, height), true)
    };
    if p.choice {
        for i in 0..p.options {
            place(m, 500 + i, 11., 11. + 34. * i as f32, w - 22., 30.);
        }
        return;
    }
    if p.numeric {
        let x = (w - 228.) / 2.;
        place(m, 212, x, 19., 28., 28.);
        place(m, 210, x + 36., 17., 86., 32.);
        place(m, 213, x + 130., 19., 28., 28.);
        place(m, 211, 11., 63., w - 22., 30.);
        place(m, 209, 11., 110., 62., 26.);
        place(m, 208, w - 73., 110., 62., 26.);
        return;
    }
    place(m, 200, 11., 11., 28., 28.);
    place(m, 201, 45., 11., 64., 28.);
    place(m, 202, 130., 11., 36., 28.);
    place(m, 203, w - 79., 11., 28., 28.);
    place(m, 204, w - 39., 11., 28., 28.);
    let cw = (w - 40.) / 7.;
    let mw = (w - 40.) / 4.;
    for i in 0..42 {
        m.put(
            300 + i,
            r(
                11. + (i % 7) as f32 * (cw + 3.),
                69. + (i / 7) as f32 * 29. - p.scroll,
                cw,
                26.,
            ),
            !p.months && i < weeks * 7,
        );
    }
    for i in 0..12 {
        m.put(
            400 + i,
            r(
                11. + (i % 4) as f32 * (mw + 6.),
                47. + (i / 4) as f32 * 38. - p.scroll,
                mw,
                32.,
            ),
            p.months,
        );
    }
    place(m, 205, (w - 160.) / 2., h - 84., 52., 28.);
    place(m, 206, (w + 16.) / 2., h - 84., 52., 28.);
    place(m, 207, 11., h - 37., 62., 26.);
    place(m, 208, w - 73., h - 37., 62., 26.);
}
fn popup_draw(c: &Canvas, p: &Picker, fg: u32, error: Span) {
    let (w, h, y) = (p.w, p.h - p.scroll, -p.scroll);
    let ink = rgb(fg);
    if p.numeric {
        c.text(
            "分钟前",
            r((w - 228.) / 2. + 168., 19. + y, 60., 28.),
            12.,
            ink,
            NORMAL,
            LEFT,
        );
    } else if !p.choice {
        for (name, x) in [("年", 110.), ("月", 168.)] {
            c.text(name, r(x, 11. + y, 18., 28.), 12., ink, NORMAL, LEFT);
        }
        if !p.months {
            let cw = (w - 40.) / 7.;
            for (i, name) in render::DAYS.iter().enumerate() {
                c.text(
                    name,
                    r(11. + i as f32 * (cw + 3.), 47. + y, cw, 14.),
                    11.,
                    ink,
                    NORMAL,
                    CENTER,
                );
            }
        }
        for (name, x) in [("时", (w - 160.) / 2. + 57.), ("分", (w + 16.) / 2. + 57.)] {
            c.text(name, r(x, h - 84., 20., 28.), 12., ink, NORMAL, LEFT);
        }
    }
    c.text(
        error.text(),
        r(78., h - 37., w - 156., 26.),
        10.,
        ink,
        NORMAL,
        CENTER,
    );
}
fn popup_key(p: &Picker, weeks: i32, id: i32, key: u32) -> i32 {
    let (base, count, columns) = match id {
        500.. if p.choice => (500, p.options, 1),
        400..=411 => (400, 12, 4),
        300..=341 => (300, weeks * 7, 7),
        _ => return 0,
    };
    if count <= 0 || id - base >= count {
        return 0;
    }
    let delta = match key {
        35 => return base + count - 1,
        36 => return base,
        37 => -1,
        39 => 1,
        38 => -columns,
        40 => columns,
        _ => return 0,
    };
    base + (id - base + delta).rem_euclid(count)
}
fn popup_action(id: i32, date: &mut Date, months: &mut bool, grid: &Grid) -> i32 {
    match id {
        203 => {
            *months = !*months;
            1
        }
        200 | 204 => {
            date.day = 1;
            let delta = if id == 200 { -1 } else { 1 };
            if *months {
                date.year = (date.year + delta).clamp(1, 9999);
            } else if let Some(next) = date.step_month(delta) {
                *date = next;
            }
            2
        }
        400..=411 => {
            date.day = 1;
            date.month = id - 399;
            *months = false;
            3
        }
        300..=341 => {
            let cell = grid[(id - 300) as usize];
            if !cell.selectable {
                return 0;
            }
            *date = cell.date;
            4
        }
        _ => 0,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn box_at(height: f32) -> Rect {
        r(0., 0., 420., height)
    }
    #[test]
    fn four_week_february_to_month_grid_and_back() {
        let mut p = Popup::new(false, 0);
        let mut day = Date::new(2026, 2, 1);
        let viewport = box_at(600.);
        let anchor = box_at(48.);
        let (_, places) = p.layout(viewport, anchor, day, day);
        assert_eq!(
            places
                .iter()
                .filter(|(id, _, shown)| *shown && (300..342).contains(id))
                .count(),
            28
        );
        assert_eq!(p.day(300), Some((day, true, true, true)));
        assert_eq!(p.next(day, 300, 37), 327);
        assert_eq!(p.action(203, &mut day), 1);
        let (_, places) = p.layout(viewport, anchor, day, day);
        assert_eq!(
            places
                .iter()
                .filter(|(id, _, shown)| *shown && (400..412).contains(id))
                .count(),
            12
        );
        assert!(
            places
                .iter()
                .all(|(id, _, shown)| !*shown || !(300..342).contains(id))
        );
        assert_eq!(p.action(411, &mut day), 3);
        assert_eq!(day, Date::new(2026, 12, 1));
    }
    #[test]
    fn choice_focus_reveals_the_last_item_and_wraps() {
        let mut p = Popup::new(false, 18);
        let day = Date::default();
        let (viewport, places) = p.layout(box_at(230.), box_at(26.), day, day);
        let last = places.last().unwrap().1;
        assert!(p.reveal(last.y, last.bottom()));
        let (_, places) = p.layout(box_at(230.), box_at(26.), day, day);
        assert!(places.last().unwrap().1.bottom() <= viewport.h);
        assert_eq!(p.next(day, 517, 40), 500);
    }
}

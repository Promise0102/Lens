use super::*;

#[derive(Clone, Copy, Default, Debug, PartialEq)]
#[repr(C)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
pub(super) fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}
impl Rect {
    pub fn right(self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(self) -> f32 {
        self.y + self.h
    }
    pub fn cx(self) -> f32 {
        self.x + self.w / 2.
    }
    pub fn cy(self) -> f32 {
        self.y + self.h / 2.
    }
    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
    pub fn inset(self, d: f32) -> Self {
        r(self.x + d, self.y + d, self.w - 2. * d, self.h - 2. * d)
    }
    pub fn centered(self, w: f32, h: f32) -> Self {
        r(self.cx() - w / 2., self.cy() - h / 2., w, h)
    }
    pub fn clipped(self, b: Self) -> Self {
        let x = self.x.max(b.x);
        let y = self.y.max(b.y);
        r(
            x,
            y,
            (self.right().min(b.right()) - x).max(0.),
            (self.bottom().min(b.bottom()) - y).max(0.),
        )
    }
    pub fn visible(self) -> bool {
        self.w > 0. && self.h > 0.
    }
}
// Mirrors CalendarLayout. This value also supplies all pointer targets.
#[repr(C)]
pub(super) struct Layout {
    pub content: Rect,
    pub header: Rect,
    pub weekdays: Rect,
    pub days: Rect,
    pub summary: Rect,
    pub agenda: Rect,
    pub previous: Rect,
    pub title: Rect,
    pub next: Rect,
    pub create: Rect,
    pub list: Rect,
    pub picker: Rect,
    pub today: Rect,
    pub heading: Rect,
    pub board_today: Rect,
    pub next_item: Rect,
    pub day: Rect,
    pub upcoming: Rect,
    pub views: [Rect; 4],
    pub body: Rect,
    pub cells: [Rect; 42],
    pub corner: f32,
    pub month_font: f32,
    pub year_font: f32,
    pub weekday_font: f32,
    pub day_font: f32,
    pub summary_font: f32,
    pub lunar_h: f32,
    pub diameter: f32,
    pub gap: f32,
    pub bottom_pad: f32,
    pub lunar_summary: f32,
    pub remaining: f32,
    pub lunar_font: f32,
    pub badge: f32,
    pub highlight: f32,
    pub title_gap: f32,
    pub summary_gap: f32,
    pub line_gap: f32,
    pub nav_scale: f32,
    pub compact: bool,
    pub strip: bool,
}
const EMPTY: Rect = Rect {
    x: 0.,
    y: 0.,
    w: 0.,
    h: 0.,
};
impl Default for Layout {
    fn default() -> Self {
        Self {
            content: EMPTY,
            header: EMPTY,
            weekdays: EMPTY,
            days: EMPTY,
            summary: EMPTY,
            agenda: EMPTY,
            previous: EMPTY,
            title: EMPTY,
            next: EMPTY,
            create: EMPTY,
            list: EMPTY,
            picker: EMPTY,
            today: EMPTY,
            heading: EMPTY,
            board_today: EMPTY,
            next_item: EMPTY,
            day: EMPTY,
            upcoming: EMPTY,
            views: [EMPTY; 4],
            body: EMPTY,
            cells: [EMPTY; 42],
            corner: 22.,
            month_font: 34.,
            year_font: 18.,
            weekday_font: 14.,
            day_font: 22.,
            summary_font: 140.,
            lunar_h: 16.,
            diameter: 34.,
            gap: 2.,
            bottom_pad: 20.,
            lunar_summary: 16.,
            remaining: 14.,
            lunar_font: 11.,
            badge: 16.,
            highlight: 52.,
            title_gap: 12.,
            summary_gap: 40.,
            line_gap: 9.,
            nav_scale: 1.,
            compact: false,
            strip: false,
        }
    }
}
impl Layout {
    fn grid(&mut self, rows: usize) {
        let w = self.days.w / 7.;
        let h = self.days.h / rows as f32;
        for (i, cell) in self.cells[..rows * 7].iter_mut().enumerate() {
            *cell = r(
                self.days.x + (i % 7) as f32 * w,
                self.days.y + (i / 7) as f32 * h,
                w,
                h,
            );
        }
    }
    fn island(&mut self, width: f32, height: f32, rows: usize) {
        self.strip = height < 200.;
        let k = if self.strip {
            (width / 320.).min(height / 152.).clamp(1., 1.3)
        } else {
            (width / 480.).min(height / 260.).clamp(0.66, 2.)
        };
        let dim = |small: f32, large: f32| if height < 200. { small * k } else { large * k };
        let (p, gap, nav, hh) = (dim(12., 20.), dim(12., 18.), dim(16., 24.), dim(18., 28.));
        self.content = r(0., 0., width, height).inset(p);
        let left = (self.content.w - gap) * if self.strip { 0.34 } else { 0.36 };
        let right = self.content.w - gap - left;
        let x = p + left + gap;
        self.summary = r(p, p, left, self.content.h);
        self.header = r(x, p, right, hh);
        self.next = r(x + right - nav, p, nav, hh);
        self.previous = r(self.next.x - nav - dim(2., 5.), p, nav, hh);
        self.today = r(
            self.previous.x - dim(36., 53.),
            p + dim(1., 3.),
            dim(32., 48.),
            dim(16., 22.),
        );
        self.title = r(x, p, (self.today.x - x - dim(3., 5.)).max(0.), hh);
        self.weekdays = r(x, p + dim(21., 36.), right, dim(12., 18.));
        let start = self.weekdays.bottom() + dim(2., 7.);
        self.days = r(x, start, right, (self.content.bottom() - start).max(0.));
        self.grid(rows);
        self.month_font = dim(13., 21.);
        self.year_font = dim(11., 17.);
        self.weekday_font = dim(9., 12.);
        self.summary_font = dim(38., 58.);
        self.lunar_summary = dim(10., 13.);
        self.remaining = dim(9.5, 12.);
        let unit = (self.days.h / 6.).min(right / 7.);
        if self.strip {
            self.day_font = (self.days.h / 6. * 0.68).clamp(10. * k, 13. * k);
            self.diameter = (self.cells[0].h - 1.5).min(right / 7. - 2.).min(18. * k);
        } else {
            self.day_font = (14. * k).max(unit * 0.42);
            self.diameter = (28. * k).max(unit * 0.8).min(unit - 2. * k);
            self.corner = 22. * k;
        }
        self.compact = height <= 360. || width <= 360.;
        let pw = (width - 24.).min(304.);
        let ph = if self.compact { 203. } else { 231. };
        let py = if self.strip {
            self.header.bottom() + 4. * k
        } else {
            (self.header.bottom() + 5. * k).min(height - ph - 1.)
        };
        self.picker = r(x.clamp(12., (width - pw - 12.).max(12.)), py, pw, ph);
    }
    fn board(&mut self, width: f32, height: f32, title: f32, view: i32, rows: usize) {
        let size = |a: f32, b: f32| {
            if width <= 560. || height <= 400. {
                a
            } else {
                b
            }
        };
        let (x, y) = (size(17., 23.), size(15., 21.));
        let w = (width - 2. * x).max(0.);
        let h = (height - y - size(13., 19.)).max(0.);
        self.content = r(x, y, w, h);
        let single = width < 460.;
        let rw = if single {
            0.
        } else {
            (w * 0.46).clamp(180., 380.)
        };
        let rx = x + w - rw;
        let lw = if single {
            w
        } else {
            (w - rw - size(14., 24.)).max(0.)
        };
        self.month_font = 15.;
        self.year_font = 15.;
        self.weekday_font = 12.;
        self.day_font = size(13., 15.);
        self.diameter = size(24., 28.);
        self.heading = r(x, y, lw, 54.);
        self.board_today = r(x + lw - 52., y + 3., 52., 26.);
        let mut sx = self.board_today.x - 172.;
        let mut sy = y + 3.;
        let mut top = y + size(62., 70.);
        if sx < x + 150. {
            sx = x;
            sy = y + 58.;
            top = sy + 26. + size(8., 12.);
        }
        self.views = std::array::from_fn(|i| r(sx + i as f32 * 34., sy, 34., 26.));
        if !single || view != ALL {
            let (nx, ny, nw) = if single {
                (x, top, w)
            } else {
                self.header = r(rx, y, rw, 32.);
                (rx, y + 1., rw)
            };
            let tw = (if title <= 0. { 104. } else { title + 8. }).min((nw - 68.).max(0.));
            self.previous = r(nx, ny, 30., 30.);
            self.next = r(nx + nw - 30., ny, 30., 30.);
            self.title = r(nx + (nw - tw) / 2., ny, tw, 30.);
            if single {
                top += 38.;
            }
        }
        if view == ALL {
            let bottom = if height >= 380. {
                (h * 0.22).clamp(88., 140.)
            } else {
                0.
            };
            self.upcoming = r(x, self.content.bottom() - bottom, w, bottom);
            let end = self.upcoming.y - if bottom > 0. { 14. } else { 0. };
            if !single {
                self.weekdays = r(rx, y + 38., rw, 20.);
                self.days = r(rx, y + 62., rw, (end - y - 62.).max(0.));
                self.grid(rows);
            }
            self.next_item = r(x, top, lw, size(64., 76.));
            let dy = self.next_item.bottom() + 14.;
            self.day = r(x, dy, lw, (end - dy).max(0.));
        } else {
            self.body = r(x, top, w, (self.content.bottom() - top).max(0.));
            if view == MONTH {
                self.weekdays = r(x, top, w, 20.);
                self.days = r(x, top + 22., w, (self.body.h - 22.).max(0.));
                self.grid(6);
            }
        }
        self.create = r(self.board_today.x - 32., y + 2., 28., 28.);
        let pw = (width - 40.).clamp(0., 304.);
        self.set_picker(
            (self.title.cx() - pw / 2.).clamp(1., (width - pw - 1.).max(1.)),
            self.title.bottom() + 6.,
            pw,
            height,
        );
    }
    fn set_picker(&mut self, x: f32, y: f32, w: f32, height: f32) {
        let mut h: f32 = if self.compact { 203. } else { 231. };
        if !self.strip {
            h = h.min((height - y - 1.).max(0.));
        }
        self.picker = r(x, y, w, h);
    }
    fn classic(
        &mut self,
        width: f32,
        height: f32,
        title: f32,
        agenda: bool,
        split: bool,
        rows: usize,
    ) {
        // Continuous interpolation over the strip, compact and spacious sizes.
        let t = ((width - 320.) / 500.)
            .min((height - 240.) / 260.)
            .clamp(0., 1.);
        let g = (width / 820.).min(height / 500.).clamp(1., 1.5);
        let u = ((height - 152.) / 88.).clamp(0., 1.);
        self.strip = u < 1.;
        let mix = |a: f32, b: f32| (a + (b - a) * t) * g;
        let low = |a: f32, b: f32| a + (b - a) * u;
        let theme = |a: f32, b: f32| if split { a } else { b };
        let px = mix(12., theme(26., 28.));
        let pt = mix(low(9., 12.), 24.);
        let pb = mix(low(8., 10.), 20.);
        let wh = mix(low(12., 16.), 24.);
        let gap = mix(low(2., 3.), theme(8., 10.));
        let col = mix(low(10., 8.), 22.);
        let hh = mix(low(20., 30.), if split || agenda { 48. } else { 52. });
        self.month_font = theme(mix(low(12.5, 15.), 22.), mix(low(13., 18.), 34.));
        self.year_font = theme(self.month_font, mix(low(10.5, 11.5), 18.));
        self.weekday_font = mix(low(9., 10.5), theme(13., 14.));
        self.title_gap = mix(4., 12.);
        self.summary_font = mix(low(40., 48.), 140.);
        self.lunar_summary = mix(low(10., 11.), 16.);
        self.remaining = mix(low(9., 10.), 14.);
        self.summary_gap = mix(low(2., 10.), 40.);
        self.line_gap = mix(low(1., 4.), 9.);
        self.bottom_pad = mix(0., 20.);
        let (x, y) = (px + 1., pt + 1.);
        let w = (width - 2. * px - 2.).max(0.);
        let h = (height - pt - pb - 2.).max(0.);
        self.content = r(x, y, w, h);
        self.header = r(x, y, w, hh);
        let (dx, dw) = if agenda {
            let aw = ((w * 0.29 * 64.).floor() / 64.).max(110.);
            self.agenda = r(self.content.right() - aw, y + hh + gap, aw, h - hh - gap);
            (x, w - aw - mix(8., 20.))
        } else if split {
            let left = ((w - col) / 2.35).max(0.);
            self.summary = r(x, y + hh + gap, left, h - hh - gap);
            (x + left + col, w - left - col)
        } else {
            (x, w)
        };
        self.weekdays = r(dx, y + hh + gap, dw, wh);
        self.days = r(
            dx,
            self.weekdays.bottom() + gap,
            dw,
            (self.content.bottom() - self.weekdays.bottom() - gap).max(0.),
        );
        let unit = (self.days.h / 6.).min(dw / 7. * 1.05);
        if split && !agenda {
            let surplus = (self.days.h - rows as f32 * dw / 7. * 1.6).max(0.);
            self.weekdays.y += surplus / 2.;
            self.days.y += surplus / 2.;
            self.days.h -= surplus;
        }
        let tu = ((unit - 27.) / 32.).clamp(0., (t + 0.35).min(1.));
        let gu = (unit / 61.).clamp(1., g * 1.2);
        let su = ((self.days.h / 6. - 15.) / 12.).clamp(0., 1.);
        let cell = |a: f32, b: f32| (a + (b - a) * tu) * gu;
        let small = |a: f32, b: f32| a + (b - a) * su;
        self.day_font = cell(small(10.5, 13.), theme(21., 22.));
        self.diameter = cell(small(14., 18.), 34.);
        self.lunar_h = if su < 1. { 0. } else { cell(9., 16.) };
        self.gap = cell(0., 2.);
        self.lunar_font = cell(8., theme(10., 11.));
        self.badge = cell(11., 16.).min(dw / 7. * 0.3);
        self.highlight = self.diameter + theme(2. * gu, self.gap + self.lunar_h);
        let nav = mix(low(16., 22.), 34.);
        let hg = mix(low(3., 4.), 10.);
        self.nav_scale = nav / 34.;
        let tw = if title <= 0. {
            theme(
                105.203125 * self.month_font / 22.,
                123.015625 * self.month_font / 34.,
            )
        } else {
            title
        };
        let tw = tw.min((w - nav * 2. - hg * 3.).max(0.));
        self.previous = r(x, y + (hh - nav) / 2., nav, nav);
        let th = theme(mix(low(18., 26.), 40.), hh);
        self.title = r(x + nav + hg, y + (hh - th) / 2., tw, th);
        self.next = r(self.title.right() + hg, self.previous.y, nav, nav);
        self.set_picker(
            x,
            y + hh + if self.compact { 6. } else { 8. },
            theme(width - 40., w).min(304.),
            height,
        );
        self.grid(if split { rows } else { 6 });
    }
    pub fn hit(&self, x: f32, y: f32) -> (i32, i32) {
        for (kind, area) in [
            (1, self.previous),
            (2, self.title),
            (3, self.next),
            (4, self.create),
            (5, self.list),
            (7, self.today),
            (7, self.board_today),
        ] {
            if area.contains(x, y) {
                return (kind, -1);
            }
        }
        for (kind, areas) in [(8, &self.views[..]), (6, &self.cells[..])] {
            if let Some(i) = areas.iter().position(|b| b.contains(x, y)) {
                return (kind, i as i32);
            }
        }
        (0, -1)
    }
    pub fn mark(&self, i: usize) -> Rect {
        let Some(b) = self.cells.get(i) else {
            return EMPTY;
        };
        b.centered(self.highlight.min(b.w), self.highlight.min(b.h))
    }
}
#[unsafe(no_mangle)]
pub(super) extern "C" fn lens_calendar_layout(
    theme: i32,
    w: f32,
    h: f32,
    title: f32,
    agenda: bool,
    view: i32,
    rows: i32,
    out: &mut Layout,
) {
    let n = rows.clamp(4, 6) as usize;
    *out = Layout::default();
    match theme {
        4..=7 => out.content = r(0., 0., w, h),
        ISLAND => out.island(w, h, n),
        _ => {
            out.compact = w <= 360. || h <= 360.;
            out.corner = (w * 0.06470588).min(h * 0.06111111).max(22.);
            if theme == TODO {
                out.board(w, h, title, view, n);
            } else {
                out.classic(w, h, title, agenda, theme != SPACIOUS, n);
            }
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_calendar_hit(l: &Layout, x: f32, y: f32, index: &mut i32) -> i32 {
    let (k, i) = l.hit(x, y);
    *index = i;
    k
}
#[unsafe(no_mangle)]
extern "C" fn lens_calendar_mark(l: &Layout, index: i32) -> Rect {
    l.mark(index as usize)
}

#[repr(C)]
#[derive(Default)]
pub(super) struct Form {
    pub panel: Rect,
    pub heading: Rect,
    pub viewport: Rect,
    pub footer: Rect,
    pub feedback: Rect,
    pub title: Rect,
    pub start: Rect,
    pub end: Rect,
    pub reminder: Rect,
    pub repeat: Rect,
    pub colors: Rect,
    pub notes: Rect,
    pub content_h: f32,
}
#[unsafe(no_mangle)]
pub(super) extern "C" fn lens_calendar_form(w: f32, h: f32, out: &mut Form) {
    let (p, m) = if h <= 400. { (13., 11.) } else { (19., 15.) };
    let width = (w - 30.).clamp(0., 440.);
    let panel = r((w - width) / 2., m, width, (h - 2. * m).max(0.));
    let x = panel.x + p;
    let inner = (width - 2. * p).max(0.);
    let heading = r(x, m + p, inner, 44.);
    let feedback = r(x, panel.bottom() - p - 14., inner, 14.);
    let footer = r(x, feedback.y - 40., inner, 32.);
    let field = |y| r(76., y, (inner - 76.).max(0.), 34.);
    *out = Form {
        panel,
        heading,
        viewport: r(
            x,
            heading.bottom() + 8.,
            inner,
            (footer.y - heading.bottom() - 16.).max(0.),
        ),
        footer,
        feedback,
        title: r(0., 19., inner, 33.),
        start: field(60.5),
        end: field(106.5),
        reminder: field(152.5),
        repeat: field(198.5),
        colors: r(0., 242., inner, 65.),
        notes: r(0., 332., inner, 40.),
        content_h: 372.,
    };
}
#[unsafe(no_mangle)]
pub(super) extern "C" fn lens_calendar_reveal(f: &Form, scroll: f32, ctrl: Rect) -> f32 {
    let value = if ctrl.y < scroll {
        ctrl.y
    } else {
        scroll.max(ctrl.bottom() - f.viewport.h)
    };
    value.clamp(0., (f.content_h - f.viewport.h).max(0.))
}
#[unsafe(no_mangle)]
pub(super) extern "C" fn lens_calendar_popup(
    host: Rect,
    anchor: Rect,
    width: f32,
    height: f32,
) -> Rect {
    let w = width.min((host.w - 16.).max(0.));
    let h = height.min((host.h - 16.).max(0.));
    let y = if anchor.bottom() + 6. + h <= host.bottom() - 8. {
        anchor.bottom() + 6.
    } else {
        anchor.y - h - 6.
    };
    r(
        anchor
            .x
            .max(host.x + 8.)
            .min((host.right() - w - 8.).max(host.x + 8.)),
        y.max(host.y + 8.)
            .min((host.bottom() - h - 8.).max(host.y + 8.)),
        w,
        h,
    )
}
#[unsafe(no_mangle)]
pub(super) extern "C" fn lens_calendar_weeks(year: i32, month: i32) -> i32 {
    let first = Date::new(year, month, 1);
    if first.valid() {
        (first.weekday() + month_length(year, month) + 6) / 7
    } else {
        0
    }
}
const _: () = assert!(size_of::<Layout>() == 1120 && size_of::<Form>() == 196);

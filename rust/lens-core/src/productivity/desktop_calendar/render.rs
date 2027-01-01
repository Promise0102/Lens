use super::*;
#[repr(C)]
#[derive(Default)]
pub(super) struct Lunar {
    pub label: Span,
    full: Span,
    pub mark: Span,
    festival: bool,
    holiday: i32,
}
#[repr(C)]
#[derive(Default)]
pub(super) struct Task {
    pub title: Span,
    pub notes: Span,
    pub start: i64,
    pub end: i64,
    pub reminder: i64,
    pub color: u32,
    pub completed: bool,
    pub projected: bool,
    pub timed: bool,
    pub reminded: bool,
}
#[repr(C)]
#[derive(Default)]
pub(super) struct Block {
    pub id: usize,
    pub start: f32,
    pub end: f32,
    pub lane: i32,
    pub lanes: i32,
    pub from: Local,
    pub to: Local,
    pub has_end: bool,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(super) struct Row {
    pub task: usize,
    pub area: Rect,
    pub check: Rect,
    pub title: Rect,
    pub time: Rect,
    pub notes: Rect,
    pub edit: Rect,
    pub remove: Rect,
}
#[repr(C)]
pub(super) struct Agenda {
    pub area: Rect,
    pub heading: Rect,
    pub list: Rect,
    pub status: Rect,
    pub total: f32,
    pub max: f32,
    pub scroll: f32,
    pub min_zoom: f32,
    pub day: f32,
    pub upcoming: f32,
    pub cells: [f32; 42],
}
#[repr(C)]
struct Weather {
    condition: Span,
    temperature: i32,
    low: i32,
    high: i32,
    code: i32,
    available: bool,
    day: bool,
    range: bool,
}
#[repr(C)]
pub(super) struct View {
    pub p: Palette,
    pub theme: i32,
    pub mode: i32,
    corner: f32,
    edges: u32,
    pub focus: i32,
    hover: i32,
    pressed: i32,
    pub agenda_focus: i32,
    pub scroll: f32,
    pub board_scroll: f32,
    pub day_scroll: f32,
    pub upcoming_scroll: f32,
    pub zoom: f32,
    pub cells: [f32; 42],
    seconds: i32,
    pub agenda: bool,
    picker: bool,
    pub usable: bool,
    pub clock: bool,
    pub now: i64,
    pub status: Span,
    weather: Weather,
}
#[repr(C)]
pub(super) struct Host {
    pub canvas: Canvas,
    pub data: *mut c_void,
    lunar: extern "C" fn(Date, &mut Lunar),
    prepare: extern "C" fn(*mut c_void, *const Date, usize),
    tasks: extern "C" fn(*mut c_void, Date, bool, &mut usize) -> *const usize,
    task: extern "C" fn(*mut c_void, usize, &mut Task),
    block: extern "C" fn(*mut c_void, Date, &mut usize) -> *const Block,
    time: extern "C" fn(*mut c_void, i64, &mut Local) -> bool,
    label: extern "C" fn(*mut c_void, usize, &mut Span),
    pub row: extern "C" fn(*mut c_void, &Row),
}
const _: () = assert!(
    size_of::<View>() == 336
        && size_of::<Task>() == 64
        && size_of::<Row>() == 120
        && size_of::<Agenda>() == 256
        && size_of::<Block>() == 88
);
impl Host {
    pub fn details(&self, date: Date) -> Lunar {
        let mut out = Lunar::default();
        (self.lunar)(date, &mut out);
        out
    }
    pub fn ids(&self, date: Date, sorted: bool) -> &[usize] {
        let mut len = 0;
        let ptr = (self.tasks)(self.data, date, sorted, &mut len);
        if len == 0 {
            return &[];
        }
        // SAFETY: PrepareDays precedes any lookup. Host indexes in std::map remain
        // stable for this frame, even while sorted views for other days are inserted.
        unsafe { std::slice::from_raw_parts(ptr, len) }
    }
    pub fn get(&self, id: usize) -> Task {
        let mut t = Task::default();
        (self.task)(self.data, id, &mut t);
        t
    }
    pub fn blocks(&self, date: Date) -> &[Block] {
        let mut len = 0;
        let ptr = (self.block)(self.data, date, &mut len);
        if len == 0 {
            return &[];
        }
        // SAFETY: the host's day cache retains its block arrays throughout this frame.
        unsafe { std::slice::from_raw_parts(ptr, len) }
    }
    pub fn local(&self, stamp: i64) -> Option<Local> {
        let mut t = Local::default();
        (self.time)(self.data, stamp, &mut t).then_some(t)
    }
    pub fn schedule(&self, id: usize) -> String {
        let mut s = Span::default();
        (self.label)(self.data, id, &mut s);
        s.text().to_owned()
    }
}
pub(super) const DAYS: [&str; 7] = ["日", "一", "二", "三", "四", "五", "六"];
pub(super) fn weekday(day: Date) -> &'static str {
    DAYS[day.weekday().max(0) as usize]
}
pub(super) fn sunday(day: Date) -> Date {
    day.add(-day.weekday()).unwrap_or(day)
}
fn elapsed(d: Date) -> i32 {
    d.epoch_days() - Date::new(d.year, 1, 1).epoch_days() + 1
}
impl View {
    fn covered(&self, l: &Layout, b: Rect) -> bool {
        self.picker && l.picker.clipped(b).visible()
    }
    fn weekdays(&self, c: &Canvas, l: &Layout) {
        for i in 0..7 {
            let a = l.weekdays;
            let w = a.w / 7.;
            let b = r(a.x + i as f32 * w, a.y, w, a.h);
            if self.covered(l, b) {
                continue;
            }
            let island = self.theme == ISLAND;
            let name = DAYS[(i + usize::from(island || self.theme == SPACIOUS)) % 7];
            c.text(
                name,
                b,
                l.weekday_font,
                self.p.text.fade(if island { 0.68 } else { 0.64 }),
                if island { NORMAL } else { MEDIUM },
                CENTER,
            );
        }
    }
    fn arrows(&self, c: &Canvas, l: &Layout, anchor: Date, scale: f32) {
        for (i, b, disabled) in [
            (0, l.previous, anchor.year == 1 && anchor.month == 1),
            (2, l.next, anchor.year == 9999 && anchor.month == 12),
        ] {
            if !b.visible() || self.covered(l, b) {
                continue;
            }
            let down = !disabled && self.pressed == i;
            let hover = !disabled && (self.hover == i || self.focus == i);
            if self.theme == ISLAND {
                if down || hover {
                    c.round(
                        b,
                        6. * scale,
                        self.p.text.fade(if down { 0.16 } else { 0.08 }),
                    );
                }
                c.chevron(
                    b,
                    i == 2,
                    self.p.text.fade(if disabled { 0.35 } else { 0.8 }),
                    b.w / 24.,
                );
            } else {
                if down || hover {
                    c.round(
                        b,
                        b.w / 2.,
                        if down {
                            rgb(0).fade(0.12)
                        } else {
                            WHITE.fade(0.08)
                        },
                    );
                    c.border(b, b.w / 2., WHITE.fade(if down { 0.3 } else { 0.4 }), 1.);
                } else if self.p.material != 3 && !self.p.ready {
                    c.round(b, b.w / 2., FAINT);
                    c.border(b, b.w / 2., WHITE.fade(0.18), 1.);
                }
                c.chevron(
                    b,
                    i == 2,
                    self.p.text.fade(if disabled { 0.3 } else { 1. }),
                    l.nav_scale,
                );
            }
        }
    }
    fn base(&self, c: &Canvas, l: &mut Layout) {
        let a = r(0., 0., self.p.w, self.p.h);
        if self.corner >= 0. {
            l.corner = self.corner;
        }
        l.corner = l.corner.clamp(0., a.w.min(a.h) / 2.);
        c.round(a, l.corner, HIT);
        if self.p.material == 2 {
            c.round(a, l.corner, self.p.panel);
            if self.theme < ISLAND {
                c.border(a.inset(0.5), l.corner - 0.5, WHITE.fade(0.08), 1.);
            }
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_calendar_render(
    host: &Host,
    m: &Calendar,
    v: &View,
    l: &mut Layout,
    a: &mut Agenda,
) {
    let c = &host.canvas;
    let p = &v.p;
    let (w, h) = (p.w, p.h);
    let rows = if v.theme == SPACIOUS {
        6
    } else {
        m.grid.iter().rposition(|d| d.current).unwrap_or(41) as i32 / 7 + 1
    };
    let layout = |tw: f32, out: &mut Layout| {
        layout::lens_calendar_layout(v.theme, w, h, tw, v.agenda, v.mode, rows, out)
    };
    layout(0., l);
    if v.theme >= ISLAND {
        v.base(c, l);
        if v.theme == ISLAND {
            island(host, m, v, l)
        } else {
            square(host, m, v)
        }
    } else {
        let week = sunday(m.selection);
        let dates: Vec<_> = m
            .grid
            .iter()
            .map(|d| d.date)
            .chain((0..7).filter_map(|i| week.add(i)))
            .chain((0..14).filter_map(|i| m.today.add(i)))
            .chain([m.selection])
            .collect();
        (host.prepare)(host.data, dates.as_ptr(), dates.len());
        let (month, year) = (
            format!("{}月", m.anchor.month),
            format!("{}年", m.anchor.year),
        );
        let label = if v.theme == TODO && v.mode == WEEK {
            let end = week.add(6).unwrap_or(Date::new(9999, 12, 31));
            let extra = if week.month != end.month {
                format!("{}月", end.month)
            } else {
                String::new()
            };
            format!("{}月{}日 – {extra}{}日", week.month, week.day, end.day)
        } else {
            format!("{year}{month}")
        };
        let mw = c.measure(&month, l.month_font, SEMI);
        let yw = c.measure(&year, l.year_font, SEMI);
        let split = v.theme != SPACIOUS;
        layout(
            if split {
                c.measure(&label, l.month_font, SEMI)
            } else {
                mw + l.title_gap + yw
            },
            l,
        );
        v.base(c, l);
        v.arrows(c, l, m.anchor, 1.);
        let t = l.title;
        if !v.covered(l, t) {
            if v.hover == 1 {
                c.round(t, 5., WHITE.fade(0.07));
            }
            if split {
                c.text(&label, t, l.month_font, p.text, SEMI, LEFT)
            } else {
                c.text(
                    &month,
                    r(t.x, t.y, mw, t.h),
                    l.month_font,
                    p.text,
                    SEMI,
                    LEFT,
                );
                let dy = l.month_font * 0.19;
                c.text(
                    &year,
                    r(t.x + mw + l.title_gap, t.y + dy, yw, t.h - dy),
                    l.year_font,
                    p.text.fade(0.78),
                    SEMI,
                    LEFT,
                );
            }
            if v.focus == 1 {
                c.border(t, 5., p.accent, 2.);
            }
        }
        if v.theme == TODO {
            board::draw(host, m, v, l, a);
        } else {
            classic(host, m, v, l);
            if v.agenda {
                board::agenda(host, m, v, l, a);
            }
        }
        for (id, b) in [(45, l.create), (46, l.list)] {
            if v.focus == id {
                c.border(b, 5., p.accent, 2.);
            }
        }
    }
    let tint = p.accent.fade(0.9);
    let d = l.corner;
    for (mask, x, y, xx, yy) in [
        (1, 1., d, 1., h - d),
        (2, w - 1., d, w - 1., h - d),
        (4, d, 1., w - d, 1.),
        (8, d, h - 1., w - d, h - 1.),
    ] {
        if v.edges & mask != 0 {
            c.line(x, y, xx, yy, tint, 2.);
        }
    }
}
fn classic(host: &Host, m: &Calendar, v: &View, l: &Layout) {
    let c = &host.canvas;
    let p = v.p;
    let split = v.theme != SPACIOUS;
    v.weekdays(c, l);
    for (i, day) in m.grid.iter().enumerate() {
        let b = l.cells[i];
        if v.covered(l, b) || !b.visible() || (split && !day.current) {
            continue;
        }
        let info = host.details(day.date);
        let tasks = host.ids(day.date, false);
        let caption = l.lunar_h >= 6.;
        // Leave a dot when the row cannot fit a complete title and ellipsis
        // beside the holiday badge. Avoid clipping a partial Chinese glyph.
        let preview = caption && !tasks.is_empty() && b.w >= 48. && b.h >= 36.;
        let fade = if day.current { 1. } else { 0.38 };
        let ink = p.text.fade(
            fade * if !day.today && matches!(day.date.weekday(), 0 | 6) {
                0.78
            } else {
                1.
            },
        );
        let top = b.cy() - (l.diameter + l.gap + l.lunar_h) / 2.;
        let mut mark = l.mark(i);
        let radius = if preview {
            let w = b.w.min(52.);
            mark = r(b.cx() - w / 2., b.y, w, b.h.min(30.));
            8.
        } else if split {
            mark = r(mark.x, top + (l.diameter - mark.w) / 2., mark.w, mark.w);
            mark.w / 2.
        } else {
            mark.w * 0.16
        };
        if day.today {
            c.round(mark, radius, p.accent);
            c.border(mark.inset(0.5), radius - 0.5, WHITE.fade(0.22), 1.);
        } else if day.selectable && day.date == m.selection {
            c.border(mark.inset(1.), radius - 1., p.accent, 2.);
        }
        c.clip(b);
        let compact = v.agenda && p.w <= 600.;
        let number = day.date.day.to_string();
        if preview {
            let size = (5. + p.w * 0.0395)
                .min((l.days.h / 6. - 15.) / 1.3)
                .clamp(14., 24.);
            let nh = 1.3 * size;
            c.text(&number, r(b.x, b.y + 1., b.w, nh), size, ink, SEMI, CENTER);
            let cap = (((b.h - nh - 4.) / 16.) as usize).clamp(1, 3);
            for (j, &id) in tasks.iter().take(cap).enumerate() {
                let task = host.get(id);
                let bar = r(
                    b.x + 2.,
                    b.y + 3. + nh + j as f32 * 16.,
                    b.w - 4. - if info.holiday != 0 && compact { 9. } else { 0. },
                    14.,
                );
                if !bar.visible() {
                    continue;
                }
                c.round(bar, 3., task.mark(if task.completed { 0.2 } else { 0.34 }));
                c.line(
                    bar.x,
                    bar.y,
                    bar.x,
                    bar.bottom(),
                    task.mark(if task.completed { 0.55 } else { 1. }),
                    2.,
                );
                c.clip(bar);
                task.title(
                    c,
                    task.title.text(),
                    r(bar.x + 5., bar.y, bar.w - 7., bar.h),
                    11.,
                    p.text.fade(task.alpha(0.55)),
                    NORMAL,
                );
                c.pop();
            }
            if tasks.len() > cap && p.w > 440. {
                c.text(
                    &format!("+{}", tasks.len() - cap),
                    r(
                        b.right() - 22.,
                        if info.holiday != 0 {
                            b.bottom() - 13.
                        } else {
                            b.y + 1.
                        },
                        20.,
                        12.,
                    ),
                    9.,
                    p.text.fade(0.7),
                    NORMAL,
                    CENTER,
                );
            }
        } else {
            c.text(
                &number,
                r(b.x, top, b.w, l.diameter),
                l.day_font,
                ink,
                if split { 560 } else { SEMI },
                CENTER,
            );
            let festival = !info.mark.text().is_empty();
            let color = if day.today && !split {
                p.text.fade(0.92)
            } else {
                ink.fade(if festival { 0.95 } else { 0.6 })
            };
            let line = r(b.x + 2., top + l.diameter + l.gap, b.w - 4., l.lunar_h);
            if !caption {
                if festival || !tasks.is_empty() {
                    c.ellipse(
                        r(b.cx() - 1.25, b.bottom() - 3., 2.5, 2.5),
                        if day.today {
                            WHITE
                        } else if !tasks.is_empty() {
                            p.accent
                        } else {
                            color
                        },
                        0.,
                    );
                }
            } else if !tasks.is_empty() {
                let d = (l.lunar_h * 0.36).clamp(3., 5.);
                c.ellipse(
                    line.centered(d, d),
                    if day.today && !split { WHITE } else { p.accent },
                    0.,
                );
            } else if !split {
                c.text(
                    info.label.text(),
                    line,
                    l.lunar_font,
                    color,
                    NORMAL,
                    CENTER | TRIM,
                );
            } else if festival {
                if c.measure(info.label.text(), l.lunar_font, NORMAL) <= line.w {
                    c.text(info.label.text(), line, l.lunar_font, color, NORMAL, CENTER);
                } else {
                    let d = (l.lunar_h * 0.36).clamp(3., 5.);
                    c.ellipse(line.centered(d, d), color, 0.);
                }
            }
        }
        if info.holiday != 0 {
            let work = info.holiday == 2;
            let large = l.badge >= 12.;
            let d = if large {
                l.badge
            } else {
                (l.badge * 0.5).max(4.5)
            };
            let x = b.cx() + l.diameter / 2.;
            let badge = if preview {
                r(
                    b.right() - d - 1.,
                    if compact { b.bottom() - d } else { b.y },
                    d,
                    d,
                )
            } else {
                r(
                    if large {
                        (b.right() - d - 1.).min(x + 1.)
                    } else {
                        (b.right() - d).min(x - d * 0.25)
                    },
                    b.y.max(top - d * 0.25),
                    d,
                    d,
                )
            };
            c.ellipse(
                badge,
                rgb(if work { 0xff7900 } else { 0x3488ff }).fade(fade),
                0.,
            );
            if large {
                c.text(
                    if work { "班" } else { "休" },
                    badge,
                    d * 0.625,
                    WHITE.fade(fade),
                    NORMAL,
                    CENTER,
                );
            }
        }
        c.pop();
        if v.focus == i as i32 + 3 {
            c.border(b.inset(1.), 8., p.accent, 2.);
        }
    }
    if split && !v.agenda {
        let d = m.summary();
        let n = elapsed(d);
        let total = if month_length(d.year, 2) == 29 {
            366
        } else {
            365
        };
        let group = l.summary_font * 0.9
            + l.summary_gap
            + l.lunar_summary * 1.3
            + l.line_gap
            + l.remaining * 1.3;
        let b = l.summary;
        let y = b.y + (b.h - l.bottom_pad - group) / 2.;
        let num = r(b.x, y, b.w, l.summary_font * 0.9);
        if !v.covered(l, num) {
            c.text(&d.day.to_string(), num, l.summary_font, p.text, 650, CENTER);
        }
        c.text(
            &format!("{} 周{}", host.details(d).full.text(), weekday(d)),
            r(
                b.x,
                num.bottom() + l.summary_gap,
                b.w,
                l.lunar_summary * 1.5,
            ),
            l.lunar_summary,
            p.text.fade(0.88),
            NORMAL,
            CENTER,
        );
        let left = r(b.x, y + group - l.remaining * 1.3, b.w, l.remaining * 1.3);
        if !v.covered(l, left) {
            c.text(
                &format!("{n}/{total} 今年剩余{}天", total - n),
                left,
                l.remaining,
                p.text.fade(0.58),
                NORMAL,
                CENTER,
            );
        }
    }
}

fn square(host: &Host, m: &Calendar, v: &View) {
    let c = &host.canvas;
    let p = v.p;
    let k = (p.w.min(p.h) / 152.).max(0.5);
    let (x, y) = ((p.w - 152. * k) / 2., (p.h - 152. * k) / 2.);
    let at = |a: f32, b: f32, w: f32, h: f32| r(x + a * k, y + b * k, w * k, h * k);
    let d = m.today;
    let day = d.day.to_string();
    let ym = format!("{}年{:02}月", d.year, d.month);
    let info = host.details(d);
    let lunar = info.full.text();
    let lunar = if lunar.is_empty() || lunar.starts_with("农历") {
        lunar.to_owned()
    } else {
        format!("农历{lunar}")
    };
    let dim = p.text.fade(0.62);
    match v.theme {
        4 => {
            let week = format!("周{}", weekday(d));
            let month = format!("{}月", d.month);
            let size = 17. * k;
            let ww = c.measure(&week, size, BOLD);
            let mw = c.measure(&month, size, SEMI);
            let left = x + 76. * k - (ww + 5. * k + mw) / 2.;
            c.text(
                &week,
                r(left, y + 17. * k, ww + 2., 24. * k),
                size,
                p.accent,
                BOLD,
                LEFT,
            );
            c.text(
                &month,
                r(left + ww + 5. * k, y + 17. * k, mw + 2., 24. * k),
                size,
                dim,
                SEMI,
                LEFT,
            );
            c.text(&day, at(0., 42., 152., 98.), 82. * k, p.text, BOLD, CENTER);
        }
        5 => {
            c.text(
                &format!("{}年", d.year),
                at(12., 9., 70., 18.),
                13. * k,
                p.accent,
                BOLD,
                LEFT,
            );
            let w = c.measure(&lunar, 8.5 * k, NORMAL);
            c.text(
                &lunar,
                r(x + 140. * k - w, y + 11. * k, w + 2., 16. * k),
                8.5 * k,
                dim,
                NORMAL,
                LEFT,
            );
            let cw = 136. / 7.;
            let h = 98. / 6.;
            for (i, name) in DAYS.iter().enumerate() {
                c.text(
                    name,
                    at(8. + i as f32 * cw, 31., cw, 13.),
                    8. * k,
                    if i == 0 || i == 6 { dim } else { p.text },
                    SEMI,
                    CENTER,
                );
            }
            for (i, cell) in m.grid.iter().enumerate() {
                let b = at(8. + (i % 7) as f32 * cw, 46. + (i / 7) as f32 * h, cw, h);
                let dia = b.w.min(b.h) - k;
                if cell.today {
                    c.ellipse(b.centered(dia, dia), p.accent, 0.);
                }
                c.text(
                    &cell.date.day.to_string(),
                    b,
                    9. * k,
                    if cell.today {
                        WHITE
                    } else if cell.current {
                        p.text
                    } else {
                        p.text.fade(0.34)
                    },
                    SEMI,
                    CENTER,
                );
            }
        }
        6 => {
            c.text(&ym, at(0., 15., 152., 16.), 10.5 * k, p.text, BOLD, CENTER);
            c.text(
                &day,
                at(0., 30., 152., 74.),
                66. * k,
                p.accent,
                BOLD,
                CENTER,
            );
            c.text(
                &lunar,
                at(0., 106., 152., 15.),
                9.5 * k,
                p.text,
                SEMI,
                CENTER,
            );
            let days = (0..400).find(|&n| {
                d.add(n)
                    .is_some_and(|day| host.details(day).full.text() == "正月初一")
            });
            if let Some(n) = days {
                let s = if n == 0 {
                    "今天过年".to_owned()
                } else {
                    format!("距离过年还有 {n}天")
                };
                c.text(&s, at(0., 122., 152., 15.), 9.5 * k, p.text, SEMI, CENTER);
            }
        }
        _ => {
            let left = (1. - v.seconds as f32 / 86400.).clamp(0., 1.);
            c.text(&day, at(15., 8., 122., 62.), 54. * k, p.accent, BOLD, LEFT);
            c.text(
                &format!("{ym}   星期{}", weekday(d)),
                at(16., 72., 130., 15.),
                9.5 * k,
                p.text,
                BOLD,
                LEFT,
            );
            c.text(&lunar, at(16., 88., 130., 15.), 9.5 * k, dim, NORMAL, LEFT);
            c.text(
                &format!("今日剩余    {}%", (left * 100.).round()),
                at(16., 108., 130., 15.),
                9.5 * k,
                p.text,
                BOLD,
                LEFT,
            );
            let bar = at(16., 128., 120., 8.);
            c.border(bar, bar.h / 2., p.text, 1.3 * k);
            let mut fill = bar.inset(2.2 * k);
            fill.w *= left;
            if fill.w > fill.h {
                c.round(fill, fill.h / 2., p.text);
            }
        }
    }
}
fn weather(c: &Canvas, w: &Weather, x: f32, y: f32, k: f32, fg: Ink) {
    let at = |a: f32, b: f32, width: f32, h: f32| r(x + a * k, y + b * k, width * k, h * k);
    if w.code <= 2 {
        let clear = w.code <= 1;
        c.ellipse(
            if clear {
                at(3., 0., 15., 15.)
            } else {
                at(10., -1., 10., 10.)
            },
            if w.day { rgb(0xffd60a) } else { fg },
            0.,
        );
        if clear {
            return;
        }
    }
    c.ellipse(at(2., 4., 10., 10.), fg.fade(0.9), 0.);
    c.ellipse(at(7., 1., 12., 12.), fg.fade(0.9), 0.);
    c.round(at(0., 8., 22., 7.), 3.5 * k, fg.fade(0.9));
    for i in [0., 5., 10.] {
        match w.code {
            51..=67 | 80..=82 | 95.. => c.line(
                x + (5. + i) * k,
                y + 17. * k,
                x + (3. + i) * k,
                y + 21. * k,
                rgb(0x64d2ff),
                1.5 * k,
            ),
            71..=77 | 85 | 86 => c.ellipse(at(4. + i, 17., 3., 3.), fg, 0.),
            _ => {}
        }
    }
}
fn island(host: &Host, m: &Calendar, v: &View, l: &mut Layout) {
    let c = &host.canvas;
    let p = v.p;
    let strip = l.strip;
    let s = l.summary_font / if strip { 38. } else { 58. };
    let dim = |a: f32, b: f32| if strip { a * s } else { b * s };
    let muted = p.text.fade(0.8);
    let d = m.selection;
    let today = d == m.today;
    if today && m.anchor.same_month(d) {
        l.today = Rect::default();
    }
    let a = l.summary;
    let (x, y, w) = (a.x, a.y, a.w);
    c.clip(a);
    c.text(
        &format!("{}星期{}", if today { "今天 · " } else { "" }, weekday(d)),
        r(x, y, w, dim(15., 23.)),
        dim(11., 16.),
        if today { p.accent } else { muted },
        SEMI,
        TRIM,
    );
    c.text(
        &d.day.to_string(),
        r(x - 1., y + dim(13., 22.), w + 1., dim(44., 65.)),
        l.summary_font,
        p.text,
        BOLD,
        LEFT,
    );
    let thursday = d.add(3 - (d.weekday() + 6) % 7).unwrap_or(d);
    let week = (elapsed(thursday) - 1) / 7 + 1;
    let details = host.details(d);
    c.text(
        &format!("{} · 第{week}周", details.full.text()),
        r(x, y + dim(57., 87.), w, dim(14., 20.)),
        dim(10., 13.),
        muted,
        NORMAL,
        TRIM,
    );
    let mut tag = details.mark.text().to_owned();
    let mut suffix = String::new();
    if today {
        let wy = y + dim(76., 124.);
        let ws = dim(0.72, 1.);
        let f = &v.weather;
        if f.available {
            weather(c, f, x, wy + 5. * ws, ws, p.text);
            let temp = format!("{}°", f.temperature);
            let tw = c.measure(&temp, 19. * ws, SEMI);
            c.text(
                &temp,
                r(x + 30. * ws, wy, tw + 2., 29. * ws),
                19. * ws,
                p.text,
                SEMI,
                LEFT,
            );
            let dx = x + 38. * ws + tw;
            if !strip || !f.range {
                c.text(
                    f.condition.text(),
                    r(
                        dx,
                        wy + if f.range {
                            -3. * ws
                        } else if strip {
                            7. * ws
                        } else {
                            0.
                        },
                        a.right() - dx,
                        16. * ws,
                    ),
                    11. * ws,
                    muted,
                    NORMAL,
                    TRIM,
                );
            }
            if f.range {
                c.text(
                    &format!("{}° / {}°", f.low, f.high),
                    r(
                        dx,
                        wy + if strip { 7. * ws } else { 12. * ws },
                        a.right() - dx,
                        16. * ws,
                    ),
                    11. * ws,
                    muted,
                    NORMAL,
                    TRIM,
                );
            }
        } else {
            c.text(
                "天气暂不可用",
                r(x, wy, w, 22. * ws),
                12. * ws,
                muted,
                NORMAL,
                TRIM,
            );
        }
        if tag.is_empty() {
            for n in 1..=60 {
                let Some(next) = d.add(n) else { break };
                tag = host.details(next).mark.text().to_owned();
                if tag.is_empty() {
                    continue;
                }
                suffix = if n == 1 {
                    "明天".into()
                } else {
                    format!("{n} 天后")
                };
                break;
            }
        }
    } else {
        let n = d.epoch_days() - m.today.epoch_days();
        suffix = format!("{} 天{}", n.abs(), if n > 0 { "后" } else { "前" });
    }
    if !tag.is_empty() && !suffix.is_empty() {
        tag.push_str("  ")
    }
    tag += &suffix;
    if !tag.is_empty() {
        let pad = dim(7., 9.);
        let font = dim(9.5, 12.);
        let h = dim(18., 24.);
        let badge = r(
            x,
            a.bottom() - h,
            w.min(c.measure(&tag, font, NORMAL) + 2. * pad),
            h,
        );
        c.round(badge, h / 2., p.text.fade(0.08));
        c.text(
            &tag,
            r(x + pad, badge.y, badge.w - 2. * pad, h),
            font,
            muted,
            NORMAL,
            TRIM,
        );
    }
    c.pop();
    let month = [
        "一月",
        "二月",
        "三月",
        "四月",
        "五月",
        "六月",
        "七月",
        "八月",
        "九月",
        "十月",
        "十一月",
        "十二月",
    ][(m.anchor.month - 1) as usize];
    let year = m.anchor.year.to_string();
    let mw = c.measure(month, l.month_font, SEMI);
    let yw = c.measure(&year, l.year_font, MEDIUM);
    let gap = 7. * s;
    let pad = 4. * s;
    let stacked = mw + yw + gap + 2. * pad > l.title.w;
    let tw = if stacked {
        c.measure(month, 16. * s, SEMI)
            .max(c.measure(&year, 10. * s, MEDIUM))
    } else {
        mw + yw + gap
    };
    let tx = l.title.x;
    l.title.x -= pad;
    l.title.w = (l.title.w + pad).min(tw + 2. * pad);
    let t = l.title;
    if !v.covered(l, t) {
        if v.hover == 1 {
            c.round(t, 6. * s, p.text.fade(0.08));
        }
        if stacked {
            c.text(
                month,
                r(tx, t.y, t.right() - tx, 18. * s),
                16. * s,
                p.text,
                SEMI,
                LEFT,
            );
            c.text(
                &year,
                r(tx, t.y + 17. * s, t.right() - tx, 11. * s),
                10. * s,
                muted,
                MEDIUM,
                LEFT,
            );
        } else {
            c.text(
                month,
                r(tx, t.y, t.right() - tx, t.h),
                l.month_font,
                p.text,
                SEMI,
                LEFT,
            );
            c.text(
                &year,
                r(tx + mw + gap, t.y + 2. * s, yw, t.h - 2. * s),
                l.year_font,
                muted,
                MEDIUM,
                LEFT,
            );
        }
        if v.focus == 1 {
            c.border(t, 6. * s, p.accent, 1.5 * s);
        }
    }
    let b = l.today;
    if b.visible() && !v.covered(l, b) {
        c.round(
            b,
            b.h / 2.,
            p.accent.fade(if v.hover == TODAY { 0.25 } else { 0.14 }),
        );
        c.text("今天", b, dim(9.5, 12.), p.accent, SEMI, CENTER);
        if v.focus == TODAY {
            c.border(b, b.h / 2., p.accent, 1.5 * s);
        }
    }
    v.arrows(c, l, m.anchor, s);
    v.weekdays(c, l);
    for (i, cell) in m.grid.iter().enumerate() {
        let b = l.cells[i];
        if !cell.current || v.covered(l, b) {
            continue;
        }
        let circle = b.centered(l.diameter, l.diameter);
        let selected = cell.date == d;
        if cell.today {
            c.ellipse(circle, p.accent, 0.);
        } else if selected || v.hover == i as i32 + 3 {
            c.ellipse(circle, p.text.fade(if selected { 0.16 } else { 0.08 }), 0.);
        }
        let fade = if cell.date < m.today {
            0.68
        } else if i % 7 >= 5 {
            0.82
        } else {
            0.96
        };
        c.text(
            &cell.date.day.to_string(),
            b,
            l.day_font,
            if cell.today { WHITE } else { p.text.fade(fade) },
            if cell.today { BOLD } else { MEDIUM },
            CENTER,
        );
        let mark = host.details(cell.date);
        if !mark.mark.text().is_empty() {
            let dot = dim(2.5, 3.);
            c.ellipse(
                r(
                    b.cx() - dot / 2.,
                    if strip {
                        b.bottom() - dot - 0.5
                    } else {
                        b.cy() + 8. * s
                    },
                    dot,
                    dot,
                ),
                if cell.today {
                    WHITE
                } else if mark.festival {
                    p.accent
                } else {
                    muted
                },
                0.,
            );
        }
        if v.focus == i as i32 + 3 {
            c.ellipse(circle, p.accent, 1.5 * s);
        }
    }
}

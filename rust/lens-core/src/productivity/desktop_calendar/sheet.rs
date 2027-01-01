//! Shared task/countdown sheet. Placement and paint use one form traversal,
//! so a hidden field has neither a frame nor a tab stop.
use super::{editor::Button, *};
const PAPER: Ink = rgb(0x1c1c20);
const INPUT: Ink = rgb(0x26262b);
const BORDER: Ink = rgb(0x333338);
const TEXT: Ink = rgb(0xf1f1f2);
const DIM: Ink = rgb(0x9b9b9d);
const FAINT_TEXT: Ink = rgb(0x656567);
const ACCENT: Ink = rgb(0x5b7bea);
const FOOTER: Ink = rgb(0x19191c);
const RULE: Ink = rgb(0x2f2f33);
const COLORS: [u32; 6] = [0, 0xff6961, 0xffa348, 0xf5d65c, 0x6bd89b, 0x65b4ff];
#[derive(Clone, Copy, Default)]
pub struct Sheet {
    pub w: f32,
    pub h: f32,
    pub scroll: f32,
    pub steps: i32,
    pub color: i32,
    pub countdown: bool,
    pub existing: bool,
    pub en: bool,
    pub expanded: bool,
    pub all_day: bool,
    pub completed: bool,
    pub reminder: bool,
    pub appearance: bool,
    pub single: bool,
    pub count_up: bool,
}
#[derive(Clone, Copy, Default)]
pub struct Hint {
    pub date: Date,
    pub today: Date,
    pub days: i32,
    pub start: i32,
    pub end: i32,
}
#[derive(Clone, Copy, Default)]
pub struct Metrics {
    pub content: f32,
    pub viewport: f32,
    pub scroll: f32,
}

fn frame(c: &Canvas, b: Rect, radius: f32, fill: Ink) {
    c.round(b, radius, fill);
    c.border(b, radius, BORDER, 1.);
}
impl Sheet {
    pub fn tr<'a>(&self, zh: &'a str, en: &'a str) -> &'a str {
        if self.en { en } else { zh }
    }
    fn hint(&self, h: &Hint) -> String {
        let day = |d: Date| {
            if d == h.today {
                self.tr("今天", "today").to_owned()
            } else if self.en {
                format!("{:04}/{:02}/{:02}", d.year, d.month, d.day)
            } else {
                format!("{}月{}日", d.month, d.day)
            }
        };
        let date = h.date;
        let days = h.days.clamp(1, 366);
        let mut end = date.add(days - 1).unwrap_or(date);
        if self.all_day {
            if days == 1 {
                return format!(
                    "{}{}",
                    self.tr("全天 · 结束于 ", "All day · ends "),
                    day(end)
                );
            }
            return format!(
                "{}{}{}{}{}{days}{}",
                self.tr("全天 · ", "All day · "),
                day(date),
                self.tr(" 至 ", " to "),
                day(end),
                self.tr("，共 ", ", "),
                self.tr(" 天", " days")
            );
        }
        if days == 1 && h.end <= h.start {
            end = date.add(1).unwrap_or(end);
        }
        let clock = |n: i32| format!("{:02}:{:02}", n / 60, n % 60);
        let extra = if end == date {
            String::new()
        } else {
            format!("{} ", day(end))
        };
        format!("{} {} – {extra}{}", day(date), clock(h.start), clock(h.end))
    }
    fn body(
        &self,
        m: Option<&dyn Fn(i32, Rect, bool)>,
        paint: Option<(&Canvas, &Hint)>,
    ) -> Metrics {
        let (w, h) = (self.w, self.h);
        let inner = (w - 48.).max(160.);
        let half = (inner - 14.) / 2.;
        let top = if self.countdown { 68. } else { 103. };
        let viewport = (h - 196.).max(40.) + 103. - top;
        let put = |id, b, show| {
            if let Some(m) = m {
                m(id, b, show)
            }
        };
        let show = |id, b| put(id, b, true);
        let label = |s: &str, x, y, width| {
            if let Some((c, _)) = paint {
                c.text(s, r(x, y, width, 16.), 12., DIM, SEMI, LEFT);
            }
        };
        let edit = |id, b: Rect, visible| {
            let (dx, dy) = if id == 101 { (16., 10.) } else { (12., 8.) };
            put(
                id,
                r(b.x + dx, b.y + dy, b.w - 2. * dx, b.h - 2. * dy),
                visible,
            );
            if visible && let Some((c, _)) = paint {
                frame(c, b, 12., INPUT);
            }
        };
        show(-1, r(24., top, inner, viewport));
        edit(101, r(0., 0., inner, 52.), true);
        let mut y = 68.;
        if self.countdown {
            show(182, r(0., y, inner / 2. - 4., 34.));
            show(183, r(inner / 2. + 4., y, inner / 2. - 4., 34.));
            y += 42.;
            label(
                if self.count_up {
                    self.tr("起始日", "Start date")
                } else {
                    self.tr("目标日", "Target date")
                },
                0.,
                y + 12.,
                half,
            );
            show(114, r(half, y, inner - half, 42.));
            y += 56.;
            show(118, r(0., y, inner, 34.));
            y += 42.;
            if self.appearance {
                if !self.single {
                    label(self.tr("字体颜色", "Text color"), 0., y + 12., half);
                    show(160, r(half, y, inner - half, 42.));
                    y += 56.;
                }
                label(
                    if self.single {
                        self.tr("颜色", "Color")
                    } else {
                        self.tr("背景颜色", "Background color")
                    },
                    0.,
                    y + 12.,
                    half,
                );
                show(180, r(half, y, inner - half, 42.));
                y += 56.;
            }
        } else {
            let right = half + 14.;
            let color_x = if self.existing { right } else { 0. };
            if self.existing {
                label(self.tr("状态", "Status"), 0., y, half);
                if let Some((c, _)) = paint {
                    frame(c, r(0., y + 24., half, 42.), 13., INPUT);
                }
            }
            put(110, r(4., y + 28., (half - 8.) / 2., 34.), self.existing);
            put(
                111,
                r(half / 2., y + 28., (half - 8.) / 2., 34.),
                self.existing,
            );
            label(self.tr("颜色标签", "Colour"), color_x, y, half);
            if let Some((c, _)) = paint {
                let names = if self.en {
                    ["None", "Red", "Orange", "Yellow", "Green", "Blue"]
                } else {
                    ["无", "红", "橙", "黄", "绿", "蓝"]
                };
                if let Some(name) = names.get(self.color as usize) {
                    c.text(
                        name,
                        r(color_x + if self.en { 48. } else { 56. }, y, 64., 16.),
                        12.,
                        FAINT_TEXT,
                        NORMAL,
                        LEFT,
                    );
                }
            }
            y += 24.;
            for i in 0..6 {
                show(140 + i, r(color_x + i as f32 * 36., y, 36., 42.));
            }
            y += 58.;
            label(self.tr("排期", "Schedule"), 0., y, inner);
            y += 24.;
            if let Some((c, _)) = paint {
                frame(c, r(0., y, inner, 42.), 13., INPUT);
            }
            show(112, r(4., y + 4., (inner - 8.) / 2., 34.));
            show(113, r(inner / 2., y + 4., (inner - 8.) / 2., 34.));
            y += 58.;
            label(self.tr("日期", "Date"), 0., y, half);
            label(self.tr("持续天数", "Duration"), right, y, half);
            y += 24.;
            show(114, r(0., y, half, 42.));
            if let Some((c, _)) = paint {
                frame(c, r(right, y, half, 42.), 12., INPUT);
                c.text(
                    self.tr("天", "days"),
                    r(inner - 65., y, 27., 42.),
                    12.,
                    FAINT_TEXT,
                    NORMAL,
                    CENTER,
                );
            }
            show(116, r(half + 16., y + 4., 34., 34.));
            show(115, r(half + 54., y + 8., (half - 116.).max(30.), 26.));
            show(117, r(inner - 36., y + 4., 34., 34.));
            y += 54.;
            let mut x = 0.;
            let widths = if self.en {
                [68., 68., 100., 100.]
            } else {
                [54., 54., 66., 66.]
            };
            for (i, width) in widths.into_iter().enumerate() {
                show(126 + i as i32, r(x, y, width, 30.));
                x += width + 8.;
            }
            y += 42.;
            if !self.all_day {
                label(self.tr("开始", "Starts"), 0., y, half);
                label(self.tr("结束", "Ends"), right, y, half);
                y += 24.;
            }
            put(124, r(0., y, half, 42.), !self.all_day);
            put(125, r(right, y, half, 42.), !self.all_day);
            if !self.all_day {
                y += 58.;
            }
            if let Some((c, hint)) = paint {
                let hint_color = rgb(0xb7c6ff);
                c.round(r(0., y, inner, 34.), 11., rgb(0x212330));
                icon(c, 113, r(12., y + 10., 14., 14.), hint_color);
                c.text(
                    &self.hint(hint),
                    r(33., y, inner - 44., 34.),
                    12.,
                    hint_color,
                    NORMAL,
                    LEFT,
                );
            }
            y += 50.;
            label(self.tr("提醒", "Reminder"), 0., y, half);
            label(self.tr("重复", "Repeat"), right, y, half);
            y += 24.;
            show(118, r(0., y, half, 42.));
            show(119, r(right, y, half, 42.));
            y += 58.;
            if let Some((c, _)) = paint {
                c.shape(9, r(0., y, inner, y), RULE, 0., 1.);
            }
            show(120, r(-8., y + 15., inner + 16., 36.));
            y += 65.;
            if self.expanded {
                label(self.tr("子任务", "Sub-steps"), 0., y, inner);
                y += 24.;
            }
            for i in 0..self.steps.clamp(0, 100) {
                let id = 1000 + i * 3;
                put(id, r(0., y, 28., 34.), self.expanded);
                edit(id + 1, r(36., y, inner - 72., 34.), self.expanded);
                put(id + 2, r(inner - 28., y, 28., 34.), self.expanded);
                if self.expanded {
                    y += 42.;
                }
            }
            edit(121, r(0., y, inner - 76., 42.), self.expanded);
            put(122, r(inner - 68., y, 68., 42.), self.expanded);
            if self.expanded {
                y += 58.;
                label(self.tr("备注", "Notes"), 0., y, inner);
                y += 24.;
            }
            edit(105, r(0., y, inner, 100.), self.expanded);
            if self.expanded {
                y += 116.;
            }
        }
        let scroll = self.scroll.clamp(0., (y - viewport).max(0.));
        show(-2, r(0., -scroll, inner, y));
        show(108, r(w - 52., 22., 28., 28.));
        if !self.countdown {
            put(123, r(24., h - 58., 64., 40.), self.existing);
        }
        let save = if self.existing { 118. } else { 144. };
        show(107, r(w - 94. - save, h - 58., 62., 40.));
        show(106, r(w - 24. - save, h - 58., save, 40.));
        Metrics {
            content: y,
            viewport,
            scroll,
        }
    }
}
impl Sheet {
    pub fn place(&self, place: impl Fn(i32, Rect, bool)) -> Metrics {
        self.body(Some(&place), None)
    }
    pub fn draw(
        &self,
        form: bool,
        hint: &Hint,
        feedback: &str,
        mut emit: impl FnMut(&Command) -> f32,
    ) {
        draw::with_canvas(&mut emit, |c| sheet_draw(c, self, form, hint, feedback))
    }
    pub fn button(
        &self,
        title: &str,
        size: (f32, f32),
        state: u32,
        id: i32,
        swatch: u32,
        alpha: u32,
        mut emit: impl FnMut(&Command) -> f32,
    ) {
        let b = Button {
            title: Span::new(title),
            w: size.0,
            h: size.1,
            state,
            id,
        };
        draw::with_canvas(&mut emit, |c| sheet_button(c, self, &b, swatch, alpha))
    }
}
fn sheet_draw(c: &Canvas, s: &Sheet, form: bool, hint: &Hint, feedback: &str) {
    if form {
        s.body(None, Some((c, hint)));
        return;
    }
    let (w, h) = (s.w, s.h);
    c.shape(8, r(0., h - 73., w, 73.), FOOTER, 0., 0.);
    let name = if s.countdown {
        s.tr("倒数日", "Countdown")
    } else if s.existing {
        s.tr("编辑任务", "Edit task")
    } else {
        s.tr("添加任务", "Add task")
    };
    c.text(name, r(24., 22., w - 100., 26.), 19., TEXT, BOLD, LEFT);
    if !s.countdown {
        let sub = if s.existing {
            s.tr(
                "保存后，日历、桌面清单和灵动岛会一起更新。",
                "Changes appear in the calendar, desktop list and island together.",
            )
        } else {
            s.tr(
                "把想做的事，安排进每一天。",
                "Give the things you want to do a place in your days.",
            )
        };
        c.text(sub, r(24., 52., w - 88., 16.), 12., DIM, NORMAL, LEFT);
        c.shape(9, r(0., 84., w, 84.), RULE, 0., 1.);
    }
    c.line(0., h - 73., w, h - 73., RULE, 1.);
    c.text(
        feedback,
        r(24., h - 101., w - 48., 20.),
        11.,
        rgb(0xff8989),
        NORMAL,
        LEFT,
    );
}

fn icon(c: &Canvas, kind: i32, b: Rect, ink: Ink) {
    let k = b.w / 16.;
    let at = |x: f32, y: f32, w: f32, h: f32| r(b.x + x * k, b.y + y * k, w * k, h * k);
    let line = |x: f32, y: f32, u: f32, v: f32| {
        c.line(
            b.x + x * k,
            b.y + y * k,
            b.x + u * k,
            b.y + v * k,
            ink,
            1.3 * k,
        )
    };
    let arc = |bounds, start, sweep| {
        c.command(Command {
            kind: 11,
            bounds,
            ink,
            stroke: 1.3 * k,
            size: start,
            flags: sweep,
            ..Default::default()
        });
    };
    match kind {
        108 => {
            line(4., 4., 12., 12.);
            line(12., 4., 4., 12.);
        }
        114 => {
            c.shape(12, at(3., 4., 10., 10.), ink, 0., 1.3 * k);
            line(3., 7., 13., 7.);
            line(5., 2., 5., 5.);
            line(11., 2., 11., 5.);
        }
        112 | 120 => {
            let sun = kind == 112;
            let outer = if sun { 7. } else { 6. };
            c.ellipse(
                b.centered(
                    if sun { 6. * k } else { 8. * k },
                    if sun { 6. * k } else { 8. * k },
                ),
                ink,
                1.3 * k,
            );
            if !sun {
                c.ellipse(at(7., 7., 2., 2.), ink, 1.3 * k);
            }
            for i in 0..8 {
                let (y, x) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                line(8. + 5. * x, 8. + 5. * y, 8. + outer * x, 8. + outer * y);
            }
        }
        119 => {
            arc(at(3., 3., 10., 10.), 205., 135);
            arc(at(3., 3., 10., 10.), 25., 135);
            line(12., 2., 13., 6.);
            line(9., 5., 13., 6.);
            line(3., 10., 4., 14.);
            line(3., 10., 7., 11.);
        }
        118 => {
            arc(at(4., 3., 8., 9.), 180., 180);
            line(4., 7., 3., 12.);
            line(12., 7., 13., 12.);
            line(3., 12., 13., 12.);
            arc(at(6., 12., 4., 3.), 0., 180);
        }
        _ => {
            c.ellipse(at(2.5, 2.5, 11., 11.), ink, 1.3 * k);
            line(8., 5., 8., 8.);
            line(8., 8., 10.5, 9.5);
        }
    }
}
fn sheet_button(c: &Canvas, s: &Sheet, b: &Button, swatch: u32, alpha: u32) {
    let (w, h, id) = (b.w, b.h, b.id);
    let area = r(0., 0., w, h);
    let title = b.title.text();
    let bg = match id {
        106 | 107 | 123 => FOOTER,
        110..=113 | 116 | 117 | 182 | 183 => INPUT,
        _ => PAPER,
    };
    c.shape(8, area, bg, 0., 0.);
    let mut ink = if b.disabled() { FAINT_TEXT } else { TEXT };
    match id {
        160 | 180 if s.appearance => {
            frame(c, area, 12., if b.down() { rgb(0x2d2d33) } else { INPUT });
            let circle = r(12., (h - 20.) / 2., 20., 20.);
            c.ellipse(circle, rgb(swatch).fade(alpha.min(255) as f32 / 255.), 0.);
            c.ellipse(circle, WHITE.fade(0.35), 1.);
            c.text(
                &format!("#{swatch:06X}"),
                r(42., 0., w - 66., h),
                13.,
                TEXT,
                NORMAL,
                LEFT,
            );
            c.text("›", r(w - 24., 0., 16., h), 18., DIM, NORMAL, CENTER);
        }
        140..=145 => {
            let circle = area.centered(26., 26.);
            if id == 140 {
                c.shape(10, circle, rgb(0x434347), 0., 0.);
            } else {
                c.ellipse(circle, rgb(COLORS[(id - 140) as usize]), 0.);
            }
            c.ellipse(circle, WHITE.fade(0.18), 1.5);
            if s.color == id - 140 {
                c.ellipse(circle.inset(-4.), WHITE.fade(0.9), 2.);
            }
        }
        108 => icon(c, id, r(6., 6., 16., 16.), DIM),
        118 if s.countdown => {
            frame(c, area, 10., if b.down() { rgb(0x2d2d33) } else { INPUT });
            c.text(title, r(14., 0., w - 70., h), 13., ink, NORMAL, LEFT);
            let track = r(w - 48., (h - 20.) / 2., 42., 20.);
            c.round(track, 10., if s.reminder { ACCENT } else { rgb(0x4b4b50) });
            c.round(
                r(
                    track.x + if s.reminder { 23. } else { 3. },
                    track.y + 2.,
                    16.,
                    16.,
                ),
                8.,
                WHITE,
            );
        }
        106 => {
            c.round(area, 12., if b.disabled() { rgb(0x374579) } else { ACCENT });
            c.text(
                title,
                r(18., 0., w - 72., h),
                13.,
                if b.disabled() { rgb(0x808083) } else { WHITE },
                NORMAL,
                LEFT,
            );
            let key = r(w - 61., (h - 16.) / 2., 45., 16.);
            c.round(
                key,
                6.,
                if b.disabled() {
                    rgb(0x414e7f)
                } else {
                    rgb(0x7993ee)
                },
            );
            c.text(
                "Ctrl ↵",
                key,
                10.,
                if b.disabled() {
                    rgb(0x7e85a2)
                } else {
                    rgb(0xe8edff)
                },
                NORMAL,
                CENTER,
            );
        }
        110..=113 | 182 | 183 => {
            let selected = match id {
                110 => !s.completed,
                111 => s.completed,
                112 => s.all_day,
                113 => !s.all_day,
                182 => s.count_up,
                _ => !s.count_up,
            };
            if selected {
                c.round(area, 9., if id <= 111 { rgb(0x3a3a42) } else { ACCENT });
            }
            ink = if selected { WHITE } else { DIM };
            if id == 112 || id == 113 {
                let content = title.chars().count() as f32 * if s.en { 6.6 } else { 13. };
                let left = (w - content - 21.) / 2.;
                icon(c, id, r(left, (h - 15.) / 2., 15., 15.), ink);
                c.text(
                    title,
                    r(left + 21., 0., content + 3., h),
                    13.,
                    ink,
                    NORMAL,
                    LEFT,
                );
            } else {
                c.text(title, area, 13., ink, NORMAL, CENTER);
            }
        }
        114 | 118 | 119 | 124 | 125 => {
            frame(c, area, 12., INPUT);
            if id == 118 || id == 119 {
                c.text(title, r(38., 0., w - 72., h), 13., ink, NORMAL, LEFT);
                icon(c, id, r(13., (h - 16.) / 2., 16., 16.), FAINT_TEXT);
                c.text("⌄", r(w - 28., 0., 16., h), 14., FAINT_TEXT, NORMAL, CENTER);
            } else {
                c.text(title, r(14., 0., w - 48., h), 13., ink, NORMAL, LEFT);
                icon(c, id, r(w - 28., (h - 14.) / 2., 14., 14.), FAINT_TEXT);
            }
        }
        120 => {
            icon(c, 120, r(8., (h - 16.) / 2., 16., 16.), DIM);
            c.text(
                s.tr("更多选项", "More options"),
                r(32., 0., w - 180., h),
                13.,
                TEXT,
                SEMI,
                LEFT,
            );
            c.text(
                s.tr("子任务与备注", "Sub-steps and notes"),
                r(w - 176., 0., 148., h),
                12.,
                FAINT_TEXT,
                NORMAL,
                RIGHT,
            );
            c.text(
                if s.expanded { "⌃" } else { "⌄" },
                r(w - 24., 0., 16., h),
                14.,
                FAINT_TEXT,
                NORMAL,
                CENTER,
            );
        }
        126..=129 => {
            c.round(
                area,
                15.,
                if b.down() {
                    rgb(0x38383d)
                } else {
                    rgb(0x2c2c30)
                },
            );
            c.text(title, area, 12., DIM, NORMAL, CENTER);
        }
        _ => {
            if id == 107 || id == 122 {
                c.round(
                    area,
                    12.,
                    if b.down() {
                        rgb(0x36363c)
                    } else {
                        rgb(0x2a2a2f)
                    },
                );
            }
            if id == 123 {
                ink = rgb(0xff6961);
            }
            c.text(title, area, 13., ink, NORMAL, CENTER);
        }
    }
    if b.focused() {
        c.border(area.inset(1.), 9., ACCENT, 1.);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timed_fields_and_expanded_steps_have_room() {
        let mut s = Sheet {
            w: 560.,
            h: 820.,
            all_day: true,
            ..Default::default()
        };
        let a = s.body(None, None);
        s.all_day = false;
        let t = s.body(None, None);
        assert_eq!(t.content - a.content, 82.);
        s.expanded = true;
        s.steps = 100;
        s.scroll = f32::MAX;
        let expanded = s.body(None, None);
        assert_eq!(expanded.scroll + expanded.viewport, expanded.content);
        assert!(expanded.content > 4200.);
        let h = Hint {
            date: Date::new(2024, 2, 29),
            today: Date::default(),
            days: 1,
            start: 1380,
            end: 15,
        };
        assert_eq!(s.hint(&h), "2月29日 23:00 – 3月1日 00:15");
    }
}

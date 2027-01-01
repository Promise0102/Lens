//! Gregorian calendar interaction and presentation. Festival and lunar
//! information is borrowed from the shared local calendar cache.
use super::{Text, paint::*};
use std::ffi::c_void;

const RED: u32 = 0xff453a;
const PREV: i32 = 940;
const NEXT: i32 = 941;
const TODAY: i32 = 942;
const AREA: i32 = 950;

#[repr(C)]
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    year: i32,
    month: i32,
    day: i32,
}
impl Date {
    fn first(self) -> Self {
        Self { day: 1, ..self }
    }
    fn days(self) -> i32 {
        match self.month {
            2 if self.year % 4 == 0 && (self.year % 100 != 0 || self.year % 400 == 0) => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        }
    }
    fn ordinal(self) -> i32 {
        let y = self.year - 1;
        let mut day = y * 365 + y / 4 - y / 100 + y / 400 + self.day;
        for month in 1..self.month {
            day += Self { month, ..self }.days();
        }
        day
    }
    fn weekday(self) -> i32 {
        self.ordinal().rem_euclid(7)
    }
    fn month_step(self, step: i32) -> Self {
        let i = self.month - 1 + step;
        Self {
            year: self.year + i.div_euclid(12),
            month: i.rem_euclid(12) + 1,
            day: 1,
        }
    }
    fn add(self, step: i32) -> Self {
        let mut d = Self {
            day: self.day + step,
            ..self
        };
        while d.day < 1 {
            let prev = d.month_step(-1);
            d = Self {
                day: d.day + prev.days(),
                ..prev
            };
        }
        while d.day > d.days() {
            d = Self {
                day: d.day - d.days(),
                ..d.month_step(1)
            };
        }
        d
    }
    fn week(self) -> i32 {
        let iso = match self.weekday() {
            0 => 7,
            n => n,
        };
        let thursday = self.add(4 - iso);
        (thursday.ordinal()
            - Self {
                month: 1,
                day: 1,
                ..thursday
            }
            .ordinal())
            / 7
            + 1
    }
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Transition {
    start: f64,
    direction: i32,
    from: Date,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Calendar {
    selected: Date,
    month: Date,
    month_motion: Transition,
    day_motion: Transition,
    pill_at: f64,
    wheel_at: f64,
    pill: bool,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Info {
    lunar: Text,
    mark: Text,
    festival: bool,
}
#[repr(C)]
pub struct CalendarView {
    ctx: *mut c_void,
    lookup: unsafe extern "C" fn(*mut c_void, Date) -> Info,
    condition: Text,
    today: Date,
    temperature: i32,
    low: i32,
    high: i32,
    code: i32,
    slide: f32,
    hot: [f32; 32],
    prev: f32,
    next: f32,
    back: f32,
    english: bool,
    weather: bool,
    day: bool,
    range: bool,
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Hit {
    area: Rect,
    action: i32,
}
#[repr(C)]
pub struct Hits {
    values: [Hit; 35],
    count: u32,
}
impl Hits {
    fn push(&mut self, area: Rect, action: i32) {
        self.values[self.count as usize] = Hit { area, action };
        self.count += 1;
    }
}
impl Calendar {
    fn reset(&mut self, today: Date) {
        let static_frame = Transition {
            start: -1.,
            direction: 1,
            from: today,
        };
        *self = Self {
            selected: today,
            month: today.first(),
            month_motion: static_frame,
            day_motion: static_frame,
            pill_at: -1.,
            wheel_at: self.wheel_at,
            pill: false,
        };
    }
    fn select(&mut self, next: Date, at: f64) -> bool {
        if self.selected == next {
            return false;
        }
        self.day_motion = Transition {
            start: at,
            direction: if next > self.selected { 1 } else { -1 },
            from: self.selected,
        };
        self.selected = next;
        true
    }
    fn show_month(&mut self, next: Date, at: f64) -> bool {
        if self.month == next {
            return false;
        }
        self.month_motion = Transition {
            start: at,
            direction: if next > self.month { 1 } else { -1 },
            from: self.month,
        };
        self.month = next;
        true
    }
    fn shift(&mut self, step: i32, at: f64) -> bool {
        let next = self.month.month_step(step);
        if !(1901..=2099).contains(&next.year) {
            return false;
        }
        self.show_month(next, at)
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_calendar_reset(state: &mut Calendar, today: Date) {
    state.reset(today);
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_calendar_action(
    state: &mut Calendar,
    today: Date,
    hit: i32,
    wheel: i32,
    now: f64,
    animate: bool,
    almanac: bool,
) -> bool {
    if state.month.year == 0 {
        state.reset(today);
    }
    let at = if animate { now } else { -1. };
    if wheel != 0 {
        if now - state.wheel_at < 0.28 {
            return false;
        }
        state.wheel_at = now;
        let step = if wheel < 0 { 1 } else { -1 };
        if almanac {
            let next = state.selected.add(step);
            return (1900..=2100).contains(&next.year) && state.select(next, at);
        }
        return state.shift(step, at);
    }
    match hit {
        901..=931 if hit - 900 <= state.month.days() => state.select(
            Date {
                day: hit - 900,
                ..state.month
            },
            at,
        ),
        PREV => state.shift(-1, at),
        NEXT => state.shift(1, at),
        TODAY => {
            let month = state.show_month(today.first(), at);
            state.select(today, at) || month
        }
        _ => false,
    }
}
fn progress(now: f64, start: f64, duration: f64) -> f32 {
    if start < 0. {
        1.
    } else {
        ((now - start) / duration).clamp(0., 1.) as f32
    }
}
fn ease(t: f32) -> f32 {
    let a = 1. - t.clamp(0., 1.);
    1. - a * a * a
}
fn spring(t: f32) -> f32 {
    if t >= 1. {
        1.
    } else {
        1. - (-6. * t).exp() * (7. * t).cos()
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_calendar_active(state: &Calendar, now: f64) -> bool {
    let active = |at: f64, d: f64| at >= 0. && now - at < d;
    active(state.month_motion.start, 0.34)
        || active(state.day_motion.start, 0.32)
        || active(state.pill_at, 0.2)
}
fn tag(c: &Canvas, x: f32, y: f32, label: &[u16], suffix: &[u16], hot: bool, a: f32) -> f32 {
    let lw = c.measure(label, 10.5, MEDIUM);
    let sw = if suffix.is_empty() {
        0.
    } else {
        c.measure(suffix, 10.5, MEDIUM) + 5.
    };
    let width = lw + sw + 16.;
    c.round(
        rect(x, y, width, 20.),
        10.,
        if hot { RED } else { WHITE },
        if hot { 0.16 * a } else { 0.08 * a },
    );
    c.label(
        label,
        rect(x + 8., y, lw + 2., 20.),
        10.5,
        if hot { 0xff6961 } else { WHITE },
        a,
        MEDIUM,
        LEFT,
    );
    c.label(
        suffix,
        rect(x + 8. + lw + 5., y, sw, 20.),
        10.5,
        WHITE,
        0.58 * a,
        MEDIUM,
        LEFT,
    );
    width
}
impl CalendarView {
    fn info(&self, date: Date) -> Info {
        // The host may evict the previous cache entry on every lookup.
        // Finish borrowing one day's labels before requesting another.
        unsafe { (self.lookup)(self.ctx, date) }
    }
    fn glyph(&self, c: &Canvas, x: f32, y: f32, a: f32) {
        let clear = self.code <= 1;
        let rain = matches!(self.code,51..=67|80..=82|95..=99);
        let snow = matches!(self.code, 71..=77 | 85 | 86);
        if self.code <= 2 {
            if self.day {
                c.ellipse(
                    if clear {
                        rect(x + 3., y, 14., 14.)
                    } else {
                        rect(x + 10., y - 1., 10., 10.)
                    },
                    0xffd60a,
                    a,
                );
            } else {
                c.arc(
                    x + if clear { 10. } else { 16. },
                    y + 6.,
                    0.,
                    if clear { 6. } else { 5. },
                    200.,
                    220.,
                    0xf2f2f7,
                    a,
                );
            }
            if clear {
                return;
            }
        }
        let cloud = if rain || snow || self.code >= 45 {
            0xc7c7cc
        } else {
            0xe5e5ea
        };
        c.ellipse(rect(x + 2., y + 4., 10., 10.), cloud, a);
        c.ellipse(rect(x + 7., y + 1., 12., 12.), cloud, a);
        c.round(rect(x, y + 8., 21., 7.), 3.5, cloud, a);
        for i in 0..3 {
            let dx = i as f32 * 5.;
            if rain {
                c.line(x + 5. + dx, y + 17., x + 3. + dx, y + 21., 0x64d2ff, a, 1.5);
            }
            if snow {
                c.ellipse(rect(x + 4. + dx, y + 17., 3., 3.), WHITE, a);
            }
        }
    }
    fn pane(&self, c: &Canvas, date: Date, x: f32, y: f32, w: f32, a: f32) {
        if a <= 0.01 {
            return;
        }
        let today = date == self.today;
        let en = self.english;
        let weekdays = if en {
            [
                "Sunday",
                "Monday",
                "Tuesday",
                "Wednesday",
                "Thursday",
                "Friday",
                "Saturday",
            ]
        } else {
            [
                "星期日",
                "星期一",
                "星期二",
                "星期三",
                "星期四",
                "星期五",
                "星期六",
            ]
        };
        let weekday = weekdays[date.weekday() as usize];
        let label = if today {
            format!("{} · {weekday}", if en { "Today" } else { "今天" })
        } else {
            weekday.to_owned()
        };
        c.label(
            &wide(&label),
            rect(x, y, w, 15.),
            11.,
            if today { RED } else { WHITE },
            if today { a } else { 0.58 * a },
            SEMIBOLD,
            LEFT,
        );
        c.label(
            &wide(&date.day.to_string()),
            rect(x - 1., y + 14., w, 48.),
            40.,
            WHITE,
            a,
            BOLD,
            LEFT,
        );
        let info = self.info(date);
        let mut line = Vec::new();
        if !en && info.lunar.size > 0 {
            line.extend_from_slice(info.lunar.view());
            line.extend(" · ".encode_utf16());
        }
        let week = if en {
            format!("Week {}", date.week())
        } else {
            format!("第{}周", date.week())
        };
        line.extend(week.encode_utf16());
        c.fitted(
            &line,
            rect(x, y + 62., w, 15.),
            10.5,
            WHITE,
            0.58 * a,
            NORMAL,
            LEFT,
        );
        if today && self.weather {
            self.glyph(c, x, y + 86., a);
            let temperature = wide(&format!("{}°", self.temperature));
            let tw = c.measure(&temperature, 15., SEMIBOLD);
            c.label(
                &temperature,
                rect(x + 28., y + 82., tw + 2., 22.),
                15.,
                WHITE,
                a,
                SEMIBOLD,
                LEFT,
            );
            let rx = x + 28. + tw + 7.;
            let rw = (x + w - rx).max(1.);
            c.fitted(
                self.condition.view(),
                rect(rx, y + if self.range { 80. } else { 86. }, rw, 13.),
                10.,
                WHITE,
                0.58 * a,
                NORMAL,
                LEFT,
            );
            if self.range {
                c.label(
                    &wide(&format!("{}° / {}°", self.low, self.high)),
                    rect(rx, y + 92., rw, 13.),
                    10.,
                    WHITE,
                    0.58 * a,
                    NORMAL,
                    LEFT,
                );
            }
        }
        let y = y + 124.;
        c.clip(rect(x, y, w + 14., 20.), || {
            if today {
                if info.mark.size > 0 {
                    let mut label = wide(if en { "Today · " } else { "今日 · " });
                    label.extend_from_slice(info.mark.view());
                    tag(c, x, y, &label, &[], info.festival, a);
                } else {
                    for offset in 1..=60 {
                        let next = date.add(offset);
                        if next.year > 9999 {
                            break;
                        }
                        let upcoming = self.info(next);
                        if upcoming.mark.size == 0 {
                            continue;
                        }
                        let suffix = match (offset, en) {
                            (1, true) => "tomorrow".to_string(),
                            (1, false) => "明天".to_string(),
                            (_, true) => format!("in {offset} days"),
                            _ => format!("{offset} 天后"),
                        };
                        tag(c, x, y, upcoming.mark.view(), &wide(&suffix), false, a);
                        break;
                    }
                }
            } else {
                let days = date.ordinal() - self.today.ordinal();
                let relative = match (days, en) {
                    (1, true) => "Tomorrow".to_string(),
                    (-1, true) => "Yesterday".to_string(),
                    (1, false) => "明天".to_string(),
                    (-1, false) => "昨天".to_string(),
                    (n, true) if n > 0 => format!("In {n} days"),
                    (n, true) => format!("{} days ago", -n),
                    (n, false) if n > 0 => format!("{n} 天后"),
                    (n, false) => format!("{} 天前", -n),
                };
                let mut at = x;
                if info.mark.size > 0 {
                    at += tag(c, at, y, info.mark.view(), &[], info.festival, a) + 5.;
                }
                tag(c, at, y, &wide(&relative), &[], false, a);
            }
        });
    }
    fn header(&self, c: &Canvas, date: Date, x: f32, y: f32, a: f32) {
        if a <= 0.01 {
            return;
        }
        let months = if self.english {
            [
                "January",
                "February",
                "March",
                "April",
                "May",
                "June",
                "July",
                "August",
                "September",
                "October",
                "November",
                "December",
            ]
        } else {
            [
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
            ]
        };
        let name = wide(months[date.month.clamp(1, 12) as usize - 1]);
        let width = c.measure(&name, 13., SEMIBOLD);
        c.label(
            &name,
            rect(x, y, width + 2., 20.),
            13.,
            WHITE,
            a,
            SEMIBOLD,
            LEFT,
        );
        c.label(
            &wide(&date.year.to_string()),
            rect(x + width + 4., y, 44., 20.),
            13.,
            WHITE,
            0.34 * a,
            MEDIUM,
            LEFT,
        );
    }
    #[allow(clippy::too_many_arguments)]
    fn grid(
        &self,
        c: &Canvas,
        month: Date,
        selected: Date,
        area: Rect,
        a: f32,
        t: f32,
        mut hits: Option<&mut Hits>,
    ) {
        if a <= 0.01 {
            return;
        }
        let first = (month.weekday() + 6) % 7;
        let days = month.days();
        let rows = (first + days + 6) / 7;
        let width = area.w / 7.;
        let height = area.h / rows as f32;
        for day in 1..=days {
            let index = first + day - 1;
            let col = index % 7;
            let row = index / 7;
            let date = Date { day, ..month };
            let x = area.x + width * (col as f32 + 0.5);
            let y = area.y + height * (row as f32 + 0.5) - 1.;
            let today = date == self.today;
            if today {
                c.ellipse(rect(x - 9.5, y - 9.5, 19., 19.), RED, a);
            } else {
                let hover = if hits.is_some() {
                    self.hot[day as usize]
                } else {
                    0.
                };
                let pop = if date == selected { spring(t) } else { 0. };
                let radius = 9.5 * (0.6 + 0.4 * pop.max(hover));
                let selection = if date == selected {
                    0.2 * (ease(t) * 1.2).min(1.)
                } else {
                    0.
                };
                let fill = selection.max(0.1 * hover);
                if fill > 0. {
                    c.ellipse(
                        rect(x - radius, y - radius, radius * 2., radius * 2.),
                        WHITE,
                        fill * a,
                    );
                }
            }
            let shade = if today {
                1.
            } else if date < self.today {
                0.34
            } else if col >= 5 {
                0.58
            } else {
                0.96
            };
            c.label(
                &wide(&day.to_string()),
                rect(x - width / 2., y - 8., width, 16.),
                10.5,
                WHITE,
                shade * a,
                if today { BOLD } else { MEDIUM },
                CENTER,
            );
            let info = self.info(date);
            if info.mark.size != 0 {
                c.ellipse(
                    rect(x - 1.5, y + 7., 3., 3.),
                    if today || !info.festival { WHITE } else { RED },
                    if today || info.festival { a } else { 0.58 * a },
                );
            }
            if let Some(ref mut hits) = hits {
                hits.push(
                    rect(x - width / 2., area.y + height * row as f32, width, height),
                    900 + day,
                );
            }
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_island_calendar(
    c: Canvas,
    state: &mut Calendar,
    view: &CalendarView,
    card: Rect,
    alpha: f32,
    now: f64,
    animate: bool,
) -> Hits {
    let mut hits = Hits {
        values: [Hit::default(); 35],
        count: 0,
    };
    let pane = 104_f32.min(card.w * 0.35);
    let x = card.x + pane + 14.;
    let width = card.x + card.w - x;
    let day = progress(now, state.day_motion.start, 0.32);
    let fade = ease(day);
    let shift = state.day_motion.direction as f32 * 10.;
    c.clip(rect(card.x, card.y, pane + 14., card.h), || {
        if day < 1. {
            view.pane(
                &c,
                state.day_motion.from,
                card.x - shift * fade,
                card.y,
                pane,
                (1. - fade) * alpha,
            );
        }
        view.pane(
            &c,
            state.selected,
            card.x + shift * (1. - spring(day)),
            card.y,
            pane,
            fade * alpha,
        );
    });
    let month = progress(now, state.month_motion.start, 0.34);
    let shift = state.month_motion.direction as f32 * 22.;
    let fade = ease(month);
    c.clip(rect(x, card.y, width - 46., 20.), || {
        if month < 1. {
            view.header(&c, state.month_motion.from, x, card.y, (1. - fade) * alpha);
        }
        view.header(&c, state.month, x, card.y, fade * alpha);
    });
    let away = state.selected != view.today || state.month != view.today.first();
    if away != state.pill {
        state.pill = away;
        state.pill_at = if animate { now } else { -1. };
    }
    let pill = progress(now, state.pill_at, 0.2);
    let shown = if away { ease(pill) } else { 1. - ease(pill) };
    let right = x + width;
    if shown > 0.01 {
        let label = wide(if view.english { "Today" } else { "今天" });
        let tw = c.measure(&label, 9.5, SEMIBOLD) + 14.;
        let scale = 0.8 + 0.2 * if away { spring(pill) } else { 1. };
        let pw = tw * scale;
        let ph = 18. * scale;
        let area = rect(
            right - 46. - tw + (tw - pw) / 2.,
            card.y + 1. + (18. - ph) / 2.,
            pw,
            ph,
        );
        c.round(area, ph / 2., RED, (0.14 + 0.1 * view.back) * shown * alpha);
        c.label(
            &label,
            area,
            9.5 * scale,
            RED,
            shown * alpha,
            SEMIBOLD,
            CENTER,
        );
        if away {
            hits.push(rect(right - 46. - tw, card.y, tw, 20.), TODAY);
        }
    }
    for (index, hover) in [view.prev, view.next].into_iter().enumerate() {
        let cx = right - 32. + index as f32 * 22.;
        let cy = card.y + 10.;
        if hover > 0. {
            c.ellipse(
                rect(cx - 10., cy - 10., 20., 20.),
                WHITE,
                0.1 * hover * alpha,
            );
        }
        let dir = if index == 1 { 1. } else { -1. };
        c.line(
            cx - 2. * dir,
            cy - 4.,
            cx + 2. * dir,
            cy,
            WHITE,
            (0.58 + 0.42 * hover) * alpha,
            1.6,
        );
        c.line(
            cx + 2. * dir,
            cy,
            cx - 2. * dir,
            cy + 4.,
            WHITE,
            (0.58 + 0.42 * hover) * alpha,
            1.6,
        );
        hits.push(
            rect(cx - 11., cy - 11., 22., 22.),
            if index == 0 { PREV } else { NEXT },
        );
    }
    let names = if view.english {
        "MTWTFSS"
    } else {
        "一二三四五六日"
    };
    let cell = width / 7.;
    for (i, ch) in names.encode_utf16().enumerate() {
        c.label(
            &[ch],
            rect(x + cell * i as f32, card.y + 25., cell, 13.),
            8.5,
            WHITE,
            0.34 * alpha,
            MEDIUM,
            CENTER,
        );
    }
    let area = rect(x, card.y + 40., width, card.h - 40.);
    c.clip(area, || {
        if month < 1. {
            c.offset(view.slide - shift * fade, 0.);
            view.grid(
                &c,
                state.month_motion.from,
                state.selected,
                area,
                (1. - fade) * alpha,
                day,
                None,
            );
        }
        c.offset(view.slide + shift * (1. - spring(month)), 0.);
        view.grid(
            &c,
            state.month,
            state.selected,
            area,
            fade * alpha,
            day,
            Some(&mut hits),
        );
        c.offset(view.slide, 0.);
    });
    hits.push(card, AREA);
    hits
}

#[cfg(test)]
mod tests {
    use super::*;
    fn date(year: i32, month: i32, day: i32) -> Date {
        Date { year, month, day }
    }
    #[test]
    fn handles_iso_week_and_leap_years() {
        assert_eq!(date(2021, 1, 1).week(), 53);
        assert_eq!(date(2019, 12, 30).week(), 1);
        assert_eq!(date(1900, 3, 1).add(-1), date(1900, 2, 28));
        assert_eq!(date(2000, 2, 28).add(1), date(2000, 2, 29));
        assert_eq!(date(2025, 1, 1).weekday(), 3);
    }
    #[test]
    fn changes_month_and_debounces_wheel() {
        let today = date(2024, 12, 31);
        let mut state = Calendar::default();
        state.reset(today);
        let action = |s: &mut Calendar, hit, wheel, now, almanac| {
            lens_island_calendar_action(s, today, hit, wheel, now, true, almanac)
        };
        assert!(action(&mut state, AREA, -120, 2., false));
        assert_eq!(state.month, date(2025, 1, 1));
        assert!(!action(&mut state, AREA, -120, 2.2, false));
        assert!(action(&mut state, 901, 0, 2.6, false));
        assert_eq!(state.selected, date(2025, 1, 1));
        assert!(action(&mut state, TODAY, 0, 3., false));
        assert_eq!(state.month, today.first());
        assert_eq!(state.selected, today);
        assert!(lens_island_calendar_active(&state, 3.33));
        assert!(!lens_island_calendar_active(&state, 3.35));
        assert!(action(&mut state, AREA, -120, 4., true));
        assert_eq!(state.selected, date(2025, 1, 1));
        assert_eq!(state.month, today.first());
    }
    #[test]
    fn january_reserves_space_for_all_controls() {
        assert_eq!(std::mem::size_of::<Calendar>(), 96);
        assert_eq!(std::mem::size_of::<CalendarView>(), 208);
        assert_eq!(std::mem::size_of::<Hits>(), 704);
        unsafe extern "C" fn lookup(_: *mut c_void, _: Date) -> Info {
            let text = Text {
                ptr: std::ptr::null(),
                size: 0,
            };
            Info {
                lunar: text,
                mark: text,
                festival: false,
            }
        }
        let today = date(2024, 1, 31);
        let mut state = Calendar::default();
        state.reset(today);
        state.select(date(2024, 1, 4), -1.);
        let mut probe = probe::Probe::default();
        let v = CalendarView {
            ctx: std::ptr::null_mut(),
            lookup,
            condition: Text {
                ptr: std::ptr::null(),
                size: 0,
            },
            today,
            temperature: 0,
            low: 0,
            high: 0,
            code: 0,
            slide: 0.,
            hot: [0.; 32],
            prev: 0.,
            next: 0.,
            back: 0.,
            english: true,
            weather: false,
            day: false,
            range: false,
        };
        let hits = lens_island_calendar(
            probe.canvas(),
            &mut state,
            &v,
            rect(0., 0., 350., 144.),
            1.,
            2.,
            false,
        );
        assert_eq!(hits.count, 35);
        assert_eq!(hits.values[0].action, TODAY);
        assert_eq!(hits.values[33].action, 931);
        assert_eq!(hits.values[34].action, AREA);
        assert_eq!(probe.depth, 0);
    }
}

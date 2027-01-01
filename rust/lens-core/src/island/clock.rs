use super::paint::*;
use std::f32::consts::{PI, TAU};

/// SYSTEMTIME is passed by value. The host supplies the same local snapshot to
/// all widgets and keeps flip timers asleep until the minute changes.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Time {
    pub year: u16,
    pub month: u16,
    pub weekday: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
    pub millis: u16,
}
#[repr(C)]
pub struct Progress {
    day: f64,
    week: f64,
    weekday: u32,
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_island_clock_progress(t: Time) -> Progress {
    let seconds = u32::from(t.hour.min(23)) * 3600
        + u32::from(t.minute.min(59)) * 60
        + u32::from(t.second.min(59));
    let weekday = (u32::from(t.weekday) % 7 + 6) % 7 + 1;
    let day = seconds as f64 / 86400.;
    Progress {
        day,
        week: (f64::from(weekday - 1) + day) / 7.,
        weekday,
    }
}

impl Time {
    fn digits(self) -> [usize; 6] {
        [
            self.hour / 10,
            self.hour % 10,
            self.minute / 10,
            self.minute % 10,
            self.second / 10,
            self.second % 10,
        ]
        .map(|n| usize::from(n % 10))
    }
    fn stamp(self) -> Vec<u16> {
        wide(&format!(
            "{:02}:{:02}:{:02}",
            self.hour, self.minute, self.second
        ))
    }
    fn hour_minute(self) -> Vec<u16> {
        wide(&format!("{:02}:{:02}", self.hour, self.minute))
    }
    pub(super) fn day_name(self, en: bool) -> &'static str {
        let days = if en {
            ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]
        } else {
            ["周日", "周一", "周二", "周三", "周四", "周五", "周六"]
        };
        days[usize::from(self.weekday % 7)]
    }
    fn date(self, en: bool) -> String {
        if en {
            let months = [
                "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
            ];
            format!(
                "{} {}",
                months[usize::from(self.month.clamp(1, 12)) - 1],
                self.day
            )
        } else {
            format!("{}月{}日", self.month, self.day)
        }
    }
}

fn scale(card: Rect) -> f32 {
    1_f32.min(card.w / 200.).min(card.h / 144.)
}
fn fit_size(c: &Canvas, example: &[u16], size: f32, width: f32, weight: u32) -> f32 {
    size * (width / c.measure(example, size, weight).max(1.)).min(1.)
}
fn flip(c: &Canvas, card: Rect, t: Time, old: Time, phase: f32, alpha: f32) {
    let s = scale(card);
    let left = card.x + (card.w - 196. * s) / 2.;
    let top = card.y + (card.h - 96. * s) / 2.;
    let phase = if phase.is_finite() {
        phase.clamp(0., 1.)
    } else {
        1.
    };
    let middle = top + 48. * s;
    let font = fit_size(c, &wide("88"), 82. * s, 90. * s, BOLD);
    for index in 0..2 {
        let tile = rect(left + index as f32 * 102. * s, top, 94. * s, 96. * s);
        let digits = |v: Time| {
            let hour = match v.hour % 12 {
                0 => 12,
                h => h,
            };
            wide(&format!("{:02}", if index == 0 { hour } else { v.minute }))
        };
        let fresh = digits(t);
        let before = digits(old);
        let flip =
            phase < 1. && (before != fresh || (index == 0 && (old.hour >= 12) != (t.hour >= 12)));
        let face = |previous: bool, factor: f32, brightness: f32| {
            let value = if previous { &before } else { &fresh };
            c.fold(
                value,
                rect(tile.x, tile.y - 4. * s, tile.w, 99. * s),
                font,
                middle,
                factor,
                0xbebebe,
                alpha * brightness,
                CENTER,
            );
            if index == 0 {
                let pm = if previous { old.hour } else { t.hour } >= 12;
                c.fold(
                    &wide(if pm { "PM" } else { "AM" }),
                    rect(tile.x + 7. * s, tile.y + 78. * s, 20. * s, 12. * s),
                    8. * s,
                    middle,
                    factor,
                    0xbebebe,
                    alpha * brightness,
                    LEFT,
                );
            }
        };
        c.round(tile, 8. * s, 0x101010, alpha);
        c.clip(rect(tile.x, tile.y, tile.w, 48. * s), || {
            face(false, 1., 1.)
        });
        c.clip(rect(tile.x, middle, tile.w, 48. * s), || face(flip, 1., 1.));
        if flip {
            let first = phase < 0.5;
            let factor = (phase * PI).cos().abs();
            c.clip(
                rect(tile.x, if first { tile.y } else { middle }, tile.w, 48. * s),
                || {
                    c.round(
                        rect(tile.x, middle - 48. * s * factor, tile.w, 96. * s * factor),
                        (8. * s).min(24. * s * factor),
                        if first { 0x121212 } else { 0x151515 },
                        alpha,
                    );
                    face(first, factor, 0.72 + 0.28 * factor);
                },
            );
        }
        c.line(
            tile.x,
            middle,
            tile.x + tile.w,
            middle,
            0,
            0.96 * alpha,
            1.1 * s,
        );
        c.line(
            tile.x + 2. * s,
            middle + 1.1 * s,
            tile.x + tile.w - 2. * s,
            middle + 1.1 * s,
            WHITE,
            0.035 * alpha,
            0.5 * s,
        );
    }
}

const DIGITS: [[u8; 10]; 10] = [
    [63, 63, 51, 51, 51, 51, 51, 51, 63, 63],
    [12, 28, 60, 12, 12, 12, 12, 12, 63, 63],
    [63, 63, 3, 3, 63, 63, 48, 48, 63, 63],
    [63, 63, 3, 3, 31, 31, 3, 3, 63, 63],
    [51, 51, 51, 51, 63, 63, 3, 3, 3, 3],
    [63, 63, 48, 48, 63, 63, 3, 3, 63, 63],
    [63, 63, 48, 48, 63, 63, 51, 51, 63, 63],
    [63, 63, 3, 3, 6, 6, 12, 12, 12, 12],
    [63, 63, 51, 51, 63, 63, 51, 51, 63, 63],
    [63, 63, 51, 51, 63, 63, 3, 3, 63, 63],
];

#[unsafe(no_mangle)]
pub extern "C" fn lens_island_pixel_number(
    c: Canvas,
    value: u16,
    x: f32,
    y: f32,
    pitch: f32,
    color: u32,
    alpha: f32,
) {
    pixel_number(&c, value, x, y, pitch, color, alpha)
}
fn pixel_number(c: &Canvas, value: u16, x: f32, y: f32, pitch: f32, color: u32, alpha: f32) {
    let cell = 3.35 / 4. * pitch;
    let dot = |row: usize, col: usize| {
        c.round(
            rect(x + col as f32 * pitch, y + row as f32 * pitch, cell, cell),
            0.,
            color,
            alpha,
        )
    };
    match value {
        58 => {
            for row in [2, 3, 6, 7] {
                dot(row, 0);
                dot(row, 1);
            }
        }
        48..=57 => {
            for (row, bits) in DIGITS[usize::from(value - 48)].iter().enumerate() {
                for col in 0..6 {
                    if bits & (1 << (5 - col)) != 0 {
                        dot(row, col);
                    }
                }
            }
        }
        _ => {}
    }
}
fn pixel(c: &Canvas, card: Rect, t: Time, alpha: f32) {
    let s = scale(card);
    let pitch = 4. * s;
    let left = card.x + (card.w - 47. * pitch + 0.65 * s) / 2.;
    let top = card.y + (card.h - 10. * pitch + 0.65 * s) / 2.;
    for col in 0..=47 {
        let x = left + col as f32 * pitch;
        c.line(
            x,
            top - 3. * pitch,
            x,
            top + 13. * pitch,
            WHITE,
            (0.035 - 0.025 * col as f32 / 47.) * alpha,
            0.35 * s,
        );
    }
    for row in -3..=13 {
        let y = top + row as f32 * pitch;
        c.line(
            left,
            y,
            left + 47. * pitch,
            y,
            WHITE,
            0.025 * alpha,
            0.35 * s,
        );
    }
    let mut x = left;
    for (i, n) in t.digits().into_iter().enumerate() {
        pixel_number(c, 48 + n as u16, x, top, pitch, 0xd7d7d7, alpha);
        x += 7. * pitch;
        if i == 1 || i == 3 {
            pixel_number(c, 58, x, top, pitch, 0xd7d7d7, alpha);
            x += 3. * pitch;
        }
    }
}

fn digital(c: &Canvas, card: Rect, t: Time, alpha: f32) {
    let s = scale(card);
    let mut x = card.x + (card.w - 184. * s) / 2.;
    let y = card.y + (card.h - 38. * s) / 2.;
    let segments = [0x3f, 0x06, 0x5b, 0x4f, 0x66, 0x6d, 0x7d, 0x07, 0x7f, 0x6f];
    let horizontal = |x: f32, y: f32| {
        c.poly(
            &[
                x + 3.8 * s,
                y,
                x + 16.2 * s,
                y,
                x + 18. * s,
                y + 1.8 * s,
                x + 16.2 * s,
                y + 3.6 * s,
                x + 3.8 * s,
                y + 3.6 * s,
                x + 2. * s,
                y + 1.8 * s,
            ],
            WHITE,
            alpha,
            0.,
        )
    };
    let vertical = |x: f32, y: f32| {
        c.poly(
            &[
                x + 1.8 * s,
                y,
                x + 3.6 * s,
                y + 1.8 * s,
                x + 3.6 * s,
                y + 13.8 * s,
                x + 1.8 * s,
                y + 15.6 * s,
                x,
                y + 13.8 * s,
                x,
                y + 1.8 * s,
            ],
            WHITE,
            alpha,
            0.,
        )
    };
    for (i, n) in t.digits().into_iter().enumerate() {
        let mask = segments[n];
        if mask & 1 != 0 {
            horizontal(x, y);
        }
        if mask & 2 != 0 {
            vertical(x + 16.4 * s, y + 2. * s);
        }
        if mask & 4 != 0 {
            vertical(x + 16.4 * s, y + 20.4 * s);
        }
        if mask & 8 != 0 {
            horizontal(x, y + 34.4 * s);
        }
        if mask & 16 != 0 {
            vertical(x, y + 20.4 * s);
        }
        if mask & 32 != 0 {
            vertical(x, y + 2. * s);
        }
        if mask & 64 != 0 {
            horizontal(x, y + 17.2 * s);
        }
        x += 28. * s;
        if i == 1 || i == 3 {
            for offset in [11., 23.] {
                c.poly(
                    &[
                        x,
                        y + offset * s,
                        x + 4. * s,
                        y + offset * s,
                        x + 4. * s,
                        y + (offset + 4.) * s,
                        x,
                        y + (offset + 4.) * s,
                    ],
                    WHITE,
                    alpha,
                    0.,
                );
            }
            x += 12. * s;
        }
    }
}

fn progress(c: &Canvas, card: Rect, t: Time, en: bool, alpha: f32) {
    const VIOLET: u32 = 0x6668f5;
    const LIGHT: u32 = 0xe6e8fb;
    let s = scale(card);
    let w = 168. * s;
    let left = card.x + (card.w - w) / 2.;
    let top = card.y + (card.h - 126. * s) / 2.;
    let date = wide(&format!("{} ", t.date(en)));
    let day = wide(t.day_name(en));
    let ds = 13. * s;
    let dw = c.measure(&date, ds, SEMIBOLD);
    let day_width = c.measure(&day, ds, SEMIBOLD);
    let dx = left + (w - dw - day_width) / 2.;
    c.label(
        &date,
        rect(dx, top, dw + 1., 20. * s),
        ds,
        LIGHT,
        0.84 * alpha,
        SEMIBOLD,
        LEFT,
    );
    c.label(
        &day,
        rect(dx + dw, top, day_width + 1., 20. * s),
        ds,
        VIOLET,
        alpha,
        SEMIBOLD,
        LEFT,
    );
    let hours = wide(&format!("{:02}", t.hour));
    let minutes = wide(&format!(":{:02}", t.minute));
    let size = fit_size(c, &wide("88:88"), 52. * s, w, BOLD);
    let hw = c.measure(&hours, size, BOLD);
    let mw = c.measure(&minutes, size, BOLD);
    let x = left + (w - hw - mw) / 2.;
    c.label(
        &hours,
        rect(x, top + 18. * s, hw + 1., 66. * s),
        size,
        VIOLET,
        alpha,
        BOLD,
        LEFT,
    );
    c.label(
        &minutes,
        rect(x + hw, top + 18. * s, mw + 1., 66. * s),
        size,
        LIGHT,
        alpha,
        BOLD,
        LEFT,
    );
    let p = lens_island_clock_progress(t);
    let labels = if en {
        ["Today", "This week"]
    } else {
        ["今日", "本周"]
    };
    let details = [
        t.stamp(),
        wide(&format!(
            "{}{}/7",
            if en { "Day " } else { "周" },
            p.weekday
        )),
    ];
    let col = 76. * s;
    for (i, value) in [p.day, p.week].into_iter().enumerate() {
        let x = left + i as f32 * 92. * s;
        let size = if en { 10. } else { 11. } * s;
        let label = wide(labels[i]);
        let lw = c.measure(&label, size, SEMIBOLD);
        let color = if i == 0 { VIOLET } else { LIGHT };
        c.label(
            &label,
            rect(x, top + 85. * s, lw + 1., 17. * s),
            size,
            color,
            if i == 0 { alpha } else { 0.8 * alpha },
            SEMIBOLD,
            LEFT,
        );
        let percent = wide(&format!("{}%", (value * 100.).round() as u32));
        c.label(
            &percent,
            rect(x + lw + 4. * s, top + 85. * s, col - lw - 4. * s, 17. * s),
            size,
            LIGHT,
            0.9 * alpha,
            SEMIBOLD,
            LEFT,
        );
        c.round(
            rect(x, top + 104. * s, col, 3. * s),
            1.5 * s,
            LIGHT,
            0.18 * alpha,
        );
        if value > 0. {
            c.round(
                rect(x, top + 104. * s, col * value as f32, 3. * s),
                1.5 * s,
                color,
                if i == 0 { alpha } else { 0.68 * alpha },
            );
        }
        c.label(
            &details[i],
            rect(x, top + 110. * s, col, 15. * s),
            10. * s,
            LIGHT,
            0.57 * alpha,
            MEDIUM,
            LEFT,
        );
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_island_clock(
    c: Canvas,
    card: Rect,
    now: Time,
    english: bool,
    style: u32,
    alpha: f32,
    old: Time,
    phase: f32,
) {
    clock(&c, card, now, english, style, alpha, old, phase)
}
fn clock(c: &Canvas, card: Rect, t: Time, en: bool, style: u32, alpha: f32, old: Time, phase: f32) {
    if alpha <= 0.01 || card.w <= 0. || card.h <= 0. {
        return;
    }
    c.clip(card, || match style {
        0 => {
            let date = if en {
                format!("{}, {}", t.day_name(en), t.date(en))
            } else {
                format!("{} {}", t.date(en), t.day_name(en))
            };
            let date = wide(&date);
            let s = 1_f32.min(card.w / 200.);
            let width = (card.w - 16. * s).max(1.);
            let y = card.y + (card.h - 94. * s) / 2.;
            let ds = fit_size(c, &date, 14. * s, width, SEMIBOLD);
            let ts = fit_size(c, &wide("88:88"), 54. * s, width, BOLD);
            c.label(
                &date,
                rect(card.x, y, card.w, 20. * s),
                ds,
                WHITE,
                0.72 * alpha,
                SEMIBOLD,
                CENTER,
            );
            c.label(
                &t.hour_minute(),
                rect(card.x, y + 20. * s, card.w, 74. * s),
                ts,
                WHITE,
                alpha,
                BOLD,
                CENTER,
            );
        }
        2 => digital(c, card, t, alpha),
        3 => {
            let s = scale(card);
            let y = card.y + (card.h - 108. * s) / 2.;
            let date = wide(&format!("{:04}.{:02}.{:02}", t.year, t.month, t.day));
            let ts = fit_size(c, &wide("88:88"), 64. * s, 184. * s, BOLD);
            c.label(
                &t.hour_minute(),
                rect(card.x, y, card.w, 82. * s),
                ts,
                WHITE,
                alpha,
                BOLD,
                CENTER,
            );
            c.label(
                &date,
                rect(card.x, y + 82. * s, card.w, 26. * s),
                18. * s,
                WHITE,
                alpha,
                BOLD,
                CENTER,
            );
        }
        4 => flip(c, card, t, old, phase, alpha),
        5 => pixel(c, card, t, alpha),
        _ => progress(c, card, t, en, alpha),
    });
}

pub(super) fn status(c: &Canvas, t: Time, font: u8, right: f32, cy: f32, h: f32, alpha: f32) {
    let x = right
        - match font {
            0 => 79.,
            3 => 80.,
            _ => 83.,
        };
    c.arc(x, cy, 6.3, 7.85, 0., 360., 0xd4d0ff, alpha);
    let hand = |angle: f32, length: f32| {
        c.line(
            x,
            cy,
            x + length * angle.sin(),
            cy - length * angle.cos(),
            0xf5f4ff,
            alpha,
            1.5,
        )
    };
    hand(
        (f32::from(t.hour % 12) + f32::from(t.minute) / 60.) * TAU / 12.,
        3.3,
    );
    hand(f32::from(t.minute) * TAU / 60., 5.);
    c.ellipse(rect(x - 1., cy - 1., 2., 2.), 0xf5f4ff, alpha);
    if matches!(font, 4 | 5) {
        clock(
            c,
            rect(right - 72., cy - 26., 72., 52.),
            t,
            false,
            if font == 4 { 2 } else { 5 },
            alpha,
            t,
            1.,
        );
    } else {
        let (size, face, weight) = match font {
            1 => (15.5, 2, BOLD),
            2 => (14.5, 3, BOLD),
            3 => (17., 1, BOLD),
            _ => (15., 0, SEMIBOLD),
        };
        c.font(
            &t.stamp(),
            rect(right - 72., 0., 72., h),
            size,
            WHITE,
            alpha,
            weight,
            CENTER,
            face,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::super::paint::probe::Probe;
    use super::*;
    #[test]
    fn six_styles_balance_clips_and_flip_does_not_change_the_other_tile() {
        let time = Time {
            year: 2026,
            month: 12,
            day: 31,
            weekday: 4,
            hour: 23,
            minute: 59,
            second: 58,
            ..Time::default()
        };
        let old = Time { minute: 58, ..time };
        for style in 0..6 {
            let mut probe = Probe::default();
            lens_island_clock(
                probe.canvas(),
                rect(0., 0., 200., 144.),
                time,
                false,
                style,
                1.,
                old,
                0.25,
            );
            assert_eq!(probe.depth, 0);
            assert!(probe.ops.len() > 3);
            if style == 4 {
                assert_eq!(probe.labels.iter().filter(|s| *s == "11").count(), 2);
                assert_eq!(probe.labels.iter().filter(|s| *s == "58").count(), 2);
            }
            if style == 1 {
                assert!(probe.labels.iter().any(|s| s == "周4/7"));
            }
        }
    }
    #[test]
    fn monday_starts_a_new_week() {
        let p = lens_island_clock_progress(Time {
            weekday: 1,
            ..Time::default()
        });
        assert_eq!((p.weekday, p.week, p.day), (1, 0., 0.));
        let p = lens_island_clock_progress(Time {
            weekday: 0,
            hour: 23,
            minute: 59,
            second: 59,
            ..Time::default()
        });
        assert!(p.week < 1. && p.week > 0.99999 && p.weekday == 7);
    }
}

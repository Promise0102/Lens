use super::{paint::*, wire::*};
use crate::productivity::Date;
const HEAVY: i32 = 700;
use crate::productivity::{countdown::Metrics as Reading, timer::Snapshot};
mod session;
#[repr(C)]
#[derive(Clone, Copy)]
struct Button {
    control: i32,
    area: Area,
}
fn buttons(f: &Frame, style: i32) -> [Button; 2] {
    let [toggle, reset] = if style == 1 {
        [f.at(92., 116., 64., 24.), f.at(164., 116., 64., 24.)]
    } else {
        [f.at(12., 112., 28., 28.), f.at(112., 112., 28., 28.)]
    };
    [
        Button {
            control: 1,
            area: toggle,
        },
        Button {
            control: 3,
            area: reset,
        },
    ]
}
#[unsafe(no_mangle)]
extern "C" fn lens_pomodoro_progress(remaining: i64, length: i64) -> f64 {
    if length <= 0 {
        0.
    } else {
        (1. - remaining as f64 / length as f64).clamp(0., 1.)
    }
}
fn duration(ms: i64) -> String {
    let seconds = ms.max(0).saturating_add(999) / 1000;
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}
fn phase(id: i32) -> &'static str {
    match id {
        0 => "专注",
        1 => "短休息",
        _ => "长休息",
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_pomodoro_buttons(w: f32, h: f32, style: i32, out: &mut [Button; 2]) {
    *out = buttons(&Frame::new(w, h, style == 2, 4.), style)
}
#[unsafe(no_mangle)]
extern "C" fn lens_pomodoro_hit(w: f32, h: f32, style: i32, x: f32, y: f32) -> i32 {
    buttons(&Frame::new(w, h, style == 2, 4.), style)
        .iter()
        .find(|b| contains(b.area, x, y))
        .map_or(0, |b| b.control)
}
#[unsafe(no_mangle)]
extern "C" fn lens_pomodoro_time(ms: i64, out: Writer) {
    out.send(&duration(ms))
}
#[unsafe(no_mangle)]
extern "C" fn lens_pomodoro_phase(id: i32, out: Writer) {
    out.send(phase(id))
}
#[unsafe(no_mangle)]
extern "C" fn lens_pomodoro_draw(
    c: &Panel,
    w: f32,
    h: f32,
    s: &Snapshot,
    look: &Look,
    hover: i32,
    pressed: i32,
) {
    let style = look.style.clamp(1, 2);
    let f = Frame::new(w, h, style == 2, 4.);
    let k = f.k;
    let (color, a) = (look.color, look.alpha as f32 / 255.);
    let fresh = !s.running && s.remaining >= s.length;
    let focus = s.phase == 0;
    let time = duration(s.remaining);
    let phase = phase(s.phase);
    let text = |s: &str, rect, size: f32, alpha: f32, weight| {
        c.label(s, rect, size * k, color, a * alpha, weight, CENTER)
    };
    if style == 1 {
        text(
            &format!("{phase} · 第 {} / {} 轮", s.round, s.rounds),
            f.at(20., 8., 280., 16.),
            10.5,
            0.6,
            BOLD,
        );
        c.label(
            &time,
            f.at(10., 14., 300., 104.),
            c.fitted(&time, 84. * k, 292. * k, HEAVY),
            color,
            a,
            HEAVY,
            CENTER,
        );
    } else {
        let title = if s.running {
            format!("{phase}中")
        } else if !fresh {
            "已暂停".into()
        } else if focus {
            "开始专注".into()
        } else {
            "开始休息".into()
        };
        text(&title, f.at(8., 18., 136., 18.), 12., 0.92, NORMAL);
        c.label(
            &time,
            f.at(8., 38., 136., 60.),
            c.fitted(&time, 40. * k, 126. * k, HEAVY),
            color,
            a,
            HEAVY,
            CENTER,
        );
        for i in 0..s.rounds.clamp(0, 8) {
            let x = f.x(76. + (i as f32 - (s.rounds - 1) as f32 / 2.) * 11.5);
            let y = f.y(126.);
            let r = 3.5 * k;
            if i < s.round - 1 || !focus && i < s.round {
                c.ellipse([x - r, y - r, 2. * r, 2. * r], color, 0.9 * a)
            } else {
                c.sector(
                    [x, y, r - 1.1 * k, r],
                    0.,
                    360.,
                    color,
                    if i == s.round - 1 { 0.95 * a } else { 0.6 * a },
                )
            }
        }
    }
    for Button { control, area } in buttons(&f, style) {
        let primary = control == 1;
        let state = if pressed == control {
            2
        } else if hover == control {
            1
        } else {
            0
        };
        let [x, y, width, height] = area;
        if style == 1 {
            c.round(
                area,
                height / 2.,
                color,
                ((if primary { 0.22 } else { 0.1 }) + state as f32 * 0.08) * a,
            );
            let title = if !primary {
                "重置"
            } else if s.running {
                "暂停"
            } else if fresh {
                "开始"
            } else {
                "继续"
            };
            text(
                title,
                [x, y + 3. * k, width, height - 6. * k],
                11.,
                if primary { 1. } else { 0.8 },
                BOLD,
            );
            continue;
        }
        if state > 0 {
            c.ellipse(area, color, if state == 2 { 0.24 * a } else { 0.13 * a })
        }
        let x = x + width / 2.;
        let y = y + height / 2.;
        let u = width.min(height) / 24.;
        let a = if primary { 0.95 * a } else { 0.75 * a };
        if !primary {
            c.sector([x, y, 3.9 * u, 5.5 * u], 45., 285., color, a);
            let d = 4.7 * std::f32::consts::FRAC_1_SQRT_2 * u;
            let (x, y) = (x + d, y - d);
            c.polygon(
                &[
                    x - 3.6 * u,
                    y - 2.8 * u,
                    x + 2.4 * u,
                    y - u,
                    x - 1.4 * u,
                    y + 3.2 * u,
                ],
                color,
                a,
                0.8 * u,
            );
        } else if s.running {
            for d in [-4.4, 1.2] {
                c.round([x + d * u, y - 5. * u, 3.2 * u, 10. * u], u, color, a)
            }
        } else {
            c.polygon(
                &[
                    x - 3.2 * u,
                    y - 5.2 * u,
                    x + 5.2 * u,
                    y,
                    x - 3.2 * u,
                    y + 5.2 * u,
                ],
                color,
                a,
                1.4 * u,
            )
        }
    }
}
impl Reading {
    fn lead(&self) -> &'static str {
        if !self.set {
            "未设置"
        } else if self.days > 0 {
            "还有"
        } else if self.days < 0 {
            "已过去"
        } else if self.count_up {
            "第一天"
        } else {
            "就是今天"
        }
    }
}
fn date(d: Date) -> String {
    let mut s = format!("{}年{}月{}日", d.year, d.month, d.day);
    if let Some(day) = ["日", "一", "二", "三", "四", "五", "六"].get(d.weekday() as usize) {
        s.push_str(" 星期");
        s.push_str(day)
    }
    s
}
#[unsafe(no_mangle)]
extern "C" fn lens_countdown_date(day: Date, out: Writer) {
    out.send(&date(day))
}
#[unsafe(no_mangle)]
extern "C" fn lens_countdown_lead(r: &Reading, out: Writer) {
    out.send(r.lead())
}
#[repr(C)]
#[derive(Clone, Copy)]
struct CountdownLook {
    look: Look,
    accent: u32,
    accent_alpha: i32,
}
#[unsafe(no_mangle)]
extern "C" fn lens_countdown_draw(
    c: &Canvas,
    w: f32,
    h: f32,
    r: &Reading,
    title: Str,
    look: &CountdownLook,
) {
    let style = look.look.style.clamp(1, 3);
    let f = Frame::new(w, h, style != 1, 4.);
    let k = f.k;
    let (color, a) = (look.look.color, look.look.alpha as f32 / 255.);
    let (accent, aa) = (look.accent, look.accent_alpha as f32 / 255.);
    let title = title.get().unwrap_or("");
    let lead = r.lead();
    let days = if r.set {
        r.days.unsigned_abs().to_string()
    } else {
        "--".into()
    };
    let d = r.target;
    let date = if r.set {
        date(d)
    } else {
        "在设置中选择日期".to_string()
    };
    let fit = |s: &str, pt: f32, width: f32, weight| c.fitted(s, pt * k, width * k, weight);
    if style == 3 {
        c.round(f.at(16., 20., 6., 6.), 3. * k, accent, aa);
        c.label(
            title,
            f.at(28., 13., 110., 20.),
            fit(title, 12.5, 108., HEAVY),
            color,
            a,
            HEAVY,
            LEFT,
        );
        let size = fit(&days, 46., 104., BOLD);
        c.label(
            &days,
            f.at(14., 40., 124., 60.),
            size,
            accent,
            aa,
            BOLD,
            LEFT,
        );
        c.label(
            "天",
            [
                f.x(19.) + c.width(&days, size, BOLD),
                f.y(72.),
                20. * k,
                18. * k,
            ],
            11. * k,
            accent,
            aa,
            BOLD,
            LEFT,
        );
        c.label(
            lead,
            f.at(16., 102., 120., 14.),
            10. * k,
            accent,
            aa * 0.92,
            BOLD,
            LEFT,
        );
        let short = if r.set {
            format!("{}/{}/{}", d.year, d.month, d.day)
        } else {
            date
        };
        c.label(
            &short,
            f.at(16., 120., 124., 14.),
            fit(&short, 10., 122., NORMAL),
            color,
            a * 0.6,
            NORMAL,
            LEFT,
        );
        return;
    }
    let [y, size, maximum] = if style == 1 {
        [15., 15.5, 280.]
    } else {
        [17., 12.5, 132.]
    };
    let size = size * k;
    let gap = size * 0.36;
    let lead_width = c.width(lead, size, NORMAL);
    let title_size = c
        .fitted(title, size, maximum * k - gap - lead_width, HEAVY)
        .max(size * 0.6);
    let width = c.width(title, title_size, HEAVY);
    let x = (w - width - gap - lead_width) / 2.;
    c.label(
        title,
        [x, f.y(y), width + 2., size * 1.5],
        title_size,
        color,
        a,
        HEAVY,
        LEFT,
    );
    c.label(
        lead,
        [x + width + gap, f.y(y), lead_width + 2., size * 1.5],
        size,
        color,
        a * 0.92,
        NORMAL,
        LEFT,
    );
    let (number, stamp, pt) = if style == 1 {
        (
            f.at(20., 36., 280., 78.),
            f.at(20., 116., 280., 20.),
            [62., 270., 13., 280.],
        )
    } else {
        (
            f.at(8., 38., 136., 72.),
            f.at(8., 116., 136., 18.),
            [54., 130., 10.5, 136.],
        )
    };
    c.label(
        &days,
        number,
        fit(&days, pt[0], pt[1], HEAVY),
        color,
        a,
        HEAVY,
        CENTER,
    );
    c.label(
        &date,
        stamp,
        fit(&date, pt[2], pt[3], NORMAL),
        color,
        a * 0.9,
        NORMAL,
        CENTER,
    );
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timer_buttons_and_date() {
        assert_eq!(duration(60001), "01:01");
        assert_eq!(duration(-4), "00:00");
        assert_eq!(lens_pomodoro_hit(320., 152., 1, 92., 116.), 1);
        assert_eq!(lens_pomodoro_hit(320., 152., 1, 156., 116.), 0);
        assert_eq!(lens_pomodoro_hit(152., 152., 2, 126., 126.), 3);
        assert_eq!(date(Date::new(2024, 2, 29)), "2024年2月29日 星期四");
    }
}

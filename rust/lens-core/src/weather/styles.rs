//! Layout coordinates are DIPs in a 320 × 152 frame. Wide and tall windows
//! center the content block without stretching individual icons.
use super::*;
#[derive(Clone, Copy)]
struct Frame {
    s: f32,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    floor: f32,
}
fn frame(w: f32, h: f32, status: bool) -> Frame {
    let s = (w / 320.).min(h / 152.).clamp(1., 2.4);
    let block = h.min(152. * s * 1.3);
    let span = w.min(320. * s * 1.6);
    let floor = (h + block) / 2.;
    Frame {
        s,
        left: (w - span) / 2. + 16. * s,
        right: (w + span) / 2. - 16. * s,
        top: (h - block) / 2. + 14. * s,
        bottom: floor - 14. * s - if status { 9. * s } else { 0. },
        floor,
    }
}
pub(super) fn rects(w: f32, h: f32, style: i32) -> [Area; 9] {
    let mut out = [[0.; 4]; 9];
    let Frame {
        s,
        left,
        right,
        top,
        bottom,
        floor,
    } = frame(w, h, false);
    let (width, head) = (right - left, top.max(24.));
    out[8] = [left, floor - 13. * s, width, 11. * s];
    if style == 3 {
        out[0] = [left, head, 118. * s, bottom - head];
        return out;
    }
    let y = if style == 4 {
        top + 50. * s
    } else {
        bottom - 56. * s
    };
    out[0] = [left, head, width, (y - head - 4. * s).max(0.)];
    let column = width / 6.;
    for (i, area) in out[2..8].iter_mut().enumerate() {
        *area = [left + column * i as f32, y, column, bottom - y]
    }
    out
}
fn degrees(value: f64) -> String {
    format!("{}°", temp(value))
}
fn hour_text(i: usize, h: &ForecastHour) -> String {
    if i == 0 {
        return "现在".into();
    }
    let mut t = hour_label(&h.time);
    if t != "--" && !t.contains(':') {
        t.push('时')
    }
    t
}
struct Facts<'a> {
    data: Option<&'a Snapshot>,
    city: String,
    current: String,
    condition: String,
    high: String,
    low: String,
    located: bool,
    image: u32,
}
impl<'a> Facts<'a> {
    fn new(flags: &Status, data: Option<&'a Snapshot>, city: &str) -> Self {
        let day = data.and_then(|v| v.forecast.first());
        Self {
            data,
            city: data
                .map(|s| simplify(&s.city_name))
                .or_else(|| named(city).map(|p| simplify(&p.name)))
                .unwrap_or_else(|| HERE.into()),
            current: data
                .map(|s| degrees(s.temperature))
                .unwrap_or_else(|| "--°".into()),
            condition: data.map(|s| simplify(&s.condition)).unwrap_or_else(|| {
                if flags.error == Error::Ok {
                    "正在获取".into()
                } else {
                    "暂不可用".into()
                }
            }),
            high: day.map(|d| degrees(d.high)).unwrap_or_else(|| "--°".into()),
            low: day.map(|d| degrees(d.low)).unwrap_or_else(|| "--°".into()),
            located: data.map_or(city == "auto", |v| v.city_id == "auto"),
            image: data.map_or(0, |s| icon(s.weather_code, s.is_day)),
        }
    }
    fn place(&self, c: &Canvas, [mut x, y, size, limit]: Area, right: bool, small: bool) {
        let (weight, alpha) = if small { (NORMAL, 0.8) } else { (BOLD, 1.) };
        let arrow = if self.located { size * 0.95 } else { 0. };
        let name = c.fit(&self.city, size, weight, limit - arrow, 0.);
        let width = c.width(&name, size, weight) + 1.;
        if right {
            x -= width + arrow
        }
        c.text(&name, [x, y, width, size * 1.4], size, alpha, weight, LEFT);
        if self.located {
            let (a, x, y) = (size * 0.62, x + width + size * 0.22, y + size * 0.42);
            c.polygon(
                &[
                    x + a,
                    y,
                    x,
                    y + a * 0.42,
                    x + a * 0.5,
                    y + a * 0.5,
                    x + a * 0.58,
                    y + a,
                ],
                WHITE,
                alpha,
                0.,
            );
        }
    }
    fn hours(&self, c: &Canvas, m: Frame) {
        let s = m.s;
        let (column, top) = ((m.right - m.left) / 6., m.bottom - 56. * s);
        for i in 0..6 {
            let h = self.data.and_then(|d| d.hourly.get(i));
            let x = m.left + column * i as f32;
            let time = h.map_or_else(|| "--".into(), |h| hour_text(i, h));
            c.text(
                &time,
                [x, top, column, 14. * s],
                10.5 * s,
                0.76,
                NORMAL,
                CENTER,
            );
            if let Some(h) = h {
                let day = h.is_day.unwrap_or_else(|| {
                    h.time
                        .get(11..13)
                        .is_some_and(|t| ("06".."18").contains(&t))
                });
                draw_icon(
                    c,
                    icon(h.weather_code, day),
                    [
                        x + (column - 22. * s) / 2.,
                        top + 15.5 * s,
                        22. * s,
                        22. * s,
                    ],
                );
            }
            let t = h.map_or_else(|| "--".into(), |h| degrees(h.temperature));
            c.text(
                &t,
                [x, top + 39.5 * s, column, 16.5 * s],
                12.5 * s,
                1.,
                MEDIUM,
                CENTER,
            );
        }
    }
    fn first(&self, c: &Canvas, m: Frame) {
        let Frame {
            s,
            left,
            right,
            top,
            ..
        } = m;
        draw_icon(
            c,
            self.image,
            [left - 3. * s, top - 3. * s, 44. * s, 44. * s],
        );
        let x = left + 46. * s;
        let width = c.width(&self.current, 38. * s, BOLD) + 1.;
        c.text(
            &self.current,
            [x, top - 8. * s, width, 52. * s],
            38. * s,
            1.,
            BOLD,
            LEFT,
        );
        let x = x + width + 7. * s;
        let high = format!("最高 {}", self.high);
        let low = format!("最低 {}", self.low);
        let range = c
            .width(&high, 11. * s, NORMAL)
            .max(c.width(&low, 11. * s, NORMAL))
            + 1.;
        c.text(
            &high,
            [x, top + 3. * s, range, 15. * s],
            11. * s,
            0.8,
            NORMAL,
            LEFT,
        );
        c.text(
            &low,
            [x, top + 19. * s, range, 15. * s],
            11. * s,
            0.8,
            NORMAL,
            LEFT,
        );
        let limit = (right - (x + range + 10. * s)).max(0.);
        self.place(c, [right, top + s, 13. * s, limit], true, false);
        c.text(
            &c.fit(&self.condition, 11. * s, NORMAL, limit, 0.),
            [right - limit, top + 19. * s, limit, 15. * s],
            11. * s,
            0.8,
            NORMAL,
            RIGHT,
        );
        self.hours(c, m)
    }
    fn second(&self, c: &Canvas, m: Frame) {
        let Frame {
            s,
            left,
            right,
            top,
            ..
        } = m;
        let width = right - left;
        self.place(c, [left, top - 2. * s, 13. * s, width * 0.55], false, false);
        c.text(
            &self.current,
            [left - 2. * s, top + 5. * s, width * 0.6, 58. * s],
            43. * s,
            1.,
            LIGHT,
            LEFT,
        );
        draw_icon(
            c,
            self.image,
            [right - 26. * s, top - 4. * s, 26. * s, 26. * s],
        );
        c.text(
            &c.fit(&self.condition, 12. * s, MEDIUM, width * 0.42, 0.),
            [right - width * 0.42, top + 25. * s, width * 0.42, 16. * s],
            12. * s,
            1.,
            MEDIUM,
            RIGHT,
        );
        c.text(
            &format!("最高 {}  最低 {}", self.high, self.low),
            [right - width * 0.5, top + 41. * s, width * 0.5, 15. * s],
            11. * s,
            0.8,
            NORMAL,
            RIGHT,
        );
        self.hours(c, m)
    }
    fn daily(&self, c: &Canvas, m: Frame) {
        let Frame {
            s,
            left,
            right,
            top,
            bottom,
            ..
        } = m;
        let split = left + 122. * s;
        self.place(c, [left, top - 2. * s, 13. * s, 112. * s], false, false);
        c.text(
            &self.current,
            [left - 2. * s, top + 6. * s, 122. * s, 52. * s],
            38. * s,
            1.,
            LIGHT,
            LEFT,
        );
        draw_icon(c, self.image, [left - s, top + 57. * s, 22. * s, 22. * s]);
        c.text(
            &c.fit(&self.condition, 12. * s, MEDIUM, 86. * s, 0.),
            [left + 26. * s, top + 60. * s, 86. * s, 16. * s],
            12. * s,
            1.,
            MEDIUM,
            LEFT,
        );
        if let Some(d) = self.data {
            let feels = d
                .apparent_temperature
                .map(|t| format!("体感 {}  ", degrees(t)))
                .unwrap_or_default();
            c.text(
                &format!("{feels}湿度 {}%", temp(d.humidity)),
                [left, bottom - 15. * s, 116. * s, 14. * s],
                10.5 * s,
                0.76,
                NORMAL,
                LEFT,
            );
        }
        c.round(
            [split - s, top + 2. * s, s, bottom - top - 4. * s],
            0.5 * s,
            WHITE,
            0.16,
        );
        let (x, row) = (split + 11. * s, (bottom - top) / 3.);
        let days = self.data.map(|d| d.forecast.as_slice()).unwrap_or_default();
        let (mut low, mut high) = (1000f64, -1000f64);
        for d in days {
            low = low.min(d.low);
            high = high.max(d.high)
        }
        let current = self.data.map_or(0., |v| v.temperature);
        if (low - 30. ..=high + 30.).contains(&current) {
            low = low.min(current);
            high = high.max(current)
        }
        let span = (high - low).max(1.);
        for (i, name) in ["今天", "明天", "后天"].into_iter().enumerate() {
            let day = days.get(i);
            let y = top + row * i as f32 + row / 2.;
            let (alpha, weight) = if i == 0 { (1., MEDIUM) } else { (0.82, NORMAL) };
            c.text(
                name,
                [x, y - 8. * s, 30. * s, 16. * s],
                12. * s,
                alpha,
                weight,
                LEFT,
            );
            if let Some(d) = day {
                draw_icon(
                    c,
                    icon(d.weather_code, true),
                    [x + 31. * s, y - 11. * s, 22. * s, 22. * s],
                )
            }
            c.text(
                &day.map_or_else(|| "--".into(), |d| degrees(d.low)),
                [x + 54. * s, y - 8. * s, 27. * s, 16. * s],
                12. * s,
                0.72,
                NORMAL,
                RIGHT,
            );
            let start = x + 87. * s;
            let bar = right - 31. * s - start;
            c.round([start, y - 2.5 * s, bar, 5. * s], 2.5 * s, WHITE, 0.2);
            if let Some(d) = day.filter(|_| bar > 0.) {
                let from = ((d.low - low) / span) as f32;
                let to = ((d.high - low) / span) as f32;
                c.round(
                    [
                        start + bar * from,
                        y - 2.5 * s,
                        (5. * s).max(bar * (to - from)),
                        5. * s,
                    ],
                    2.5 * s,
                    SUN,
                    1.,
                );
                if i == 0 {
                    let at = start + bar * ((current - low) / span).clamp(0., 1.) as f32;
                    c.ellipse([at - 4. * s, y - 4. * s, 8. * s, 8. * s], 0x20304a, 0.55);
                    c.ellipse([at - 2.6 * s, y - 2.6 * s, 5.2 * s, 5.2 * s], WHITE, 1.);
                }
            }
            c.text(
                &day.map_or_else(|| "--".into(), |d| degrees(d.high)),
                [right - 28. * s, y - 8.5 * s, 28. * s, 17. * s],
                12.5 * s,
                1.,
                MEDIUM,
                RIGHT,
            );
        }
    }
    fn curve(&self, c: &Canvas, m: Frame) {
        let Frame {
            s,
            left,
            right,
            top,
            bottom,
            ..
        } = m;
        let width = right - left;
        let w = c.width(&self.current, 40. * s, LIGHT) + 1.;
        c.text(
            &self.current,
            [left - 2. * s, top - 13. * s, w, 54. * s],
            40. * s,
            1.,
            LIGHT,
            LEFT,
        );
        let x = left + w + 6. * s;
        let limit = (right - 96. * s - x).max(0.);
        c.text(
            &c.fit(&self.condition, 13. * s, BOLD, limit, 0.),
            [x, top, limit, 17. * s],
            13. * s,
            1.,
            BOLD,
            LEFT,
        );
        self.place(c, [x, top + 18. * s, 11. * s, limit], false, true);
        draw_icon(
            c,
            self.image,
            [right - 28. * s, top - 4. * s, 28. * s, 28. * s],
        );
        c.text(
            &format!("{} / {}", self.high, self.low),
            [right - 90. * s, top + 27. * s, 90. * s, 14. * s],
            10.5 * s,
            0.8,
            NORMAL,
            RIGHT,
        );
        let hours = self.data.map(|d| d.hourly.as_slice()).unwrap_or_default();
        let (col, labels, plot_top, plot_bottom) = (
            width / 6.,
            bottom - 13. * s,
            top + 62. * s,
            bottom - 20. * s,
        );
        if hours.len() < 2
            || hours
                .iter()
                .any(|h| !(-100.0..=70.0).contains(&h.temperature))
        {
            c.text(
                if self.data.is_some() {
                    "暂无逐小时预报"
                } else {
                    &self.condition
                },
                [left, (plot_top + plot_bottom) / 2. - 8. * s, width, 16. * s],
                11. * s,
                0.7,
                NORMAL,
                CENTER,
            );
            return;
        }
        let (mut low, mut high) = (1000f64, -1000f64);
        for h in hours {
            low = low.min(h.temperature);
            high = high.max(h.temperature)
        }
        let (span, middle) = ((high - low).max(2.), (high + low) / 2.);
        let px = |i: f32| left + col * (i + 0.5);
        let py = |v: f64| {
            (plot_top + plot_bottom) / 2. - ((v - middle) / span) as f32 * (plot_bottom - plot_top)
        };
        let value = |i: usize| hours[i.min(hours.len() - 1)].temperature;
        // Catmull-Rom interpolation, ten samples per interval.
        let mut points = Vec::with_capacity(106);
        for i in 0..hours.len() - 1 {
            let (a, b, v, d) = (
                value(i.saturating_sub(1)),
                value(i),
                value(i + 1),
                value(i + 2),
            );
            for step in 0..10 {
                let t = step as f64 / 10.;
                let q = 0.5
                    * (2. * b
                        + (-a + v) * t
                        + (2. * a - 5. * b + 4. * v - d) * t * t
                        + (-a + 3. * b - 3. * v + d) * t * t * t);
                points.extend([
                    px((i as f64 + t) as f32),
                    py(q.clamp(low - span * 0.15, high + span * 0.15)),
                ]);
            }
        }
        let last = hours.len() - 1;
        points.extend([
            px(last as f32),
            py(value(last)),
            px(last as f32),
            labels - s,
            px(0.),
            labels - s,
        ]);
        c.polygon(&points, WHITE, 0.1, 0.);
        for pair in points[..points.len() - 4].windows(4).step_by(2) {
            c.line([pair[0], pair[1], pair[2], pair[3]], WHITE, 0.92, 1.8 * s)
        }
        for (i, h) in hours.iter().enumerate() {
            let (x, y) = (px(i as f32), py(h.temperature));
            let dot = if i == 0 { 3.6 * s } else { 2.6 * s };
            if i == 0 {
                c.ellipse(
                    [
                        x - dot - 2. * s,
                        y - dot - 2. * s,
                        2. * dot + 4. * s,
                        2. * dot + 4. * s,
                    ],
                    WHITE,
                    0.28,
                )
            }
            c.ellipse([x - dot, y - dot, 2. * dot, 2. * dot], WHITE, 1.);
            c.text(
                &degrees(h.temperature),
                [x - col / 2., y - 19. * s, col, 14. * s],
                10.5 * s,
                1.,
                MEDIUM,
                CENTER,
            );
            c.text(
                &hour_text(i, h),
                [x - col / 2., labels, col, 13. * s],
                10. * s,
                0.76,
                NORMAL,
                CENTER,
            );
        }
    }
}
pub(super) fn draw(
    c: &Canvas,
    w: f32,
    h: f32,
    flags: &Status,
    data: Option<&Snapshot>,
    city: &str,
    style: i32,
) {
    let note = status(flags, data);
    let m = frame(w, h, !note.is_empty());
    let facts = Facts::new(flags, data, city);
    match style {
        2 => facts.second(c, m),
        3 => facts.daily(c, m),
        4 => facts.curve(c, m),
        _ => facts.first(c, m),
    }
    if !note.is_empty() {
        let area = [m.left, m.floor - 13. * m.s, m.right - m.left, 11. * m.s];
        c.label(note, area, 8. * m.s, 0xffd5ae, 1., NORMAL, CENTER)
    }
}

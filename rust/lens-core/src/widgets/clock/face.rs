//! Face geometry is specified in the original 400×190 / 170×170 coordinate
//! systems. DirectWrite supplies only glyph metrics and rasterization.
use super::*;
#[derive(Default)]
pub struct Frame {
    pub pixels: [u32; 2],
    pub size: [f32; 2],
    dpi_scale: f32,
    pub corner: f32,
    pub panel: bool,
    hit: bool,
}
pub struct Command<'a> {
    pub area: Area,
    pub color: u32,
    pub alpha: f32,
    pub size: f32,
    pub kind: i32,
    pub weight: i32,
    pub flags: i32,
    pub text: &'a str,
}
pub trait Port {
    fn zone(&self) -> &str;
    fn paint(&self, c: &Command<'_>, metrics: Option<&mut Area>) -> bool;
}
#[repr(C)]
pub struct Time {
    pub year: u16,
    pub month: u16,
    pub weekday: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
    pub ms: u16,
}
impl Time {
    fn valid(&self) -> bool {
        (1..=12).contains(&self.month)
            && self.weekday < 7
            && self.hour < 24
            && self.minute < 60
            && self.second < 60
    }
    fn chinese(&self) -> String {
        let weekday = ["日", "一", "二", "三", "四", "五", "六"][self.weekday as usize];
        format!("{}月{}日 周{weekday}", self.month, self.day)
    }
}
pub fn frame(
    style: i32,
    p: &Clock,
    t: &Time,
    dpi: u32,
    interactive: bool,
    corner: f32,
    out: &mut Frame,
) -> bool {
    if !lens_clock_valid(p) || !(0..12).contains(&style) || !t.valid() || !(48..=768).contains(&dpi)
    {
        return false;
    }
    let [w, h] = p.extent(style >= 7);
    let dpi_scale = dpi as f32 / 96.;
    let panel = p.material != 0;
    let hit = panel || interactive && (!p.custom || p.alpha != 0);
    let radius = if !hit {
        0.
    } else if style >= 7 {
        if corner >= 0. {
            corner
        } else {
            22f32.max((w * 0.064705886).min(h * 0.06111111))
        }
    } else {
        (if corner >= 0. { corner } else { 22. }) * (p.scale as f32 / 100.)
    };
    *out = Frame {
        pixels: [w, h].map(|n| (n * dpi_scale).ceil() as u32),
        size: [w, h],
        dpi_scale,
        corner: radius.min(w.min(h) / 2.),
        panel,
        hit,
    };
    true
}
pub fn mask(frame: &Frame, pixels: &mut [u32]) {
    if !frame.hit {
        return;
    }
    let [w, h] = frame.pixels;
    let radius = frame.corner * frame.dpi_scale;
    if w == 0 || (w as usize).checked_mul(h as usize) != Some(pixels.len()) {
        return;
    }
    let data = pixels;
    for (y, row) in data.chunks_exact_mut(w as usize).enumerate() {
        let dy = radius - y.min(h as usize - 1 - y) as f32 - 0.5;
        for (x, px) in row.iter_mut().enumerate() {
            if *px >> 24 != 0 {
                continue;
            }
            let dx = radius - x.min(w as usize - 1 - x) as f32 - 0.5;
            if dx <= 0. || dy <= 0. || dx * dx + dy * dy <= radius * radius {
                *px = 0x01000000
            }
        }
    }
}
const HEAVY: i32 = 700;
pub const CJK: i32 = 1;
pub const LEADING: i32 = 2;
pub const STRIP: i32 = 4;
struct Face<'a> {
    port: &'a dyn Port,
    color: u32,
    opacity: f32,
    x: f32,
    y: f32,
    unit: f32,
}
impl Face<'_> {
    fn primitive(&self, kind: i32, area: Area, size: f32, rgb: u32, a: f32) -> bool {
        let [x, y, r, b] = area;
        let u = self.unit;
        let area = [
            self.x + x * u,
            self.y + y * u,
            self.x + r * u,
            self.y + b * u,
        ];
        self.port.paint(
            &Command {
                area,
                color: rgb,
                alpha: a * self.opacity,
                size: size * u,
                kind,
                weight: 0,
                flags: 0,
                text: "",
            },
            None,
        )
    }
    fn bar(&self, x: f32, y: f32, w: f32, h: f32, a: f32) -> bool {
        self.primitive(1, [x, y, x + w, y + h], w.min(h) / 2., self.color, a)
    }
    fn label(
        &self,
        s: &str,
        size: f32,
        weight: i32,
        pos: [f32; 3],
        alpha: f32,
        flags: i32,
    ) -> bool {
        let [x, y, w] = pos;
        let left = if flags & LEADING != 0 { x } else { x - w / 2. };
        let u = self.unit;
        let text = s;
        self.port.paint(
            &Command {
                area: [
                    self.x + left * u,
                    self.y + (y - size) * u,
                    w * u,
                    2. * size * u,
                ],
                color: self.color,
                alpha: alpha * self.opacity,
                size: size * u,
                kind: 0,
                weight,
                flags,
                text,
            },
            None,
        )
    }
    fn draw(&self, style: i32, t: &Time) -> bool {
        let time = format!("{:02}:{:02}", t.hour, t.minute);
        let day = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"][t.weekday as usize];
        let date = format!("{:02} / {:02}", t.month, t.day);
        let long = format!("{day}   ·   {} / {date}", t.year);
        match style {
            0 => {
                self.bar(266., 63., 2., 68., 0.4)
                    && self.label(&time, 84., BOLD, [141., 92., 245.], 1., 0)
                    && self.label(day, 25., HEAVY, [325., 77., 102.], 1., 0)
                    && self.label(&date, 19., BOLD, [325., 113., 102.], 0.74, 0)
            }
            1 => {
                for i in 0..24 {
                    let h = if i == t.hour {
                        21.
                    } else if i % 6 == 0 {
                        14.
                    } else {
                        9.
                    };
                    let a = if i == t.hour {
                        1.
                    } else if i < t.hour {
                        0.72
                    } else {
                        0.24
                    };
                    if !self.bar(60. + i as f32 * 12., 110. - h / 2., 4., h, a) {
                        return false;
                    }
                }
                self.label(&time, 72., LIGHT, [200., 53., 316.], 1., 0)
                    && self.label(&long, 18., BOLD, [200., 145., 332.], 0.86, 0)
            }
            2 => {
                let twelve = format!("{:02}:{:02}", (t.hour + 11) % 12 + 1, t.minute);
                self.label(&long, 18., BOLD, [200., 44., 336.], 0.76, 0)
                    && self.label(&twelve, 94., HEAVY, [169., 107., 272.], 1., 0)
                    && self.label(
                        if t.hour < 12 { "AM" } else { "PM" },
                        26.,
                        BOLD,
                        [336., 131., 60.],
                        0.86,
                        0,
                    )
            }
            8 => {
                self.label(&t.chinese(), 13., BOLD, [85., 50., 170.], 0.72, CJK)
                    && self.label(
                        &format!("{}:{:02}", t.hour, t.minute),
                        54.,
                        BOLD,
                        [85., 96., 170.],
                        1.,
                        0,
                    )
            }
            11 => {
                let zone = self.port.zone();
                let zone = zone.split_once(')').map_or(zone, |(_, s)| s);
                let city = zone
                    .split([',', '，', '、', ';', '；', '(', '（'])
                    .next()
                    .unwrap_or("")
                    .trim();
                self.label(&time, 47., LIGHT, [20., 70., 150.], 1., LEADING)
                    && self.label(
                        if city.is_empty() {
                            "本地时间"
                        } else {
                            city
                        },
                        14.5,
                        HEAVY,
                        [22., 118., 140.],
                        1.,
                        CJK | LEADING,
                    )
                    && self.label(
                        &t.chinese(),
                        11.5,
                        NORMAL,
                        [22., 139., 140.],
                        0.74,
                        CJK | LEADING,
                    )
            }
            _ => self.analog(style, t),
        }
    }
    fn analog(&self, style: i32, t: &Time) -> bool {
        let square = style == 10;
        let classic = style == 7;
        let ends = |angle: f32, d1: f32, d2: f32| {
            let (s, c) = angle.to_radians().sin_cos();
            [85. + s * d1, 85. - c * d1, 85. + s * d2, 85. - c * d2]
        };
        if !square {
            for tick in 0..60 {
                let (depth, width, a) = match (classic, tick % 5 == 0, tick % 15 == 0) {
                    (true, true, _) => (6., 2., 0.95),
                    (true, false, _) => (3.5, 1., 0.42),
                    (false, _, true) => (13., 3.2, 1.),
                    (false, true, _) => (10., 2.4, 0.6),
                    _ => continue,
                };
                if !self.primitive(
                    2,
                    ends(tick as f32 * 6., 71. - depth, 71.),
                    width,
                    self.color,
                    a,
                ) {
                    return false;
                }
            }
        }
        if square || classic {
            for hour in 1..=12 {
                let (s, c) = (hour as f32 * 30.).to_radians().sin_cos();
                let reach = if square {
                    62. / s.abs().max(c.abs())
                } else {
                    52.
                };
                let a = if square && hour % 3 != 0 { 0.78 } else { 1. };
                if !self.label(
                    &hour.to_string(),
                    if square { 15. } else { 14. },
                    BOLD,
                    [85. + s * reach, 85. - c * reach, 34.],
                    a,
                    0,
                ) {
                    return false;
                }
            }
        }
        let seconds = t.second as f32;
        let minutes = t.minute as f32 + seconds / 60.;
        let hours = (t.hour % 12) as f32 + minutes / 60.;
        let hand = |angle, length, tail: f32, width, rgb| {
            let [x, y, r, b] = ends(angle, -tail, length);
            self.primitive(2, [x, y + 1.2, r, b + 1.2], width, 0, 0.16)
                && self.primitive(2, [x, y, r, b], width, rgb, 1.)
        };
        let blade = |angle, length, width| {
            hand(angle, 15., 0., 2.2, self.color) && hand(angle, length, -13., width, self.color)
        };
        let reach = if square {
            50.
        } else if classic {
            46.
        } else {
            56.
        };
        const RED: u32 = 0xff453b;
        blade(hours * 30., reach * 0.62, 6.4)
            && blade(minutes * 6., reach, 5.)
            && hand(seconds * 6., reach + 5., 13., 1.5, RED)
            && self.primitive(3, [85.; 4], 4.2, self.color, 1.)
            && self.primitive(3, [85.; 4], 2.6, RED, 1.)
    }
    fn strip(&self, large: bool, t: &Time, p: &Clock, f: &Frame) -> bool {
        let [w, h] = f.size;
        let [base_w, base_h] = p.base();
        let scale = p.scale as f32 / 100.;
        let mut unit = scale * ((base_w - 32.) / 440.).min((base_h - 28.) / 152.);
        let digits = format!("{:02}:{:02}:{:02}", t.hour, t.minute, t.second);
        let date = if large {
            format!("{}.{:02}.{:02}", t.year, t.month, t.day)
        } else {
            t.chinese()
        };
        let lines = if large {
            [(true, 66., 0., 1., 0), (false, 18., 116., 1., 0)]
        } else {
            [(false, 14., 8., 195. / 255., CJK), (true, 60., 36., 1., 0)]
        };
        let compose = |u: f32, x: f32, y: f32, measure: bool| {
            let mut ink = [-1.0e9f32; 4];
            for (seconds, pt, top, a, font) in lines {
                let text = if seconds {
                    if measure { "00:00:00" } else { &digits }
                } else {
                    &date
                };
                let mut overflow = [0.; 4];
                let ok = self.port.paint(
                    &Command {
                        area: [x, y + top * u, 440. * u, (152. - top) * u],
                        color: self.color,
                        alpha: a * self.opacity,
                        size: pt * (4. / 3.) * u,
                        kind: 0,
                        weight: if font == CJK { BOLD } else { HEAVY },
                        flags: font | STRIP,
                        text,
                    },
                    measure.then_some(&mut overflow),
                );
                if !ok {
                    return None;
                }
                overflow[1] -= top * u;
                for (value, n) in ink.iter_mut().zip(overflow) {
                    *value = value.max(n)
                }
            }
            Some(ink)
        };
        // Measure all-zero digits so the baseline remains stable as seconds change.
        let Some(mut ink) = compose(unit, 0., 0., true) else {
            return false;
        };
        let fit = ((w - 64. * scale) / (440. * unit + ink[0] + ink[2]))
            .min((h - 52. * scale) / (152. * unit + ink[1] + ink[3]))
            .clamp(0.4, 1.6);
        if (fit - 1.).abs() > 0.01 {
            unit *= fit;
            let Some(next) = compose(unit, 0., 0., true) else {
                return false;
            };
            ink = next;
        }
        let snap = |v: f32| (v * f.dpi_scale).round() / f.dpi_scale;
        let x = snap(((w - 440. * unit) + (ink[0] - ink[2])) / 2.);
        let y = snap(((h - 152. * unit) + (ink[1] - ink[3])) / 2.);
        compose(unit, x, y, false).is_some()
    }
}
pub fn draw(port: &dyn Port, style: i32, p: &Clock, t: &Time, frame: &Frame) -> bool {
    if !t.valid() {
        return false;
    }
    let [w, h] = frame.size;
    let card = style >= 7;
    let span = if card { w.min(h) } else { w };
    let face = Face {
        port,
        color: if p.custom { p.color as u32 } else { WHITE },
        opacity: if p.custom { p.alpha as f32 / 255. } else { 1. },
        x: (w - span) / 2.,
        y: if card { (h - span) / 2. } else { 0. },
        unit: span / if card { 170. } else { 400. },
    };
    if matches!(style, 3..=6) {
        face.strip(style == 6, t, p, frame)
    } else {
        face.draw(style, t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_slots_draw_into_an_isolated_sink() {
        use std::cell::Cell;
        #[derive(Default)]
        struct Sink([Cell<usize>; 4]);
        impl Port for Sink {
            fn zone(&self) -> &str {
                ""
            }
            fn paint(&self, c: &Command<'_>, metrics: Option<&mut Area>) -> bool {
                if let Some(m) = metrics {
                    *m = [0.; 4];
                    return true;
                }
                let count = &self.0[c.kind as usize];
                count.set(count.get() + 1);
                c.size > 0. && c.area.iter().all(|n| n.is_finite()) && (0.0..=1.).contains(&c.alpha)
            }
        }
        let t = Time {
            year: 2026,
            month: 12,
            weekday: 2,
            day: 22,
            hour: 11,
            minute: 20,
            second: 13,
            ms: 0,
        };
        let mut p = default_profile(0);
        let mut f = Frame {
            pixels: [0; 2],
            size: [0.; 2],
            dpi_scale: 0.,
            corner: 0.,
            panel: false,
            hit: false,
        };
        for style in 0..12 {
            let port = Sink::default();
            assert!(frame(style, &p, &t, 120, true, -1., &mut f));
            assert!(draw(&port, style, &p, &t, &f));
            assert_eq!(
                port.0[2].get(),
                match style {
                    7 => 70,
                    9 => 22,
                    10 => 10,
                    _ => 0,
                }
            );
            assert_eq!(f.pixels, if style >= 7 { [238, 238] } else { [500, 238] });
        }
        let mut pixels = vec![0; 238 * 238];
        mask(&f, &mut pixels);
        assert_eq!(pixels[0], 0);
        assert_ne!(pixels[119], 0);
        p.material = 0;
        p.custom = true;
        p.alpha = 0;
        assert!(frame(0, &p, &t, 96, true, -1., &mut f));
        assert!(!f.hit);
    }
}

use super::*;
use std::f32::consts::{PI, TAU};
pub(super) fn icon(code: i32, day: bool) -> u32 {
    match code {
        0 => {
            if day {
                6201
            } else {
                6202
            }
        }
        1 | 2 => {
            if day {
                6203
            } else {
                6220
            }
        }
        3 => 6204,
        4..=48 => 6205,
        49..=67 | 80..=82 => 6206,
        68..=77 | 85 | 86 => 6207,
        95..=99 => 6208,
        _ => 0,
    }
}
struct Icon<'a> {
    c: &'a Canvas,
    x: f32,
    y: f32,
    u: f32,
}
impl Icon<'_> {
    fn x(&self, v: f32) -> f32 {
        self.x + v * self.u
    }
    fn y(&self, v: f32) -> f32 {
        self.y + v * self.u
    }
    fn area(&self, x: f32, y: f32, w: f32, h: f32) -> Area {
        [self.x(x), self.y(y), w * self.u, h * self.u]
    }
    fn disc(&self, x: f32, y: f32, r: f32, rgb: u32) {
        self.c
            .ellipse(self.area(x - r, y - r, 2. * r, 2. * r), rgb, 1.)
    }
    fn capsule(&self, [x, y, a, b]: Area, width: f32, rgb: u32) {
        self.c.line(
            [self.x(x), self.y(y), self.x(a), self.y(b)],
            rgb,
            1.,
            width * self.u,
        );
        self.disc(x, y, width / 2., rgb);
        self.disc(a, b, width / 2., rgb)
    }
    fn sun(&self, cx: f32, cy: f32, r: f32) {
        self.disc(cx, cy, r, SUN);
        for i in 0..8 {
            let (dy, dx) = (PI / 4. * i as f32).sin_cos();
            self.capsule(
                [
                    cx + dx * r * 1.5,
                    cy + dy * r * 1.5,
                    cx + dx * r * 1.92,
                    cy + dy * r * 1.92,
                ],
                r * 0.32,
                SUN,
            )
        }
    }
    fn moon(&self, x: f32, y: f32, r: f32) {
        let (ox, oy, small) = (0.42 * r, -0.32 * r, 0.84 * r);
        let (d, base) = (ox.hypot(oy), oy.atan2(ox));
        let outer = ((d * d + r * r - small * small) / (2. * d * r)).acos();
        let inner = ((d * d + small * small - r * r) / (2. * d * small)).acos();
        let mut points = Vec::with_capacity(84);
        for i in 0..=28 {
            let a = base + outer + (TAU - 2. * outer) * i as f32 / 28.;
            points.extend([self.x(x + r * a.cos()), self.y(y + r * a.sin())]);
        }
        for i in 1..14 {
            let a = base + PI + inner - 2. * inner * i as f32 / 14.;
            points.extend([
                self.x(x + ox + small * a.cos()),
                self.y(y + oy + small * a.sin()),
            ]);
        }
        self.c.polygon(&points, 0xffe7a3, 1., 0.);
    }
    fn cloud(&self, x: f32, y: f32, w: f32, rgb: u32) {
        self.c.round(
            self.area(x, y + 0.34 * w, w, 0.30 * w),
            0.15 * w * self.u,
            rgb,
            1.,
        );
        self.disc(x + 0.30 * w, y + 0.37 * w, 0.19 * w, rgb);
        self.disc(x + 0.57 * w, y + 0.27 * w, 0.27 * w, rgb);
    }
}
pub(super) fn draw_icon(c: &Canvas, id: u32, [x, y, w, h]: Area) {
    let u = w.min(h);
    let b = Icon {
        c,
        x: x + (w - u) / 2.,
        y: y + (h - u) / 2.,
        u,
    };
    match id {
        6201 => b.sun(0.5, 0.5, 0.2),
        6202 => b.moon(0.55, 0.46, 0.37),
        6203 | 6220 => {
            if id == 6203 {
                b.sun(0.37, 0.36, 0.15)
            } else {
                b.moon(0.43, 0.33, 0.25)
            }
            b.cloud(0.22, 0.4, 0.74, WHITE)
        }
        6204 => {
            b.cloud(0.36, 0.15, 0.6, 0xc9d2dd);
            b.cloud(0.05, 0.33, 0.8, WHITE)
        }
        6205 => {
            b.cloud(0.12, 0.07, 0.76, WHITE);
            c.round(b.area(0.12, 0.66, 0.76, 0.075), 0.0375 * u, 0xe4e9ee, 0.95);
            c.round(b.area(0.24, 0.81, 0.52, 0.075), 0.0375 * u, 0xe4e9ee, 0.8)
        }
        6206 => {
            b.cloud(0.1, 0.06, 0.8, WHITE);
            for x in [0.37, 0.56, 0.75] {
                b.capsule([x, 0.68, x - 0.07, 0.87], 0.075, 0x6ccbff)
            }
        }
        6207 => {
            b.cloud(0.1, 0.06, 0.8, WHITE);
            for x in [0.32, 0.5, 0.68] {
                b.disc(x, 0.7, 0.048, 0xe3f3ff)
            }
            for x in [0.41, 0.59] {
                b.disc(x, 0.86, 0.048, 0xe3f3ff)
            }
        }
        6208 => {
            b.cloud(0.10, 0.05, 0.80, 0xd3dae3);
            c.polygon(
                &[
                    b.x(0.56),
                    b.y(0.47),
                    b.x(0.37),
                    b.y(0.74),
                    b.x(0.50),
                    b.y(0.74),
                    b.x(0.44),
                    b.y(0.97),
                    b.x(0.67),
                    b.y(0.67),
                    b.x(0.54),
                    b.y(0.67),
                    b.x(0.63),
                    b.y(0.47),
                ],
                SUN,
                1.,
                0.02 * u,
            )
        }
        _ => {
            c.round(b.area(0.14, 0.14, 0.72, 0.72), 0.2 * u, WHITE, 0.14);
            c.text("?", b.area(0., 0.16, 1., 0.7), 0.5 * u, 0.9, MEDIUM, CENTER)
        }
    }
}

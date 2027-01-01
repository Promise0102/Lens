//! Small live previews use the same set of expression and clock masks as the island.
use super::{canvas::*, *};

const DOCK_IMAGES: [&str; 9] = [
    "dock/launchpad.png",
    "icons/island-expanded/clock.png",
    "icons/island-expanded/calendar-weather.png",
    "icons/island-expanded/todos.png",
    "icons/island-expanded/music.png",
    "lume-prism.png",
    "icons/island-expanded/system.png",
    "dock/system-tray.png",
    "dock/control-center.png",
];

impl Scene<'_> {
    fn replay(&mut self, r: Box2, duration: f32, delay: f32) -> f32 {
        if self.ui.reduced {
            return 0.;
        }
        let b = rect(r.right() - 114., r.y + 3., 110., 31.);
        self.button(
            b,
            "sample/replay",
            self.t("预览动画", "Replay motion"),
            Control::Replay,
            false,
            true,
        );
        let Some(at) = self.ui.demo_start else {
            return 0.;
        };
        let elapsed = self.ui.tick.saturating_sub(at) as f32 - delay;
        let t = (elapsed / duration).clamp(0., 2.);
        self.frame.animate |= t < 2. && r.end() > self.body.y && r.y < self.body.end();
        if t < 1. { t } else { 2. - t }
    }

    pub fn dock_sample(&mut self, b: Box2) {
        let d = self.ui.state("dock");
        let read = |key, fallback| self.ui.preview_value("dock", key, fallback);
        self.gradient(b, 12., 0xff1c2546, 0xff586794, 24.);
        let edge = d["edge"].as_str().unwrap_or("bottom");
        let vertical = matches!(edge, "left" | "right");
        let mut items: Vec<_> = DOCK_IMAGES
            .iter()
            .enumerate()
            .filter(|(i, _)| match i {
                0 => d["launchpadEnabled"] != false,
                3 | 4 => d["showRunning"] != false,
                7 => d["showNotificationArea"] != false,
                8 => d["systemTray"] == true,
                _ => true,
            })
            .collect();
        let canvas = if vertical {
            rect(b.x + 12., b.y + 6., b.w - 24., b.h - 12.)
        } else {
            rect(b.x + 15., b.y + 7., b.w - 30., b.h - 14.)
        };
        let mut replay = 0.;
        let duration = read("animationDuration", 400).clamp(50., 2000.);
        let scale = read("iconScale", 100).clamp(50., 120.) / 100.;
        let count = items.len() as f32;
        let gap = read("iconSpacing", 10).clamp(4., 24.) * if vertical { 0.18 } else { 0.66 };
        let length = if vertical { canvas.h } else { canvas.w };
        let size = (if vertical { 15. } else { 32. } * scale)
            .min((length - 16. - gap * (count - 1.)) / count);
        let mode = d["positionMode"].as_str().unwrap_or("center");
        let offset = read("positionOffset", 0).clamp(0., 50.) / 100.;
        let inset = read("bottomOffset", 0).clamp(0., 160.) / 160. * 24.;
        let reflection = (d["reflection"] == true && !vertical).then(|| {
            (
                read("reflectionRatio", 50).clamp(0., 100.) / 100.,
                1. - read("reflectionTransparency", 50).clamp(0., 100.) / 100.,
            )
        });
        let width = size * count + gap * (count - 1.) + 16.;
        let height = size + 14. + reflection.map_or(0., |v| size * v.0);
        let align = match mode {
            "left" => offset,
            "right" => 1. - offset,
            _ => 0.5,
        };
        let pos = self.tween("dock/align", align) * (length - width);
        let r = if vertical {
            rect(
                if edge == "left" {
                    canvas.x + inset
                } else {
                    canvas.right() - height - inset
                },
                canvas.y + pos,
                height,
                width,
            )
        } else {
            rect(
                canvas.x + pos,
                if edge == "top" {
                    canvas.y + inset
                } else {
                    canvas.end() - height - inset
                },
                width,
                height,
            )
        };
        let (one, two) = match d["material"].as_str() {
            Some("none") => (0, 0),
            Some("acrylic") => (0xe8434761, 0xe8262b41),
            Some("frosted-glass") => (0xb37e89ad, 0xb3495489),
            _ => (0x7794aaff, 0x43dddbff),
        };
        if one != 0 {
            let radius = self.ui.state(glass::SCOPE)["components"]["dock"]["cornerRadius"]
                .as_f64()
                .unwrap_or(22.) as f32
                * 0.64;
            self.gradient(r, radius.min(height * 0.5), one, two, 48.);
            self.panel(r, radius, 0, 0x62e3ebff);
        }
        if d["animation"] == true
            && [
                d["animateLaunch"] != false,
                d["animateRestore"] != false,
                d["animateClose"] != false,
            ]
            .contains(&true)
        {
            let button = if vertical {
                rect(b.x + 10., b.y, b.w / 2. + 40., 38.)
            } else if edge == "top" {
                rect(b.x, b.end() - 36., b.w, 36.)
            } else {
                b
            };
            replay = self.replay(button, duration, 0.);
        }
        for (j, (i, icon)) in items.drain(..).enumerate() {
            let flow = j as f32 * (size + gap);
            let mut item = if vertical {
                rect(r.x + 7., r.y + 8. + flow, size, size)
            } else {
                rect(r.x + 8. + flow, r.y + 7., size, size)
            };
            if i == 5 && d["animateLaunch"] != false {
                let shift = (replay * std::f32::consts::FRAC_PI_2).sin() * 16.;
                match edge {
                    "top" => item.y += shift,
                    "left" => item.x += shift,
                    "right" => item.x -= shift,
                    _ => item.y -= shift,
                }
            } else if i == 2 && d["animateClose"] != false {
                item = item.pad(replay * size * 0.4);
            } else if i == 1 && d["animateRestore"] != false {
                item = item.pad(replay * size * 0.25);
            }
            self.image_with_reflection(
                item,
                icon,
                if matches!(i, 1..=6) { reflection } else { None },
            );
        }
    }
    pub fn launchpad_sample(&mut self, b: Box2) {
        let scale = self
            .ui
            .preview_value("dock", "launchpadScale", 100)
            .clamp(60., 140.)
            / 140.;
        let size = self
            .ui
            .preview_value("dock", "launchpadIconScale", 100)
            .clamp(50., 120.)
            / 120.
            * 25.;
        self.gradient(b, 13., 0xff1e244f, 0xff506e94, 36.);
        let w = (b.w * 0.79 * scale).min(360.);
        let h = b.h * scale;
        let r = rect(b.x + (b.w - w) * 0.5, b.mid() - h * 0.5, w, h);
        self.panel(r, 14., 0x98202848, 0x55ffffff);
        self.fill(rect(r.x + w * 0.30, r.y + 6., w * 0.4, 10.), 5., 0x396673bb);
        for (i, icon) in DOCK_IMAGES.iter().take(8).enumerate() {
            let x = r.x + w * (0.2 + (i % 4) as f32 * 0.2) - size / 2.;
            let y = r.y + 19. + (h - 19.) * (0.25 + (i / 4) as f32 * 0.5) - size / 2.;
            self.image(rect(x, y, size, size), icon);
        }
    }
    pub fn island_sample(&mut self, b: Box2) {
        let p = self.ui.state("dynamicIsland");
        let speed = match p["animationSpeed"].as_str() {
            Some("slow") => 600.,
            Some("fast") => 160.,
            _ => 330.,
        };
        let bounce = match p["bounce"].as_str() {
            Some("subtle") => 0.25,
            Some("bouncy") => 2.25,
            _ => 1.1,
        };
        let delay = if p["hover"] == true {
            self.ui
                .preview_value("dynamicIsland", "hoverDelayMs", 300)
                .clamp(100., 1000.)
        } else {
            0.
        };
        self.gradient(b, 14., 0xff273454, 0xff665a94, 40.);
        let t = self.replay(b, speed, delay) - 1.;
        let expand = 1. + (bounce + 1.) * t * t * t + bounce * t * t;
        let area = rect(
            b.x + 4.,
            b.y + 2.,
            b.w - if self.ui.reduced { 8. } else { 121. },
            b.h - 4.,
        );
        let height = area.h * (0.72 + expand * 0.25);
        self.island_preview(rect(area.x, area.mid() - height / 2., area.w, height));
    }

    pub fn dock_preview(&mut self, b: Box2) {
        let d = self.ui.state("dock");
        let options = DOCK_IMAGES;
        let scale = d["iconScale"].as_f64().unwrap_or(100.) as f32 / 100.;
        let gap = d["iconSpacing"].as_f64().unwrap_or(10.) as f32 * 0.79;
        let size = ((b.w - 24. - 8. * gap) / 9.)
            .min((b.h * 0.45).min(42.) * scale)
            .max(13.);
        let n = ((b.w - 12.) / (size + gap)).floor().clamp(1., 9.) as usize;
        let width = 20. + (size + gap) * n as f32 - gap;
        let r = rect(
            b.x + (b.w - width) * 0.5,
            b.mid() - (size + 21.) * 0.5,
            width,
            size + 22.,
        );
        let (one, two) = match d["material"].as_str() {
            Some("none") => (0, 0),
            Some("acrylic") => (0xff434761, 0xff262b41),
            Some("frosted-glass") => (0x8c6e7897, 0x8c434f7d),
            _ => (0x43788df8, 0x2fdddbff),
        };
        self.gradient(r, 15., one, two, 26.);
        if one != 0 {
            self.panel(r, 15., 0, 0x66c3ccff);
        }
        for (i, icon) in options.iter().take(n).enumerate() {
            let item = rect(r.x + 10. + i as f32 * (size + gap), r.y + 9., size, size);
            self.image(item, icon);
        }
    }
    pub fn island_preview(&mut self, b: Box2) {
        let d = self.ui.state("dynamicIsland");
        let clock = d["compactTimeEnabled"] == true;
        let face = d["compactFace"].as_u64().unwrap_or(6) as usize;
        let font = d["compactTimeFont"].as_u64().unwrap_or(6) as usize;
        let has_face = face < 6 && clock;
        let has_time = font < 6 && clock;
        let detail = self.ui.point.page == "dynamicIsland" && self.ui.point.tab != "time";
        let scale = if detail {
            match d["size"].as_str() {
                Some("small") => 0.82,
                Some("large") => 1.16,
                _ => 1.,
            }
        } else {
            1.
        };
        let height = if has_time || has_face {
            (b.h * 0.6).clamp(39., 68.) * scale
        } else if detail {
            b.h * 0.24 * scale
        } else {
            18.
        };
        let width = if has_time && has_face {
            (height * 5.4).min(b.w - 10.)
        } else if has_time {
            height * 3.5
        } else if has_face {
            height * 2.3
        } else {
            108. * scale
        };
        let (target, h) = if detail {
            (width, height)
        } else {
            (
                self.tween("island/width", width),
                self.tween("island/height", height),
            )
        };
        let r = rect(b.x + (b.w - target) * 0.5, b.mid() - h * 0.5, target, h);
        let radius = if detail && d["shape"] == "standard" {
            h * 0.24
        } else {
            h * 0.5
        };
        let tint = if detail {
            match d["material"].as_str() {
                Some("acrylic") => 0xd7192339,
                Some("liquid-glass") => 0x8f142346,
                Some("frosted-glass") => 0xcc566482,
                _ => 0xff060608,
            }
        } else {
            0xff060608
        };
        self.panel(r, radius, tint, 0x58ccccff);
        if has_face {
            let w = if has_time { r.w * 0.39 } else { r.w };
            self.face(
                rect(r.x + if has_time { 6. } else { 0. }, r.y, w, r.h),
                face,
                true,
            );
        }
        if has_time {
            let time = self
                .ui
                .time
                .map(|[h, m, s]| format!("{h:02}:{m:02}:{s:02}"))
                .unwrap_or_default();
            let x = if has_face {
                r.x + r.w * 0.43
            } else {
                r.x + 10.
            };
            let d = (r.h * 0.32).min((r.right() - x) * 0.15);
            let o = rect(x, r.mid() - d * 0.5, d, d);
            self.frame.commands.push(Draw::Rect {
                x: o.x,
                y: o.y,
                w: d,
                h: d,
                r: d * 0.5,
                fill: 0,
                stroke: 0xffc9caff,
                thickness: 1.8,
            });
            self.line(x + d * 0.5, o.mid(), x + d * 0.5, o.y + 3., 0xffeeeeff, 1.4);
            self.line(
                x + d * 0.5,
                o.mid(),
                x + d * 0.74,
                o.mid() + d * 0.14,
                0xffeeeeff,
                1.4,
            );
            self.clock(
                rect(x + d + 6., r.y, r.right() - x - d - 17., r.h),
                font,
                &time,
            );
        }
    }
    pub fn face(&mut self, r: Box2, id: usize, animated: bool) {
        if id == 6 {
            self.glyph(r, "\u{e711}", 16., DIM);
            return;
        }
        let sample = &self.ui.island["groups"][0]["choices"][id]["sample"];
        let u = (r.w / 64.).min(r.h / 33.);
        let x = r.x + r.w * 0.5;
        let y = r.mid();
        let white = 0xfff3f4ff;
        let pink = 0xffff9fb9;
        let blink = animated && !self.ui.reduced && self.ui.time.is_some_and(|t| t[2] % 6 == 5);
        for i in 0..2 {
            let sign = if i == 0 { -1. } else { 1. };
            let eye = x + sign * 11. * u;
            let k = sample["eyes"][i].as_str().unwrap_or("normal");
            match k {
                "star" | "heart" => self.font(
                    rect(eye - 8. * u, y - 10. * u, 16. * u, 16. * u),
                    if k == "star" { "✦" } else { "♥" },
                    13. * u,
                    if k == "star" { 0xffffdf81 } else { pink },
                    false,
                    1,
                    "Segoe UI Symbol",
                ),
                "wink" => {
                    self.line(
                        eye - 2.4 * u,
                        y - 1.4 * u,
                        eye + 3. * u,
                        y - 4. * u,
                        white,
                        1.4 * u,
                    );
                    self.line(
                        eye - 2.4 * u,
                        y - 1.4 * u,
                        eye + 3. * u,
                        y + 1. * u,
                        white,
                        1.4 * u,
                    );
                }
                _ if k == "sleep" || blink => {
                    self.fill(rect(eye - 3. * u, y - u, 6. * u, 1.5 * u), u, white)
                }
                _ => self.fill(
                    rect(eye - 2. * u, y - 5. * u, 4. * u, 7. * u),
                    2. * u,
                    white,
                ),
            }
            if id != 5 {
                for dx in [16., 18.6] {
                    self.fill(
                        rect(x + sign * dx * u, y + 1.3 * u, 1.35 * u, 3.4 * u),
                        u,
                        pink,
                    );
                }
            }
            if id == 2 {
                self.line(
                    x + sign * 17. * u,
                    y - 5. * u,
                    x + sign * 16. * u,
                    y - 9. * u,
                    pink,
                    2. * u,
                );
                self.line(
                    x + sign * 16. * u,
                    y - 9. * u,
                    x + sign * 13. * u,
                    y - 6. * u,
                    pink,
                    2. * u,
                );
            }
        }
        if id == 5 {
            self.fill(rect(x - u, y + u, 2. * u, 2. * u), u, white);
        } else {
            for (start, end) in if id == 2 {
                vec![(-5., 0.), (0., 5.)]
            } else {
                vec![(-4., 4.)]
            } {
                self.line(
                    x + start * u,
                    y + u,
                    x + u * (start + end) / 2.,
                    y + 3. * u,
                    white,
                    1.6 * u,
                );
                self.line(
                    x + u * (start + end) / 2.,
                    y + 3. * u,
                    x + end * u,
                    y + u,
                    white,
                    1.6 * u,
                );
            }
        }
    }
    pub fn clock(&mut self, r: Box2, id: usize, text: &str) {
        if id == 6 {
            self.glyph(r, "\u{e711}", 16., DIM);
            return;
        }
        if id < 4 {
            let font = ["Segoe UI", "Consolas", "Arial Rounded MT Bold", "Georgia"][id];
            self.font(
                r,
                text,
                (r.w / 4.4).min(r.h * 0.5),
                0xfffdfdff,
                true,
                1,
                font,
            );
            return;
        }
        let glyph = if id == 4 { "digital" } else { "pixel" };
        let masks = &self.ui.island["glyphs"][glyph]["paths"];
        let u = (r.w / 48.).min(r.h / 20.);
        let mut x = r.x + (r.w - u * 47.) / 2.;
        let y = r.mid() - u * 5.;
        for ch in text.bytes() {
            if ch == b':' {
                for dy in [2., 7.] {
                    self.fill(rect(x, y + dy * u, u * 1.3, u * 1.3), 0.4 * u, 0xffffffff);
                }
                x += u * 3.;
            } else if ch.is_ascii_digit() {
                if let Some(path) = masks[(ch - b'0') as usize].as_str() {
                    for part in path.split('M').skip(1) {
                        let Some((a, rest)) = part.split_once(' ') else {
                            continue;
                        };
                        let Some(i) = rest.find(['v', 'V', 'H']) else {
                            continue;
                        };
                        let (Ok(a), Ok(b), Ok(end)) = (
                            a.parse::<f32>(),
                            rest[..i].parse::<f32>(),
                            rest[i + 1..].parse::<f32>(),
                        ) else {
                            continue;
                        };
                        match rest.as_bytes()[i] {
                            b'v' => self.fill(
                                rect(x + (a - 0.42) * u, y + b * u, 0.84 * u, end * u),
                                0.,
                                0xfffdfdff,
                            ),
                            b'V' => self.line(
                                x + a * u,
                                y + b * u,
                                x + a * u,
                                y + end * u,
                                0xfffdfdff,
                                u * 0.85,
                            ),
                            _ => self.line(
                                x + a * u,
                                y + b * u,
                                x + end * u,
                                y + b * u,
                                0xfffdfdff,
                                u * 0.85,
                            ),
                        }
                    }
                }
                x += u * 7.;
            }
        }
    }
}

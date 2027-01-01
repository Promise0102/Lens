//! Layout, control geometry, gesture targets and animation for the Android canvas.
//! Distances are in dp. Every target is laid out once, then used for both drawing
//! and hit testing. The platform owns font rasterization and compositor timing.
use serde_json::Value;

mod access;
mod android;
mod backup;
mod controls;
mod device;
mod diagnostics;
mod feedback;
mod forms;
mod glyphs;
mod home;
mod interaction;
mod lists;
mod overlays;
mod pages;
mod palette;
mod panels;
mod pull;
mod routes;
mod sheets;
mod stack;
#[cfg(test)]
mod tests;
mod views;
mod widgets;

const BLUE: u32 = 0xff8797ff;
const MINT: u32 = 0xff6be1b9;

#[derive(Clone, Copy)]
struct Rect(f32, f32, f32, f32);
impl Rect {
    fn contains(self, x: f32, y: f32) -> bool {
        x >= self.0 && y >= self.1 && x < self.0 + self.2 && y < self.1 + self.3
    }
    fn inset(self, k: f32) -> Self {
        Self(self.0 + k, self.1 + k, self.2 - k * 2., self.3 - k * 2.)
    }
}

enum Op<'a> {
    Box(Rect, f32, u32),
    Line([f32; 4], f32, u32),
    Text(&'a str, [f32; 4], u32, i32),
    Paragraph(Rect, u32),
}
struct Frame<'a> {
    height: f32,
    animate: bool,
    targets: Vec<(Rect, i32)>,
    disabled: Vec<(Rect, i32)>,
    ops: Vec<Op<'a>>,
}
impl Frame<'_> {
    fn hit(&self, x: f32, y: f32) -> i32 {
        if y >= self.height {
            return 0;
        }
        self.targets
            .iter()
            .rev()
            .find(|(r, _)| r.contains(x, y))
            .map_or(0, |t| t.1)
    }
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
fn ease(ms: f32) -> f32 {
    if ms < 0. {
        1.
    } else {
        1. - (1. - (ms / 210.).clamp(0., 1.)).powi(3)
    }
}
fn color(a: u32, opacity: f32) -> u32 {
    ((opacity.clamp(0., 1.) * 255.).round() as u32) << 24 | (a & 0x00ffffff)
}
struct Panel<'a> {
    data: &'a Value,
    w: f32,
    scale: f32,
    ink: u32,
    muted: u32,
    accent: u32,
    card: u32,
    edge: u32,
    inner: u32,
    connected: u32,
    pressed: i32,
    strength: f32,
    transition: f32,
    previous: f32,
    old_progress: f32,
    phase: f32,
    frame: Frame<'a>,
}
impl<'a> Panel<'a> {
    fn label(&self, k: &str) -> &'a str {
        self.data[k].as_str().unwrap_or("")
    }
    fn flag(&self, k: &str) -> bool {
        self.data[k].as_bool().unwrap_or(false)
    }
    fn action(&self, name: &str) -> Option<(i32, &'a str, bool)> {
        self.data["actions"]
            .as_array()?
            .iter()
            .enumerate()
            .find_map(|(i, row)| {
                if row[0].as_str() != Some(name) {
                    return None;
                }
                Some((
                    i as i32 + 1,
                    row[1].as_str().unwrap_or(""),
                    row[2].as_bool().unwrap_or(false),
                ))
            })
    }
    fn rect(&mut self, r: Rect, radius: f32, c: u32) {
        if r.2 > 0. && r.3 > 0. {
            self.frame.ops.push(Op::Box(r, radius, c))
        }
    }
    fn line(&mut self, x: f32, y: f32, u: f32, v: f32, t: f32, c: u32) {
        self.frame.ops.push(Op::Line([x, y, u, v], t, c))
    }
    fn text(&mut self, s: &'a str, x: f32, y: f32, w: f32, size: f32, c: u32, style: i32) {
        if !s.is_empty() && w > 0. {
            self.frame
                .ops
                .push(Op::Text(s, [x, y, w, size * self.scale], c, style))
        }
    }
    fn plate(&mut self, height: f32) {
        self.frame.height = height;
        let r = Rect(0., 0., self.w, height);
        self.rect(r, 23., self.edge);
        self.rect(r.inset(1.), 22., self.card);
    }
    fn action_box(&mut self, name: &str, r: Rect) -> Option<(&'a str, bool)> {
        let (id, label, enabled) = self.action(name)?;
        if enabled {
            self.frame.targets.push((r, id));
            if id == self.pressed && self.strength > 0. {
                self.rect(r.inset(2.), 14., color(self.accent, 0.22 * self.strength))
            }
        } else if self.flag("shaped") {
            self.frame.disabled.push((r, id))
        }
        Some((label, enabled))
    }
    fn mark(&mut self, name: &str, x: f32, y: f32, c: u32) {
        let stroke = 1.85;
        match name {
            "key" => {
                self.rect(Rect(x - 10., y - 6., 12., 12.), 6., c);
                self.rect(Rect(x - 7., y - 3., 6., 6.), 3., self.card);
                self.line(x + 1., y, x + 10., y, stroke, c);
                self.line(x + 9., y, x + 9., y + 4., stroke, c);
                self.line(x + 5., y, x + 5., y + 3., stroke, c);
            }
            "cert" => {
                self.line(x - 8., y - 7., x, y - 10., stroke, c);
                self.line(x, y - 10., x + 8., y - 7., stroke, c);
                for d in [-1., 1.] {
                    self.line(x + 8. * d, y - 7., x + 7. * d, y + 4., stroke, c);
                    self.line(x + 7. * d, y + 4., x, y + 10., stroke, c);
                }
                self.line(x - 3., y, x - 1., y + 2., stroke, c);
                self.line(x - 1., y + 2., x + 4., y - 3., stroke, c);
            }
            "delete" => {
                self.line(x - 8., y - 6., x + 8., y - 6., stroke, c);
                self.line(x - 2., y - 9., x + 2., y - 9., stroke, c);
                for d in [-1., 1.] {
                    self.line(x + 6. * d, y - 3., x + 5. * d, y + 8., stroke, c);
                    self.line(x + 2. * d, y - 2., x + 1.7 * d, y + 4., 1., c);
                }
                self.line(x - 5., y + 8., x + 5., y + 8., stroke, c);
            }
            "sync" | "live" => {
                for d in [-1., 1.] {
                    self.line(x - 8. * d, y - 4. * d, x + 8. * d, y - 4. * d, stroke, c);
                    self.line(x + 8. * d, y - 4. * d, x + 3. * d, y - 9. * d, stroke, c);
                }
                if name == "live" {
                    self.rect(Rect(x - 10., y - 10., 5., 5.), 3., c)
                }
            }
            "ping" => {
                self.rect(Rect(x - 10., y - 10., 20., 20.), 10., c);
                self.rect(Rect(x - 8., y - 8., 16., 16.), 8., self.card);
                self.rect(Rect(x - 3., y - 3., 6., 6.), 3., c);
                self.line(x, y, x + 9., y - 9., stroke, c);
            }
            "media" => {
                self.rect(Rect(x - 10., y - 9., 20., 18.), 4., c);
                self.rect(Rect(x - 8., y - 7., 16., 14.), 2., self.card);
                self.rect(Rect(x + 2., y - 5., 4., 4.), 2., c);
                self.line(x - 7., y + 5., x - 3., y, stroke, c);
                self.line(x - 3., y, x + 5., y + 7., stroke, c);
            }
            "search" => {
                self.rect(Rect(x - 10., y - 10., 17., 17.), 9., c);
                self.rect(Rect(x - 8., y - 8., 13., 13.), 7., self.card);
                self.line(x + 4., y + 4., x + 10., y + 10., stroke, c);
            }
            "back" => {
                self.line(x - 9., y, x + 9., y, stroke, c);
                for d in [-1., 1.] {
                    self.line(x - 9., y, x - 1., y + 8. * d, stroke, c)
                }
            }
            "more" => {
                for k in [-7., 0., 7.] {
                    self.rect(Rect(x + k - 1.9, y - 1.9, 3.8, 3.8), 2., c)
                }
            }
            "add" | "cancel" => {
                let s = if name == "add" { 0. } else { 6. };
                let d = if name == "add" { 9. } else { 6. };
                self.line(x - d, y - s, x + d, y + s, stroke, c);
                self.line(x - s, y + d, x + s, y - d, stroke, c);
            }
            "copy" | "push" => {
                let d = if name == "copy" { 1. } else { -1. };
                self.line(x, y - 10. * d, x, y + 3. * d, stroke, c);
                for h in [-1., 1.] {
                    self.line(x, y + 3. * d, x + 5. * h, y - 2. * d, stroke, c);
                }
                self.line(x - 8., y + 9., x + 8., y + 9., stroke, c);
            }
            "files" => {
                self.rect(Rect(x - 10., y - 8., 9., 5.), 2., c);
                self.rect(Rect(x - 10., y - 5., 20., 13.), 2.5, c);
                self.line(x - 6., y, x + 6., y, 1.6, self.card);
            }
            "cloud" => {
                self.rect(Rect(x - 12., y - 3., 24., 11.), 5.5, c);
                self.rect(Rect(x - 6., y - 9., 14., 14.), 7., c);
            }
            "screen" => {
                self.rect(Rect(x - 12., y - 10., 24., 17.), 4., c);
                self.rect(Rect(x - 10., y - 8., 20., 13.), 2., self.card);
                self.line(x, y + 6., x, y + 10., stroke, c);
                self.line(x - 5., y + 10., x + 5., y + 10., stroke, c)
            }
            "text" | "edit" => {
                self.line(x - 8., y - 7., x + 8., y - 7., stroke, c);
                self.line(x - 8., y, x + 3., y, stroke, c);
                self.line(x - 8., y + 7., x - 2., y + 7., stroke, c);
                self.line(x + 2., y + 8., x + 9., y + 1., 3., c)
            }
            "open" | "next" => {
                let dir = if self.flag("open") { 1. } else { -1. };
                for d in [-1., 1.] {
                    if name == "open" {
                        self.line(x - 5. * d, y + 2.5 * dir, x, y - 2.5 * dir, stroke, c)
                    } else {
                        self.line(x - 2., y - 5. * d, x + 3., y, stroke, c)
                    }
                }
            }
            "theme" | "settings" | "history" | "colors" => {
                if name == "theme" && self.label("kind") == "header" && self.flag("open") {
                    self.rect(Rect(x - 10., y - 10., 20., 20.), 10., c);
                    self.rect(Rect(x - 5., y - 13., 18., 18.), 9., self.card);
                    return;
                }
                if name == "colors" {
                    for (dx, dy, shade) in [
                        (-5., -5., c),
                        (5., -5., 0xffe3a8dc),
                        (-5., 5., 0xfff3b673),
                        (5., 5., 0xffafa6ff),
                    ] {
                        self.rect(Rect(x + dx - 4., y + dy - 4., 8., 8.), 4., shade)
                    }
                    return;
                }
                let radius = if name == "history" { 10. } else { 7. };
                self.rect(
                    Rect(x - radius, y - radius, 2. * radius, 2. * radius),
                    radius,
                    c,
                );
                self.rect(
                    Rect(
                        x - radius + 2.,
                        y - radius + 2.,
                        radius * 2. - 4.,
                        radius * 2. - 4.,
                    ),
                    radius,
                    self.card,
                );
                if name == "history" {
                    self.line(x, y, x, y - 5., stroke, c);
                    self.line(x, y, x + 4., y + 2., stroke, c)
                } else {
                    for n in 0..8 {
                        let (a, b) = (n as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                        let ring = if name == "theme" { 9. } else { 7. };
                        self.line(
                            x + a * ring,
                            y + b * ring,
                            x + a * 10.5,
                            y + b * 10.5,
                            if name == "theme" { 1.6 } else { 3. },
                            c,
                        )
                    }
                    if name == "settings" {
                        self.rect(Rect(x - 2.5, y - 2.5, 5., 5.), 3., c)
                    }
                }
            }
            _ => (),
        }
    }
    fn tool(&mut self, key: &str, x: f32, y: f32) {
        if let Some((_, enabled)) = self.action_box(key, Rect(x - 24., y - 24., 48., 48.)) {
            self.mark(
                key,
                x,
                y,
                if enabled {
                    self.ink
                } else {
                    color(self.muted, 0.45)
                },
            )
        }
    }
    fn header(&mut self) {
        let count = self.data["actions"].as_array().map_or(0, Vec::len);
        let budget = self.w - count as f32 * 48.;
        let columns = ((self.w / 48.).floor() as usize).max(1);
        let stack = budget < 90.;
        let title = if stack { self.w } else { budget };
        let title_h = self.height(0, 34.);
        let band = (title_h + 8.).max(if stack { 42. } else { 62. });
        let rows = if stack { count.div_ceil(columns) } else { 0 };
        self.frame.height = band + rows as f32 * 48.;
        let mut index = 0;
        for key in ["more", "settings", "history", "colors", "theme"] {
            if self.action(key).is_some() {
                let col = index % columns;
                let row = rows.saturating_sub(index / columns + 1);
                let y = if stack {
                    band + row as f32 * 48. + 24.
                } else {
                    band / 2.
                };
                self.tool(key, self.w - col as f32 * 48. - 24., y);
                index += 1;
            }
        }
        self.local(
            0,
            self.label("title"),
            Rect(4., band / 2., title - 8., 0.),
            if title > 120. { 23. } else { 18. },
            self.ink,
            1,
        )
    }
    // The first control is navigation. Remaining controls follow the title,
    // or move below it in narrow windows without reducing their hit targets.
    fn toolbar(&mut self) {
        let Some(items) = self.data["actions"].as_array() else {
            return;
        };
        let n = items.len().saturating_sub(1);
        let columns = ((self.w / 48.) as usize).max(1);
        let stacked = self.w - 48. * (n as f32) < 150. && n > 0;
        let draft = self.label("kind") == "draft_head";
        let compact = draft && self.flag("open");
        let head = self.height(0, if draft { 20. } else { 30. });
        let detail = if draft && !self.label("detail").is_empty() {
            self.height(1, 16.) + 2.
        } else {
            0.
        };
        let minimum = if !draft {
            56.
        } else if compact {
            48.
        } else {
            64.
        };
        let height = (head + detail + if compact { 6. } else { 12. }).max(minimum);
        let end = if stacked {
            self.w
        } else {
            self.w - 48. * n as f32
        };
        self.frame.height = height
            + if stacked {
                n.div_ceil(columns) as f32 * 48.
            } else {
                0.
            };
        let leading = draft && self.flag("leading") && !compact && end >= 206.;
        let left = if leading { 100. } else { 50. };
        if leading {
            self.rect(
                Rect(50., height / 2. - 20., 40., 40.),
                20.,
                color(self.accent, 0.15),
            );
            self.frame.ops.push(Op::Text(
                "",
                [58., height / 2., 24., 24.],
                self.accent,
                0x20000,
            ));
        }
        self.local(
            0,
            self.label("title"),
            Rect(left, (height - detail) / 2., end - left - 4., 0.),
            if draft { 16. } else { 19. },
            self.ink,
            if draft { 13 } else { 2 << 4 | 1 },
        );
        if detail > 0. {
            let tint = if self.flag("error") {
                if self.flag("dark") {
                    0xffffa0af
                } else {
                    0xffac193d
                }
            } else if self.flag("connected") {
                self.accent
            } else {
                self.muted
            };
            self.local(
                1,
                self.label("detail"),
                Rect(left, (height + head) / 2. + 1., end - left - 4., 0.),
                12.,
                tint,
                8,
            );
        }
        if draft && compact && self.flag("busy") {
            self.track(self.frame.height - 4.)
        }
        for (index, item) in items.iter().enumerate() {
            let Some(role) = item[0].as_str() else {
                continue;
            };
            let (x, y) = if index == 0 {
                (0., height / 2.)
            } else if stacked {
                let first = (index - 1) / columns * columns;
                let right = (n - first).min(columns) - (index - 1 - first);
                (
                    self.w - 48. * right as f32,
                    height + (first / columns) as f32 * 48. + 24.,
                )
            } else {
                (self.w - 48. * (n - index + 1) as f32, height / 2.)
            };
            let Some((_, active)) = self.action_box(role, Rect(x, y - 24., 48., 48.)) else {
                continue;
            };
            let tint = if active {
                self.ink
            } else {
                color(self.muted, 0.45)
            };
            self.frame.ops.push(Op::Text(
                "",
                [x + 12., y, 24., 24.],
                tint,
                0x20000 | (index as i32 + 1),
            ));
        }
    }
    fn options(&mut self) {
        let Some(items) = self.data["actions"].as_array() else {
            return;
        };
        let row = |i| self.height(4 + i, 0.).max(32.) + 16.;
        let heights: Vec<_> = (0..items.len()).map(row).collect();
        self.plate(12. + heights.iter().sum::<f32>());
        let mut y = 6.;
        for (index, item) in items.iter().enumerate() {
            let Some(role) = item[0].as_str() else {
                continue;
            };
            let h = heights[index];
            let Some((_, active)) = self.action_box(role, Rect(6., y, self.w - 12., h)) else {
                continue;
            };
            let tint = if active {
                self.ink
            } else {
                color(self.muted, 0.55)
            };
            let mid = y + h / 2.;
            if role == "description" {
                self.rect(Rect(12., y, self.w - 24., 1.), 0., self.inner)
            }
            self.frame.ops.push(Op::Text(
                "",
                [16., mid, 22., 22.],
                tint,
                0x20000 | (index as i32 + 1),
            ));
            self.local_action(role, Rect(50., mid, self.w - 64., 0.), 14., tint, 0);
            y += h;
        }
    }
    fn chip(&mut self, role: &str, r: Rect, primary: bool) {
        self.rect(
            r,
            15.,
            if primary {
                color(self.accent, 0.2)
            } else {
                self.inner
            },
        );
        if let Some((_, enabled)) = self.action_box(role, r) {
            self.local_action(
                role,
                Rect(r.0 + 5., r.1 + r.3 * 0.5, r.2 - 10., 0.),
                14.,
                if enabled { self.accent } else { self.muted },
                3,
            )
        }
    }
    fn track(&mut self, y: f32) {
        let w = self.w - 32.;
        self.rect(Rect(16., y, w, 4.), 2., self.inner);
        let p = self.data["progress"].as_f64().unwrap_or(-1.) as f32;
        if p.is_finite() && p >= 0. {
            let progress = mix(
                self.old_progress.clamp(0., 1.),
                p.clamp(0., 1.),
                self.transition,
            );
            self.rect(Rect(16., y, w * progress, 4.), 2., self.accent)
        } else {
            let t = if self.phase < 0. {
                0.5
            } else {
                self.frame.animate = true;
                0.5 - 0.5 * (self.phase * std::f32::consts::TAU).cos()
            };
            self.rect(Rect(16. + w * 0.68 * t, y, w * 0.32, 4.), 2., self.accent)
        }
    }
    fn device(&mut self) {
        let w = self.w;
        let title_h = self.height(0, 22.);
        let detail_h = self.height(1, 17.);
        let side = if w < 270. || self.scale > 1.25 {
            14.
        } else {
            74.
        };
        let narrow = w < 220.;
        let header = (title_h + detail_h + 24.).max(76.);
        let header_end = header + if narrow { 48. } else { 0. };
        let head_w = if narrow { w } else { w - 96. };
        let mut body = header_end + 3.;
        let status = !self.label("status").is_empty();
        let tools: f32 = if self.action("retry").is_some() {
            2.
        } else if self.action("connect").is_some() {
            1.
        } else {
            0.
        };
        let button_width = (66. * self.scale).max(66.).min((w - 28.) / tools.max(1.));
        let stagger = tools == 2. && w < 136.;
        let chip_width = if stagger { w - 24. } else { button_width };
        let chip_h = 48_f32
            .max(self.action_height("retry", 0.) + 14.)
            .max(self.action_height("connect", 0.) + 14.);
        let stacked = status && w - tools * (button_width + 4.) < 195.;
        let hint = self.label("hint");
        let hint_h = if hint.is_empty() {
            0.
        } else {
            self.height(3, 17.) + 6.
        };
        let status_h = self.height(2, 18.);
        let band_h = if stacked {
            status_h + 8.
        } else {
            chip_h.max(status_h + 8.)
        };
        let band_y = body + 1.;
        if status {
            body += band_h + hint_h + 14.;
            if stacked {
                body += chip_h + 8. + if stagger { chip_h + 4. } else { 0. };
            }
        }

        let roles: Vec<_> = ["copy", "push", "files"]
            .into_iter()
            .filter(|key| self.action(key).is_some())
            .collect();
        let cols = if w < 290. || self.scale > 1.2 {
            1
        } else {
            roles.len().max(1)
        };
        let rows = roles.len().div_ceil(cols);
        let text_h = roles
            .iter()
            .fold(0_f32, |height, key| height.max(self.action_height(key, 0.)));
        let row_h = if cols == 1 {
            50_f32.max(text_h + 16.)
        } else {
            76_f32.max(50. + text_h)
        };
        let extra = if rows == 0 {
            0.
        } else {
            rows as f32 * (row_h + 8.) + if cols == 1 { 8. } else { 4. }
        };
        let expand = mix(
            self.previous,
            self.flag("open") as u8 as f32,
            self.transition,
        );
        self.plate(body + extra * expand + 5.);
        if side > 20. {
            self.rect(
                Rect(15., header / 2. - 22., 46., 46.),
                15.,
                color(self.accent, 0.16),
            );
            self.mark(
                if self.flag("relay") {
                    "cloud"
                } else {
                    "screen"
                },
                38.,
                header / 2. + 1.,
                self.accent,
            );
        }
        self.action_box("open", Rect(0., 0., head_w, header));
        let top = (header - title_h - detail_h - 4.) / 2.;
        self.local(
            0,
            self.label("title"),
            Rect(
                side,
                (top + title_h / 2.).floor(),
                (head_w - side - 28.).max(1.),
                0.,
            ),
            17.,
            self.ink,
            5,
        );
        self.local(
            1,
            self.label("detail"),
            Rect(
                side,
                top + title_h + 4. + detail_h / 2.,
                (head_w - side - 8.).max(1.),
                0.,
            ),
            12.,
            self.muted,
            8,
        );
        self.mark(
            "open",
            head_w - 13.,
            (top + title_h / 2.).floor() + 2.,
            self.muted,
        );
        let tools_y = if narrow { header + 24. } else { header / 2. };
        self.tool("text", w - 72., tools_y);
        self.tool("more", w - 24., tools_y);
        if self.flag("busy") {
            self.track(header_end - 3.)
        }
        if status {
            let c = if self.flag("connected") {
                self.connected
            } else {
                self.muted
            };
            let y = band_y + band_h / 2.;
            self.rect(Rect(19., y - 4., 8., 8.), 4., c);
            let avail = if stacked {
                w - 48.
            } else {
                w - 49. - (button_width + 4.) * tools
            };
            self.local(2, self.label("status"), Rect(35., y, avail, 0.), 13., c, 1);
            self.local(
                3,
                hint,
                Rect(19., band_y + band_h + hint_h / 2. + 3.5, w - 38., 0.),
                12.,
                self.muted,
                0,
            );
            let top = if stacked {
                band_y + band_h + hint_h + 8.
            } else {
                band_y + (band_h - chip_h) / 2.
            };
            if tools >= 1. {
                self.chip(
                    "connect",
                    Rect(w - 12. - chip_width, top, chip_width, chip_h),
                    true,
                )
            }
            if tools >= 2. {
                let r = if stagger {
                    Rect(12., top + chip_h + 4., chip_width, chip_h)
                } else {
                    Rect(w - 16. - chip_width * 2., top, chip_width, chip_h)
                };
                self.chip("retry", r, false)
            }
        }
        if roles.is_empty() || expand <= 0. {
            return;
        }
        let cell = (w - 24. - 8. * (cols - 1) as f32) / cols as f32;
        for (index, name) in roles.iter().enumerate() {
            let x = 12. + (index % cols) as f32 * (cell + 8.);
            let y = body + (index / cols) as f32 * (row_h + 8.);
            let r = Rect(x, y, cell, row_h);
            self.rect(r, 16., self.inner);
            let Some((_, _, enabled)) = self.action(name) else {
                continue;
            };
            if self.flag("open") && expand > 0.97 && r.1 + r.3 <= self.frame.height {
                self.action_box(name, r);
            }
            let tint = if enabled {
                self.accent
            } else {
                color(self.muted, 0.4)
            };
            let ink = if enabled { self.ink } else { self.muted };
            if cols == 1 {
                let indent = if cell >= 120. { 48. } else { 10. };
                if indent > 10. {
                    self.mark(name, x + 25., y + row_h / 2., tint);
                }
                self.local_action(
                    name,
                    Rect(x + indent, y + row_h / 2., cell - indent - 10., 0.),
                    14.,
                    ink,
                    1,
                );
            } else {
                self.mark(name, x + cell / 2., y + 23., tint);
                self.local_action(
                    name,
                    Rect(x + 3., y + (row_h + 32.) / 2., cell - 6., 0.),
                    13.,
                    ink,
                    3,
                );
            }
        }
    }
    fn segments(&mut self) {
        let Some(options) = self.data["actions"].as_array() else {
            return;
        };
        let count = options.len();
        if count == 0 {
            return;
        }
        let vertical = self.w < 65. * count as f32;
        let height = (0..count).fold(48_f32, |h, i| h.max(self.height(i + 4, 0.) + 16.));
        let step = if vertical {
            height.max(50.)
        } else {
            (self.w - 8.) / count as f32
        };
        let width = self.w - 8.;
        let bounds = |index: f32| {
            if vertical {
                Rect(4., 4. + step * index, width, step)
            } else {
                Rect(4. + step * index, 4., step, height)
            }
        };
        let target = self.data["selection"]
            .as_u64()
            .unwrap_or(0)
            .min(count as u64 - 1) as f32;
        let from = self.previous.clamp(0., count as f32 - 1.);
        self.plate(if vertical {
            8. + step * count as f32
        } else {
            8. + height
        });
        self.rect(
            bounds(mix(from, target, self.transition)).inset(1.),
            16.,
            color(self.accent, 0.25),
        );
        for (i, option) in options.iter().enumerate() {
            let Some(role) = option[0].as_str() else {
                continue;
            };
            let r = bounds(i as f32);
            let Some((title, enabled)) = self.action_box(role, r) else {
                continue;
            };
            let selected = i as f32 == target;
            let tint = if !enabled {
                color(self.muted, 0.65)
            } else if selected {
                self.accent
            } else {
                self.ink
            };
            self.local(
                4 + i,
                title,
                Rect(r.0 + 3., r.1 + r.3 * 0.5, r.2 - 6., 0.),
                13.,
                tint,
                if selected { 3 } else { 2 },
            );
        }
    }
    fn commands(&mut self) {
        let Some(rows) = self.data["actions"].as_array() else {
            return;
        };
        let a = self.height(0, 22.);
        let b = self.height(1, 17.);
        let header = (a + b + 24.).max(76.);
        let row_h = |i: usize| 54_f32.max(self.height(4 + i, 0.) + 18.);
        let heights: Vec<_> = (0..rows.len()).map(row_h).collect();
        self.plate(header + 14. + heights.iter().sum::<f32>());
        let side = if self.w > 200. { 56. } else { 12. };
        if side > 20. {
            self.mark(
                if self.flag("relay") {
                    "cloud"
                } else {
                    "screen"
                },
                32.,
                header / 2.,
                self.accent,
            );
        }
        self.local(
            0,
            self.label("title"),
            Rect(side, (header - b - 4.) / 2., self.w - side - 16., 0.),
            17.,
            self.ink,
            1,
        );
        self.local(
            1,
            self.label("detail"),
            Rect(side, (header + a + 4.) / 2., self.w - side - 16., 0.),
            12.,
            self.muted,
            8,
        );
        self.rect(Rect(16., header, self.w - 32., 1.), 0., self.inner);
        let mut y = header + 4.;
        for (action, height) in rows.iter().zip(heights) {
            let Some(role) = action[0].as_str() else {
                continue;
            };
            let Some((_, enabled)) = self.action_box(role, Rect(8., y, self.w - 16., height))
            else {
                continue;
            };
            let ink = if !enabled {
                self.muted
            } else if role == "delete" {
                if self.ink == 0xfff3f5ff {
                    0xffffa0af
                } else {
                    0xffac193d
                }
            } else {
                self.ink
            };
            let mid = y + height / 2.;
            self.mark(
                role,
                32.,
                mid,
                if enabled && role != "delete" {
                    self.accent
                } else {
                    ink
                },
            );
            self.local_action(role, Rect(56., mid, self.w - 76., 0.), 15., ink, 0);
            y += height;
        }
    }
    fn row(&mut self, kind: &str) {
        let toggle = kind == "toggle";
        let check = kind == "check";
        let progress = kind == "progress";
        let title = self.label("title");
        let subtitle = self.label("detail");
        let hint = self.label("hint");
        if progress {
            let head = self.height(0, 22.);
            let detail = if subtitle.is_empty() {
                0.
            } else {
                self.height(1, 18.) + 5.
            };
            let tail = if hint.is_empty() {
                0.
            } else {
                self.height(3, 18.) + 5.
            };
            let height = (head + detail + tail + 42.).max(if hint.is_empty() { 94. } else { 115. });
            self.plate(height);
            let text_w = (self.w - 72.).max(1.);
            let first = (height - head - detail - tail - 19.) / 2.;
            self.local(
                0,
                title,
                Rect(18., first + head / 2., text_w, 0.),
                15.,
                self.ink,
                9,
            );
            self.local(
                1,
                subtitle,
                Rect(18., first + head + detail / 2. + 1.5, text_w, 0.),
                12.,
                self.muted,
                0,
            );
            self.local(
                3,
                hint,
                Rect(18., first + head + detail + tail / 2. + 1.5, text_w, 0.),
                12.,
                self.accent,
                1,
            );
            self.tool("cancel", self.w - 28., height * 0.5 - 4.);
            self.track(height - 10.);
            return;
        }
        let read_only = kind == "row" && self.action("main").is_none();
        let enabled = read_only || self.action("main").is_some_and(|x| x.2);
        let reset = self.action("reset").is_some();
        let title_h = self.height(0, 22.);
        let detail_h = if subtitle.is_empty() {
            0.
        } else {
            self.height(1, 18.) + 6.
        };
        let reset_h = self.action_height("reset", 0.) + 16.;
        let stacked = reset && self.w < 211.;
        let info = self.action("info").is_some();
        let switch_below = toggle && info && self.w < 205.;
        let h = (title_h + detail_h + 20.)
            .max(if subtitle.is_empty() { 62. } else { 78. })
            .max(if stacked { 0. } else { reset_h + 10. });
        let total = if switch_below {
            h + 44.
        } else if stacked {
            h + reset_h.max(48.) + 10.
        } else {
            h
        };
        self.plate(total);
        let leading = self.flag("leading") && (info || self.w >= 220.);
        let start = if leading { 54. } else { 18. };
        let end = if stacked || switch_below || read_only {
            18.
        } else if reset {
            88.
        } else if toggle {
            72.
        } else {
            54.
        };
        let y = (h - detail_h) / 2.;
        let text_w = (self.w - start - end).max(1.);
        if leading {
            // The host caches the Rust vector path once per symbol.
            self.frame.ops.push(Op::Text(
                "",
                [13., h * 0.5, 24., 24.],
                if enabled || info {
                    self.accent
                } else {
                    self.muted
                },
                0x20000,
            ));
        }
        self.local(
            0,
            title,
            Rect(start, y, text_w, 0.),
            15.,
            if !enabled { self.muted } else { self.ink },
            1,
        );
        self.local(
            1,
            subtitle,
            Rect(start, y + (title_h + detail_h + 6.) / 2., text_w, 0.),
            12.,
            if self.flag("error") {
                if self.flag("dark") {
                    0xffffa0af
                } else {
                    0xffac193d
                }
            } else if self.flag("connected") {
                self.connected
            } else {
                self.muted
            },
            0,
        );
        let active_width = if reset && !stacked {
            self.w - 84.
        } else {
            self.w
        };
        let inset = if info { 50. } else { 0. };
        if info {
            self.action_box("info", Rect(0., 0., inset, h));
        }
        self.action_box(
            "main",
            Rect(
                inset,
                0.,
                active_width - inset,
                if switch_below { total } else { h },
            ),
        );
        if stacked {
            self.chip("reset", Rect(10., h, self.w - 20., reset_h.max(48.)), true)
        } else if reset {
            let chip_h = reset_h.max(48.);
            self.chip(
                "reset",
                Rect(self.w - 80., (h - chip_h) / 2., 70., chip_h),
                true,
            )
        } else if switch_below {
            self.switch(self.w - 38., h + 21., enabled)
        } else if toggle {
            self.switch(self.w - 38., h * 0.5, enabled)
        } else if check {
            let x = self.w - 29.;
            let y = h / 2.;
            let t = mix(
                self.previous,
                self.flag("open") as u8 as f32,
                self.transition,
            );
            let ink = if enabled { self.accent } else { self.muted };
            let r = Rect(x - 11., y - 11., 22., 22.);
            self.rect(r, 6., self.muted);
            self.rect(r.inset(2.), 4., self.card);
            if t > 0. {
                self.rect(r, 6., color(ink, t));
                let stroke = color(self.on_accent(), t);
                self.line(x - 6., y, x - 2., y + 4., 2., stroke);
                self.line(x - 2., y + 4., x + 6., y - 5., 2., stroke);
            }
        } else if !read_only {
            self.mark("next", self.w - 24., h * 0.5, self.muted)
        }
    }
    fn switch(&mut self, x: f32, y: f32, enabled: bool) {
        let t = mix(
            self.previous,
            self.flag("open") as u8 as f32,
            self.transition,
        );
        let tint = if enabled { self.accent } else { self.muted };
        self.rect(
            Rect(x - 23., y - 13., 46., 26.),
            13.,
            color(tint, 0.25 + 0.68 * t),
        );
        self.rect(Rect(x - 20. + 20. * t, y - 10., 20., 20.), 10., 0xfff8f9ff)
    }
    fn action_grid(&mut self, compact: bool) {
        let Some(items) = self.data["actions"].as_array() else {
            return;
        };
        if items.is_empty() {
            return;
        }
        let label = self.data["labelWidth"].as_u64().unwrap_or_default() as f32;
        let cols =
            if compact || self.w < 310. || self.scale > 1.15 || self.w < 2. * (label + 24.) + 8. {
                1
            } else {
                items.len().min(2)
            };
        let cell = (self.w - 8. * (cols - 1) as f32) / cols as f32;
        let mut top = 0.;
        let mut row_h = 0.;
        for (i, row) in items.iter().enumerate() {
            let Some(name) = row[0].as_str() else {
                continue;
            };
            if i % cols == 0 {
                top = if i == 0 { 0. } else { self.frame.height + 8. };
                row_h = (i..(i + cols).min(items.len()))
                    .fold(50_f32, |h, j| h.max(self.height(4 + j, 0.) + 18.));
                self.frame.height = top + row_h;
            }
            let x = (i % cols) as f32 * (cell + 8.);
            let last = i + 1 == items.len() && i % cols == 0;
            let w = if last { self.w } else { cell };
            let r = Rect(x, top, w, row_h);
            let enabled = row[2].as_bool() == Some(true);
            let primary = name == "filled";
            let fg = if !enabled {
                self.muted
            } else if primary {
                self.on_accent()
            } else if name == "delete" {
                if self.ink == 0xfff3f5ff {
                    0xffffa0af
                } else {
                    0xffac193d
                }
            } else {
                self.accent
            };
            if primary || name != "plain" {
                self.rect(
                    r,
                    16.,
                    if primary && enabled {
                        self.accent
                    } else {
                        self.inner
                    },
                );
            }
            if enabled {
                self.frame.targets.push((r, i as i32 + 1));
                if self.pressed == i as i32 + 1 && self.strength > 0. {
                    self.rect(r.inset(1.), 15., color(fg, 0.16 * self.strength));
                }
            } else if self.flag("shaped") {
                self.frame.disabled.push((r, i as i32 + 1));
            }
            self.local(
                4 + i,
                row[1].as_str().unwrap_or(""),
                Rect(x + 5., top + row_h / 2., w - 10., 0.),
                14.,
                fg,
                3,
            );
        }
    }
    fn connection(&mut self) {
        let Some(rows) = self.data["actions"].as_array() else {
            return;
        };
        if rows.is_empty() {
            return;
        }
        let tail = 4 + rows.len();
        let heights: Vec<_> = (0..rows.len())
            .map(|i| {
                let head = self.height(4 + i, 22.);
                let line = self.height(tail + i, 18.);
                (head, line, (head + line + 24.).max(72.))
            })
            .collect();
        self.plate(8. + heights.iter().map(|v| v.2).sum::<f32>());
        let mut y = 4.;
        for (i, row) in rows.iter().enumerate() {
            let Some(role) = row[0].as_str() else {
                continue;
            };
            let (head, line, h) = heights[i];
            let mid = y + h / 2.;
            let left = if self.w >= 295. { 54. } else { 16. };
            self.action_box(role, Rect(4., y, self.w - 8., h));
            if left > 16. {
                self.mark(role, 28., mid, self.accent)
            }
            self.local(
                4 + i,
                row[1].as_str().unwrap_or(""),
                Rect(left, mid - (line + 6.) / 2., self.w - left - 42., 0.),
                15.,
                self.ink,
                1,
            );
            self.local(
                tail + i,
                self.data["fields"][i].as_str().unwrap_or(""),
                Rect(left, mid + (head + 6.) / 2., self.w - left - 42., 0.),
                13.,
                self.muted,
                4,
            );
            self.mark("next", self.w - 22., mid, self.muted);
            y += h;
            if i + 1 < rows.len() {
                self.rect(Rect(left, y - 1., self.w - left - 12., 1.), 0., self.inner)
            }
        }
    }
    fn on_accent(&self) -> u32 {
        if self.ink == 0xfff3f5ff {
            0xff151a30
        } else {
            0xffffffff
        }
    }
    fn draw(mut self) -> Frame<'a> {
        match self.label("kind") {
            "toolbar" | "draft_head" => self.toolbar(),
            "draft_send" => self.draft_send(),
            "options" => self.options(),
            "prompt" => {
                let title = if self.label("title").is_empty() {
                    0.
                } else {
                    self.height(0, 28.)
                };
                let body = if self.label("detail").is_empty() {
                    0.
                } else {
                    self.height(1, 22.)
                };
                let gap = if title > 0. && body > 0. { 12. } else { 0. };
                self.frame.height = (title + gap + body + 8.).max(1.);
                self.local(
                    0,
                    self.label("title"),
                    Rect(0., 4. + title / 2., self.w, 0.),
                    21.,
                    self.ink,
                    1,
                );
                self.local(
                    1,
                    self.label("detail"),
                    Rect(0., 4. + title + gap + body / 2., self.w, 0.),
                    15.,
                    self.muted,
                    0,
                );
            }
            "log_event" | "log_stats" | "log_strip" | "summary" => self.diagnostic(),
            "notice" | "title_notice" | "result_copy" | "result_failure" => self.feedback(),
            "connection" => self.connection(),
            "actions" => self.action_grid(false),
            "action" => self.action_grid(true),
            "header" => self.header(),
            "home_menu" => self.home_menu(),
            "empty" | "home_error" | "history_empty" | "history_filter" | "history_error"
            | "sync_empty" => self.status(),
            "history_date" | "history_pinned" => self.history_section(),
            "commands" => self.commands(),
            "segments" => self.segments(),
            "button" => {
                self.frame.height = 54.;
                let r = Rect(0., 0., self.w, 54.);
                let enabled = self.action("main").is_some_and(|x| x.2);
                self.rect(r, 18., if enabled { self.accent } else { self.inner });
                self.action_box("main", r);
                self.text(
                    self.label("title"),
                    8.,
                    27.,
                    self.w - 16.,
                    15.,
                    if enabled {
                        self.on_accent()
                    } else {
                        self.muted
                    },
                    3,
                );
            }
            "tool" => {
                self.frame.height = 48.;
                if let Some(role) = self.data["actions"][0][0].as_str() {
                    self.tool(role, self.w * 0.5, 24.)
                }
            }
            "device" => self.device(),
            "switch" => {
                self.frame.height = 48.;
                self.action_box("main", Rect(0., 0., self.w, 48.));
                self.switch(self.w * 0.5, 24., self.flag("enabled"))
            }
            "progress" | "toggle" | "check" | "row" => self.row(self.label("kind")),
            "plus" => {
                self.frame.height = 58.;
                self.rect(Rect(1., 1., self.w - 2., 56.), 19., self.accent);
                self.action_box("add", Rect(0., 0., self.w, 58.));
                self.mark("add", self.w / 2., 29., self.on_accent())
            }
            _ => (),
        }
        self.frame
    }
}

// width, scale, elapsed since a value changed, previous toggle, pressed action,
// time since release, previous progress and busy phase. Negative times disable motion.
fn layout<'a>(data: &'a Value, m: &[f32; 8]) -> Frame<'a> {
    let dark = data["dark"].as_bool().unwrap_or(true);
    let accent = data["accent"].as_i64().map(|x| x as u32).unwrap_or(0);
    let transition = ease(m[2]);
    let strength = if m[5] < 0. { 1. } else { 1. - ease(m[5]) };
    let mut frame = Panel {
        data,
        w: m[0].max(48.),
        scale: m[1].clamp(0.9, 1.5),
        ink: if dark { 0xfff3f5ff } else { 0xff18243d },
        muted: if dark { 0xffa6afc4 } else { 0xff526181 },
        card: if dark { 0xf5222633 } else { 0xf5f9faff },
        edge: if dark { 0x55aebbe0 } else { 0xaacbd3ea },
        inner: if dark { 0x15c5cdff } else { 0x11455dc8 },
        accent: if accent != 0 {
            accent
        } else if dark {
            BLUE
        } else {
            0xff4656be
        },
        connected: if dark { MINT } else { 0xff00765d },
        pressed: m[4] as i32,
        strength,
        transition,
        previous: m[3],
        old_progress: m[6],
        phase: m[7],
        frame: Frame {
            height: 0.,
            animate: transition < 1. || (m[5] >= 0. && strength > 0.),
            targets: vec![],
            disabled: vec![],
            ops: vec![],
        },
    }
    .draw();
    if data["rtl"].as_bool() == Some(true) {
        frame.mirror(m[0].max(48.));
    }
    frame
}

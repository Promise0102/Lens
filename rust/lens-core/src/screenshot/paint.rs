//! The same short-lived primitive stream paints the overlay and vector marks.
//! Native code only executes GDI+ / DirectWrite calls on the supplied target.
use super::*;
use std::ffi::c_void;
#[repr(C)]
#[derive(Clone, Copy)]
struct FloatPoint {
    x: f32,
    y: f32,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct BoxF {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}
fn area(x: f32, y: f32, w: f32, h: f32) -> BoxF {
    BoxF { x, y, w, h }
}
impl From<Rect> for BoxF {
    fn from(r: Rect) -> Self {
        area(r.left as f32, r.top as f32, r.w() as f32, r.h() as f32)
    }
}
#[repr(C)]
struct Draw {
    kind: i32,
    argb: u32,
    bounds: BoxF,
    size: f32,
    code: i32,
    points: View<FloatPoint>,
    text: View<u16>,
}
#[repr(C)]
struct Canvas {
    context: *mut c_void,
    emit: extern "C" fn(*mut c_void, &Draw) -> bool,
}
const BACK: i32 = 0;
const BORDER: i32 = 1;
const OVAL: i32 = 2;
const BOX: i32 = 3;
const DISK: i32 = 4;
const LINE: i32 = 5;
const ICON: i32 = 6;
const LABEL: i32 = 7;
const FONT: i32 = 8;
const CURVE: i32 = 9;
const POLYGON: i32 = 10;
const SHAFT: i32 = 11;
const INK: u32 = 0xff111111;
const ACTIVE: u32 = 0xffdcecfb;
impl Canvas {
    fn draw(&self, kind: i32, argb: u32, bounds: impl Into<BoxF>, size: f32, code: i32) {
        (self.emit)(
            self.context,
            &Draw {
                kind,
                argb,
                bounds: bounds.into(),
                size,
                code,
                points: (&[][..]).into(),
                text: (&[][..]).into(),
            },
        );
    }
    fn text(&self, b: Rect, size: f32, argb: u32, text: &str) {
        self.label(b, size, argb, text, LABEL, 0);
    }
    fn label(&self, b: Rect, size: f32, argb: u32, text: &str, kind: i32, code: i32) {
        let text = text.encode_utf16().collect::<Vec<_>>();
        (self.emit)(
            self.context,
            &Draw {
                kind,
                argb,
                bounds: b.into(),
                size,
                code,
                points: (&[][..]).into(),
                text: text.as_slice().into(),
            },
        );
    }
    fn path(&self, kind: i32, argb: u32, size: f32, points: &[FloatPoint]) {
        (self.emit)(
            self.context,
            &Draw {
                kind,
                argb,
                bounds: EMPTY.into(),
                size,
                code: 0,
                points: points.into(),
                text: (&[][..]).into(),
            },
        );
    }
    fn panel(&self, r: Rect) {
        self.draw(BACK, 0xff000000 | CONTROLS.background, r, 0., 0);
        self.draw(BORDER, 0xff6f9abe, r, 1., 0)
    }
    fn arrow(&self, s: Style, start: Point, end: Point) {
        let color = s.color | 0xff000000;
        let dx = end.x as f64 - start.x as f64;
        let dy = end.y as f64 - start.y as f64;
        let d = dx.hypot(dy);
        if s.variant == 3 && d > 0. {
            let (ux, uy) = (dx / d, dy / d);
            let path = s.tapered(d).map(|(along, across)| FloatPoint {
                x: (start.x as f64 + ux * along - uy * across) as f32,
                y: (start.y as f64 + uy * along + ux * across) as f32,
            });
            self.path(POLYGON, color, 0., &path);
            return;
        }
        let angle = dy.atan2(dx);
        let reverse = angle + std::f64::consts::PI;
        let offset = |p: Point, dir: f64, length: f64| FloatPoint {
            x: (p.x as f64 - length * dir.cos()) as f32,
            y: (p.y as f64 - length * dir.sin()) as f32,
        };
        let head = |p, dir: f64| {
            self.path(
                POLYGON,
                color,
                0.,
                &[
                    offset(p, dir, 0.),
                    offset(p, dir - 0.45, s.head()),
                    offset(p, dir + 0.45, s.head()),
                ],
            )
        };
        let inset = if matches!(s.variant, 0 | 2) {
            s.head() * 0.45_f64.cos()
        } else {
            0.
        };
        let a = offset(start, reverse, if s.variant == 2 { inset } else { 0. });
        let b = offset(end, angle, inset);
        self.draw(SHAFT, color, area(a.x, a.y, b.x, b.y), s.width as f32, 0);
        if matches!(s.variant, 0 | 2) {
            head(end, angle)
        }
        if s.variant == 2 {
            head(start, reverse)
        }
    }
    fn option(&self, e: &Editor, b: OptionButton) {
        let (i, r) = (b.id, b.area);
        let s = e.style;
        let ui = e.layout.ui;
        let x = (r.left + r.right) as f32 * 0.5;
        let y = (r.top + r.bottom) as f32 * 0.5;
        let fill = |color| self.draw(BACK, color, r, 0., 0);
        let center = |d: f32| area(x - d, y - d, d * 2., d * 2.);
        match i {
            20..=44 => {
                let custom = i == 44;
                let color = if custom {
                    s.color
                } else {
                    COLORS[(i - 20) as usize]
                };
                fill(0xff000000 | color);
                self.draw(
                    BORDER,
                    if custom {
                        0xff555555
                    } else if s.color == color {
                        0xff2184ee
                    } else {
                        0xff999999
                    },
                    r,
                    1.,
                    0,
                )
            }
            0 => {
                fill(ACTIVE);
                let n = e.stroke();
                if e.brush_tool() || n > 8 {
                    self.text(
                        rect(r.left + 3, r.top + 5, r.right, r.bottom),
                        12. * ui,
                        INK,
                        &n.to_string(),
                    )
                } else {
                    self.draw(DISK, INK, center((n as f32 * 0.5).max(1.5)), 0., 0)
                }
            }
            7..=9 => {
                if [s.bold, s.italic, s.outline][(i - 7) as usize] {
                    fill(ACTIVE)
                }
                let (glyph, style) = match i {
                    7 => ("B", 1),
                    8 => ("I", 2),
                    _ => ("A", 0),
                };
                self.label(r, 18. * ui, INK, glyph, FONT, style)
            }
            2..=5 | 10..=13 => {
                let v = if i >= 10 {
                    VARIANTS[(i - 10) as usize]
                } else {
                    i - 2
                };
                if s.variant == v {
                    fill(ACTIVE)
                }
                let d = 7. * ui;
                if i < 10 {
                    self.draw([BORDER, OVAL, BOX, DISK][v as usize], INK, center(d), ui, 0)
                } else {
                    if v >= 2 {
                        self.draw(OVAL, INK, center(d + 2.), ui, 0)
                    }
                    if v % 2 == 0 {
                        self.draw(ICON, INK, center(d), 0., 4)
                    } else {
                        for j in 0..4 {
                            let y = y - d + j as f32 * 4. * ui;
                            self.draw(LINE, INK, area(x - d, y, x + d, y), ui, 0)
                        }
                    }
                }
            }
            _ => (),
        }
    }
    fn toolbar(&self, e: &Editor, dirty: Rect) {
        let layout = &e.layout;
        let ui = layout.ui;
        let visible = |r: Rect| r.valid() && !dirty.intersect(r).empty();
        if visible(layout.toolbar) {
            self.panel(layout.toolbar);
            for i in [7, 9] {
                let a = layout.buttons[i - 1];
                let b = layout.buttons[i];
                if b.top == a.top && b.left > a.right {
                    let x = (b.left + a.right) as f32 * 0.5;
                    self.draw(
                        LINE,
                        0xffc2c2c2,
                        area(x, b.top as f32 + 8. * ui, x, b.bottom as f32 - 8. * ui),
                        1.,
                        0,
                    )
                }
            }
            for (index, r) in layout.buttons.into_iter().enumerate() {
                let i = index as i32;
                let selected = i < 7 && e.style.tool == i + 1;
                if selected || e.hover == i {
                    self.draw(BACK, if selected { ACTIVE } else { 0xffe3effb }, r, 0., 0)
                }
                let disabled = i == 7 && !e.history.can_undo() || i == 8 && !e.history.can_redo();
                let w = r.w() as f32;
                let h = r.h() as f32;
                let icon = (20. * e.scale).min(w * 0.6);
                self.draw(
                    ICON,
                    if disabled { 0x64111111 } else { INK },
                    area(
                        r.left as f32 + (w - icon) / 2.,
                        r.top as f32 + (h - icon) / 2.,
                        icon,
                        icon,
                    ),
                    0.,
                    i,
                )
            }
        }
        if visible(layout.options) {
            self.panel(layout.options);
            for &b in layout.options() {
                self.option(e, b)
            }
            let r = layout.strength;
            if e.style.tool == MOSAIC && r.valid() {
                self.text(
                    rect(r.right - (26. * ui) as i32, r.top + 5, r.right, r.bottom),
                    12. * ui,
                    0xff333333,
                    &e.strength.to_string(),
                )
            }
        }
        if visible(layout.popup) {
            self.panel(layout.popup)
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_shot_vector(a: Mark, c: Canvas) {
    let p = a.points.slice();
    if p.is_empty() {
        return;
    }
    let s = a.style;
    let color = s.color & 0xffffff
        | if s.tool == MARKER {
            0x55000000
        } else {
            0xff000000
        };
    let width = s.width as f32 * if s.tool == MARKER { 5. } else { 1. };
    let first = p[0];
    let last = p[p.len() - 1];
    match s.tool {
        SHAPE => {
            let kind = match s.variant {
                1 => OVAL,
                2 => BOX,
                3 => DISK,
                _ => BORDER,
            };
            c.draw(kind, color, normalize(first, last), width, 1)
        }
        ARROW => c.arrow(s, first, last),
        PEN | MARKER if p.len() == 1 => c.draw(
            DISK,
            color,
            area(
                first.x as f32 - width / 2.,
                first.y as f32 - width / 2.,
                width,
                width,
            ),
            0.,
            0,
        ),
        PEN | MARKER => {
            let mut path = Vec::with_capacity(p.len());
            for (i, &q) in p.iter().enumerate() {
                path.push(if i == 0 || i + 1 == p.len() {
                    FloatPoint {
                        x: q.x as f32,
                        y: q.y as f32,
                    }
                } else {
                    let (l, r) = (p[i - 1], p[i + 1]);
                    FloatPoint {
                        x: (l.x as f32 + 2. * q.x as f32 + r.x as f32) * 0.25,
                        y: (l.y as f32 + 2. * q.y as f32 + r.y as f32) * 0.25,
                    }
                })
            }
            c.path(CURVE, color, width, &path)
        }
        _ => (),
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_shot_overlay(e: &Editor, dirty: Rect, c: Canvas) {
    let s = e.selection;
    let scale = e.scale;
    if s.valid() {
        c.draw(BORDER, 0xff20a9ef, s, (1.5 * scale).max(1.5), 0);
        let r = ((4. * scale) as i32).max(3);
        for p in s.handles() {
            let b = xywh(p.x - r, p.y - r, r * 2, r * 2);
            c.draw(DISK, 0xff20a9ef, b, 0., 0);
            c.draw(OVAL, 0xffffffff, b, 1.5 * scale, 0)
        }
        let label = format!("{} x {} px", s.w(), s.h());
        let w = e
            .bounds
            .w()
            .min(((label.len() as f32 * 8. + 12.) * scale) as i32);
        let h = (27. * scale) as i32;
        let x = s.left.min(e.bounds.right - w).max(0);
        let y = if s.top >= h + 8 {
            s.top - h - 8
        } else {
            s.top + 8
        };
        c.draw(BACK, 0xe1191b1e, xywh(x, y, w, h), 0., 0);
        c.text(
            rect(x + 5, y + 2, x + w, y + h),
            14. * scale,
            0xffffffff,
            &label,
        );
        if !e.moving() {
            c.toolbar(e, dirty)
        }
    }
    if !e.error.is_empty() {
        let y = if s.valid() {
            (e.bounds.bottom - 35).min(e.layout.toolbar.bottom + 8)
        } else {
            20
        };
        let right = e.bounds.right.min(420);
        c.draw(BACK, 0xff222222, rect(20, y, right, y + 30), 0., 0);
        c.text(rect(25, y + 3, right, y + 30), 14., 0xffffffff, e.error)
    }
}

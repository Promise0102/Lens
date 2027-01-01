//! Build the visible Dock and launchpad from borrowed icons and text.
//! Commands are submitted immediately so Direct2D keeps its device/bitmap caches.
#![allow(clippy::too_many_arguments)]
use super::{
    View,
    launch::{Launch, lens_launchpad_icon},
    layout::{Grid, Rect, lens_launchpad_cell, rect},
};
use std::ffi::c_void;
type Text = View<u16>;
const WHITE: u32 = 0xffffff;
const ACCENT: u32 = 0x9ee5ff;
#[repr(C)]
pub struct Canvas {
    context: *mut c_void,
    send: extern "C" fn(*mut c_void, &Command) -> f32,
}
#[repr(u32)]
#[derive(Clone, Copy, Default, PartialEq)]
enum Op {
    #[default]
    Round,
    Ellipse,
    Line,
    Ring,
    Dashed,
    Bitmap,
    Frame,
    Text,
    Measure,
    Bind,
}
#[repr(C)]
struct Command {
    op: Op,
    area: Rect,
    color: u32,
    alpha: f32,
    size: f32,
    extra: f32,
    slot: u32,
    text: Text,
}
impl Default for Command {
    fn default() -> Self {
        Self {
            op: Op::Round,
            area: Rect::default(),
            color: WHITE,
            alpha: 1.,
            size: 0.,
            extra: 0.,
            slot: 0,
            text: Text {
                data: std::ptr::null(),
                len: 0,
            },
        }
    }
}
fn text_view(s: &[u16]) -> Text {
    Text {
        data: s.as_ptr(),
        len: s.len(),
    }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}
impl Canvas {
    fn draw(&self, cmd: Command) -> f32 {
        (self.send)(self.context, &cmd)
    }
    fn round(&self, area: Rect, size: f32, color: u32, alpha: f32) {
        self.draw(Command {
            area,
            size,
            color,
            alpha,
            ..Command::default()
        });
    }
    fn ellipse(&self, area: Rect, color: u32, alpha: f32) {
        self.draw(Command {
            op: Op::Ellipse,
            area,
            color,
            alpha,
            ..Command::default()
        });
    }
    fn line(&self, x: f32, y: f32, x2: f32, y2: f32, color: u32, alpha: f32, size: f32) {
        self.draw(Command {
            op: Op::Line,
            area: rect(x, y, x2, y2),
            color,
            alpha,
            size,
            ..Command::default()
        });
    }
    fn image(&self, slot: u32, area: Rect, alpha: f32, radius: f32) -> bool {
        self.draw(Command {
            op: Op::Bitmap,
            slot,
            area,
            alpha,
            size: radius,
            ..Command::default()
        }) != 0.
    }
    fn frame(&self, slot: u32, area: Rect, alpha: f32) -> bool {
        self.draw(Command {
            op: Op::Frame,
            slot,
            area,
            alpha,
            ..Command::default()
        }) != 0.
    }
    fn label(&self, text: Text, area: Rect, size: f32, color: u32, alpha: f32, center: bool) {
        self.draw(Command {
            op: Op::Text,
            text,
            area,
            size,
            color,
            alpha,
            slot: center as u32,
            ..Command::default()
        });
    }
    fn measure(&self, text: Text, size: f32) -> f32 {
        self.draw(Command {
            op: Op::Measure,
            text,
            size,
            ..Command::default()
        })
    }
    fn glyph(&self, kind: i32, r: Rect) {
        match kind {
            0 => {
                let cell = r.w * 0.2;
                let gap = (r.w - 3. * cell) / 4.;
                for y in 0..3 {
                    for x in 0..3 {
                        self.round(
                            rect(
                                r.x + gap + x as f32 * (cell + gap),
                                r.y + gap + y as f32 * (cell + gap),
                                cell,
                                cell,
                            ),
                            cell * 0.3,
                            WHITE,
                            0.92,
                        );
                    }
                }
            }
            8 => {
                let tile = r.w * 0.374;
                let gap = r.w * 0.035;
                let inset = (r.w - 2. * tile - gap) / 2.;
                for (i, color) in [0x32b9f4, 0x169de8, 0x168ee0, 0x0878d5]
                    .into_iter()
                    .enumerate()
                {
                    self.round(
                        rect(
                            r.x + inset + (i % 2) as f32 * (tile + gap),
                            r.y + inset + (i / 2) as f32 * (tile + gap),
                            tile,
                            tile,
                        ),
                        0.,
                        color,
                        1.,
                    );
                }
            }
            7 => {
                let w = r.w * 0.74;
                let track = r.w * 0.23;
                let x = r.x + (r.w - w) / 2.;
                let knob = track * 0.72;
                let inset = (track - knob) / 2.;
                for (x0, y) in [(x, r.y + r.h * 0.2), (x + w - track, r.y + r.h * 0.57)] {
                    self.round(rect(x, y, w, track), track / 2., WHITE, 0.92);
                    self.ellipse(rect(x0 + inset, y + inset, knob, knob), 0x1b1c20, 0.85);
                }
            }
            9 => {
                let x = r.x + r.w / 2.;
                let y = r.y + r.h / 2.;
                let u = r.w * 0.055;
                for i in -1..=1 {
                    self.ellipse(
                        rect(x + i as f32 * 4. * u - u, y - 4. * u, 2. * u, 2. * u),
                        WHITE,
                        0.92,
                    );
                }
                self.line(x - 4. * u, y + u, x, y + 4. * u, WHITE, 0.92, 1.6 * u);
                self.line(x, y + 4. * u, x + 4. * u, y + u, WHITE, 0.92, 1.6 * u);
            }
            _ => {}
        }
    }
}
#[repr(C)]
#[derive(Default)]
pub struct Item {
    kind: i32,
    art: Rect,
    mirror: Rect,
    dot: Rect,
    thumbnail: Rect,
    press: f32,
    running: f32,
    settle: f32,
    reflection: f32,
    count: u32,
    dragged: bool,
    reduced: bool,
    hover: bool,
    pulse: bool,
    collection_target: bool,
    frosted: bool,
    has_thumbnail: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_paint(c: &Canvas, item: &Item) {
    let mut r = item.art;
    let size = r.w;
    if item.kind == 4 {
        c.line(r.x, r.y, r.x + r.w, r.y + r.h, WHITE, 0.7, 2.);
        return;
    }
    if !item.dragged && item.press > 0. && !item.reduced {
        r = r.pad(-size * 0.038 * item.press);
    }
    if item.hover || item.pulse {
        let settle = if item.pulse { item.settle } else { 0. };
        let alpha = if item.hover {
            1.
        } else if item.reduced {
            0.9
        } else {
            1. - settle
        };
        let target = r.pad(
            4. + if item.pulse && !item.reduced {
                2. * settle
            } else {
                0.
            },
        );
        c.round(target, 12., 0x102733, 0.64 * alpha);
        c.draw(Command {
            op: Op::Dashed,
            area: target,
            size: 12.,
            color: ACCENT,
            alpha: 0.98 * alpha,
            extra: 1.6,
            ..Command::default()
        });
        if !item.reduced && settle > 0. {
            r = r.pad(-4.5 * (settle * std::f32::consts::TAU).sin() * (1. - settle));
        }
    }
    if item.has_thumbnail {
        let t = item.thumbnail;
        c.image(1, t, 1., 0.);
        let badge = size * 0.44;
        c.image(
            0,
            rect(
                t.x + t.w - badge * 0.78,
                t.y + t.h - badge * 0.86,
                badge,
                badge,
            ),
            1.,
            0.,
        );
        return;
    }
    match item.kind {
        0 | 7 | 8 | 9 => {
            if item.kind == 8 || !c.image(0, r, 1., 0.) {
                c.glyph(item.kind, r);
            }
        }
        5 => {
            c.round(
                r,
                size * 0.22,
                WHITE,
                if item.collection_target {
                    0.28
                } else if item.frosted {
                    0.16
                } else {
                    0.10
                },
            );
            let mini = size * 0.29;
            let margin = size * 0.14;
            let pitch = size * 0.43;
            for i in 0..item.count.min(4) {
                let slot = rect(
                    r.x + margin + (i % 2) as f32 * pitch,
                    r.y + margin + (i / 2) as f32 * pitch,
                    mini,
                    mini,
                );
                if !c.image(i, slot, 1., 0.) {
                    c.round(slot, mini * 0.2, WHITE, 0.2);
                }
            }
        }
        _ => {
            if c.image(0, r, 1., 0.) {
                if item.reflection > 0. {
                    c.image(2, item.mirror, item.reflection, 0.);
                }
            } else {
                c.round(r, size * 0.22, WHITE, 0.14);
            }
        }
    }
    if item.running > 0. && !item.dragged {
        c.round(item.dot, 2., WHITE, 0.85 * item.running);
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_recycle(
    c: &Canvas,
    bounds: Rect,
    x0: f32,
    y0: f32,
    t: f32,
    bitmap: bool,
    multiple: bool,
) {
    if t >= 1. {
        return;
    }
    let travel = t * t * (3. - 2. * t);
    let x = x0 + (bounds.x + bounds.w / 2. - x0) * travel;
    let y =
        y0 + (bounds.y + bounds.h * 0.40 - y0) * travel - 12. * (t * std::f32::consts::PI).sin();
    let size = if bitmap { 48. } else { 32. } * (1. - 0.9 * travel);
    let alpha = 1. - t * t;
    let b = rect(x - size / 2., y - size / 2., size, size);
    if bitmap {
        c.image(0, b, alpha, 0.);
        return;
    }
    if multiple {
        c.round(
            rect(
                b.x + size * 0.24,
                b.y - size * 0.10,
                size * 0.68,
                size * 0.88,
            ),
            size * 0.12,
            ACCENT,
            alpha * 0.72,
        );
    }
    let page = rect(b.x + size * 0.08, b.y, size * 0.68, size * 0.88);
    c.round(page, size * 0.12, 0xf6faff, alpha);
    for row in [0.36, 0.58] {
        c.line(
            page.x + size * 0.16,
            page.y + size * row,
            page.x + size * 0.49,
            page.y + size * row,
            0x296582,
            alpha * 0.8,
            size * 0.055,
        );
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_tip(
    c: &Canvas,
    text: Text,
    icon: Rect,
    alpha: f32,
    edge: i32,
    width: f32,
    depth: f32,
    stacked: bool,
) {
    let size = icon.w;
    let w = c.measure(text, 12.) + 20.;
    let h = 24.;
    let mut x = icon.x + (size - w) / 2.;
    let mut y = icon.y + (size - h) / 2.;
    match edge {
        1 => y = icon.y + size + 8.,
        2 => x = icon.x + size + 8.,
        3 => x = icon.x - w - 8.,
        _ => y = if stacked { 72f32.min(icon.y) } else { icon.y } - h - 8.,
    }
    let (max_x, max_y) = if matches!(edge, 2 | 3) {
        (depth, width)
    } else {
        (width, depth)
    };
    let r = rect(
        x.clamp(0., (max_x - w).max(0.)),
        y.clamp(0., (max_y - h).max(0.)),
        w,
        h,
    );
    c.round(r, 8., 0x1c1c1e, 0.72 * alpha);
    c.label(text, r, 12., WHITE, 0.95 * alpha, true);
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_ghost(
    c: &Canvas,
    r: Rect,
    label: Text,
    removing: bool,
    launcher: bool,
    group: bool,
) {
    if !c.image(0, r, if removing { 0.8 } else { 1. }, 0.) {
        c.round(
            r,
            r.w * 0.22,
            WHITE,
            if launcher && !group { 0.12 } else { 0.14 },
        );
    }
    if label.len > 0 {
        let w = c.measure(label, 12.) + 22.;
        let pill = rect((88. - w) / 2., 0., w, 26.);
        c.round(pill, 8., 0x1c1c1e, 0.78);
        c.label(label, pill, 12., WHITE, 0.95, true);
    }
}
#[repr(C)]
pub struct Gallery {
    width: f32,
    height: f32,
    w: f32,
    h: f32,
    cols: usize,
    pub(super) page_size: usize,
    pages: usize,
    pub(super) page: usize,
    pub(super) begin: usize,
    pub(super) count: usize,
}
impl Gallery {
    // Use the same geometry for hit testing and painting, including partial pages.
    pub(super) fn card(&self, i: usize) -> (Rect, Rect) {
        let card = rect(
            (i % self.cols) as f32 * (self.w + 12.),
            (i / self.cols) as f32 * (self.h + 12.),
            self.w,
            self.h,
        );
        let close = rect(card.x + card.w - 8. - 26., card.y + 8., 26., 26.);
        (card, close)
    }
}
pub(super) fn lens_dock_gallery(width: f32, height: f32, n: usize, page: usize) -> Gallery {
    let w = width.min(216.);
    let h = height.min(170.);
    let cols = n
        .min((((width + 12.) / (w + 12.)) as usize).clamp(1, 5))
        .max(1);
    let page_size = cols * (((height + 12.) / (h + 12.)) as usize).clamp(1, 3);
    let pages = n.div_ceil(page_size);
    let page = page.min(pages.saturating_sub(1));
    let begin = page * page_size;
    let count = page_size.min(n - begin);
    let rows = count.div_ceil(cols);
    Gallery {
        width: cols as f32 * (w + 12.) - 12.,
        height: rows as f32 * (h + 12.) - 12.,
        w,
        h,
        cols,
        page_size,
        pages,
        page,
        begin,
        count,
    }
}
#[repr(C)]
pub struct Card {
    bounds: Rect,
    close: Rect,
    caption: Rect,
    image: Rect,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_card(
    c: &Canvas,
    g: &Gallery,
    i: usize,
    icon: bool,
    closable: bool,
    hot: f32,
) -> Card {
    let (card, close) = g.card(i);
    c.round(card, 11., 0xe4ecef, 0.96);
    if icon {
        c.image(0, rect(card.x + 8., card.y + 13., 16., 16.), 1., 0.);
    }
    let inset = if icon { 32. } else { 8. };
    if closable {
        let hot = hot.clamp(0., 1.);
        let x = close.x + 13.;
        let y = close.y + 13.;
        let ink = if hot > 0.46 { WHITE } else { 0x3b4852 };
        c.round(close, 8., 0x334556, 0.09);
        if hot > 0. {
            c.round(close, 8., 0xe44750, hot);
        }
        c.line(x - 4., y - 4., x + 4., y + 4., ink, 1., 1.7);
        c.line(x + 4., y - 4., x - 4., y + 4., ink, 1., 1.7);
    }
    let right = if closable {
        close.x - 6.
    } else {
        card.x + card.w - 8.
    };
    Card {
        bounds: card,
        close,
        caption: rect(card.x + inset, card.y + 4., right - card.x - inset, 34.),
        image: rect(card.x + 8., card.y + 40., card.w - 16., card.h - 40. - 8.),
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_card_image(
    c: &Canvas,
    card: &Card,
    title: Text,
    width: i32,
    height: i32,
) -> Rect {
    if card.caption.w > 0. {
        c.label(title, card.caption, 14., 0x30383c, 1., false);
    }
    let mut image = card.image;
    if width > 0 && height > 0 {
        let fit = (image.w / width as f32).min(image.h / height as f32);
        let w = width as f32 * fit;
        let h = height as f32 * fit;
        image = rect(
            image.x + (image.w - w) / 2.,
            image.y + (image.h - h) / 2.,
            w,
            h,
        );
        c.round(image, 5., 0x272b30, 1.);
        c.image(1, image, 1., 5.);
    } else {
        c.round(image, 5., 0xcbd5da, 1.);
        let size = 48f32.min(image.w).min(image.h);
        c.image(
            0,
            rect(
                image.x + (image.w - size) / 2.,
                image.y + (image.h - size) / 2.,
                size,
                size,
            ),
            1.,
            0.,
        );
    }
    image
}

#[repr(C)]
pub struct Panel {
    grid: Grid,
    panel: Rect,
    title: Rect,
    heading: Text,
    typed: Text,
    query: Text,
    s: f32,
    alpha: f32,
    radius: f32,
    page: i32,
    pages: i32,
    hover: i32,
    collection: bool,
    compact: bool,
    renaming: bool,
    rename_tile: bool,
    show_field: bool,
    show_max: bool,
    maximized: bool,
    empty: bool,
    composing: bool,
}
impl Panel {
    fn map(&self, r: Rect) -> Rect {
        if !self.collection {
            return r;
        }
        let x = self.panel.w / self.grid.width;
        let y = self.panel.h / self.grid.height;
        rect(
            self.panel.x + r.x * x,
            self.panel.y + r.y * y,
            r.w * x,
            r.h * y,
        )
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_panel(c: &Canvas, p: &Panel) {
    let g = &p.grid;
    let s = p.s;
    let a = p.alpha;
    if p.collection && !p.compact {
        c.frame(0, g.panel, 1. - a);
        if !c.frame(1, g.panel, a) {
            c.round(g.panel, p.radius, 0x07111f, 0.72);
        }
        c.round(g.panel, p.radius, 0, 0.34 * a);
    }
    c.round(
        rect(0., 0., g.width * s, g.height * s),
        p.radius * s,
        WHITE,
        1. / 255.,
    );
    if p.collection {
        if !p.compact {
            let b = p.map(g.back);
            let x = b.x + b.w / 2.;
            let y = b.y + b.h / 2.;
            if p.hover == 5 {
                c.round(b, b.w / 2., WHITE, 0.10);
            }
            c.line(x + 5. * s, y - 8. * s, x - 3. * s, y, WHITE, 0.9, 1.8 * s);
            c.line(x - 3. * s, y, x + 5. * s, y + 8. * s, WHITE, 0.9, 1.8 * s);
        }
        if !p.renaming || p.rename_tile {
            let t = p.map(p.title);
            c.label(
                p.heading,
                rect(t.x + 4. * s, t.y, t.w - 8. * s, t.h),
                17. * s,
                WHITE,
                0.95 * a,
                true,
            );
        }
    }
    if !p.collection || !p.compact {
        let field = p.map(g.search);
        let x = field.x + 22. * s;
        let y = field.y + field.h / 2. - s;
        c.draw(Command {
            op: Op::Ring,
            area: rect(x, y, 5.2 * s, 6.6 * s),
            alpha: 0.8 * a,
            ..Command::default()
        });
        c.line(
            x + 4.6 * s,
            y + 4.6 * s,
            x + 8.6 * s,
            y + 8.6 * s,
            WHITE,
            0.8 * a,
            1.5 * s,
        );
        if !p.collection {
            let add = p.map(g.add);
            let x = add.x + add.w / 2.;
            let y = add.y + add.h / 2.;
            let arm = 7.5 * s;
            if p.hover == 2 {
                c.round(add, add.w / 2., WHITE, 0.10);
            }
            c.line(x - arm, y, x + arm, y, WHITE, 0.92, 1.7 * s);
            c.line(x, y - arm, x, y + arm, WHITE, 0.92, 1.7 * s);
            if !p.compact && p.show_max {
                let m = p.map(g.maximize);
                let mx = m.x + m.w / 2.;
                let my = m.y + m.h / 2.;
                if p.hover == 6 {
                    c.round(m, m.w / 2., WHITE, 0.10);
                }
                for d in [1f32, -1.] {
                    let ax = mx + d * 1.6 * s;
                    let ay = my - d * 1.6 * s;
                    let bx = mx + d * 6.6 * s;
                    let by = my - d * 6.6 * s;
                    c.line(ax, ay, bx, by, WHITE, 0.92, 1.5 * s);
                    let (tx, ty, back) = if p.maximized {
                        (ax, ay, d)
                    } else {
                        (bx, by, -d)
                    };
                    c.line(tx, ty, tx + back * 3.8 * s, ty, WHITE, 0.92, 1.5 * s);
                    c.line(tx, ty, tx, ty - back * 3.8 * s, WHITE, 0.92, 1.5 * s);
                }
            }
        }
        if p.show_field {
            let r = if p.compact {
                rect(field.x, field.y + 2. * s, field.w, field.h - 4. * s)
            } else {
                rect(
                    field.x + 40. * s,
                    field.y + 8. * s,
                    field.w - 56. * s,
                    field.h - 16. * s,
                )
            };
            if p.renaming && p.query.len != 0 {
                c.label(p.query, r, 14. * s, WHITE, 0.95, false);
            } else if p.typed.len != 0 {
                c.label(p.typed, r, 14. * s, WHITE, 0.95, false);
            } else {
                if p.query.len == 0 && !p.composing {
                    let hint = if p.collection {
                        "搜索当前收纳"
                    } else {
                        "搜索桌面项目"
                    };
                    c.label(text_view(&wide(hint)), r, 14. * s, WHITE, 0.55 * a, false);
                }
                if !p.renaming && !c.frame(2, r, a) && p.query.len != 0 {
                    c.label(p.query, r, 14. * s, WHITE, 0.95, false);
                }
            }
        }
    }
    if p.empty {
        let label = if p.query.len != 0 {
            "没有找到匹配的项目"
        } else if p.collection {
            "这个收纳还是空的"
        } else {
            "桌面上没有项目"
        };
        c.label(
            text_view(&wide(label)),
            p.map(g.grid),
            15. * s,
            WHITE,
            0.6,
            true,
        );
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_pager(c: &Canvas, p: &Panel) {
    if p.pages <= 1 {
        return;
    }
    let s = p.s;
    for (r, sign, active, hover) in [
        (p.grid.prev, 1., p.page > 0, p.hover == 3),
        (p.grid.next, -1., p.page + 1 < p.pages, p.hover == 4),
    ] {
        let alpha = if !active {
            0.2
        } else if hover {
            1.
        } else {
            0.7
        };
        let r = p.map(r);
        let x = r.x + r.w / 2.;
        let y = r.y + r.h / 2.;
        let d = sign * 4. * s;
        c.line(x + d, y - 7. * s, x - d, y, WHITE, alpha, 1.6 * s);
        c.line(x - d, y, x + d, y + 7. * s, WHITE, alpha, 1.6 * s);
    }
    let text = format!("{} / {}", p.page + 1, p.pages);
    c.label(
        text_view(&wide(&text)),
        p.map(p.grid.page),
        14. * s,
        WHITE,
        0.8,
        true,
    );
}
#[repr(C)]
pub struct Entry {
    cell: Rect,
    name: Text,
    x: f32,
    y: f32,
    base: f32,
    scale: f32,
    count: u32,
    floating: bool,
    collection: bool,
    target: bool,
    renaming: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_entry(c: &Canvas, p: &Panel, t: &Entry) {
    let cell = t.cell;
    let icon = t.base * t.scale;
    let top = t.y + (cell.h - t.base - 18. - 6.) / 2. - (icon - t.base);
    let local = rect(t.x + (cell.w - icon) / 2., top, icon, icon);
    let r = if t.floating { local } else { p.map(local) };
    let a = if t.floating { 1. } else { p.alpha };
    if t.collection {
        c.round(
            r,
            icon * 0.22 * p.s,
            WHITE,
            if t.target { 0.18 } else { 0.04 },
        );
        let inset = r.w * 0.15;
        let gap = r.w * 0.08;
        let side = (r.w - inset * 2. - gap) / 2.;
        let count = if t.count == 0 { 4 } else { t.count.min(4) };
        for i in 0..count {
            let area = rect(
                r.x + inset + (i % 2) as f32 * (side + gap),
                r.y + inset + (i / 2) as f32 * (side + gap),
                side,
                side,
            );
            if !c.image(i, area, a, 0.) {
                c.round(area, side * 0.25, WHITE, 0.42 * a);
            }
        }
    } else if !c.image(0, r, a, 0.) {
        c.round(r, icon * 0.22 * p.s, WHITE, 0.14 * a);
    }
    if t.floating || t.renaming {
        return;
    }
    let area = p.map(rect(t.x + 4., top + icon + 6., cell.w - 8., 18.));
    let name = fit(c, t.name.slice(), (cell.w - 16.) * p.s, 12. * p.s);
    c.label(text_view(&name), area, 12. * p.s, WHITE, 0.95 * a, true);
}
#[repr(C)]
pub struct LauncherEntry {
    key: super::Text,
    name: Text,
    count: u32,
    collection: bool,
    dragged: bool,
    target: bool,
    renaming: bool,
}
/// # Safety
/// Descriptors, UTF-16 strings, keys and image banks live through all synchronous draws.
/// Only the Win32 canvas is called during submission. It cannot re-enter the animator.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_launchpad_scene(
    a: &mut Launch,
    c: &Canvas,
    p: &mut Panel,
    items: View<LauncherEntry>,
    icon_scale: i32,
    x: f32,
    y: f32,
    ghost: bool,
) {
    let entries = items.slice();
    p.empty = entries.is_empty();
    p.s = if p.collection {
        (p.panel.w / p.grid.width).min(p.panel.h / p.grid.height)
    } else {
        1.
    };
    p.alpha = if p.collection {
        p.alpha.clamp(0., 1.)
    } else {
        1.
    };
    let field = (!p.collection || !p.compact).then(|| p.map(p.grid.search));
    a.glass(
        &p.grid,
        p.radius,
        field,
        !p.collection,
        !p.compact && p.show_max,
    );
    lens_launchpad_panel(c, p);
    let mut floating = None;
    for (i, item) in entries.iter().enumerate() {
        let cell = lens_launchpad_cell(&p.grid, i as i32);
        let icon = lens_launchpad_icon(cell, if p.compact { 100 } else { icon_scale });
        if !p.collection && item.collection {
            a.folder(icon);
        }
        let (left, top, scale) = a.tile(item.key.slice(), cell);
        let t = Entry {
            cell,
            name: item.name,
            x: if item.dragged { x } else { left },
            y: if item.dragged { y } else { top },
            base: icon.w,
            scale,
            count: item.count,
            floating: item.dragged,
            collection: item.collection,
            target: item.target,
            renaming: item.renaming,
        };
        if item.dragged {
            if !ghost {
                floating = Some((i, t));
            }
            continue;
        }
        c.draw(Command {
            op: Op::Bind,
            slot: i as u32,
            ..Command::default()
        });
        lens_launchpad_entry(c, p, &t);
    }
    lens_launchpad_pager(c, p);
    if let Some((i, t)) = floating {
        c.draw(Command {
            op: Op::Bind,
            slot: i as u32,
            ..Command::default()
        });
        lens_launchpad_entry(c, p, &t);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct Trace(Vec<(Op, Rect)>);
    extern "C" fn paint(ptr: *mut c_void, cmd: &Command) -> f32 {
        // SAFETY: the test driver supplies the only live trace until drawing returns.
        unsafe {
            (*ptr.cast::<Trace>()).0.push((cmd.op, cmd.area));
        }
        0.
    }
    #[test]
    fn launcher_draws_placeholder_and_ghost_in_the_correct_layer() {
        let mut t = Trace::default();
        let c = Canvas {
            context: std::ptr::from_mut(&mut t).cast(),
            send: paint,
        };
        let grid =
            super::super::layout::lens_launchpad_grid(900., 540., false, 100, false, false, true);
        let label = wide("App");
        let empty = text_view(&[]);
        let mut p = Panel {
            grid,
            panel: grid.panel,
            title: Rect::default(),
            heading: empty,
            typed: empty,
            query: empty,
            s: 1.,
            alpha: 1.,
            radius: 32.,
            page: 0,
            pages: 2,
            hover: 0,
            collection: false,
            compact: false,
            renaming: false,
            rename_tile: false,
            show_field: true,
            show_max: true,
            maximized: false,
            empty: false,
            composing: false,
        };
        let entries = [true, false].map(|dragged| LauncherEntry {
            key: super::super::Text {
                data: b"a".as_ptr(),
                len: 1,
            },
            name: text_view(&label),
            count: 0,
            collection: false,
            dragged,
            target: false,
            renaming: false,
        });
        let data = View {
            data: entries.as_ptr(),
            len: entries.len(),
        };
        let mut a = Launch::default();
        // SAFETY: all borrowed entries, labels and the trace are live until the draw finishes.
        unsafe {
            lens_launchpad_scene(&mut a, &c, &mut p, data, 100, 10., 10., false);
        }
        let binds = t.0.iter().filter(|cmd| cmd.0 == Op::Bind).count();
        assert_eq!(binds, 2);
        let placeholder = t.0.iter().position(|cmd| cmd.0 == Op::Text).unwrap();
        let raster = t.0.iter().position(|cmd| cmd.0 == Op::Frame).unwrap();
        assert!(placeholder < raster);
        let pager = t.0.iter().rposition(|cmd| cmd.0 == Op::Text).unwrap();
        let drag = t.0.iter().rposition(|cmd| cmd.0 == Op::Bind).unwrap();
        assert!(pager < drag);
        t.0.clear();
        p.composing = true;
        let data = View {
            data: entries.as_ptr(),
            len: entries.len(),
        };
        // SAFETY: same borrowed inputs, now with a separate drag window.
        unsafe {
            lens_launchpad_scene(&mut a, &c, &mut p, data, 100, 10., 10., true);
        }
        assert_eq!(t.0.iter().filter(|cmd| cmd.0 == Op::Bind).count(), 1);
        let raster = t.0.iter().position(|cmd| cmd.0 == Op::Frame).unwrap();
        assert!(t.0[..raster].iter().all(|cmd| cmd.0 != Op::Text));
        // Only the app name and page number remain during IME composition.
        assert_eq!(t.0.iter().filter(|cmd| cmd.0 == Op::Text).count(), 2);
    }
    #[test]
    fn bar_draw_and_hit_are_identical_and_drag_hides_its_tip() {
        use super::super::{ABSENT, bar, layout::Tile};
        let mut trace = Trace::default();
        let c = Canvas {
            context: std::ptr::from_mut(&mut trace).cast(),
            send: paint,
        };
        let mut actor = bar::Actor::default();
        actor.motion.scale.value = 1.4;
        actor.motion.offset.value = 4.;
        actor.motion.running.value = 1.;
        let slots = [rect(24., 21., 58., 58.)];
        let actors = [actor];
        let tiles = [Tile {
            kind: 2,
            scale: 1.4,
            rank: 0,
        }];
        let order = [0usize];
        let images = [Art {
            thumbnail: Rect::default(),
            count: 0,
            hover: false,
            pulse: false,
            collection_target: false,
            has_thumbnail: false,
        }];
        let flight = Flight {
            phase: bar::lens_dock_recycle_phase(-1., false),
            x: 0.,
            y: 0.,
            bitmap: false,
            multiple: false,
        };
        let label = wide("test");
        let mut style = BarStyle {
            edge: 0,
            depth: 269.,
            left: 42.,
            width: 600.,
            reflection: 0.,
            opacity: 1.,
            dragged: ABSENT,
            label: 0,
            stacked: false,
            reduced: false,
            frosted: false,
            over_target: false,
        };
        fn span<T>(s: &[T]) -> View<T> {
            View {
                data: s.as_ptr(),
                len: s.len(),
            }
        }
        let draw = |s: &BarStyle| {
            // SAFETY: the local trace and descriptor arrays are live throughout all draws.
            unsafe {
                lens_dock_scene(
                    &c,
                    s,
                    span(&order),
                    span(&tiles),
                    span(&slots),
                    span(&actors),
                    span(&images),
                    &flight,
                    text_view(&label),
                );
            }
        };
        for edge in 0..4 {
            style.edge = edge;
            trace.0.clear();
            draw(&style);
            let art = trace.0.iter().find(|cmd| cmd.0 == Op::Bitmap).unwrap().1;
            assert_eq!(
                art,
                bar::lens_dock_icon_rect(&actor, slots[0], style.left, edge, style.depth)
            );
            assert!(trace.0.last().unwrap().0 == Op::Text);
        }
        style.dragged = 0;
        trace.0.clear();
        draw(&style);
        assert!(trace.0.is_empty());
    }
    #[test]
    fn builtins_have_individual_artwork_and_running_dots_stay_on_bar() {
        let mut t = Trace::default();
        let c = Canvas {
            context: std::ptr::from_mut(&mut t).cast(),
            send: paint,
        };
        for (kind, expected) in [(0, 9), (7, 4), (8, 4), (9, 5)] {
            t.0.clear();
            lens_dock_paint(
                &c,
                &Item {
                    kind,
                    art: rect(0., 0., 58., 58.),
                    ..Item::default()
                },
            );
            assert_eq!(t.0.iter().filter(|x| x.0 != Op::Bitmap).count(), expected);
        }
        t.0.clear();
        let dot = rect(22., 70., 4., 4.);
        lens_dock_paint(
            &c,
            &Item {
                kind: 2,
                running: 1.,
                dot,
                art: rect(0., 0., 58., 58.),
                ..Item::default()
            },
        );
        assert_eq!(t.0.last().unwrap().1, dot);
    }
}

#[repr(C)]
pub struct BarStyle {
    edge: i32,
    depth: f32,
    left: f32,
    width: f32,
    reflection: f32,
    opacity: f32,
    dragged: usize,
    label: usize,
    stacked: bool,
    reduced: bool,
    frosted: bool,
    over_target: bool,
}
#[repr(C)]
pub struct Art {
    thumbnail: Rect,
    count: u32,
    hover: bool,
    pulse: bool,
    collection_target: bool,
    has_thumbnail: bool,
}
#[repr(C)]
pub struct Flight {
    phase: super::bar::Recycle,
    x: f32,
    y: f32,
    bitmap: bool,
    multiple: bool,
}
const _: () = {
    use std::mem::size_of;
    #[cfg(target_pointer_width = "64")]
    assert!(size_of::<BarStyle>() == 48);
    assert!(size_of::<Art>() == 24 && size_of::<Flight>() == 24);
};
#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_body(c: &Canvas, area: Rect, radius: f32) {
    // Keep the glass body clickable while letting headroom pass through.
    c.round(area, radius, WHITE, 1. / 255.);
}
fn fit<'a>(c: &Canvas, text: &'a [u16], width: f32, size: f32) -> std::borrow::Cow<'a, [u16]> {
    if c.measure(text_view(text), size) <= width {
        return std::borrow::Cow::Borrowed(text);
    }
    let mut out = Vec::with_capacity(text.len() + 1);
    let (mut low, mut high) = (0, text.len());
    while low < high {
        let mid = low + (high - low).div_ceil(2);
        let end = if mid < text.len() && (0xd800..=0xdbff).contains(&text[mid - 1]) {
            mid + 1
        } else {
            mid
        };
        out.clear();
        out.extend_from_slice(&text[..end]);
        out.push(0x2026);
        if c.measure(text_view(&out), size) <= width {
            low = end;
        } else {
            high = mid - 1;
        }
    }
    if low != 0 && low < text.len() && (0xd800..=0xdbff).contains(&text[low - 1]) {
        low -= 1;
    }
    out.clear();
    out.extend_from_slice(&text[..low]);
    out.push(0x2026);
    std::borrow::Cow::Owned(out)
}
/// # Safety
/// The UI thread owns all descriptors, image banks and UTF-16 through the last
/// synchronous draw. Model indices are shared by the five input arrays.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_dock_scene(
    c: &Canvas,
    s: &BarStyle,
    order: View<usize>,
    tiles: View<super::layout::Tile>,
    slots: View<Rect>,
    actors: View<super::bar::Actor>,
    images: View<Art>,
    flight: &Flight,
    label: Text,
) {
    use super::bar::{ICON, TOP, lens_dock_icon_rect};
    use super::layout::PITCH;
    use super::screen::lens_dock_physical;
    let physical = |r| lens_dock_physical(r, s.edge, s.depth);
    let mut bin = None;
    let mut tip = None;
    for &i in order.slice() {
        if i == s.dragged {
            continue;
        }
        let (Some(tile), Some(&slot), Some(actor), Some(image)) = (
            tiles.slice().get(i),
            slots.slice().get(i),
            actors.slice().get(i),
            images.slice().get(i),
        ) else {
            continue;
        };
        let m = actor.motion;
        let left = s.left + slot.x + m.offset.value;
        if tile.kind == 4 {
            if slot.w > 0. {
                let top = TOP + 12. + if s.stacked { PITCH } else { 0. };
                lens_dock_paint(
                    c,
                    &Item {
                        kind: 4,
                        art: physical(rect(left + 0.5, top, 0., 76.)),
                        ..Item::default()
                    },
                );
            }
            continue;
        }
        let art = lens_dock_icon_rect(actor, slot, s.left, s.edge, s.depth);
        let bottom = TOP + slot.y + ICON;
        let mut row = Item {
            kind: tile.kind,
            art,
            thumbnail: image.thumbnail,
            press: m.press.value,
            reduced: s.reduced,
            hover: image.hover,
            pulse: image.pulse,
            settle: flight.phase.settle,
            has_thumbnail: image.has_thumbnail,
            count: image.count,
            collection_target: image.collection_target,
            frosted: s.frosted,
            ..Item::default()
        };
        if (!s.stacked || slot.y >= PITCH) && !image.has_thumbnail {
            if matches!(tile.kind, 1..=3 | 6) {
                row.mirror = physical(rect(left, bottom + 1., art.w, art.w));
                row.reflection = s.reflection;
            }
            row.running = m.running.value;
            row.dot = physical(rect(left + art.w / 2. - 2., bottom + 6., 4., 4.));
        }
        if i == s.label {
            tip = Some(art);
        }
        if image.pulse {
            bin = Some(art);
        }
        c.draw(Command {
            op: Op::Bind,
            slot: i as u32,
            ..Command::default()
        });
        lens_dock_paint(c, &row);
    }
    if let Some(bounds) = bin {
        if flight.phase.live && flight.phase.flight < 1. {
            c.draw(Command {
                op: Op::Bind,
                slot: images.len as u32,
                ..Command::default()
            });
            lens_dock_recycle(
                c,
                bounds,
                flight.x,
                flight.y,
                flight.phase.flight,
                flight.bitmap,
                flight.multiple,
            );
        }
    }
    if let Some(art) = tip {
        if s.dragged == super::ABSENT && !s.over_target && s.opacity > 0. {
            let available = match s.edge {
                2 => s.depth - art.x - art.w - 28.,
                3 => art.x - 28.,
                _ => 220.,
            };
            let text = fit(c, label.slice(), available.max(24.), 12.);
            lens_dock_tip(
                c,
                text_view(&text),
                art,
                s.opacity.min(1.),
                s.edge,
                s.width,
                s.depth,
                s.stacked,
            );
        }
    }
}

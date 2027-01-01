//! Organizer scene and text shaping policy. The native sink only measures and
//! submits geometry and supplies a cached bitmap and UTF-16 name on demand.
use super::{
    ffi::View,
    motion::Render,
    view::{Grid, NONE, Panel, Wide, intersects},
};
use crate::dock::{Rect, rect};
use std::{collections::HashSet, ffi::c_void};
const WHITE: u32 = 0xffffff;
const BLUE: u32 = 0x8bc8ff;
#[repr(u32)]
#[derive(PartialEq, Debug, Clone, Copy)]
enum Op {
    Round,
    Line,
    Clip,
    Pop,
    Image,
    Measure,
    MeasureWrap,
    Text,
    Wrap,
    Caption,
}
#[repr(C)]
struct Draw {
    op: Op,
    area: Rect,
    color: u32,
    alpha: f32,
    size: f32,
    weight: u32,
    flags: u32,
    index: usize,
    text: Wide,
}
#[repr(C)]
struct Canvas {
    context: *mut c_void,
    send: extern "C" fn(*mut c_void, &Draw) -> f32,
    name: extern "C" fn(*mut c_void, usize) -> Wide,
}
#[repr(C)]
struct Scene {
    hover: usize,
    selected: usize,
    hot_tab: usize,
    drop_tab: usize,
    insert: usize,
    count: usize,
    selection: View<usize>,
    cells: View<Render>,
    slots: View<Rect>,
    query: Wide,
    marquee: Rect,
    feedback: f32,
    external: bool,
    marquee_active: bool,
    animated: bool,
    merge: bool,
    drop: bool,
    title_edit: bool,
    search_edit: bool,
    inbox: bool,
}
#[derive(Clone, Copy)]
struct Font {
    size: f32,
    weight: u32,
    center: bool,
}
const TITLE: Font = Font {
    size: 13.,
    weight: 600,
    center: false,
};
const LABEL: Font = Font {
    size: 10.5,
    weight: 400,
    center: true,
};
const TAB: Font = Font {
    size: 13.,
    weight: 400,
    center: true,
};
const LIST: Font = Font {
    size: 12.,
    weight: 400,
    center: false,
};
impl Canvas {
    fn shape(&self, op: Op, area: Rect, size: f32, color: u32, alpha: f32, index: usize) -> f32 {
        (self.send)(
            self.context,
            &Draw {
                op,
                area,
                color,
                alpha,
                size,
                weight: 400,
                flags: 0,
                index,
                text: View::new(&[]),
            },
        )
    }
    fn round(&self, r: Rect, radius: f32, color: u32, alpha: f32) {
        self.shape(Op::Round, r, radius, color, alpha, 0);
    }
    fn line(&self, a: (f32, f32), b: (f32, f32), rgb: u32, alpha: f32, size: f32) {
        self.shape(Op::Line, rect(a.0, a.1, b.0, b.1), size, rgb, alpha, 0);
    }
    fn outline(&self, r: Rect, radius: f32, rgb: u32, alpha: f32, thickness: f32) {
        // Four quarter arcs and their straight edges. Keep the tile interior clear.
        static CIRCLE: std::sync::OnceLock<[(f32, f32); 52]> = std::sync::OnceLock::new();
        let circle = CIRCLE.get_or_init(|| {
            std::array::from_fn(|i| {
                let angle =
                    (-0.5 + (i / 13) as f32 * 0.5 + (i % 13) as f32 / 24.) * std::f32::consts::PI;
                (angle.cos(), angle.sin())
            })
        });
        let point = |i: usize| {
            let (u, v) = circle[i];
            let cx = if i < 26 {
                r.x + r.w - radius
            } else {
                r.x + radius
            };
            let cy = if (13..39).contains(&i) {
                r.y + r.h - radius
            } else {
                r.y + radius
            };
            (cx + radius * u, cy + radius * v)
        };
        let mut a = point(0);
        for i in 1..=52 {
            let b = point(i % 52);
            self.line(a, b, rgb, alpha, thickness);
            a = b;
        }
    }
    fn push(&self, r: Rect) -> bool {
        self.shape(Op::Clip, r, 0., 0, 0., 0) > 0.
    }
    fn pop(&self) {
        self.shape(Op::Pop, Rect::default(), 0., 0, 0., 0);
    }
    fn glyphs(&self, op: Op, text: &[u16], area: Rect, f: Font, alpha: f32, extra: u32) -> f32 {
        (self.send)(
            self.context,
            &Draw {
                op,
                area,
                color: WHITE,
                alpha,
                size: f.size,
                weight: f.weight,
                flags: u32::from(f.center) | extra,
                index: 0,
                text: View::new(text),
            },
        )
    }
    fn measure(&self, text: &[u16], f: Font) -> f32 {
        self.glyphs(Op::Measure, text, Rect::default(), f, 1., 0)
    }
    fn text(&self, text: &[u16], area: Rect, f: Font, alpha: f32) {
        self.glyphs(Op::Text, text, area, f, alpha, 0);
    }
    fn literal(&self, text: &str, area: Rect, f: Font, alpha: f32) {
        self.text(&text.encode_utf16().collect::<Vec<_>>(), area, f, alpha);
    }
    fn tab(&self, text: &[u16], mut area: Rect) {
        if area.w <= 0. || area.h <= 0. {
            return;
        }
        if self.measure(text, TAB) <= area.w {
            self.text(text, area, TAB, 1.);
            return;
        }
        let h = self.glyphs(Op::MeasureWrap, text, area, TAB, 1., 0);
        area.y += ((area.h - h) / 2.).max(0.);
        self.glyphs(
            Op::Wrap,
            text,
            area,
            TAB,
            1.,
            if h > area.h { 2 } else { 0 },
        );
    }
    fn elide(&self, text: &[u16], width: f32, font: Font) -> Vec<u16> {
        if self.measure(text, font) <= width {
            return text.to_vec();
        }
        let mut out = Vec::with_capacity(text.len() + 1);
        let (mut low, mut high) = (0, text.len());
        while low < high {
            let mid = low + (high - low).div_ceil(2);
            out.clear();
            out.extend_from_slice(&text[..boundary(text, mid)]);
            out.push(0x2026);
            if self.measure(&out, font) <= width {
                low = mid;
            } else {
                high = mid - 1;
            }
        }
        out.clear();
        out.extend_from_slice(trim(&text[..boundary(text, low)]));
        out.push(0x2026);
        out
    }
    fn label(&self, text: &[u16], width: f32) -> (Vec<u16>, Vec<u16>) {
        let mut text = text.to_vec();
        for c in &mut text {
            if *c < 32 || matches!(*c, 0x2028 | 0x2029) {
                *c = 32;
            }
        }
        if self.measure(&text, LABEL) <= width {
            return (text, vec![]);
        }
        let mut split = 0;
        for i in 1..text.len() {
            if boundary(&text, i) != i {
                continue;
            }
            let (a, b) = (text[i - 1], text[i]);
            let camel = (97..=122).contains(&a) && (65..=90).contains(&b);
            if !matches!(a, 32 | 45 | 95) && b != 32 && !camel && a < 0x2e80 && b < 0x2e80 {
                continue;
            }
            if self.measure(&text[..i], LABEL) > width {
                break;
            }
            if b == 32 || i + 2 >= text.len() && b < 128 && a != 32 {
                continue;
            }
            if split > 0
                && i + 1 == text.len()
                && a >= 0x2e80
                && b >= 0x2e80
                && self.measure(&text[split..], LABEL) <= width
            {
                break;
            }
            split = i;
        }
        if split == 0 {
            (self.elide(&text, width, LABEL), vec![])
        } else {
            (
                trim(&text[..split]).to_vec(),
                self.elide(&text[split..], width, LABEL),
            )
        }
    }
}
fn trim(mut text: &[u16]) -> &[u16] {
    while text.last() == Some(&32) {
        text = &text[..text.len() - 1];
    }
    text
}
fn boundary(text: &[u16], i: usize) -> usize {
    if i > 0 && i < text.len() && (0xdc00..=0xdfff).contains(&text[i]) {
        i - 1
    } else {
        i
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_label(c: &Canvas, text: Wide, width: f32) {
    let (first, second) = c.label(text.slice(), width);
    c.glyphs(Op::Caption, &first, Rect::default(), LABEL, 1., 0);
    c.glyphs(Op::Caption, &second, Rect::default(), LABEL, 1., 2);
}
fn icon(panel: &Panel, item: Render, clip: Option<Rect>) -> Rect {
    let r = item.bounds;
    let s = panel.scale();
    let mut icon = if panel.list {
        rect(r.x + 9., r.y + (r.h - 24. * s) / 2., 24. * s, 24. * s)
    } else {
        rect(
            r.x + (r.w - 44. * s) / 2.,
            r.y + if panel.names { 8.5 * s } else { 0. },
            44. * s,
            44. * s,
        )
    };
    icon = icon.pad(icon.w * (item.scale - 1.) / 2.);
    icon.y -= item.lift;
    if let Some(v) = clip.filter(|v| {
        (item.scale != 1. || item.lift != 0.)
            && r.x >= v.x
            && r.y >= v.y
            && r.x + r.w <= v.x + v.w
            && r.y + r.h <= v.y + v.h
            && icon.w <= v.w
            && icon.h <= v.h
    }) {
        icon.x = icon.x.clamp(v.x, (v.x + v.w - icon.w).max(v.x));
        icon.y = icon.y.clamp(v.y, (v.y + v.h - icon.h).max(v.y));
    }
    icon
}

impl Canvas {
    fn badge(&self, icon: Rect, count: usize, v: Rect) {
        if count == 0 || v.w < 24. || v.h < 20. {
            return;
        }
        let f = Font {
            size: 11.,
            weight: 600,
            center: true,
        };
        let text: Vec<_> = count.to_string().encode_utf16().collect();
        let w = v.w.min((self.measure(&text, f) + 12.).max(24.));
        let r = rect(
            (icon.x + icon.w - 10.).clamp(v.x, (v.x + v.w - w).max(v.x)),
            (icon.y + icon.h - 12.).clamp(v.y, (v.y + v.h - 20.).max(v.y)),
            w,
            20.,
        );
        self.round(r, 7., 0x246de0, 0.98);
        self.outline(r.pad(-0.5), 6.5, WHITE, 0.65, 1.);
        self.text(&text, r, f, 1.);
    }
    fn image(&self, r: Rect, index: usize) {
        let code = self.shape(Op::Image, r, 0., 0, 1., index);
        if code > 0. {
            return;
        }
        let folder = code < 0.;
        self.round(
            rect(r.x + r.w * 0.16, r.y + r.h * 0.08, r.w * 0.68, r.h * 0.84),
            r.w * 0.14,
            if folder { 0xe9c366 } else { 0xe6edf9 },
            0.95,
        );
        if !folder {
            for i in 0..3 {
                let y = r.y + r.h * (0.37 + i as f32 * 0.15);
                self.line(
                    (r.x + r.w * 0.32, y),
                    (r.x + r.w * if i == 2 { 0.55 } else { 0.68 }, y),
                    0x8b9aba,
                    0.95,
                    1.5,
                );
            }
        }
    }
    fn header(&self, p: &Panel, s: &Scene, g: &Grid) {
        let l = &g.layout;
        if s.merge || l.collapsed && s.drop {
            let (inset, radius) = if l.collapsed { (2., 8.) } else { (8., 18.) };
            let r = rect(0., 0., p.width, p.height).pad(-inset);
            self.round(r, radius, BLUE, 0.10);
            self.outline(r.pad(-0.5), radius - 0.5, WHITE, 0.85, 1.6);
        }
        if s.title_edit {
            return;
        }
        if p.lifted == NONE || g.tabs.is_empty() {
            let mut area = l.title;
            area.w = p.width - 28.;
            self.text(
                &self.elide(p.title.slice(), area.w, TITLE),
                area,
                TITLE,
                0.98,
            );
        } else if self.push(l.strip) {
            for (i, (&r, name)) in g.tabs.iter().zip(p.tabs.slice()).enumerate() {
                let lifted = p.lifted == i;
                if lifted {
                    self.round(r, 9., BLUE, 0.30);
                } else if i == p.active || i == s.hot_tab || i == s.drop_tab {
                    self.round(r, 9., WHITE, if i == p.active { 0.16 } else { 0.08 });
                }
                if lifted || i == s.drop_tab {
                    self.outline(
                        r.pad(-0.5),
                        8.5,
                        WHITE,
                        if lifted { 0.95 } else { 0.8 },
                        if lifted { 1.6 } else { 1.2 },
                    );
                }
                self.tab(name.slice(), rect(r.x + 10., r.y, r.w - 20., r.h));
            }
            if s.insert != NONE {
                let r = g.tabs[s.insert.min(g.tabs.len() - 1)];
                let x = if s.insert < g.tabs.len() {
                    r.x - 2.
                } else {
                    r.x + r.w + 1.
                };
                self.round(rect(x - 1.5, r.y + 3., 3., r.h - 6.), 1.5, BLUE, 1.);
            }
            self.pop();
        }
    }
    fn empty(&self, p: &Panel, s: &Scene, g: &Grid) {
        let w = p.width;
        if p.filtered {
            self.literal(
                "没有找到匹配的项目",
                rect(29., g.layout.viewport.y + 30., w - 58., 16.),
                Font {
                    center: true,
                    ..LIST
                },
                0.7,
            );
            return;
        }
        let y = (p.height + 20.) / 2.;
        self.outline(rect(w / 2. - 16., y - 43.5, 32., 32.), 10., WHITE, 0.5, 1.3);
        self.line(
            (w / 2. - 7., y - 27.5),
            (w / 2. + 7., y - 27.5),
            WHITE,
            0.5,
            1.3,
        );
        self.line((w / 2., y - 34.5), (w / 2., y - 20.5), WHITE, 0.5, 1.3);
        let (title, note) = if s.inbox {
            (
                "自动收纳桌面新项目",
                "开启“自动收纳新图标”后，新出现的桌面项目会自动收集到这里",
            )
        } else {
            ("把图标放进来", "拖入快捷方式、文件或文件夹")
        };
        self.literal(
            title,
            rect(24., y + 8.5, w - 48., 19.),
            Font {
                size: 14.,
                weight: 500,
                center: true,
            },
            0.83,
        );
        self.literal(
            note,
            rect(24., y + 36.5, w - 48., 15.),
            Font { size: 11., ..LABEL },
            0.5,
        );
    }
}
struct Items<'a> {
    canvas: &'a Canvas,
    panel: &'a Panel,
    scene: &'a Scene,
    viewport: Rect,
    selection: HashSet<usize>,
}
impl Items<'_> {
    fn draw(&self, item: Render, show_name: bool) {
        let (c, p, s, v) = (self.canvas, self.panel, self.scene, self.viewport);
        let index = item.index;
        if index >= p.count {
            return;
        }
        let r = item.bounds;
        let art = icon(p, item, (s.animated && !item.floating).then_some(v));
        if !intersects(r, v) && (!s.animated || !intersects(art, v)) {
            return;
        }
        let hot = index == s.hover;
        let chosen = index == s.selected || self.selection.contains(&index);
        let scale = p.scale();
        if (hot || chosen) && !item.floating {
            let tile = if p.list {
                r.pad(-1.)
            } else {
                let mut y = r.y + 2.34 * scale - 8.;
                if r.y >= v.y {
                    y = y.max(v.y + 1.);
                }
                rect(r.x - 4., y, r.w + 8., r.y + r.h - 1. - y)
            };
            let color = if chosen { 0x99d1ff } else { 0xcce8ff };
            c.round(
                tile,
                5.,
                color,
                if chosen && hot {
                    0.4
                } else if chosen {
                    0.32
                } else {
                    0.18
                },
            );
            c.outline(tile, 5., color, if chosen { 0.62 } else { 0.35 }, 1.);
        }
        c.image(art, index);
        if !show_name || !p.names {
            return;
        }
        // Name scratch is borrowed until the next name request only.
        let name = (c.name)(c.context, index);
        if p.list {
            let label = rect(
                r.x + 21. + 24. * scale,
                r.y + 1.,
                r.w - 38. - 24. * scale,
                r.h - 2.,
            );
            c.text(&c.elide(name.slice(), label.w, LIST), label, LIST, 1.);
        } else {
            let margin = (r.x - v.x).min(v.x + v.w - r.x - r.w).max(0.);
            let extra = margin.min(((p.spacing as f32 - 2.) / 2.).clamp(0., 7.));
            let mut label = rect(r.x - extra, r.y + 52.5 * scale + 3., r.w + extra * 2., 14.);
            let (first, second) = c.label(name.slice(), label.w);
            c.text(&first, label, LABEL, 0.98);
            if !second.is_empty() {
                label.y += 14.;
                c.text(&second, label, LABEL, 0.98);
            }
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_draw(c: &Canvas, p: &Panel, s: &Scene) {
    let g = p.geometry();
    c.header(p, s, &g);
    if g.layout.collapsed {
        return;
    }
    let v = g.layout.viewport;
    if p.search && !s.search_edit {
        let font = Font {
            center: true,
            ..LIST
        };
        if s.query.slice().is_empty() {
            c.literal("搜索名称或关键词", g.layout.input, font, 0.6);
        } else {
            c.text(s.query.slice(), g.layout.input, font, 1.);
        }
    }
    if g.count == 0 {
        c.empty(p, s, &g);
    }
    if !c.push(v) {
        return;
    }
    let items = Items {
        canvas: c,
        panel: p,
        scene: s,
        viewport: v,
        selection: s.selection.slice().iter().copied().collect(),
    };
    if s.animated {
        if s.external && s.feedback > 0. {
            c.round(v, 8., BLUE, 0.10 * s.feedback);
            c.outline(v.pad(-1.), 7., WHITE, 0.8 * s.feedback, 1.5);
        }
        for &r in s.slots.slice().iter().filter(|&&r| intersects(r, v)) {
            c.round(r, 8., BLUE, 0.075 * s.feedback);
            c.outline(r.pad(-2.), 7., WHITE, 0.45 * s.feedback, 1.2);
        }
        let cells = s.cells.slice();
        let primary = cells.iter().rev().find(|cell| cell.floating);
        for &cell in cells.iter().filter(|cell| !cell.floating) {
            items.draw(cell, true);
        }
        if s.marquee_active {
            c.round(s.marquee, 2., BLUE, 0.13);
            c.outline(s.marquee, 2., WHITE, 0.8, 1.);
        }
        for &cell in cells.iter().filter(|cell| cell.floating) {
            items.draw(cell, primary.is_some_and(|a| cell.index == a.index));
        }
        if s.external && s.feedback > 0. {
            c.badge(rect(v.x + v.w - 34., v.y + 8., 20., 20.), s.count, v);
        } else if let Some(&item) = primary.filter(|_| s.count > 1) {
            c.badge(icon(p, item, None), s.count, v);
        }
    } else {
        for i in 0..g.count {
            let cell = g.cell(p, i);
            items.draw(
                Render {
                    index: cell.index,
                    bounds: cell.bounds,
                    scale: 1.,
                    lift: 0.,
                    floating: false,
                },
                true,
            );
        }
    }
    c.pop();
}
const _: () = {
    use std::mem::size_of;
    #[cfg(target_pointer_width = "64")]
    assert!(size_of::<Draw>() == 64 && size_of::<Scene>() == 144);
};

#[cfg(test)]
mod tests {
    use super::super::view::sample;
    use super::*;
    #[derive(Default)]
    struct Trace {
        icons: Vec<usize>,
        names: Vec<usize>,
        clips: i32,
        text: Vec<String>,
    }
    extern "C" fn send(ctx: *mut c_void, d: &Draw) -> f32 {
        // SAFETY: only local test traces are passed to this synchronous sink.
        let trace = unsafe { &mut *ctx.cast::<Trace>() };
        match d.op {
            Op::Image => trace.icons.push(d.index),
            Op::Clip => trace.clips += 1,
            Op::Pop => trace.clips -= 1,
            Op::Text => trace.text.push(String::from_utf16_lossy(d.text.slice())),
            Op::Measure => return d.text.slice().len() as f32,
            _ => {}
        }
        1.
    }
    extern "C" fn name(ctx: *mut c_void, i: usize) -> Wide {
        // SAFETY: the trace outlives the test canvas.
        unsafe {
            (*ctx.cast::<Trace>()).names.push(i);
        }
        View::new(&[65])
    }
    fn canvas(t: &mut Trace) -> Canvas {
        Canvas {
            context: std::ptr::from_mut(t).cast(),
            send,
            name,
        }
    }
    #[test]
    fn utf16_labels_avoid_split_surrogates_and_balance_cjk() {
        let mut trace = Trace::default();
        let c = canvas(&mut trace);
        let label = |s: &str, width| {
            let (a, b) = c.label(&s.encode_utf16().collect::<Vec<_>>(), width);
            (
                String::from_utf16(&a).unwrap(),
                String::from_utf16(&b).unwrap(),
            )
        };
        assert_eq!(label("网易云音乐", 4.), ("网易云".into(), "音乐".into()));
        assert_eq!(label("OneTwo", 3.), ("One".into(), "Two".into()));
        assert_eq!(label("x\nz", 3.), ("x z".into(), "".into()));
        assert_eq!(
            String::from_utf16(&c.elide(&"💠xyz".encode_utf16().collect::<Vec<_>>(), 2., LABEL))
                .unwrap(),
            "…"
        );
    }
    #[test]
    fn layer_order_clipping_and_drag_badge_are_drawn_in_rust() {
        let mut trace = Trace::default();
        let c = canvas(&mut trace);
        let p = sample(100);
        let cells = [
            (3, 52., false),
            (1, 700., false),
            (4, 62., true),
            (0, 72., true),
        ]
        .map(|(index, y, floating)| Render {
            index,
            bounds: rect(32., y, 44., 80.),
            scale: 1.,
            lift: 0.,
            floating,
        });
        let scene = Scene {
            hover: 0,
            selected: 3,
            hot_tab: NONE,
            drop_tab: NONE,
            insert: NONE,
            count: 2,
            selection: View::new(&[3]),
            cells: View::new(&cells),
            slots: View::new(&[]),
            query: View::new(&[]),
            marquee: rect(5., 60., 80., 80.),
            feedback: 1.,
            external: false,
            marquee_active: true,
            animated: true,
            merge: false,
            drop: false,
            title_edit: false,
            search_edit: false,
            inbox: false,
        };
        lens_organizer_draw(&c, &p, &scene);
        assert_eq!(trace.clips, 0);
        assert_eq!(trace.icons, [3, 4, 0]);
        assert_eq!(trace.names, [3, 0]);
        assert_eq!(trace.text.last().unwrap(), "2");
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Ghost {
    width: f32,
    height: f32,
    x: i32,
    y: i32,
    icon: Rect,
    kind: u32,
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_ghost_frame(kind: u32, scale: i32, dpi: u32) -> Ghost {
    let (width, height, x, y, icon) = match kind {
        0 => (188., 48., 16., 18., Rect::default()),
        1 => {
            let side = 52. * 1.12;
            (side + 12., side + 12., 0., 0., rect(6., 6., side, side))
        }
        _ => {
            let size = (44. * scale.clamp(50, 120) as f32 / 100. * 1.12).max(40.);
            let width = size.max(88.);
            (
                width,
                34. + size,
                -width / 2.,
                -34. - size / 2.,
                rect((width - size) / 2., 34., size, size),
            )
        }
    };
    let px = |v: f32| (v * if dpi == 0 { 1. } else { dpi as f32 / 96. }).round() as i32;
    Ghost {
        width,
        height,
        x: px(x),
        y: px(y),
        icon,
        kind,
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_ghost(c: &Canvas, g: &Ghost, title: Wide, hint: i32, count: usize) {
    if g.kind == 0 {
        let text = [
            "松开以调整顺序",
            "拖出窗口以分离",
            "松开以分离为新窗口",
            "松开以合并到该收纳",
        ][hint.clamp(0, 3) as usize];
        let ready = hint != 1;
        c.round(
            rect(0., 0., g.width, g.height),
            12.,
            if ready { 0x2f7cf6 } else { 0x2a2f3a },
            0.94,
        );
        c.text(title.slice(), rect(14., 6., g.width - 28., 20.), TITLE, 1.);
        c.literal(
            text,
            rect(14., 26., g.width - 28., 16.),
            Font { size: 11., ..LIST },
            if ready { 0.95 } else { 0.7 },
        );
        return;
    }
    let export = g.kind == 1;
    if c.shape(Op::Image, g.icon, 0., 0, if export { 1. } else { 0.8 }, 0) <= 0. {
        c.round(
            g.icon,
            g.icon.w * 0.22,
            WHITE,
            if export { 0.12 } else { 0.14 },
        );
    }
    if !export {
        let text = if count > 1 {
            format!("移除 {count} 项")
        } else {
            "移除".into()
        };
        let label: Vec<_> = text.encode_utf16().collect();
        let w = c.measure(&label, LIST) + 22.;
        let pill = rect((g.width - w) / 2., 0., w, 26.);
        c.round(pill, 8., 0x1c1c1e, 0.78);
        c.text(
            &label,
            pill,
            Font {
                center: true,
                ..LIST
            },
            0.95,
        );
    }
}
/// # Safety
/// The host lends aligned, non-overlapping black and white BGRA DIBs.
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_organizer_editor(
    black: *mut u32,
    white: View<u32>,
    width: u32,
    height: u32,
    dpi: u32,
    title: bool,
) -> bool {
    let input = white.slice();
    if black.is_null()
        || input.is_empty()
        || (width as usize).checked_mul(height as usize) != Some(input.len())
    {
        return false;
    }
    // SAFETY: dimensions agree with the source span and both are owned by the caller.
    let pixels = unsafe { std::slice::from_raw_parts_mut(black, input.len()) };
    let scale = if dpi == 0 { 1. } else { dpi as f32 / 96. };
    let (w, h) = (width as f32, height as f32);
    let radius = (5. * scale).min(w * 0.5).min(h * 0.5);
    for (i, (dst, &src)) in pixels.iter_mut().zip(input).enumerate() {
        let mut rgba = crate::dock::edit_matte(*dst, src);
        if title {
            let x = (i % width as usize) as f32 + 0.5;
            let y = (i / width as usize) as f32 + 0.5;
            let coverage = |inset: f32| {
                let r = (radius - inset).max(0.);
                let dx = (r + inset - x).max(x - w + inset + r).max(0.);
                let dy = (r + inset - y).max(y - h + inset + r).max(0.);
                (r + 0.5 - dx.hypot(dy)).clamp(0., 1.)
            };
            let outer = coverage(0.);
            let border = (1. - coverage(scale)) * 0.25;
            let framed = |v: u8| 255. * border + v as f32 * (1. - border);
            let alpha = (framed(rgba[3]).round() * outer).round() as u8;
            for channel in &mut rgba[..3] {
                *channel = ((framed(*channel) * outer).round() as u8).min(alpha);
            }
            rgba[3] = if outer == 1. { alpha.max(1) } else { alpha };
        } else {
            rgba[3] = rgba[3].max(1);
        }
        *dst = u32::from_le_bytes(rgba);
    }
    true
}
/// # Safety
/// The shell drag DIB has capacity for the stated number of pixels.
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_organizer_export(out: *mut u32, input: View<u32>, pixels: usize) -> bool {
    let input = input.slice();
    if out.is_null() || pixels == 0 || pixels != input.len() {
        return false;
    }
    // SAFETY: this freshly allocated destination is distinct from the input.
    let out = unsafe { std::slice::from_raw_parts_mut(out, pixels) };
    for (dst, &src) in out.iter_mut().zip(input) {
        let mut rgba = src.to_le_bytes();
        let alpha = rgba[3] as u32;
        for v in &mut rgba[..3] {
            *v = if alpha == 0 {
                0
            } else {
                ((*v as u32 * 255 + alpha / 2) / alpha).min(255) as u8
            };
        }
        *dst = u32::from_le_bytes(rgba);
    }
    true
}

#[cfg(test)]
mod ghost_tests {
    use super::*;
    #[test]
    fn ghost_hotspot_stays_on_icon_center_at_fractional_zoom() {
        for dpi in [96, 120, 144, 168, 192, 240] {
            for scale in [50, 70, 100, 120] {
                let g = lens_organizer_ghost_frame(2, scale, dpi);
                let px = dpi as f32 / 96.;
                assert!(((g.icon.x + g.icon.w / 2.) * px + g.x as f32).abs() <= 0.501);
                assert!(((g.icon.y + g.icon.h / 2.) * px + g.y as f32).abs() <= 0.501);
            }
        }
    }
    #[test]
    fn title_corners_clip_and_export_helper_receives_straight_alpha() {
        let mut pixels = [0u32; 400];
        let background = [0xffffffu32; 400];
        // SAFETY: distinct local arrays sized to the passed dimensions.
        unsafe {
            assert!(lens_organizer_editor(
                pixels.as_mut_ptr(),
                View::new(&background),
                20,
                20,
                96,
                true
            ));
            assert_eq!(pixels[0], 0);
            assert_eq!(pixels[210], 0x01000000);
            assert!(pixels[10] >> 24 > 1);
            assert!(lens_organizer_export(
                pixels.as_mut_ptr(),
                View::new(&[0x80400080, 0x00010101]),
                2
            ));
            assert_eq!(&pixels[..2], &[0x808000ff, 0]);
            assert!(!lens_organizer_export(
                pixels.as_mut_ptr(),
                View::new(&[0]),
                2
            ));
        }
    }
}

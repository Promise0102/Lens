use super::View;
pub(super) const MAX_TEXT: usize = 4096;
pub(super) const MAX_POINTS: usize = 20000;

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, Eq, PartialEq)]
pub(super) struct Point {
    pub x: i32,
    pub y: i32,
}
pub(super) fn pt(x: i32, y: i32) -> Point {
    Point { x, y }
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, Eq, PartialEq)]
pub(super) struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}
pub(super) fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
    Rect {
        left,
        top,
        right,
        bottom,
    }
}
pub(super) fn xywh(x: i32, y: i32, w: i32, h: i32) -> Rect {
    rect(x, y, x + w, y + h)
}
pub(super) const EMPTY: Rect = Rect {
    left: 0,
    top: 0,
    right: 0,
    bottom: 0,
};
pub(super) const MOVE: i32 = 16;
impl Rect {
    pub fn w(self) -> i32 {
        self.right.saturating_sub(self.left)
    }
    pub fn h(self) -> i32 {
        self.bottom.saturating_sub(self.top)
    }
    pub fn valid(self) -> bool {
        self.w() > 1 && self.h() > 1
    }
    pub fn empty(self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }
    pub fn contains(self, p: Point) -> bool {
        (self.left..self.right).contains(&p.x) && (self.top..self.bottom).contains(&p.y)
    }
    pub fn clamp(self, p: Point) -> Point {
        pt(
            p.x.max(self.left).min(self.right),
            p.y.max(self.top).min(self.bottom),
        )
    }
    pub fn constrain(self, b: Self) -> Self {
        normalize(
            b.clamp(pt(self.left, self.top)),
            b.clamp(pt(self.right, self.bottom)),
        )
    }
    pub fn intersect(self, b: Self) -> Self {
        let r = rect(
            self.left.max(b.left),
            self.top.max(b.top),
            self.right.min(b.right),
            self.bottom.min(b.bottom),
        );
        if r.empty() { EMPTY } else { r }
    }
    pub fn union(self, b: Self) -> Self {
        if !self.valid() {
            return b;
        }
        if !b.valid() {
            return self;
        }
        rect(
            self.left.min(b.left),
            self.top.min(b.top),
            self.right.max(b.right),
            self.bottom.max(b.bottom),
        )
    }
    pub fn handles(self) -> [Point; 8] {
        let Self {
            left: l,
            right: r,
            top: t,
            bottom: b,
        } = self;
        let (x, y) = (i32::midpoint(l, r), i32::midpoint(t, b));
        [
            pt(l, t),
            pt(x, t),
            pt(r, t),
            pt(r, y),
            pt(r, b),
            pt(x, b),
            pt(l, b),
            pt(l, y),
        ]
    }
}
#[unsafe(no_mangle)]
pub(super) extern "C" fn lens_shot_normalize(a: Point, b: Point) -> Rect {
    rect(a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y))
}
pub(super) use lens_shot_normalize as normalize;
#[unsafe(no_mangle)]
extern "C" fn lens_shot_clamp(p: Point, b: Rect) -> Point {
    b.clamp(p)
}
#[unsafe(no_mangle)]
extern "C" fn lens_shot_constrain(r: Rect, b: Rect) -> Rect {
    r.constrain(b)
}
#[unsafe(no_mangle)]
pub(super) extern "C" fn lens_shot_handle(r: Rect, p: Point, t: i32) -> i32 {
    for (h, id) in r.handles().into_iter().zip([3, 2, 6, 4, 12, 8, 9, 1]) {
        if t >= 0 && h.x.abs_diff(p.x) <= t as u32 && h.y.abs_diff(p.y) <= t as u32 {
            return id;
        }
    }
    if r.contains(p) { MOVE } else { 0 }
}
#[unsafe(no_mangle)]
pub(super) extern "C" fn lens_shot_drag(mut r: Rect, handle: i32, d: Point, b: Rect) -> Rect {
    if handle == MOVE {
        let x = r
            .left
            .saturating_add(d.x)
            .min(b.right.saturating_sub(r.w()))
            .max(b.left);
        let y = r
            .top
            .saturating_add(d.y)
            .min(b.bottom.saturating_sub(r.h()))
            .max(b.top);
        return xywh(x, y, r.w(), r.h());
    }
    if handle & 1 != 0 {
        r.left = r.left.saturating_add(d.x)
    }
    if handle & 2 != 0 {
        r.top = r.top.saturating_add(d.y)
    }
    if handle & 4 != 0 {
        r.right = r.right.saturating_add(d.x)
    }
    if handle & 8 != 0 {
        r.bottom = r.bottom.saturating_add(d.y)
    }
    r.constrain(b)
}
#[unsafe(no_mangle)]
pub(super) extern "C" fn lens_shot_toolbar(s: Rect, b: Rect, w: i32, h: i32, gap: i32) -> Rect {
    let (w, h) = (w.min(b.w()), h.min(b.h()));
    let x = (s.right - w).max(b.left).min(b.right - w);
    let mut y = s.bottom + gap;
    if y + h > b.bottom {
        y = s.top - gap - h
    }
    xywh(x, y.max(b.top).min(b.bottom - h), w, h)
}

pub(super) const SELECT: i32 = 0;
pub(super) const SHAPE: i32 = 1;
pub(super) const ARROW: i32 = 2;
pub(super) const PEN: i32 = 3;
pub(super) const MARKER: i32 = 4;
pub(super) const MOSAIC: i32 = 5;
pub(super) const TEXT: i32 = 6;
pub(super) const ERASER: i32 = 7;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(super) struct Style {
    pub tool: i32,
    pub color: u32,
    pub width: i32,
    pub variant: i32,
    pub size: i32,
    pub brush: i32,
    pub bold: bool,
    pub italic: bool,
    pub outline: bool,
}
impl Style {
    pub fn radius(self) -> i32 {
        if self.brush > 0 {
            (self.brush / 2).max(1)
        } else {
            lens_shot_radius(self.width)
        }
    }
    pub fn font(self) -> f64 {
        if self.size > 0 {
            self.size as f64
        } else {
            (self.width as f64 + 18.).max(1.)
        }
    }
    pub fn tolerance(self) -> f64 {
        if self.tool == MOSAIC && self.variant >= 2 {
            self.radius() as f64
        } else {
            self.width as f64 * if self.tool == MARKER { 2.5 } else { 0.5 }
        }
    }
    pub fn head(self) -> f64 {
        (self.width as f64 * 4.).max(12.)
    }
    pub fn tapered(self, d: f64) -> [(f64, f64); 6] {
        let h = self.head().min(d * 0.6);
        let neck = (self.width.max(1) as f64 * 0.9).min(h * 0.35);
        let s = d - h;
        [
            (0., 0.),
            (s, neck),
            (s, h * 0.5),
            (d, 0.),
            (s, -h * 0.5),
            (s, -neck),
        ]
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_shot_radius(width: i32) -> i32 {
    width.saturating_mul(5).max(8)
}
#[unsafe(no_mangle)]
extern "C" fn lens_shot_brush(s: Style) -> i32 {
    s.radius()
}
#[unsafe(no_mangle)]
extern "C" fn lens_shot_font(s: Style) -> f64 {
    s.font()
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Mark {
    pub style: Style,
    pub points: View<Point>,
    pub text: View<u16>,
    pub family: View<u16>,
}
#[derive(Clone, Default)]
pub(super) struct Annotation {
    pub style: Style,
    pub points: Vec<Point>,
    pub text: Vec<u16>,
    pub family: Vec<u16>,
}
impl Annotation {
    pub fn view(&self) -> Mark {
        Mark {
            style: self.style,
            points: self.points.as_slice().into(),
            text: self.text.as_slice().into(),
            family: self.family.as_slice().into(),
        }
    }
    fn valid(&self) -> bool {
        (1..=MAX_POINTS).contains(&self.points.len())
            && self.text.len() <= MAX_TEXT
            && (0..=200).contains(&self.style.size)
            && self.family.len() <= 128
            && (self.style.tool != TEXT || !self.text.is_empty())
    }
    fn bytes(&self) -> usize {
        // Keep the original x64 MSVC snapshot budget even when sharing point buffers.
        128 + self.points.len() * 8 + (self.text.len() + self.family.len()) * 2
    }
}
fn segment(x: f64, y: f64, (ax, ay): (f64, f64), (bx, by): (f64, f64)) -> f64 {
    let (dx, dy) = (bx - ax, by - ay);
    let n = dx * dx + dy * dy;
    let t = if n > 0. {
        (((x - ax) * dx + (y - ay) * dy) / n).clamp(0., 1.)
    } else {
        0.
    };
    (x - ax - t * dx).hypot(y - ay - t * dy)
}
#[unsafe(no_mangle)]
extern "C" fn lens_shot_distance(p: Point, a: Point, b: Point) -> f64 {
    segment(
        p.x as f64,
        p.y as f64,
        (a.x as f64, a.y as f64),
        (b.x as f64, b.y as f64),
    )
}
#[unsafe(no_mangle)]
extern "C" fn lens_shot_hit(a: Mark, p: Point, radius: i32) -> bool {
    let points = a.points.slice();
    let Some(&first) = points.first() else {
        return false;
    };
    let last = points[points.len() - 1];
    let r = normalize(first, last);
    let s = a.style;
    let radius = radius as f64;
    let tolerance = radius + s.tolerance();
    let x = p.x as f64 - first.x as f64;
    let y = p.y as f64 - first.y as f64;
    let near = |u, v| lens_shot_distance(p, u, v) <= tolerance;
    match s.tool {
        TEXT => {
            let text = a.text.slice();
            if text.is_empty() {
                return false;
            }
            let mut lines = 0;
            let mut longest = 0;
            for line in text.split(|&c| c == 10) {
                lines += 1;
                longest = longest.max(
                    line.iter()
                        .map(|c| match c {
                            9 => 8,
                            13 => 0,
                            _ => 1,
                        })
                        .sum::<usize>(),
                )
            }
            let f = s.font();
            let margin = radius
                + 3.
                + f * if s.italic { 0.5 } else { 0.25 }
                + if s.outline { (f / 24.).max(1.) } else { 0. };
            x >= -margin
                && y >= -margin
                && x < f.max(longest as f64 * f * if s.bold { 1.2 } else { 1.1 }) + margin
                && y < lines as f64 * f * 1.8 + margin
        }
        MOSAIC if s.variant < 2 => r.contains(p),
        ARROW => {
            let (dx, dy) = (
                last.x as f64 - first.x as f64,
                last.y as f64 - first.y as f64,
            );
            let d = dx.hypot(dy);
            let (ux, uy) = if d > 0. { (dx / d, dy / d) } else { (1., 0.) };
            let (along, across) = (x * ux + y * uy, -x * uy + y * ux);
            let polygon = |vertices: &[(f64, f64)]| {
                let mut inside = false;
                let mut prev = vertices[vertices.len() - 1];
                for &v in vertices {
                    if segment(along, across, prev, v) <= radius {
                        return true;
                    }
                    if (v.1 > across) != (prev.1 > across)
                        && along < (prev.0 - v.0) * (across - v.1) / (prev.1 - v.1) + v.0
                    {
                        inside = !inside
                    }
                    prev = v;
                }
                inside
            };
            if s.variant == 3 && d > 0. {
                return polygon(&s.tapered(d));
            }
            let (inset, half) = (s.head() * 0.45_f64.cos(), s.head() * 0.45_f64.sin());
            near(first, last)
                || matches!(s.variant, 0 | 2)
                    && polygon(&[(d, 0.), (d - inset, half), (d - inset, -half)])
                || s.variant == 2 && polygon(&[(0., 0.), (inset, half), (inset, -half)])
        }
        SHAPE => match s.variant {
            2 => r.contains(p),
            1 | 3 => {
                let (rx, ry) = ((r.w() as f64 * 0.5).max(1.), (r.h() as f64 * 0.5).max(1.));
                let d = ((p.x as f64 - r.left as f64 - rx) / rx)
                    .hypot((p.y as f64 - r.top as f64 - ry) / ry);
                if s.variant == 3 {
                    d <= 1.
                } else {
                    (d - 1.).abs() * rx.min(ry) <= tolerance
                }
            }
            _ => {
                let [a, _, b, _, c, _, d, _] = r.handles();
                near(a, b) || near(b, c) || near(c, d) || near(d, a)
            }
        },
        _ => points.windows(2).any(|w| near(w[0], w[1])) || near(first, first),
    }
}

// Every operation appends a single annotation. Snapshots are therefore prefixes
// of one list, and updating a prior prefix must not change a retained redo state.
use std::rc::Rc;
#[derive(Default)]
pub(super) struct History {
    states: Vec<Vec<Rc<Annotation>>>,
    index: usize,
}
impl History {
    pub fn items(&self) -> &[Rc<Annotation>] {
        self.states.get(self.index).map_or(&[], Vec::as_slice)
    }
    fn bytes(state: &[Rc<Annotation>]) -> usize {
        24 + state.iter().map(|a| a.bytes()).sum::<usize>()
    }
    pub fn add(&mut self, a: Annotation) -> bool {
        if !a.valid()
            || self.items().len() >= 256
            || Self::bytes(self.items()) + a.bytes() > 16 * 1024 * 1024
        {
            return false;
        }
        if self.states.is_empty() {
            self.states.push(vec![])
        }
        self.states.truncate(self.index + 1);
        let mut next = self.items().to_vec();
        next.push(Rc::new(a));
        self.states.push(next);
        let mut bytes = 0;
        let mut keep = 0;
        for state in self.states.iter().rev().take(65) {
            bytes += Self::bytes(state);
            if keep > 0 && bytes > 32 * 1024 * 1024 {
                break;
            }
            keep += 1;
        }
        self.states.drain(..self.states.len() - keep);
        self.index = keep - 1;
        true
    }
    pub fn update(&mut self, a: Annotation) -> bool {
        if !a.valid() {
            return false;
        }
        let Some(last) = self.states.get_mut(self.index).and_then(|s| s.last_mut()) else {
            return false;
        };
        *last = Rc::new(a);
        true
    }
    pub fn can_undo(&self) -> bool {
        self.index > 0
    }
    pub fn can_redo(&self) -> bool {
        self.index + 1 < self.states.len()
    }
    pub fn undo(&mut self) -> bool {
        if self.can_undo() {
            self.index -= 1;
            true
        } else {
            false
        }
    }
    pub fn redo(&mut self) -> bool {
        if self.can_redo() {
            self.index += 1;
            true
        } else {
            false
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_shot_history_new() -> *mut History {
    Box::into_raw(Box::default())
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_shot_history_free(h: *mut History) {
    if !h.is_null() {
        drop(unsafe { Box::from_raw(h) })
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_shot_history_edit(h: &mut History, a: Mark, update: bool) -> bool {
    if a.points.len > MAX_POINTS || a.text.len > MAX_TEXT || a.family.len > 128 {
        return false;
    }
    let a = Annotation {
        style: a.style,
        points: a.points.slice().to_vec(),
        text: a.text.slice().to_vec(),
        family: a.family.slice().to_vec(),
    };
    if update { h.update(a) } else { h.add(a) }
}
#[unsafe(no_mangle)]
extern "C" fn lens_shot_history_control(h: &mut History, op: i32) -> bool {
    match op {
        0 => h.can_undo(),
        1 => h.can_redo(),
        2 => h.undo(),
        3 => h.redo(),
        4 => {
            *h = History::default();
            true
        }
        _ => false,
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_shot_item(h: &History, index: usize, out: &mut Mark) -> bool {
    let Some(a) = h.items().get(index) else {
        return false;
    };
    *out = a.view();
    true
}

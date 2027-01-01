//! Events complete before a host effect (capture, modal dialog, control update)
//! runs. Win32 can re-enter synchronously, so no mutable borrow spans a callback.
use super::*;

// Discriminants match screenshot_ffi.h. Keep unknown input inert.
mod input {
    pub(super) const DOWN: i32 = 0;
    pub(super) const MOTION: i32 = 1;
    pub(super) const UP: i32 = 2;
    pub(super) const CAPTURE_LOST: i32 = 3;
    pub(super) const COMMAND: i32 = 4;
    pub(super) const KEY: i32 = 5;
    pub(super) const RIGHT_CLICK: i32 = 6;
    pub(super) const DOUBLE_CLICK: i32 = 7;
    pub(super) const WHEEL: i32 = 8;
    pub(super) const CLOSE_SIZE: i32 = 9;
    pub(super) const COLOR: i32 = 10;
    pub(super) const FAMILY: i32 = 11;
    pub(super) const FONT_SIZE: i32 = 12;
    pub(super) const ARROW_STYLE: i32 = 13;
    pub(super) const STRENGTH: i32 = 14;
    pub(super) const STROKE: i32 = 15;
    pub(super) const NUMERIC: i32 = 16;
    pub(super) const DPI: i32 = 17;
    pub(super) const EXPORT: i32 = 18;
    pub(super) const PIN_LIMIT: i32 = 19;
    pub(super) const CONTROL_KEY: i32 = 20;
    pub(super) const EDIT_KEY: i32 = 21;
}

const UNDO: i32 = 7;
const REDO: i32 = 8;
const CLOSE: i32 = 9;
const PIN: i32 = 10;
const SAVE: i32 = 11;
const COPY: i32 = 12;

const PAINT: u32 = 1;
const REFRESH: u32 = 2;
const CAPTURE: u32 = 4;
const RELEASE: u32 = 8;
const STOP: u32 = 16;
const UPDATE_TEXT: u32 = 32;
const CHOOSE: u32 = 64;
const FINISH_TEXT: u32 = 128;
const CANCEL_TEXT: u32 = 256;
const RESIZE_TEXT: u32 = 512;
const SYNC_SLIDER: u32 = 1024;
const SYNC_VALUE: u32 = 2048;
const AGAIN: u32 = 4096;
const SKIP: u32 = 8192;

#[repr(C)]
#[derive(Default, Debug)]
pub(super) struct Effect {
    pub flags: u32,
    pub dirty: Rect,
    pub edit: Rect,
    pub output: i32,
}
fn effect(flags: u32) -> Effect {
    Effect {
        flags,
        ..Effect::default()
    }
}

#[repr(C)]
#[derive(Default)]
struct State {
    selection: Rect,
    style: Style,
    family: i32,
    stroke: i32,
    strength: i32,
    scale: f32,
    busy: bool,
    exportable: bool,
}

#[cfg(target_pointer_width = "64")]
const _: () = {
    use std::mem::size_of;
    assert!(size_of::<Style>() == 28 && size_of::<Mark>() == 80);
    assert!(size_of::<State>() == 64 && size_of::<Layout>() == 984 && size_of::<Effect>() == 40);
};

#[derive(Default)]
enum Gesture {
    #[default]
    Idle,
    Select(Point),
    Drag {
        start: Rect,
        anchor: Point,
        handle: i32,
    },
    Draw,
}
#[derive(Default)]
pub(super) struct Editor {
    pub selection: Rect,
    pub bounds: Rect,
    pub style: Style,
    pub scale: f32,
    pub layout: Layout,
    pub strength: i32,
    pub size_open: bool,
    pub hover: i32,
    pub history: History,
    pub error: &'static str,
    gesture: Gesture,
    painted: Rect,
    pending: Option<Annotation>,
    family: i32,
    latest: Option<i32>,
    blocked: bool,
    busy: bool,
}
impl Editor {
    fn new() -> Self {
        Self {
            style: Style {
                color: 0xff0000,
                width: 3,
                brush: 39,
                size: 20,
                ..Style::default()
            },
            scale: 1.,
            strength: 3,
            hover: -1,
            ..Self::default()
        }
    }
    pub fn moving(&self) -> bool {
        matches!(self.gesture, Gesture::Select(_) | Gesture::Drag { .. })
    }
    pub fn drawing(&self) -> bool {
        matches!(self.gesture, Gesture::Draw)
    }
    fn idle(&self) -> bool {
        matches!(self.gesture, Gesture::Idle)
    }
    fn editing(&self) -> bool {
        self.pending.as_ref().is_some_and(|a| a.style.tool == TEXT)
    }
    fn exportable(&self) -> bool {
        self.selection.valid() && self.idle() && !self.blocked && !self.editing()
    }
    pub fn brush_tool(&self) -> bool {
        matches!(self.style.tool, MOSAIC | ERASER)
    }
    pub fn stroke(&self) -> i32 {
        if self.brush_tool() {
            self.style.brush
        } else {
            self.style.width
        }
    }
    fn set_stroke(&mut self, n: i32) {
        let n = n.clamp(CONTROLS.stroke_min, CONTROLS.stroke_max);
        if self.brush_tool() {
            self.style.brush = n
        } else {
            self.style.width = n
        }
    }
    fn mark_style(&self) -> Style {
        let mut s = self.style;
        if s.tool == MOSAIC {
            s.width = self.strength
        }
        s
    }
    fn family(&self) -> Vec<u16> {
        FONTS[self.family as usize].encode_utf16().collect()
    }
    fn update(&mut self, flags: u32) -> Effect {
        let style = self.mark_style();
        if flags & UPDATE_TEXT != 0 && self.editing() {
            let family = self.family();
            if let Some(a) = self.pending.as_mut() {
                a.style = style;
                a.family = family
            }
        }
        if self.latest == Some(style.tool)
            && let Some(last) = self.history.items().last()
        {
            let mut a = (**last).clone();
            a.style = style;
            a.family = self.family();
            if self.history.update(a) {
                return effect(flags | REFRESH);
            }
        }
        effect(flags)
    }
    fn commit(&mut self) {
        if let Some(a) = self.pending.take() {
            let tool = a.style.tool;
            if self.history.add(a) {
                self.latest = Some(tool)
            } else {
                // A missing redaction must never lead to an apparently successful export.
                self.blocked = true;
                self.error = "已达编辑上限，请撤销后重新标注";
            }
        }
    }
    fn option(&mut self, id: i32) -> Effect {
        match id {
            0 => self.size_open = !self.size_open,
            2..=5 => self.style.variant = id - 2,
            7 => self.style.bold = !self.style.bold,
            8 => self.style.italic = !self.style.italic,
            9 => self.style.outline = !self.style.outline,
            10..=13 => self.style.variant = VARIANTS[(id - 10) as usize],
            20..=43 => self.style.color = COLORS[(id - 20) as usize],
            44 => {
                self.busy = true;
                return effect(CHOOSE);
            }
            _ => return effect(0),
        }
        self.update(UPDATE_TEXT | PAINT)
    }
    fn action(&mut self, cmd: i32) -> Effect {
        if self.busy {
            return effect(0);
        }
        if cmd == CLOSE {
            return effect(STOP);
        }
        if !self.idle() {
            return effect(0);
        }
        self.error = "";
        if self.editing() {
            return effect(FINISH_TEXT | AGAIN);
        }
        if self.blocked && !matches!(cmd, UNDO | REDO) {
            self.error = "标注未保存，请撤销后重新标注";
            return effect(PAINT);
        }
        match cmd {
            0..=6 => {
                self.latest = None;
                self.style.tool = if self.style.tool == cmd + 1 {
                    SELECT
                } else {
                    cmd + 1
                };
                self.size_open = false;
                self.style.variant = if self.style.tool == MOSAIC { 2 } else { 0 };
                if self.style.tool == MARKER {
                    self.style.color = 0xffff00
                }
                effect(PAINT)
            }
            UNDO => {
                self.latest = None;
                self.blocked = false;
                self.history.undo();
                effect(REFRESH)
            }
            REDO => {
                self.latest = None;
                if self.blocked {
                    return effect(PAINT);
                }
                self.history.redo();
                effect(REFRESH)
            }
            PIN | COPY | SAVE if self.exportable() => {
                self.busy = cmd != PIN;
                Effect {
                    output: cmd,
                    ..Effect::default()
                }
            }
            _ => effect(0),
        }
    }
    fn handle(&self, p: Point) -> i32 {
        if self.selection.valid() {
            lens_shot_handle(self.selection, p, (7. * self.scale) as i32)
        } else {
            0
        }
    }
    fn down(&mut self, p: Point) -> Effect {
        if self.busy {
            return effect(0);
        }
        if let Some(i) = self.layout.button(p) {
            return self.action(i);
        }
        if self.layout.options.contains(p) {
            let Some(b) = self.layout.options().iter().find(|b| b.area.contains(p)) else {
                return effect(0);
            };
            return self.option(b.id);
        }
        if self.layout.popup.contains(p) {
            return effect(0);
        }
        if self.editing() {
            return effect(FINISH_TEXT | AGAIN);
        }
        let mut result = effect(if self.size_open { PAINT } else { 0 });
        self.size_open = false;
        self.latest = None;
        self.error = "";
        let anchor = self.bounds.clamp(p);
        let handle = self.handle(p);
        if handle == MOVE && self.style.tool != SELECT {
            let a = Annotation {
                style: self.mark_style(),
                points: vec![p],
                family: self.family(),
                text: vec![],
            };
            if self.style.tool == TEXT {
                let w = ((120. * self.scale) as i32).min(self.selection.right - p.x);
                let h = (((self.style.size + 14) as f32 * self.scale) as i32)
                    .min(self.selection.bottom - p.y);
                if w >= 20 && h >= 20 {
                    result.edit = xywh(p.x, p.y, w, h);
                    self.pending = Some(a)
                }
                return result;
            }
            self.pending = Some(a);
            self.gesture = Gesture::Draw;
            self.painted = EMPTY;
            result.dirty = self.stroke_damage();
        } else if handle != 0 {
            self.gesture = Gesture::Drag {
                start: self.selection,
                anchor,
                handle,
            };
        } else {
            self.gesture = Gesture::Select(anchor);
            self.selection = EMPTY;
            self.history = History::default();
            self.blocked = false;
            result.flags |= REFRESH;
        }
        result.flags |= CAPTURE;
        result
    }
    fn stroke_damage(&mut self) -> Rect {
        let next = self.pending.as_ref().map_or(EMPTY, |a| {
            pixels::lens_shot_damage(a.view(), self.selection, 0., 0.)
        });
        let dirty = self.painted.union(next);
        self.painted = next;
        dirty
    }
    fn motion(&mut self, p: Point) -> Effect {
        match self.gesture {
            Gesture::Select(anchor) => {
                self.selection = normalize(anchor, self.bounds.clamp(p));
                effect(PAINT)
            }
            Gesture::Drag {
                start,
                anchor,
                handle,
            } => {
                self.selection = lens_shot_drag(
                    start,
                    handle,
                    pt(p.x - anchor.x, p.y - anchor.y),
                    self.bounds,
                );
                effect(PAINT)
            }
            Gesture::Draw => {
                if let Some(a) = self.pending.as_mut()
                    && a.points.len() <= MAX_POINTS
                {
                    // Retain one overflow point. Rejecting the entire stroke is safer than
                    // silently publishing an incomplete redaction.
                    let p = self.selection.clamp(p);
                    if matches!(self.style.tool, PEN | MARKER | ERASER)
                        || self.style.tool == MOSAIC && self.style.variant >= 2
                    {
                        if a.points.last() != Some(&p) {
                            a.points.push(p)
                        }
                    } else if a.points.len() == 1 {
                        a.points.push(p)
                    } else if let Some(last) = a.points.last_mut() {
                        *last = p
                    }
                }
                Effect {
                    dirty: self.stroke_damage(),
                    ..Effect::default()
                }
            }
            Gesture::Idle => {
                let hover = self.layout.button(p).unwrap_or(-1);
                if hover == self.hover {
                    return effect(0);
                }
                self.hover = hover;
                Effect {
                    dirty: self.layout.toolbar,
                    ..Effect::default()
                }
            }
        }
    }
    fn finish(&mut self, p: Option<Point>) -> Effect {
        if self.idle() {
            return effect(0);
        }
        if let Some(p) = p {
            self.motion(p);
        }
        let paint = if p.is_some() && matches!(self.gesture, Gesture::Select(_)) {
            PAINT
        } else {
            REFRESH
        };
        if self.drawing() {
            self.commit()
        }
        self.painted = EMPTY;
        self.gesture = Gesture::Idle;
        effect(paint | if p.is_some() { RELEASE } else { 0 })
    }
    fn key(&mut self, key: i32, ctrl: bool, shift: bool) -> Effect {
        if self.busy {
            return effect(0);
        }
        let step = if shift { 10 } else { 1 };
        let d = match key {
            27 => return effect(STOP),
            90 if ctrl => return self.action(if shift { REDO } else { UNDO }),
            89 if ctrl => return self.action(REDO),
            67 if ctrl => return self.action(COPY),
            83 if ctrl => return self.action(SAVE),
            13 if self.selection.valid() => return self.action(COPY),
            32 => {
                if self.editing() {
                    return effect(FINISH_TEXT | AGAIN);
                }
                self.style.tool = SELECT;
                return effect(PAINT);
            }
            37 => pt(-step, 0),
            38 => pt(0, -step),
            39 => pt(step, 0),
            40 => pt(0, step),
            _ => return effect(SKIP),
        };
        if !self.selection.valid() || self.style.tool != SELECT {
            return effect(SKIP);
        }
        self.selection = lens_shot_drag(self.selection, MOVE, d, self.bounds);
        effect(REFRESH)
    }
    fn event(&mut self, kind: i32, p: Point, n: i32) -> Effect {
        use input::*;
        match kind {
            DOWN => self.down(p),
            MOTION => self.motion(p),
            UP => self.finish(Some(p)),
            CAPTURE_LOST => self.finish(None),
            COMMAND if self.selection.valid() => self.action(n),
            KEY => self.key(n, p.x != 0, p.y != 0),
            CONTROL_KEY if matches!(n, 13 | 27) || p.x != 0 && matches!(n, 90 | 89 | 67 | 83) => {
                self.key(n, p.x != 0, p.y != 0)
            }
            CONTROL_KEY => effect(SKIP),
            EDIT_KEY if n == 27 => effect(CANCEL_TEXT | PAINT),
            EDIT_KEY if n == 13 && p.y == 0 => effect(FINISH_TEXT),
            EDIT_KEY => effect(SKIP),
            RIGHT_CLICK => {
                if self.style.tool == SELECT {
                    effect(CANCEL_TEXT | STOP)
                } else {
                    self.style.tool = SELECT;
                    effect(CANCEL_TEXT | PAINT)
                }
            }
            DOUBLE_CLICK if self.style.tool == SELECT && self.selection.contains(p) => {
                self.action(COPY)
            }
            WHEEL
                if self.selection.valid()
                    && !self.drawing()
                    && !matches!(self.style.tool, TEXT | SELECT) =>
            {
                self.set_stroke(self.stroke() + if n > 0 { 1 } else { -1 });
                self.update(PAINT)
            }
            CLOSE_SIZE if !matches!(n, 13 | 27) => effect(SKIP),
            CLOSE_SIZE => {
                self.size_open = false;
                effect(PAINT)
            }
            COLOR => {
                self.busy = false;
                if n >= 0 {
                    self.style.color = n as u32
                }
                self.update(UPDATE_TEXT | PAINT)
            }
            FAMILY | FONT_SIZE | ARROW_STYLE => {
                match kind {
                    FAMILY if (n as usize) < FONTS.len() => self.family = n,
                    FONT_SIZE if (n as usize) < SIZES.len() => self.style.size = SIZES[n as usize],
                    ARROW_STYLE if (0..4).contains(&n) => self.style.variant = n,
                    _ => return effect(0),
                }
                self.update(UPDATE_TEXT | RESIZE_TEXT | PAINT)
            }
            STRENGTH | STROKE | NUMERIC => {
                let mut result = if kind == NUMERIC {
                    self.set_stroke(n);
                    effect(SYNC_SLIDER)
                } else if kind == STRENGTH {
                    self.strength = n.clamp(CONTROLS.strength_min, CONTROLS.strength_max);
                    self.update(0)
                } else {
                    self.set_stroke(n);
                    self.update(SYNC_VALUE)
                };
                result.dirty = self.layout.options;
                result
            }
            DPI => {
                self.scale = n.max(1) as f32 / 96.;
                effect(PAINT)
            }
            EXPORT => {
                self.busy = false;
                if n == 1 {
                    self.latest = None;
                    return effect(STOP);
                }
                self.error = match n {
                    2 => "剪贴板暂不可用，请重试",
                    3 => SAVE_ERROR,
                    4 => "贴图创建失败",
                    _ => "",
                };
                effect(PAINT)
            }
            PIN_LIMIT if n >= 12 || p.x > 64 * 1024 * 1024 => {
                self.error = "请先关闭一张贴图";
                effect(PAINT)
            }
            _ => effect(0),
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_shot_new() -> *mut Editor {
    Box::into_raw(Box::new(Editor::new()))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_shot_free(e: *mut Editor) {
    if !e.is_null() {
        drop(unsafe { Box::from_raw(e) })
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_shot_reset(e: &mut Editor, bounds: Rect) {
    // The original editor retained style preferences between captures.
    let mut style = e.style;
    style.tool = SELECT;
    style.variant = 0;
    *e = Editor {
        bounds,
        style,
        family: e.family,
        strength: e.strength,
        ..Editor::new()
    };
}
#[unsafe(no_mangle)]
extern "C" fn lens_shot_state(e: &Editor) -> State {
    State {
        selection: e.selection,
        style: e.style,
        family: e.family,
        stroke: e.stroke(),
        strength: e.strength,
        scale: e.scale,
        busy: e.busy,
        exportable: e.exportable(),
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_shot_layout(e: &mut Editor, work: Rect, out: &mut Layout) {
    e.layout = e.layout(work);
    *out = e.layout;
}
#[unsafe(no_mangle)]
extern "C" fn lens_shot_event(e: &mut Editor, kind: i32, p: Point, n: i32) -> Effect {
    e.event(kind, p, n)
}
#[unsafe(no_mangle)]
extern "C" fn lens_shot_text(e: &mut Editor, text: View<u16>) {
    if !e.editing() {
        return;
    }
    if text.len == 0 {
        e.pending = None;
        return;
    }
    if let Some(a) = e.pending.as_mut() {
        a.text.extend(text.slice().iter().take(MAX_TEXT + 1))
    }
    e.commit();
}
#[unsafe(no_mangle)]
extern "C" fn lens_shot_measure(e: &Editor, p: Point, width: f32, height: f32) -> Point {
    let scale = e.scale;
    let dim = |n: f32| (n * scale) as i32;
    let w = dim(80.)
        .max((width + 18. * scale).ceil() as i32)
        .max(dim(40.))
        .min(40.max(e.selection.right - p.x));
    let h = dim((e.style.size + 14) as f32)
        .max((height + 8. * scale).ceil() as i32)
        .max(dim(24.))
        .min(24.max(e.selection.bottom - p.y));
    pt(w, h)
}
#[unsafe(no_mangle)]
extern "C" fn lens_shot_mark(e: &Editor, index: i32, out: &mut Mark) -> bool {
    let a = if index < 0 {
        e.pending.as_ref().filter(|_| e.drawing())
    } else {
        e.history.items().get(index as usize).map(|v| v.as_ref())
    };
    if let Some(a) = a {
        *out = a.view();
        true
    } else {
        false
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_shot_dirty(e: &Editor, area: Rect) -> Rect {
    let r = area.constrain(e.bounds);
    if e.drawing() && r.valid() {
        r.union(e.painted)
    } else {
        r
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_shot_cursor(e: &Editor, p: Point) -> i32 {
    if e.layout.button(p).is_some() || e.layout.options.contains(p) {
        return 1;
    }
    match e.handle(p) {
        3 | 12 => 2,
        6 | 9 => 3,
        1 | 4 => 4,
        2 | 8 => 5,
        MOVE if e.style.tool == SELECT => 6,
        _ if e.style.tool == TEXT => 7,
        _ if e.selection.contains(p)
            && (e.style.tool == ERASER || e.style.tool == MOSAIC && e.style.variant >= 2) =>
        {
            8
        }
        _ => 0,
    }
}
#[repr(C)]
struct Cursor {
    size: i32,
    and: [u8; 1568],
    xor: [u8; 1568],
}
#[unsafe(no_mangle)]
extern "C" fn lens_shot_brush_cursor(diameter: i32, out: &mut Cursor) {
    let d = diameter.clamp(3, CONTROLS.stroke_max);
    let size = (d + 22) / 16 * 16;
    let mid = size / 2;
    out.size = size;
    out.and.fill(255);
    out.xor.fill(0);
    let radius = d as f64 / 2.;
    for y in 0..size {
        for x in 0..size {
            let distance = ((x - mid) as f64).hypot((y - mid) as f64);
            if (distance - radius).abs() > 0.85
                && !(x == mid && (y - mid).abs() <= 2)
                && !(y == mid && (x - mid).abs() <= 2)
            {
                continue;
            }
            let i = ((y * size + x) / 8) as usize;
            let bit = 0x80 >> (x % 8);
            out.and[i] &= !bit;
            if distance <= radius {
                out.xor[i] |= bit
            }
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_shot_zoom(size: Point, zoom: &mut f32, delta: i32) -> Point {
    if delta == 0 {
        *zoom = 1.;
        return size;
    }
    *zoom = (*zoom * if delta > 0 { 1.1 } else { 1. / 1.1 }).clamp(0.1, 4.);
    pt(
        ((size.x as f32 * *zoom) as i32).max(16),
        ((size.y as f32 * *zoom) as i32).max(16),
    )
}

#[unsafe(no_mangle)]
extern "C" fn lens_shot_pin_key(key: i32, ctrl: bool) -> i32 {
    match key {
        27 => 4,
        67 if ctrl => 1,
        83 if ctrl => 2,
        _ => 0,
    }
}
#[cfg(test)]
#[path = "tests.rs"]
mod tests;

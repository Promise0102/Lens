//! Synchronous drawing primitives. The foreign context only owns the
//! Direct2D target and DirectWrite caches, never the island's visual state.
#![allow(clippy::too_many_arguments)]
use super::Text;
use std::ffi::c_void;

pub(super) const WHITE: u32 = 0xffffff;
pub(super) const NORMAL: u32 = 400;
pub(super) const MEDIUM: u32 = 500;
pub(super) const SEMIBOLD: u32 = 600;
pub(super) const BOLD: u32 = 700;
pub(super) const LEFT: u32 = 0;
pub(super) const CENTER: u32 = 1;
pub(super) const RIGHT: u32 = 2;

#[repr(C)]
#[derive(Default, Clone, Copy, Debug)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl Rect {
    pub(super) fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
}
pub(super) fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

#[repr(u32)]
#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub(super) enum Op {
    #[default]
    Round,
    Ellipse,
    Line,
    Arc,
    Polygon,
    Push,
    Pop,
    Text,
    Fold,
    Measure,
    Image,
    Frame,
    Wrapped,
    MeasureWrap,
    Resource,
    Offset,
    Dashed,
    Scale,
}
#[repr(C)]
#[derive(Default)]
pub(super) struct Cmd {
    pub op: Op,
    pub area: Rect,
    pub color: u32,
    pub alpha: f32,
    pub size: f32,
    pub a: f32,
    pub b: f32,
    pub weight: u32,
    pub align: u32,
    pub face: u32,
    pub data: *const c_void,
    pub len: usize,
}
const _: () = assert!(std::mem::size_of::<Cmd>() == 72);

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Canvas {
    pub(super) ctx: *mut c_void,
    pub(super) draw: unsafe extern "C" fn(*mut c_void, &Cmd) -> f32,
}

pub(super) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

impl Canvas {
    fn emit(&self, cmd: Cmd) -> f32 {
        // The function pointer and canvas remain valid for one synchronous
        // render. Data passed to a primitive is borrowed until it returns.
        unsafe { (self.draw)(self.ctx, &cmd) }
    }
    pub fn resource(&self, id: u32, area: Rect) {
        self.emit(Cmd {
            op: Op::Resource,
            color: id,
            area,
            ..Cmd::default()
        });
    }
    pub fn scale(&self, value: f32) {
        self.emit(Cmd {
            op: Op::Scale,
            a: value,
            ..Cmd::default()
        });
    }
    pub fn offset(&self, x: f32, y: f32) {
        self.emit(Cmd {
            op: Op::Offset,
            a: x,
            b: y,
            ..Cmd::default()
        });
    }
    pub fn wrapped(&self, s: &[u16], area: Rect, size: f32, color: u32, alpha: f32, weight: u32) {
        if s.is_empty() {
            return;
        }
        self.wrap_aligned(s, area, size, color, alpha, weight, LEFT);
    }
    pub fn wrap_aligned(
        &self,
        s: &[u16],
        area: Rect,
        size: f32,
        color: u32,
        alpha: f32,
        weight: u32,
        align: u32,
    ) {
        self.emit(Cmd {
            op: Op::Wrapped,
            align,
            area,
            size,
            color,
            alpha,
            weight,
            data: s.as_ptr().cast(),
            len: s.len(),
            ..Cmd::default()
        });
    }
    pub fn wrap_height(&self, s: &[u16], width: f32, size: f32, weight: u32) -> f32 {
        if s.is_empty() {
            return 0.;
        }
        self.emit(Cmd {
            op: Op::MeasureWrap,
            a: width,
            size,
            weight,
            data: s.as_ptr().cast(),
            len: s.len(),
            ..Cmd::default()
        })
    }
    pub fn round(&self, area: Rect, size: f32, color: u32, alpha: f32) {
        self.emit(Cmd {
            op: Op::Round,
            area,
            color,
            alpha,
            size,
            ..Cmd::default()
        });
    }
    pub fn dashed(&self, area: Rect, size: f32, color: u32, alpha: f32, thickness: f32) {
        self.emit(Cmd {
            op: Op::Dashed,
            area,
            size,
            color,
            alpha,
            a: thickness,
            ..Cmd::default()
        });
    }
    pub fn ellipse(&self, area: Rect, color: u32, alpha: f32) {
        self.emit(Cmd {
            op: Op::Ellipse,
            area,
            color,
            alpha,
            ..Cmd::default()
        });
    }
    pub fn line(&self, x: f32, y: f32, x2: f32, y2: f32, color: u32, alpha: f32, size: f32) {
        self.emit(Cmd {
            op: Op::Line,
            area: rect(x, y, x2, y2),
            color,
            alpha,
            size,
            ..Cmd::default()
        });
    }
    pub fn arc(
        &self,
        x: f32,
        y: f32,
        inner: f32,
        outer: f32,
        a: f32,
        b: f32,
        color: u32,
        alpha: f32,
    ) {
        self.emit(Cmd {
            op: Op::Arc,
            area: rect(x, y, inner, outer),
            a,
            b,
            color,
            alpha,
            ..Cmd::default()
        });
    }
    pub fn poly(&self, points: &[f32], color: u32, alpha: f32, size: f32) {
        self.emit(Cmd {
            op: Op::Polygon,
            color,
            alpha,
            size,
            data: points.as_ptr().cast(),
            len: points.len(),
            ..Cmd::default()
        });
    }
    pub fn clip(&self, area: Rect, draw: impl FnOnce()) {
        if self.emit(Cmd {
            op: Op::Push,
            area,
            ..Cmd::default()
        }) != 0.
        {
            draw();
            self.emit(Cmd {
                op: Op::Pop,
                ..Cmd::default()
            });
        }
    }
    pub fn label(
        &self,
        s: &[u16],
        area: Rect,
        size: f32,
        color: u32,
        alpha: f32,
        weight: u32,
        align: u32,
    ) {
        self.font(s, area, size, color, alpha, weight, align, 0);
    }
    pub fn font(
        &self,
        s: &[u16],
        area: Rect,
        size: f32,
        color: u32,
        alpha: f32,
        weight: u32,
        align: u32,
        face: u32,
    ) {
        if s.is_empty() {
            return;
        }
        self.emit(Cmd {
            op: Op::Text,
            area,
            size,
            color,
            alpha,
            weight,
            align,
            face,
            data: s.as_ptr().cast(),
            len: s.len(),
            ..Cmd::default()
        });
    }
    pub fn fold(
        &self,
        s: &[u16],
        area: Rect,
        size: f32,
        a: f32,
        b: f32,
        color: u32,
        alpha: f32,
        align: u32,
    ) {
        self.emit(Cmd {
            op: Op::Fold,
            area,
            size,
            color,
            alpha,
            weight: BOLD,
            align,
            a,
            b,
            data: s.as_ptr().cast(),
            len: s.len(),
            ..Cmd::default()
        });
    }
    pub fn measure(&self, s: &[u16], size: f32, weight: u32) -> f32 {
        if s.is_empty() {
            return 0.;
        }
        self.emit(Cmd {
            op: Op::Measure,
            size,
            weight,
            data: s.as_ptr().cast(),
            len: s.len(),
            ..Cmd::default()
        })
    }
    pub fn fit<'a>(
        &self,
        s: &'a [u16],
        width: f32,
        size: f32,
        weight: u32,
    ) -> std::borrow::Cow<'a, [u16]> {
        if width <= 0. {
            return (&[][..]).into();
        }
        if self.measure(s, size, weight) <= width {
            return s.into();
        }
        let (mut lo, mut hi) = (0, s.len());
        let mut tmp = Vec::with_capacity(s.len() + 1);
        while lo < hi {
            let mid = lo + (hi - lo).div_ceil(2);
            let end = if mid < s.len() && matches!(s[mid - 1], 0xd800..=0xdbff) {
                mid + 1
            } else {
                mid
            };
            tmp.clear();
            tmp.extend_from_slice(&s[..end]);
            tmp.push(0x2026);
            if self.measure(&tmp, size, weight) <= width {
                lo = end;
            } else {
                hi = mid - 1;
            }
        }
        if lo > 0 && lo < s.len() && matches!(s[lo - 1], 0xd800..=0xdbff) {
            lo -= 1;
        }
        tmp.clear();
        tmp.extend_from_slice(&s[..lo]);
        tmp.push(0x2026);
        tmp.into()
    }
    pub fn fitted(
        &self,
        s: &[u16],
        area: Rect,
        size: f32,
        color: u32,
        alpha: f32,
        weight: u32,
        align: u32,
    ) {
        self.label(
            &self.fit(s, area.w, size, weight),
            area,
            size,
            color,
            alpha,
            weight,
            align,
        )
    }
    pub fn image(&self, data: *const c_void, area: Rect, alpha: f32, radius: f32) -> bool {
        !data.is_null()
            && self.emit(Cmd {
                op: Op::Image,
                area,
                alpha,
                size: radius,
                data,
                ..Cmd::default()
            }) != 0.
    }
    pub fn frame(&self, data: *const c_void, area: Rect, alpha: f32) -> bool {
        !data.is_null()
            && self.emit(Cmd {
                op: Op::Frame,
                area,
                alpha,
                data,
                ..Cmd::default()
            }) != 0.
    }
}

impl Text {
    // Only called from the synchronous render entry points, before the host
    // can mutate or release any of the presentation strings.
    pub(super) fn view(&self) -> &[u16] {
        unsafe { self.units() }
    }
}

#[cfg(test)]
pub(super) mod probe {
    use super::*;
    #[derive(Default)]
    pub struct Probe {
        pub ops: Vec<(Op, Rect, u32, f32)>,
        pub labels: Vec<String>,
        pub wrapped: Vec<(String, Rect)>,
        pub depth: i32,
    }
    impl Probe {
        pub fn canvas(&mut self) -> Canvas {
            unsafe extern "C" fn draw(ctx: *mut c_void, cmd: &Cmd) -> f32 {
                let log = unsafe { &mut *ctx.cast::<Probe>() };
                if cmd.op == Op::Measure {
                    return cmd.len as f32 * cmd.size * 0.53;
                }
                if matches!(cmd.op, Op::Text | Op::Fold | Op::Wrapped | Op::MeasureWrap) {
                    let units =
                        unsafe { std::slice::from_raw_parts(cmd.data.cast::<u16>(), cmd.len) };
                    let text = String::from_utf16_lossy(units);
                    match cmd.op {
                        Op::MeasureWrap => {
                            // Synthetic fixed-width layout for scroll tests. Preserve
                            // explicit newlines and fractional line heights.
                            let cols = ((cmd.a / cmd.size) as usize).max(1);
                            let lines = text
                                .split('\n')
                                .map(|line| line.chars().count().div_ceil(cols).max(1))
                                .sum::<usize>();
                            return lines as f32 * (cmd.size + 4.25);
                        }
                        Op::Wrapped => log.wrapped.push((text, cmd.area)),
                        _ => log.labels.push(text),
                    }
                }
                log.depth += match cmd.op {
                    Op::Push => 1,
                    Op::Pop => -1,
                    _ => 0,
                };
                log.ops.push((cmd.op, cmd.area, cmd.color, cmd.alpha));
                1.
            }
            Canvas {
                ctx: (self as *mut Self).cast(),
                draw,
            }
        }
    }
}

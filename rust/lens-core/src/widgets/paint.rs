//! Synchronous widget drawing operations on a host-owned DirectWrite canvas.
pub use super::canvas::{Area, Text as Wide};
use super::wire::Ptr;
pub const WHITE: u32 = 0xffffff;
pub const LIGHT: i32 = 300;
pub const NORMAL: i32 = 400;
pub const MEDIUM: i32 = 500;
pub const BOLD: i32 = 600;
pub const LEFT: i32 = 0;
pub const CENTER: i32 = 1;
pub const RIGHT: i32 = 2;
pub fn wide<T>(s: &str, call: impl FnOnce(Wide) -> T) -> T {
    let units: Vec<_> = s.encode_utf16().collect();
    call(Wide {
        data: units.as_ptr(),
        len: units.len(),
    })
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Writer {
    ctx: Ptr,
    put: extern "C" fn(Ptr, Wide),
}
impl Writer {
    pub fn send_units(self, s: &[u16]) {
        (self.put)(
            self.ctx,
            Wide {
                data: s.as_ptr(),
                len: s.len(),
            },
        )
    }
    pub fn receive(call: impl FnOnce(Writer) -> bool) -> Option<Vec<u16>> {
        extern "C" fn receive(ctx: Ptr, v: Wide) {
            // The output vector belongs to the synchronous invocation below.
            unsafe {
                *ctx.cast::<Vec<u16>>() = v.units().to_owned();
            }
        }
        let mut units = Vec::new();
        call(Writer {
            ctx: (&raw mut units).cast(),
            put: receive,
        })
        .then_some(units)
    }
    pub fn send(self, s: &str) {
        wide(s, |text| (self.put)(self.ctx, text))
    }
}
#[repr(C)]
pub struct Canvas {
    ctx: Ptr,
    measure: extern "C" fn(Ptr, Wide, f32, i32) -> f32,
    label: extern "C" fn(Ptr, Wide, &Area, f32, u32, f32, i32, i32),
    round: extern "C" fn(Ptr, &Area, f32, u32, f32),
    ellipse: extern "C" fn(Ptr, &Area, u32, f32),
    line: extern "C" fn(Ptr, &Area, u32, f32, f32),
    polygon: extern "C" fn(Ptr, *const f32, usize, u32, f32, f32),
}
impl Canvas {
    #[allow(clippy::too_many_arguments)]
    pub fn label(
        &self,
        s: &str,
        area: Area,
        size: f32,
        color: u32,
        alpha: f32,
        weight: i32,
        align: i32,
    ) {
        wide(s, |v| {
            (self.label)(self.ctx, v, &area, size, color, alpha, weight, align)
        })
    }
    pub fn width(&self, s: &str, size: f32, weight: i32) -> f32 {
        wide(s, |v| (self.measure)(self.ctx, v, size, weight))
    }
    pub fn fit(&self, text: &str, size: f32, weight: i32, width: f32, margin: f32) -> String {
        if text.is_empty() || !width.is_finite() || width <= 0. {
            return String::new();
        }
        if self.width(text, size, weight) <= width {
            return text.into();
        }
        let available = width - margin;
        if self.width("…", size, weight) > available {
            return String::new();
        }
        // Character boundaries preserve full UTF-16 surrogate pairs after conversion.
        let starts: Vec<_> = text.char_indices().map(|(i, _)| i).collect();
        let cut = |n| format!("{}…", &text[..starts[n]]);
        let (mut lo, mut hi) = (0, starts.len() - 1);
        while lo < hi {
            let mid = lo + (hi - lo).div_ceil(2);
            if self.width(&cut(mid), size, weight) <= available {
                lo = mid
            } else {
                hi = mid - 1
            }
        }
        cut(lo)
    }
    pub fn text(&self, s: &str, area: Area, size: f32, alpha: f32, weight: i32, align: i32) {
        self.label(s, area, size, WHITE, alpha, weight, align)
    }
    pub fn round(&self, area: Area, r: f32, rgb: u32, a: f32) {
        (self.round)(self.ctx, &area, r, rgb, a)
    }
    pub fn ellipse(&self, area: Area, rgb: u32, a: f32) {
        (self.ellipse)(self.ctx, &area, rgb, a)
    }
    pub fn line(&self, ends: Area, rgb: u32, a: f32, thickness: f32) {
        (self.line)(self.ctx, &ends, rgb, a, thickness)
    }
    pub fn polygon(&self, xy: &[f32], rgb: u32, a: f32, r: f32) {
        (self.polygon)(self.ctx, xy.as_ptr(), xy.len(), rgb, a, r)
    }
}
#[repr(C)]
pub struct Panel {
    pub canvas: Canvas,
    sector: extern "C" fn(Ptr, &Area, f32, f32, u32, f32),
    scroll: extern "C" fn(Ptr, Wide, &Area, f32, f32),
    clip: extern "C" fn(Ptr, Option<&Area>) -> bool,
}
impl std::ops::Deref for Panel {
    type Target = Canvas;
    fn deref(&self) -> &Canvas {
        &self.canvas
    }
}
impl Panel {
    pub fn sector(&self, r: Area, start: f32, sweep: f32, rgb: u32, alpha: f32) {
        (self.sector)(self.ctx, &r, start, sweep, rgb, alpha)
    }
    pub fn scroll(&self, s: &str, r: Area, size: f32, offset: f32) {
        wide(s, |text| (self.scroll)(self.ctx, text, &r, size, offset))
    }
    pub fn clip(&self, r: Option<&Area>) -> bool {
        (self.clip)(self.ctx, r)
    }
}
impl Canvas {
    pub fn fitted(&self, text: &str, size: f32, width: f32, weight: i32) -> f32 {
        let measured = self.width(text, size, weight);
        if measured > width && measured > 0. {
            size * width / measured
        } else {
            size
        }
    }
}
pub fn contains([l, t, w, h]: Area, x: f32, y: f32) -> bool {
    x >= l && x < l + w && y >= t && y < t + h
}
pub fn scroll(value: &mut f32, max: f32, delta: f32, absolute: bool) -> bool {
    if !delta.is_finite() {
        return false;
    }
    let next = if absolute { delta } else { *value + delta }
        .max(0.)
        .min(max);
    let changed = *value != next;
    *value = next;
    changed
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Look {
    pub style: i32,
    pub color: u32,
    pub alpha: i32,
}
pub struct Frame {
    pub k: f32,
    left: f32,
    top: f32,
}
impl Frame {
    pub fn new(w: f32, h: f32, square: bool, limit: f32) -> Self {
        let design = if square { 152. } else { 320. };
        let k = (w / design).min(h / 152.).clamp(0.45, limit);
        Self {
            k,
            left: (w - design * k) / 2.,
            top: (h - 152. * k) / 2.,
        }
    }
    pub fn x(&self, x: f32) -> f32 {
        self.left + x * self.k
    }
    pub fn y(&self, y: f32) -> f32 {
        self.top + y * self.k
    }
    pub fn at(&self, x: f32, y: f32, w: f32, h: f32) -> Area {
        [self.x(x), self.y(y), w * self.k, h * self.k]
    }
}
// Test-only no-op rasterizer for deterministic geometry checks.
#[cfg(test)]
impl Panel {
    pub(crate) fn probe() -> Self {
        extern "C" fn width(_: Ptr, text: Wide, size: f32, _: i32) -> f32 {
            text.units().len() as f32 * size * 0.6
        }
        extern "C" fn label(_: Ptr, _: Wide, _: &Area, _: f32, _: u32, _: f32, _: i32, _: i32) {}
        extern "C" fn round(_: Ptr, _: &Area, _: f32, _: u32, _: f32) {}
        extern "C" fn ellipse(_: Ptr, _: &Area, _: u32, _: f32) {}
        extern "C" fn line(_: Ptr, _: &Area, _: u32, _: f32, _: f32) {}
        extern "C" fn polygon(_: Ptr, _: *const f32, _: usize, _: u32, _: f32, _: f32) {}
        extern "C" fn sector(_: Ptr, _: &Area, _: f32, _: f32, _: u32, _: f32) {}
        extern "C" fn scroll(_: Ptr, _: Wide, _: &Area, _: f32, _: f32) {}
        extern "C" fn clip(_: Ptr, _: Option<&Area>) -> bool {
            true
        }
        Self {
            canvas: Canvas {
                ctx: std::ptr::null_mut(),
                measure: width,
                label,
                round,
                ellipse,
                line,
                polygon,
            },
            sector,
            scroll,
            clip,
        }
    }
}

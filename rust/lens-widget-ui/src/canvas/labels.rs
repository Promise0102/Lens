use super::*;
use std::sync::OnceLock;

#[repr(C)]
#[derive(Copy, Clone)]
struct Font {
    size: f32,
    weight: i32,
    align: i32,
    face: i32,
}
#[repr(C)]
#[derive(Copy, Clone)]
struct Label {
    bounds: Rect,
    font: Font,
    rgb: u32,
    alpha: f32,
}

type FormatKey = (u32, i32, i32, bool, i32);
type MeasureKey = (Vec<u16>, u32, i32);
type LayoutKey = (Vec<u16>, u32, u32, u32, i32, i32);

#[derive(Default)]
pub(super) struct TextCache {
    formats: HashMap<FormatKey, IDWriteTextFormat>,
    widths: HashMap<MeasureKey, f32>,
    wrapped: HashMap<LayoutKey, (IDWriteTextLayout, f32)>,
    serif: Option<IDWriteRenderingParams>,
}

fn family(face: i32, chinese: bool, value: &[u16]) -> PCWSTR {
    static MONO: OnceLock<Vec<u16>> = OnceLock::new();
    static ROUNDED: OnceLock<Vec<u16>> = OnceLock::new();
    let (slot, name) = match face {
        1 => {
            return if chinese {
                w!("SimSun")
            } else {
                w!("Times New Roman")
            };
        }
        2 => (&MONO, w!("Consolas")),
        3 => (&ROUNDED, w!("Arial Rounded MT Bold")),
        _ => return text::family(value),
    };
    PCWSTR(
        slot.get_or_init(|| text::resolve(unsafe { name.as_wide() }))
            .as_ptr(),
    )
}
impl Font {
    fn valid(self) -> bool {
        self.size > 0. && self.size.is_finite()
    }
}
impl TextCache {
    fn format(&mut self, f: &Factories, value: &[u16], font: Font) -> Option<IDWriteTextFormat> {
        let chinese = text::is_chinese(value);
        let key = (
            font.size.to_bits(),
            font.weight,
            font.align,
            chinese,
            font.face,
        );
        if let Some(format) = self.formats.get(&key) {
            return Some(format.clone());
        }
        if self.formats.len() >= 48 {
            self.formats.clear()
        }
        unsafe {
            let format = f
                .write
                .CreateTextFormat(
                    family(font.face, chinese, value),
                    None,
                    DWRITE_FONT_WEIGHT(font.weight),
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    font.size,
                    w!("zh-CN"),
                )
                .ok()?;
            let _ = format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            let _ = format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = format.SetTextAlignment(match font.align {
                1 => DWRITE_TEXT_ALIGNMENT_CENTER,
                2 => DWRITE_TEXT_ALIGNMENT_TRAILING,
                _ => DWRITE_TEXT_ALIGNMENT_LEADING,
            });
            self.formats.insert(key, format.clone());
            Some(format)
        }
    }
    fn measure(&mut self, f: &Factories, value: &[u16], font: Font) -> Option<f32> {
        let key = (value.to_owned(), font.size.to_bits(), font.weight);
        if let Some(&width) = self.widths.get(&key) {
            return Some(width);
        }
        let format = self.format(f, value, font)?;
        let mut metrics = DWRITE_TEXT_METRICS::default();
        unsafe {
            let layout = f
                .write
                .CreateTextLayout(value, &format, 100000., 10000.)
                .ok()?;
            layout.GetMetrics(&mut metrics).ok()?;
        }
        let width = metrics.widthIncludingTrailingWhitespace;
        if self.widths.len() >= 512 {
            self.widths.clear()
        }
        self.widths.insert(key, width);
        Some(width)
    }
    fn layout(
        &mut self,
        f: &Factories,
        value: &[u16],
        font: Font,
        width: f32,
        limit: f32,
    ) -> Option<&(IDWriteTextLayout, f32)> {
        let key = (
            value.to_owned(),
            width.to_bits(),
            limit.to_bits(),
            font.size.to_bits(),
            font.weight,
            font.align,
        );
        if !self.wrapped.contains_key(&key) {
            let format = self.format(f, value, font)?;
            let mut metrics = DWRITE_TEXT_METRICS::default();
            unsafe {
                let layout = f
                    .write
                    .CreateTextLayout(
                        value,
                        &format,
                        width,
                        if limit > 0. { limit } else { 100000. },
                    )
                    .ok()?;
                layout
                    .SetWordWrapping(DWRITE_WORD_WRAPPING_EMERGENCY_BREAK)
                    .ok()?;
                layout
                    .SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)
                    .ok()?;
                if limit > 0. {
                    let sign = f.write.CreateEllipsisTrimmingSign(&format).ok()?;
                    let trim = DWRITE_TRIMMING {
                        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        ..Default::default()
                    };
                    layout.SetTrimming(&trim, &sign).ok()?;
                }
                layout.GetMetrics(&mut metrics).ok()?;
                if self.wrapped.len() >= 256 {
                    self.wrapped.clear()
                }
                return Some(self.wrapped.entry(key).or_insert((layout, metrics.height)));
            }
        }
        self.wrapped.get(&key)
    }
    fn draw(&mut self, s: &Surface, f: &Factories, value: &[u16], label: Label, print: bool) {
        let Label {
            bounds,
            font,
            rgb,
            alpha,
        } = label;
        if !bounds.valid() || !font.valid() || value.is_empty() {
            return;
        }
        let Some(format) = self.format(f, value, font) else {
            return;
        };
        unsafe {
            let draw = |r: Rect, ink, opacity| {
                s.target.DrawText(
                    value,
                    &format,
                    &r.raw(),
                    s.ink(ink, opacity),
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                )
            };
            if !print {
                draw(
                    Rect {
                        y: bounds.y + 1.,
                        ..bounds
                    },
                    0,
                    0.12 * alpha,
                );
                draw(bounds, rgb, alpha);
                return;
            }
            // Keep the serif face stable across pixel-aligned DIP translations.
            if self.serif.is_none()
                && let Ok(defaults) = f.write.CreateRenderingParams()
            {
                self.serif = f
                    .write
                    .CreateCustomRenderingParams(
                        defaults.GetGamma(),
                        defaults.GetEnhancedContrast(),
                        0.,
                        DWRITE_PIXEL_GEOMETRY_FLAT,
                        DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC,
                    )
                    .ok()
            }
            let previous = s.target.GetTextRenderingParams().ok();
            if let Some(params) = &self.serif {
                s.target.SetTextRenderingParams(params)
            }
            draw(bounds, rgb, alpha);
            s.target.SetTextRenderingParams(previous.as_ref());
        }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lens_canvas_measure(
    c: &mut Canvas,
    ptr: *const u16,
    n: usize,
    font: Font,
    width: f32,
    wrap: bool,
) -> f32 {
    let Some((_, f, cache)) = c.parts() else {
        return 0.;
    };
    if n == 0 || !font.valid() {
        return 0.;
    }
    let value = unsafe { std::slice::from_raw_parts(ptr, n) };
    if !wrap {
        return cache.measure(f, value, font).unwrap_or(0.);
    }
    if width <= 0. || !width.is_finite() {
        return 0.;
    }
    cache.layout(f, value, font, width, 0.).map_or(0., |l| l.1)
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_canvas_text(
    c: &mut Canvas,
    ptr: *const u16,
    n: usize,
    label: Label,
    print: bool,
) {
    if let Some((s, f, cache)) = c.parts() {
        cache.draw(
            s,
            f,
            unsafe { std::slice::from_raw_parts(ptr, n) },
            label,
            print,
        )
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_canvas_fold(
    c: &mut Canvas,
    ptr: *const u16,
    n: usize,
    label: Label,
    hinge: f32,
    scale: f32,
) {
    let Some((s, f, cache)) = c.parts() else {
        return;
    };
    if !hinge.is_finite() || !scale.is_finite() || scale <= 0.01 {
        return;
    }
    let scale = scale.min(1.);
    let folded = Matrix3x2 {
        M22: scale * s.transform.M22,
        M32: hinge * (1. - scale) * s.transform.M22 + s.transform.M32,
        ..s.transform
    };
    unsafe {
        s.target.SetTransform(&folded);
        cache.draw(s, f, std::slice::from_raw_parts(ptr, n), label, false);
        s.target.SetTransform(&s.transform);
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_canvas_wrap(
    c: &mut Canvas,
    ptr: *const u16,
    n: usize,
    label: Label,
    trim: bool,
) {
    let Some((s, f, cache)) = c.parts() else {
        return;
    };
    let Label {
        bounds: r,
        font,
        rgb,
        alpha,
    } = label;
    if n == 0 || !r.valid() || !font.valid() || !alpha.is_finite() || alpha <= 0. {
        return;
    }
    let value = unsafe { std::slice::from_raw_parts(ptr, n) };
    let Some((layout, _)) = cache.layout(f, value, font, r.width, if trim { r.height } else { 0. })
    else {
        return;
    };
    s.push(r);
    unsafe {
        s.target.DrawTextLayout(
            Vector2 {
                X: r.x,
                Y: r.y + 1.,
            },
            layout,
            s.ink(0, 0.12 * alpha),
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
        );
        s.target.DrawTextLayout(
            Vector2 { X: r.x, Y: r.y },
            layout,
            s.ink(rgb, alpha),
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
        );
    }
    s.pop()
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_canvas_scroll(
    c: &mut Canvas,
    ptr: *const u16,
    n: usize,
    mut label: Label,
    offset: f32,
) {
    let Some((s, f, cache)) = c.parts() else {
        return;
    };
    let viewport = label.bounds;
    if !viewport.valid() || !offset.is_finite() || n == 0 || !label.font.valid() {
        return;
    }
    let value = unsafe { std::slice::from_raw_parts(ptr, n) };
    let width = viewport
        .width
        .max(cache.measure(f, value, label.font).unwrap_or(0.));
    label.bounds.x -= offset.clamp(0., width - viewport.width);
    label.bounds.width = width;
    s.push(viewport);
    cache.draw(s, f, value, label, false);
    s.pop()
}

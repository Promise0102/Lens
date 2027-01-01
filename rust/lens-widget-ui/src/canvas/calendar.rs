//! Raster backend for lens-core's calendar draw stream. Commands and UTF-8
//! views are consumed synchronously; task labels never enter a retained cache.
mod controls;
mod editor;
mod forms;
mod layer;
mod modal;
mod month;
mod day_tip;
mod desktop;
mod picker;
mod present;
mod sheet;
use super::*;
use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};

#[repr(C)]
struct Ink {
    rgb: u32,
    opacity: f32,
}
#[repr(C)]
struct Command {
    kind: i32,
    bounds: Rect,
    ink: Ink,
    size: f32,
    stroke: f32,
    weight: i32,
    flags: i32,
    text: *const u8,
    len: usize,
}
#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<Command>() == 64);

struct Apartment(i32);
impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 >= 0 {
            unsafe { CoUninitialize() }
        }
    }
}
struct Renderer {
    canvas: Canvas,
    shadow: Option<Shadow>,
    // Drop COM objects before their thread's apartment reference.
    _apartment: Apartment,
}

#[unsafe(no_mangle)]
extern "C" fn lens_calendar_paint_new() -> *mut Renderer {
    let apartment = Apartment(unsafe { CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) });
    let Some(factories) = Factories::acquire() else {
        return null_mut();
    };
    let canvas = Canvas {
        factories: Some(factories),
        ..Default::default()
    };
    Box::into_raw(Box::new(Renderer {
        canvas,
        shadow: None,
        _apartment: apartment,
    }))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_calendar_paint_drop(ptr: *mut Renderer) {
    if !ptr.is_null() {
        unsafe { drop(Box::from_raw(ptr)) }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_calendar_paint_begin(p: &mut Renderer, w: f32, h: f32, dpi: u32) -> bool {
    if !(48..=768).contains(&dpi) {
        return false;
    }
    // Calendar layout coordinates have historically been rounded in f32.
    let pixels = |v: f32| (v * dpi as f32 / 96.).round() as u32;
    let (width, height) = (pixels(w), pixels(h));
    if width == 0 || height == 0 || width as u64 * height as u64 > u32::MAX as u64 / 4 {
        return false;
    }
    let Some(f) = p.canvas.factories.as_deref() else {
        return false;
    };
    let Some(mut surface) = Surface::new(f, width, height, dpi) else {
        return false;
    };
    surface.start();
    p.canvas.surface = Some(surface);
    true
}
#[unsafe(no_mangle)]
extern "C" fn lens_calendar_paint_end(p: &mut Renderer, width: &mut u32, height: &mut u32) -> bool {
    lens_canvas_end(&mut p.canvas, width, height)
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_calendar_paint_read(p: &mut Renderer, output: *mut u8, n: usize) -> bool {
    let ok = unsafe { lens_canvas_read(&p.canvas, output, n) };
    p.canvas.surface = None;
    ok
}

impl Command {
    unsafe fn label(&self, s: &Surface, f: &Factories) -> Option<f32> {
        let r = self.bounds;
        if self.kind == 5 && !r.valid() || self.kind == 7 && r.width <= 0. {
            return None;
        }
        let value = if self.len == 0 {
            vec![]
        } else {
            let bytes = unsafe { std::slice::from_raw_parts(self.text, self.len) };
            std::str::from_utf8(bytes)
                .ok()?
                .encode_utf16()
                .collect::<Vec<_>>()
        };
        let weight = if self.kind == 7 {
            DWRITE_FONT_WEIGHT_NORMAL
        } else {
            DWRITE_FONT_WEIGHT(self.weight)
        };
        unsafe {
            let format = f
                .write
                .CreateTextFormat(
                    text::family(&value),
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    self.size,
                    w!("zh-CN"),
                )
                .ok()?;
            let ink = || s.ink(self.ink.rgb, self.ink.opacity);
            let mut metrics = DWRITE_TEXT_METRICS::default();
            match self.kind {
                5 => {
                    let _ = format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                    let _ = format.SetTextAlignment(if self.flags & 1 != 0 {
                        DWRITE_TEXT_ALIGNMENT_CENTER
                    } else {
                        DWRITE_TEXT_ALIGNMENT_LEADING
                    });
                    if self.flags & 2 != 0
                        && let Ok(sign) = f.write.CreateEllipsisTrimmingSign(&format)
                    {
                        let trim = DWRITE_TRIMMING {
                            granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                            ..Default::default()
                        };
                        let _ = format.SetTrimming(&trim, &sign);
                    }
                    let _ = format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                    s.target.DrawText(
                        &value,
                        &format,
                        &r.raw(),
                        ink(),
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                    Some(0.)
                }
                6 => {
                    let layout = f
                        .write
                        .CreateTextLayout(&value, &format, 2000., 300.)
                        .ok()?;
                    layout.GetMetrics(&mut metrics).ok()?;
                    Some(metrics.widthIncludingTrailingWhitespace)
                }
                7 => {
                    let wrap = self.flags & 4 == 0;
                    let _ = format.SetWordWrapping(if wrap {
                        DWRITE_WORD_WRAPPING_EMERGENCY_BREAK
                    } else {
                        DWRITE_WORD_WRAPPING_NO_WRAP
                    });
                    let line = if !wrap || self.size == 10. {
                        14.
                    } else if self.size == 13. {
                        17.
                    } else {
                        self.size * 1.5
                    };
                    let _ = format.SetLineSpacing(
                        DWRITE_LINE_SPACING_METHOD_UNIFORM,
                        line,
                        self.size * 1.13,
                    );
                    let layout = f
                        .write
                        .CreateTextLayout(&value, &format, r.width, 200000.)
                        .ok()?;
                    layout.GetMetrics(&mut metrics).ok()?;
                    if self.flags & 2 != 0 {
                        let _ = layout.SetStrikethrough(
                            true,
                            DWRITE_TEXT_RANGE {
                                startPosition: 0,
                                length: value.len() as _,
                            },
                        );
                    }
                    if self.flags & 1 == 0 {
                        s.target.DrawTextLayout(
                            Vector2 { X: r.x, Y: r.y },
                            &layout,
                            ink(),
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                        );
                    }
                    Some(metrics.height)
                }
                _ => None,
            }
        }
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_calendar_paint_command(p: &mut Renderer, op: &Command) -> f32 {
    let Some((s, f, _)) = p.canvas.parts() else {
        return 0.;
    };
    let b = op.bounds;
    unsafe {
        match op.kind {
            0 => {
                let rect = b.rounded(op.size);
                let ink = s.ink(op.ink.rgb, op.ink.opacity);
                if op.stroke != 0. {
                    s.target.DrawRoundedRectangle(&rect, ink, op.stroke, None)
                } else {
                    s.target.FillRoundedRectangle(&rect, ink)
                }
            }
            1 => {
                let ink = s.ink(op.ink.rgb, op.ink.opacity);
                let ellipse = D2D1_ELLIPSE {
                    point: Vector2 {
                        X: b.x + b.width / 2.,
                        Y: b.y + b.height / 2.,
                    },
                    radiusX: b.width / 2.,
                    radiusY: b.height / 2.,
                };
                if op.stroke != 0. {
                    s.target.DrawEllipse(&ellipse, ink, op.stroke, None)
                } else {
                    s.target.FillEllipse(&ellipse, ink)
                }
            }
            2 => s.target.DrawLine(
                Vector2 { X: b.x, Y: b.y },
                Vector2 {
                    X: b.width,
                    Y: b.height,
                },
                s.ink(op.ink.rgb, op.ink.opacity),
                op.stroke,
                None,
            ),
            3 => s.push(b),
            4 => s.pop(),
            5..=7 => return op.label(s, f).unwrap_or(0.),
            _ => {}
        }
    }
    0.
}

type ShadowMask = extern "C" fn(*mut u32, i32, i32, i32, f32);
struct Shadow {
    size: (u32, u32, u32),
    padding: u32,
    pixels: Vec<u32>,
}
#[unsafe(no_mangle)]
extern "C" fn lens_calendar_paint_shadow(p: &mut Renderer, panel: Rect, mask: ShadowMask) {
    let Some(s) = p.canvas.active() else { return };
    if !panel.valid() {
        return;
    }
    let scale = s.dpi as f32 / 96.;
    let padding = (36. * scale).ceil() as u32 + (8. * scale).ceil() as u32 + 1;
    let dim = |v: f32| ((v * s.dpi as f32 / 96.).round() as u32).saturating_add(padding * 2);
    let (width, height) = (dim(panel.width), dim(panel.height));
    if width as u64 * height as u64 > u32::MAX as u64 / 4 {
        return;
    }
    let size = (width, height, s.dpi);
    if p.shadow.as_ref().is_none_or(|shadow| shadow.size != size) {
        let mut pixels = vec![0u32; (width * height) as usize];
        mask(
            pixels.as_mut_ptr(),
            width as _,
            height as _,
            padding as _,
            scale,
        );
        p.shadow = Some(Shadow {
            size,
            padding,
            pixels,
        })
    }
    let Some(shadow) = &p.shadow else { return };
    let props = D2D1_BITMAP_PROPERTIES {
        pixelFormat: dc_properties(D2D1_ALPHA_MODE_PREMULTIPLIED).pixelFormat,
        dpiX: s.dpi as f32,
        dpiY: s.dpi as f32,
    };
    unsafe {
        if let Ok(bitmap) = s.target.CreateBitmap(
            D2D_SIZE_U { width, height },
            Some(shadow.pixels.as_ptr().cast()),
            width * 4,
            &props,
        ) {
            let dip = 96. / s.dpi as f32;
            let pad = shadow.padding as f32 * dip;
            let dest = Rect {
                x: panel.x - pad,
                y: panel.y - pad,
                width: width as f32 * dip,
                height: height as f32 * dip,
            };
            s.target.DrawBitmap(
                &bitmap,
                Some(&dest.raw()),
                1.,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn calendar_surface_resets_and_reuses_only_matching_shadow() {
        use std::sync::atomic::{AtomicU32, Ordering};
        static MASKS: AtomicU32 = AtomicU32::new(0);
        extern "C" fn mask(pixels: *mut u32, w: i32, h: i32, _: i32, _: f32) {
            MASKS.fetch_add(1, Ordering::Relaxed);
            unsafe { std::slice::from_raw_parts_mut(pixels, (w * h) as usize).fill(0xff20304a) }
        }
        let ptr = lens_calendar_paint_new();
        assert!(!ptr.is_null());
        let mut state = unsafe { Box::from_raw(ptr) };
        for (w, dpi) in [
            (20., 0),
            (f32::NAN, 96),
            (f32::INFINITY, 96),
            (0., 96),
            (-5., 96),
            (12., 769),
        ] {
            assert!(!lens_calendar_paint_begin(&mut state, w, 100., dpi));
        }
        let mut panel = Rect {
            x: 10.,
            y: 10.,
            width: 30.,
            height: 30.,
        };
        for (dpi, width, expected) in [(96, 30., 1), (96, 30., 1), (96, 31., 2), (144, 31., 3)] {
            panel.width = width;
            assert!(lens_calendar_paint_begin(&mut state, 64., 64., dpi));
            lens_calendar_paint_shadow(&mut state, panel, mask);
            assert_eq!(MASKS.load(Ordering::Relaxed), expected);
            let (mut w, mut h) = (0, 0);
            assert!(lens_calendar_paint_end(&mut state, &mut w, &mut h));
            let mut data = vec![0u8; (w * h * 4) as usize];
            assert!(unsafe { lens_calendar_paint_read(&mut state, data.as_mut_ptr(), data.len()) });
            assert!(data.chunks_exact(4).any(|p| p == [0x4a, 0x30, 0x20, 0xff]));
            assert!(state.canvas.surface.is_none());
        }
    }
}

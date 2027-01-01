use super::*;
use ::windows::Win32::{
    Graphics::Imaging::*,
    System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
};
use std::sync::OnceLock;
use windows_sys::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

// Matches direct_write::Style. Family is a borrowed, optional NUL-terminated
// string, only read synchronously during the call.
#[repr(C)]
pub(super) struct Style {
    pub size: f32,
    pub weight: i32,
    pub italic: bool,
    pub family: *const u16,
    pub flags: u32,
}
const MAX_LAYOUT: f32 = 1_000_000.;

struct Apartment(i32);
impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 >= 0 {
            unsafe { CoUninitialize() }
        }
    }
}

fn display(text: &[u16], flags: u32) -> Vec<u16> {
    let mut result = Vec::with_capacity(text.len());
    let mut input = text.iter().copied().peekable();
    while let Some(mut c) = input.next() {
        if flags & DT_NOPREFIX == 0 && c == 38 && input.next_if_eq(&38).is_none() {
            continue;
        }
        if flags & DT_SINGLELINE != 0 && matches!(c, 10 | 13) {
            if c == 13 {
                input.next_if_eq(&10);
            }
            c = 32;
        }
        result.push(c);
    }
    result
}

pub(super) fn is_chinese(text: &[u16]) -> bool {
    text.iter().any(|c|matches!(c,0x2e80..=0x9fff|0xf900..=0xfaff|0xfe30..=0xfe4f|0xff00..=0xffef|0xd840..=0xd87f))
}

pub(super) fn resolve(preferred: &[u16]) -> Vec<u16> {
    unsafe extern "system" fn found(
        _: *const LOGFONTW,
        _: *const TEXTMETRICW,
        _: u32,
        result: isize,
    ) -> i32 {
        unsafe {
            *(result as *mut bool) = true;
        }
        0
    }
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        if !dc.is_null() {
            let mut request = LOGFONTW {
                lfCharSet: DEFAULT_CHARSET,
                ..Default::default()
            };
            for name in [
                preferred,
                w!("Segoe UI").as_wide(),
                w!("Microsoft YaHei UI").as_wide(),
                w!("Tahoma").as_wide(),
            ] {
                if name.is_empty() || name.len() >= request.lfFaceName.len() {
                    continue;
                }
                request.lfFaceName.fill(0);
                request.lfFaceName[..name.len()].copy_from_slice(name);
                let mut available = false;
                EnumFontFamiliesExW(dc, &request, Some(found), addr(&mut available), 0);
                if available {
                    DeleteDC(dc);
                    return request.lfFaceName[..=name.len()].to_vec();
                }
            }
            DeleteDC(dc);
        }
        let stock = font(GetStockObject(DEFAULT_GUI_FONT) as _);
        if stock.lfFaceName[0] != 0
            && let Some(end) = stock.lfFaceName.iter().position(|&c| c == 0)
        {
            return stock.lfFaceName[..=end].to_vec();
        }
        "Arial\0".encode_utf16().collect()
    }
}

pub(super) fn family(text: &[u16]) -> PCWSTR {
    static LATIN: OnceLock<Vec<u16>> = OnceLock::new();
    static CHINESE: OnceLock<Vec<u16>> = OnceLock::new();
    let (cache, name) = if is_chinese(text) {
        (&CHINESE, w!("Microsoft YaHei UI"))
    } else {
        (&LATIN, w!("Segoe UI"))
    };
    PCWSTR(
        cache
            .get_or_init(|| resolve(unsafe { name.as_wide() }))
            .as_ptr(),
    )
}

// Both factories are free-threaded. WIC, layouts and user text never enter the cache.
pub(super) fn layout(
    text: &[u16],
    width: f32,
    height: f32,
    style: &Style,
) -> Option<IDWriteTextLayout> {
    static WRITE: OnceLock<Option<IDWriteFactory>> = OnceLock::new();
    if !style.size.is_finite() || style.size <= 0. || text.len() > u32::MAX as usize {
        return None;
    }
    unsafe {
        let write = WRITE
            .get_or_init(|| DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok())
            .as_ref()?;
        let name = if !style.family.is_null() && *style.family != 0 {
            PCWSTR(style.family)
        } else {
            family(text)
        };
        let format = write
            .CreateTextFormat(
                name,
                None,
                DWRITE_FONT_WEIGHT(style.weight.clamp(1, 999)),
                if style.italic {
                    DWRITE_FONT_STYLE_ITALIC
                } else {
                    DWRITE_FONT_STYLE_NORMAL
                },
                DWRITE_FONT_STRETCH_NORMAL,
                style.size,
                w!(""),
            )
            .ok()?;
        let has = |flag| style.flags & flag != 0;
        let _ = format.SetTextAlignment(if has(DT_CENTER) {
            DWRITE_TEXT_ALIGNMENT_CENTER
        } else if has(DT_RIGHT) {
            DWRITE_TEXT_ALIGNMENT_TRAILING
        } else {
            DWRITE_TEXT_ALIGNMENT_LEADING
        });
        let _ = format.SetParagraphAlignment(if has(DT_VCENTER) {
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER
        } else if has(DT_BOTTOM) {
            DWRITE_PARAGRAPH_ALIGNMENT_FAR
        } else {
            DWRITE_PARAGRAPH_ALIGNMENT_NEAR
        });
        let _ = format.SetWordWrapping(if !has(DT_SINGLELINE) && has(DT_WORDBREAK) {
            DWRITE_WORD_WRAPPING_WRAP
        } else {
            DWRITE_WORD_WRAPPING_NO_WRAP
        });
        if has(DT_RTLREADING) {
            let _ = format.SetReadingDirection(DWRITE_READING_DIRECTION_RIGHT_TO_LEFT);
        }
        if has(DT_END_ELLIPSIS | DT_WORD_ELLIPSIS | DT_PATH_ELLIPSIS)
            && let Ok(sign) = write.CreateEllipsisTrimmingSign(&format)
        {
            let path = has(DT_PATH_ELLIPSIS);
            let trimming = DWRITE_TRIMMING {
                granularity: if has(DT_WORD_ELLIPSIS) {
                    DWRITE_TRIMMING_GRANULARITY_WORD
                } else {
                    DWRITE_TRIMMING_GRANULARITY_CHARACTER
                },
                delimiter: if path { b'\\' as u32 } else { 0 },
                delimiterCount: path as u32,
            };
            let _ = format.SetTrimming(&trimming, &sign);
        }
        write
            .CreateTextLayout(&display(text, style.flags), &format, width, height)
            .ok()
    }
}

pub(super) fn measure(text: &[u16], max_width: f32, style: &Style) -> Vector2 {
    if !text.is_empty() {
        let width = if max_width.is_finite() && max_width > 0. {
            max_width.min(MAX_LAYOUT)
        } else {
            MAX_LAYOUT
        };
        let mut metrics = DWRITE_TEXT_METRICS::default();
        if let Some(layout) = layout(text, width, MAX_LAYOUT, style)
            && unsafe { layout.GetMetrics(&mut metrics) }.is_ok()
        {
            return Vector2 {
                X: metrics.widthIncludingTrailingWhitespace,
                Y: metrics.height,
            };
        }
    }
    Vector2::default()
}

struct Raster {
    width: i32,
    height: i32,
    pixels: Vec<u8>,
}
fn raster(
    text: &[u16],
    extent: Vector2,
    scale: Vector2,
    color: D2D1_COLOR_F,
    style: &Style,
) -> Option<Raster> {
    static DRAW: OnceLock<Option<ID2D1Factory>> = OnceLock::new();
    if [extent.X, extent.Y, scale.X, scale.Y]
        .iter()
        .any(|v| !v.is_finite() || *v <= 0.)
    {
        return None;
    }
    let width = (extent.X as f64 * scale.X as f64).ceil() as u32;
    let height = (extent.Y as f64 * scale.Y as f64).ceil() as u32;
    if width > 16384 || height > 16384 || width * height > 16 * 1024 * 1024 {
        return None;
    }
    let layout = layout(text, extent.X, extent.Y, style)?;
    unsafe {
        let draw = DRAW
            .get_or_init(|| D2D1CreateFactory(D2D1_FACTORY_TYPE_MULTI_THREADED, None).ok())
            .as_ref()?;
        let apartment = Apartment(CoInitializeEx(null(), COINIT_MULTITHREADED as u32));
        if apartment.0 < 0 && apartment.0 != RPC_E_CHANGED_MODE {
            return None;
        }
        let imaging: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let bmp = imaging
            .CreateBitmap(
                width,
                height,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapCacheOnLoad,
            )
            .ok()?;
        let target = draw
            .CreateWicBitmapRenderTarget(&bmp, &dc_properties(D2D1_ALPHA_MODE_PREMULTIPLIED))
            .ok()?;
        let brush = target.CreateSolidColorBrush(&color, None).ok()?;
        target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        target.SetTransform(&Matrix3x2 {
            M11: scale.X,
            M22: scale.Y,
            ..Default::default()
        });
        target.BeginDraw();
        target.Clear(Some(&D2D1_COLOR_F::default()));
        target.DrawTextLayout(
            Vector2::default(),
            &layout,
            &brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
        );
        target.EndDraw(None, None).ok()?;
        let mut pixels = vec![0; (width * height * 4) as usize];
        bmp.CopyPixels(null(), width * 4, &mut pixels).ok()?;
        Some(Raster {
            width: width as i32,
            height: height as i32,
            pixels,
        })
    }
}

/// Render one physical-pixel label for a premultiplied BGRA surface. The
/// returned pixels own no layout or COM references. An empty family selects
/// the same script-aware font as the other DirectWrite widgets.
pub fn label_pixels(
    text: &str,
    font: &str,
    size: f32,
    weight: i32,
    [width, height]: [i32; 2],
    argb: u32,
    align: u8,
) -> Option<Vec<u8>> {
    if text.is_empty() || width <= 0 || height <= 0 || font.contains('\0') {
        return None;
    }
    let text: Vec<_> = text.encode_utf16().collect();
    let face = (!font.is_empty()).then(|| font.encode_utf16().chain([0]).collect::<Vec<_>>());
    let alignment = match align {
        0 => DT_LEFT,
        1 => DT_CENTER,
        _ => DT_RIGHT,
    };
    let style = Style {
        size,
        weight,
        italic: false,
        family: face.as_ref().map_or(null(), |f| f.as_ptr()),
        flags: DT_SINGLELINE | DT_NOPREFIX | DT_VCENTER | DT_END_ELLIPSIS | alignment,
    };
    let ink = color(argb.swap_bytes() >> 8, (argb >> 24) as u8);
    let extent = Vector2 {
        X: width as f32,
        Y: height as f32,
    };
    let image = raster(&text, extent, Vector2 { X: 1., Y: 1. }, ink, &style)?;
    Some(image.pixels)
}

pub(super) fn draw_dc(dc: HDC, text: &[u16], bounds: &RECT, ink: u32, style: &Style) -> bool {
    if dc.is_null() {
        return false;
    }
    let width = bounds.right.saturating_sub(bounds.left);
    let height = bounds.bottom.saturating_sub(bounds.top);
    if text.is_empty() || width <= 0 || height <= 0 {
        return true;
    }
    unsafe {
        let mut pts = [
            POINT {
                x: bounds.left,
                y: bounds.top,
            },
            POINT {
                x: bounds.right,
                y: bounds.top,
            },
            POINT {
                x: bounds.left,
                y: bounds.bottom,
            },
        ];
        if LPtoDP(dc, pts.as_mut_ptr(), 3) == 0 {
            return false;
        }
        let length = |p: POINT| {
            (p.x.saturating_sub(pts[0].x) as f32).hypot(p.y.saturating_sub(pts[0].y) as f32)
        };
        let extent = Vector2 {
            X: width as f32,
            Y: height as f32,
        };
        let scale = Vector2 {
            X: length(pts[1]) / extent.X,
            Y: length(pts[2]) / extent.Y,
        };
        let Some(r) = raster(text, extent, scale, color(ink, 255), style) else {
            return false;
        };
        let mut info = BITMAPINFO::default();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: r.width,
            biHeight: -r.height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        };
        let source = CreateCompatibleDC(null_mut());
        if source.is_null() {
            return false;
        }
        let mut pixels = null_mut();
        let bitmap = CreateDIBSection(source, &info, DIB_RGB_COLORS, &mut pixels, null_mut(), 0);
        let mut result = false;
        if !bitmap.is_null() && !pixels.is_null() {
            std::ptr::copy_nonoverlapping(r.pixels.as_ptr(), pixels.cast(), r.pixels.len());
            let old = SelectObject(source, bitmap);
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as _,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as _,
            };
            result = AlphaBlend(
                dc,
                bounds.left,
                bounds.top,
                width,
                height,
                source,
                0,
                0,
                r.width,
                r.height,
                blend,
            ) != 0;
            SelectObject(source, old);
        }
        if !bitmap.is_null() {
            DeleteObject(bitmap);
        }
        DeleteDC(source);
        result
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lens_dwrite_measure(
    text: *const u16,
    n: usize,
    max: f32,
    style: &Style,
    out: &mut Vector2,
) {
    *out = measure(unsafe { std::slice::from_raw_parts(text, n) }, max, style)
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_dwrite_dc(
    dc: HDC,
    text: *const u16,
    n: usize,
    bounds: &RECT,
    ink: u32,
    style: &Style,
) -> bool {
    draw_dc(
        dc,
        unsafe { std::slice::from_raw_parts(text, n) },
        bounds,
        ink,
        style,
    )
}
type Present = unsafe extern "C" fn(*mut c_void, *mut u8, i32, i32, bool, i32, i32) -> bool;

#[unsafe(no_mangle)]
unsafe extern "C" fn lens_dwrite_graphics(
    text: *const u16,
    n: usize,
    extent: Vector2,
    pts: &[Vector2; 4],
    argb: u32,
    style: &Style,
    ctx: *mut c_void,
    present: Present,
) -> bool {
    let text = unsafe { std::slice::from_raw_parts(text, n) };
    let dx = pts[1].X - pts[0].X;
    let dy = pts[1].Y - pts[0].Y;
    let ex = pts[2].X - pts[0].X;
    let ey = pts[2].Y - pts[0].Y;
    let scale = Vector2 {
        X: dx.hypot(dy),
        Y: ex.hypot(ey),
    };
    let ink = color(argb.swap_bytes() >> 8, (argb >> 24) as u8);
    let Some(mut r) = raster(text, extent, scale, ink, style) else {
        return false;
    };
    // Prevent resampling of an already device-aligned raster. Preserve the
    // world transform if the host uses rotation, skew, or negative scale.
    let aligned = dy.abs() < 0.001 && ex.abs() < 0.001 && dx > 0. && ey > 0.;
    unsafe {
        present(
            ctx,
            r.pixels.as_mut_ptr(),
            r.width,
            r.height,
            aligned,
            pts[3].X.round() as i32,
            pts[3].Y.round() as i32,
        )
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lens_font_chinese(text: *const u16, n: usize) -> bool {
    n != 0 && is_chinese(unsafe { std::slice::from_raw_parts(text, n) })
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_font_family(text: *const u16, n: usize) -> *const u16 {
    family(if n == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(text, n) }
    })
    .0
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_font_resolve(name: *const u16, out: &mut [u16; 32]) {
    let name = PCWSTR(name);
    let chosen = resolve(if name.is_null() {
        &[]
    } else {
        unsafe { name.as_wide() }
    });
    out[..chosen.len()].copy_from_slice(&chosen);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prefixes_and_newlines() {
        let raw = "A&&B&X\r\nC\nD\r".encode_utf16().collect::<Vec<_>>();
        assert_eq!(
            String::from_utf16(&display(&raw, DT_SINGLELINE)).unwrap(),
            "A&BX C D "
        );
        assert_eq!(display(&raw, DT_NOPREFIX), raw);
        assert!(is_chinese(&[b'X' as u16, 0xd840, 0xdced]));
        assert!(!is_chinese(&[b'X' as u16]));
    }
    #[test]
    fn raster_extent_limit_and_text() {
        let s = Style {
            size: 16.,
            weight: 400,
            italic: false,
            family: null(),
            flags: DT_NOPREFIX,
        };
        let ink = color(0x884422, 241);
        let label = "中文 Sample".encode_utf16().collect::<Vec<_>>();
        let scale = Vector2 { X: 1.5, Y: 1.5 };
        for extent in [
            Vector2 { X: 16384., Y: 1. },
            Vector2 { X: f32::NAN, Y: 2. },
            Vector2 { X: 4096., Y: 4096. },
        ] {
            assert!(raster(&label, extent, scale, ink, &s).is_none());
        }
        let r = raster(&label, Vector2 { X: 125., Y: 40. }, scale, ink, &s).unwrap();
        assert_eq!((r.width, r.height), (188, 60));
        assert!(
            r.pixels
                .chunks_exact(4)
                .any(|p| p[3] > 0 && p[0] > p[1] && p[1] > p[2])
        );
    }
}

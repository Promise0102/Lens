//! Rasterize the editor, picker and sheet command stream into the current
//! GDI DC. Keep DirectWrite for text and GDI+ antialiased paths for shapes.
use super::*;
use windows_sys::Win32::Graphics::GdiPlus as gd;

#[repr(C)]
pub(super) struct Painter {
    pub dc: HDC,
    pub dpi: u32,
}
struct Graphics(*mut gd::GpGraphics);
impl Graphics {
    fn new(dc: HDC) -> Option<Self> {
        unsafe {
            let mut g = null_mut();
            if gd::GdipCreateFromHDC(dc, &mut g) != gd::Ok {
                return None;
            }
            gd::GdipSetSmoothingMode(g, gd::SmoothingModeAntiAlias);
            Some(Self(g))
        }
    }
}
impl Drop for Graphics {
    fn drop(&mut self) {
        unsafe {
            gd::GdipDeleteGraphics(self.0);
        }
    }
}
fn argb(bgr: u32, opacity: u8) -> u32 {
    ((opacity as u32) << 24) | (bgr.swap_bytes() >> 8)
}
fn px(v: f32, dpi: u32) -> i32 {
    (v * dpi as f32 / 96.).round() as i32
}

#[unsafe(no_mangle)]
pub(super) extern "C" fn lens_todo_rounded(
    dc: HDC,
    r: RECT,
    diameter: f32,
    fill: u32,
    border: u32,
    opacity: u8,
    edge: u8,
) {
    let Some(graphics) = Graphics::new(dc) else {
        return;
    };
    let inset = if border == CLR_INVALID { 0. } else { 0.5 };
    let (x, y) = (r.left as f32 + inset, r.top as f32 + inset);
    let (w, h) = (
        (r.right - r.left) as f32 - 2. * inset,
        (r.bottom - r.top) as f32 - 2. * inset,
    );
    let d = diameter.min(w).min(h);
    unsafe {
        let mut path = null_mut();
        if gd::GdipCreatePath(gd::FillModeAlternate, &mut path) != gd::Ok {
            return;
        }
        for (left, top, angle) in [
            (x, y, 180.),
            (x + w - d, y, 270.),
            (x + w - d, y + h - d, 0.),
            (x, y + h - d, 90.),
        ] {
            gd::GdipAddPathArc(path, left, top, d, d, angle, 90.);
        }
        gd::GdipClosePathFigure(path);
        if fill != CLR_INVALID {
            let mut brush = null_mut();
            if gd::GdipCreateSolidFill(argb(fill, opacity), &mut brush) == gd::Ok {
                gd::GdipFillPath(graphics.0, brush.cast(), path);
                gd::GdipDeleteBrush(brush.cast());
            }
        }
        if border != CLR_INVALID {
            let mut pen = null_mut();
            if gd::GdipCreatePen1(argb(border, edge), 1., gd::UnitWorld, &mut pen) == gd::Ok {
                gd::GdipDrawPath(graphics.0, pen, path);
                gd::GdipDeletePen(pen);
            }
        }
        gd::GdipDeletePath(path);
    }
}

unsafe fn shape(dc: HDC, op: &Command, tint: u32, scale: f32) {
    let Some(graphics) = Graphics::new(dc) else {
        return;
    };
    let g = graphics.0;
    let b = op.bounds;
    let (x, y, w, h) = (b.x * scale, b.y * scale, b.width * scale, b.height * scale);
    unsafe {
        if op.kind == 10 {
            let mut hatch = null_mut();
            if gd::GdipCreateHatchBrush(gd::HatchStyleForwardDiagonal, tint, 0xff1c1c20, &mut hatch)
                == gd::Ok
            {
                gd::GdipFillEllipse(g, hatch.cast(), x, y, w, h);
                gd::GdipDeleteBrush(hatch.cast());
            }
        } else if op.kind == 8 || op.kind == 1 && op.stroke == 0. {
            let mut brush = null_mut();
            if gd::GdipCreateSolidFill(tint, &mut brush) == gd::Ok {
                if op.kind == 8 {
                    gd::GdipFillRectangle(g, brush.cast(), x, y, w, h);
                } else {
                    gd::GdipFillEllipse(g, brush.cast(), x, y, w, h);
                }
                gd::GdipDeleteBrush(brush.cast());
            }
        } else {
            let mut pen = null_mut();
            let width = if op.stroke > 0. { op.stroke } else { 1. } * scale;
            if gd::GdipCreatePen1(tint, width, gd::UnitWorld, &mut pen) != gd::Ok {
                return;
            }
            match op.kind {
                1 => {
                    gd::GdipDrawEllipse(g, pen, x, y, w, h);
                }
                2 | 9 => {
                    if op.kind == 9 {
                        gd::GdipSetPenDashStyle(pen, gd::DashStyleDash);
                    } else {
                        gd::GdipSetPenStartCap(pen, gd::LineCapRound);
                        gd::GdipSetPenEndCap(pen, gd::LineCapRound);
                    }
                    gd::GdipDrawLine(g, pen, x, y, w, h);
                }
                11 => {
                    gd::GdipDrawArc(g, pen, x, y, w, h, op.size, op.flags as f32);
                }
                12 => {
                    gd::GdipDrawRectangle(g, pen, x, y, w, h);
                }
                _ => {}
            }
            gd::GdipDeletePen(pen);
        }
    }
}
#[unsafe(no_mangle)]
pub(super) unsafe extern "C" fn lens_todo_paint(p: &Painter, op: &Command) -> f32 {
    let b = op.bounds;
    let rect = RECT {
        left: px(b.x, p.dpi),
        top: px(b.y, p.dpi),
        right: px(b.x + b.width, p.dpi),
        bottom: px(b.y + b.height, p.dpi),
    };
    let scale = p.dpi as f32 / 96.;
    let color = op.ink.rgb.swap_bytes() >> 8;
    let alpha = (op.ink.opacity.clamp(0., 1.) * 255.).round() as u8;
    match op.kind {
        5 => {
            let style = text::Style {
                size: op.size * scale,
                weight: op.weight,
                italic: false,
                family: null(),
                flags: DT_SINGLELINE
                    | DT_VCENTER
                    | DT_END_ELLIPSIS
                    | DT_NOPREFIX
                    | if op.flags & 1 != 0 {
                        DT_CENTER
                    } else if op.flags & 4 != 0 {
                        DT_RIGHT
                    } else {
                        DT_LEFT
                    },
            };
            if op.len > 0 {
                let bytes = unsafe { std::slice::from_raw_parts(op.text, op.len) };
                if let Ok(label) = std::str::from_utf8(bytes) {
                    let wide = label.encode_utf16().collect::<Vec<_>>();
                    text::draw_dc(p.dc, &wide, &rect, color, &style);
                }
            }
        }
        0 => {
            let (fill, border) = if op.stroke != 0. {
                (CLR_INVALID, color)
            } else {
                (color, CLR_INVALID)
            };
            lens_todo_rounded(p.dc, rect, op.size * 2. * scale, fill, border, alpha, alpha);
        }
        _ => unsafe { shape(p.dc, op, argb(color, alpha), scale) },
    }
    0.
}

// Native edit fields participate in the black/white matte passes. Colors
// must be composited against the exact matte used for this pass.
#[derive(Default)]
pub(super) struct Input {
    pub fill: u32,
    pub opacity: u8,
    pub border: u8,
    pub radius: f32,
}
pub(super) fn input(hwnd: HWND) -> Input {
    match unsafe { GetDlgCtrlID(hwnd) } {
        101 | 105 => Input {
            fill: 0,
            opacity: 26,
            border: 56,
            radius: 7.,
        },
        205 | 206 => Input {
            fill: 0xffffff,
            opacity: 18,
            border: 64,
            radius: 4.,
        },
        210 => Input {
            fill: 0xffffff,
            opacity: 20,
            border: 64,
            radius: 6.,
        },
        _ => Input::default(),
    }
}
fn matte_color(input: &Input, matte: u32) -> u32 {
    let alpha = input.opacity as u32;
    let channel = |shift: u32| {
        let fill = (input.fill >> shift) & 255;
        let bg = (matte >> shift) & 255;
        ((fill * alpha + bg * (255 - alpha) + 127) / 255) << shift
    };
    channel(0) | channel(8) | channel(16)
}
#[unsafe(no_mangle)]
extern "C" fn lens_todo_color(
    dc: HDC,
    control: HWND,
    foreground: u32,
    edit: HBRUSH,
    transparent: bool,
    matte: u32,
) -> isize {
    unsafe {
        SetTextColor(dc, foreground);
        if !transparent {
            let mut brush = LOGBRUSH::default();
            GetObjectW(edit, size_of::<LOGBRUSH>() as i32, (&raw mut brush).cast());
            SetBkColor(dc, brush.lbColor);
            return edit as isize;
        }
        let color = matte_color(&input(control), matte);
        SetBkColor(dc, color);
        SetDCBrushColor(dc, color);
        GetStockObject(DC_BRUSH) as isize
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matte_pair_and_channel_order() {
        let style = Input {
            fill: 0xffffff,
            opacity: 18,
            ..Input::default()
        };
        assert_eq!(matte_color(&style, 0), 0x121212);
        assert_eq!(matte_color(&style, 0xffffff), 0xffffff);
        assert_eq!(argb(0xabbccd, 17), 0x11cdbcab);
    }
}

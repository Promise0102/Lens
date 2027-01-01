//! Reuse the software target, brush and DIB while the pointer is captured.
//! Rendering does not depend on the caller having started GDI+ or WIC.
use super::*;
use ::windows::Win32::{Foundation::RECT as WinRect, Graphics::Gdi::HDC as WinDC};

pub(super) struct Wheel {
    target: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    buffer: dib::Dib,
    scale: f32,
}
impl Wheel {
    pub(super) fn new(width: i32, height: i32, scale: f32) -> Option<Self> {
        let buffer = dib::Dib::new(width, height)?;
        unsafe {
            let factory: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
            let target = factory
                .CreateDCRenderTarget(&dc_properties(D2D1_ALPHA_MODE_IGNORE))
                .ok()?;
            let rect = WinRect {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            };
            target.BindDC(WinDC(buffer.dc), &rect).ok()?;
            target.SetTransform(&Matrix3x2 {
                M11: scale,
                M22: scale,
                ..Default::default()
            });
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = target
                .CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)
                .ok()?;
            Some(Self {
                target,
                brush,
                buffer,
                scale,
            })
        }
    }
    fn ink(&self, argb: u32) -> &ID2D1SolidColorBrush {
        unsafe {
            self.brush
                .SetColor(&color(argb.swap_bytes() >> 8, (argb >> 24) as u8));
        }
        &self.brush
    }
    pub(super) fn paint(&self, dc: HDC, model: Picker) {
        unsafe {
            self.target.BeginDraw();
            self.target.Clear(Some(&color(0xffffff, 255)));
            model.draw(self);
            if self.target.EndDraw(None, None).is_ok() {
                rounded::lens_rounded_present(Some(&self.buffer), dc, 7. * self.scale);
            }
        }
    }
}
impl Painter for Wheel {
    fn draw(&self, kind: Shape, [x, y, w, h]: [f32; 4], argb: u32, width: f32) {
        let rect = Rect {
            x,
            y,
            width: w,
            height: h,
        };
        let ink = self.ink(argb);
        let target = &self.target;
        unsafe {
            match kind {
                Shape::Rect => target.FillRectangle(&rect.raw(), ink),
                Shape::Round => target.FillRoundedRectangle(&rect.rounded(width), ink),
                Shape::Border => target.DrawRoundedRectangle(&rect.rounded(width), ink, 1., None),
                Shape::Line => target.DrawLine(
                    Vector2 { X: x, Y: y },
                    Vector2 { X: w, Y: h },
                    ink,
                    width,
                    None,
                ),
                Shape::Ring | Shape::Disc => {
                    let ellipse = D2D1_ELLIPSE {
                        point: Vector2 {
                            X: x + w * 0.5,
                            Y: y + h * 0.5,
                        },
                        radiusX: w * 0.5,
                        radiusY: h * 0.5,
                    };
                    if matches!(kind, Shape::Disc) {
                        target.FillEllipse(&ellipse, ink);
                    } else {
                        target.DrawEllipse(&ellipse, ink, width, None);
                    }
                }
            }
        }
    }
    fn centered(&self, label: &str, [x, y, w, h]: [f32; 4], argb: u32, size: f32) {
        let units = label.encode_utf16().collect::<Vec<_>>();
        let style = text::Style {
            size,
            weight: 400,
            italic: false,
            family: null(),
            flags: DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_CENTER,
        };
        if let Some(layout) = text::layout(&units, w, h, &style) {
            unsafe {
                self.target.DrawTextLayout(
                    Vector2 { X: x, Y: y },
                    &layout,
                    self.ink(argb),
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn direct2d_wheel_renders_current_value_and_presets_across_dpi() {
        let rgb = 0x0357ea;
        let mut picker = color_init(Color::default(), rgb);
        let fx = color_event(&mut picker, Input::Down, 45., 482., false, &[&[]; 5]);
        assert!(fx.repaint);
        for scale in [1., 1.25, 1.5, 2.] {
            let (w, h) = ((320. * scale) as i32, (620. * scale) as i32);
            let wheel = Wheel::new(w, h, scale).unwrap();
            let out = dib::Dib::new(w, h).unwrap();
            wheel.paint(out.dc, picker);
            let sample = |x: f32, y: f32| unsafe {
                GetPixel(out.dc, (x * scale) as i32, (y * scale) as i32)
            };
            assert_eq!(sample(160., 150.), rgb);
            assert_eq!(sample(45., 482.), rgb);
            assert_eq!(sample(15., 15.), 0xffffff);
            assert_eq!(sample(235., 590.), 0);
            let title = (60..256).any(|x| (13..44).any(|y| sample(x as f32, y as f32) != 0xffffff));
            assert!(title);
        }
    }
}

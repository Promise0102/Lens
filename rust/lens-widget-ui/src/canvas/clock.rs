//! Clock rendering and native desktop host.
use super::*;
use lens_core::widgets::clock::{
    Clock,
    face::{self, Command, Frame, Time},
};
use windows_sys::Win32::System::{
    Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
    Registry::*,
    Time::{DYNAMIC_TIME_ZONE_INFORMATION, GetDynamicTimeZoneInformation},
};

fn zone_name() -> String {
    unsafe {
        let mut zone = DYNAMIC_TIME_ZONE_INFORMATION::default();
        if GetDynamicTimeZoneInformation(&mut zone) == u32::MAX || zone.TimeZoneKeyName[0] == 0 {
            return String::new();
        }
        let mut path: Vec<u16> = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Time Zones\\"
            .encode_utf16()
            .collect();
        path.extend(zone.TimeZoneKeyName.into_iter().take_while(|&c| c != 0));
        path.push(0);
        let mut key = null_mut();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, path.as_ptr(), 0, KEY_READ, &mut key) != ERROR_SUCCESS
        {
            return String::new();
        }
        let mut label = [0u16; 256];
        let mut bytes = size_of_val(&label) as u32 - 2;
        if RegLoadMUIStringW(
            key,
            w!("MUI_Display").0,
            label.as_mut_ptr(),
            bytes + 2,
            null_mut(),
            0,
            null(),
        ) != ERROR_SUCCESS
            && RegGetValueW(
                key,
                null(),
                w!("Display").0,
                RRF_RT_REG_SZ,
                null_mut(),
                label.as_mut_ptr().cast(),
                &mut bytes,
            ) != ERROR_SUCCESS
        {
            label[0] = 0;
        }
        RegCloseKey(key);
        let n = label.iter().position(|&v| v == 0).unwrap_or(label.len());
        String::from_utf16_lossy(&label[..n])
    }
}

mod host;
struct Ink<'a> {
    factories: &'a Factories,
    surface: &'a Surface,
    stroke: std::cell::OnceCell<Option<ID2D1StrokeStyle>>,
}
impl Ink<'_> {
    fn text(&self, c: &Command, metrics: Option<&mut [f32; 4]>) -> ::windows::core::Result<()> {
        let strip = c.flags & face::STRIP != 0;
        let chinese = c.flags & face::CJK != 0;
        let [x, y, width, height] = c.area;
        let units: Vec<_> = c.text.encode_utf16().collect();
        unsafe {
            let write = &self.factories.write;
            let format = write.CreateTextFormat(
                if chinese {
                    w!("Microsoft YaHei UI")
                } else {
                    w!("Segoe UI")
                },
                None,
                DWRITE_FONT_WEIGHT(c.weight),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                c.size,
                if strip { w!("en-US") } else { w!("zh-CN") },
            )?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            format.SetTextAlignment(if c.flags & face::LEADING != 0 {
                DWRITE_TEXT_ALIGNMENT_LEADING
            } else {
                DWRITE_TEXT_ALIGNMENT_CENTER
            })?;
            if !strip {
                format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            }
            let layout = write.CreateTextLayout(&units, &format, width, height)?;
            let typography = write.CreateTypography().and_then(|features| {
                features.AddFontFeature(DWRITE_FONT_FEATURE {
                    nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
                    parameter: 1,
                })?;
                layout.SetTypography(
                    &features,
                    DWRITE_TEXT_RANGE {
                        startPosition: 0,
                        length: units.len() as u32,
                    },
                )
            });
            if strip {
                typography?;
            }
            if let Some(bounds) = metrics {
                let m = layout.GetOverhangMetrics()?;
                *bounds = [m.left, m.top, m.right, m.bottom];
            } else {
                self.surface.target.DrawTextLayout(
                    Vector2 { X: x, Y: y },
                    &layout,
                    &self.surface.brush,
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                );
            }
        }
        Ok(())
    }
}
impl face::Port for Ink<'_> {
    fn zone(&self) -> &str {
        static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        NAME.get_or_init(zone_name)
    }
    fn paint(&self, c: &Command, metrics: Option<&mut [f32; 4]>) -> bool {
        let [left, top, right, bottom] = c.area;
        let at = Vector2 { X: left, Y: top };
        let brush = self.surface.ink(c.color, c.alpha);
        let target = &self.surface.target;
        unsafe {
            match c.kind {
                0 => return self.text(c, metrics).is_ok(),
                1 => target.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left,
                            top,
                            right,
                            bottom,
                        },
                        radiusX: c.size,
                        radiusY: c.size,
                    },
                    brush,
                ),
                2 => {
                    let Some(stroke) = self.stroke.get_or_init(|| {
                        self.factories
                            .draw
                            .CreateStrokeStyle(
                                &D2D1_STROKE_STYLE_PROPERTIES {
                                    startCap: D2D1_CAP_STYLE_ROUND,
                                    endCap: D2D1_CAP_STYLE_ROUND,
                                    dashCap: D2D1_CAP_STYLE_ROUND,
                                    miterLimit: 10.,
                                    ..Default::default()
                                },
                                None,
                            )
                            .ok()
                    }) else {
                        return false;
                    };
                    target.DrawLine(
                        at,
                        Vector2 {
                            X: right,
                            Y: bottom,
                        },
                        brush,
                        c.size,
                        stroke,
                    );
                }
                3 => target.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: at,
                        radiusX: c.size,
                        radiusY: c.size,
                    },
                    brush,
                ),
                _ => return false,
            }
        }
        true
    }
}
struct Apartment(bool);
impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                CoUninitialize();
            }
        }
    }
}
// WIC and DirectWrite objects must go away before the creating apartment.
struct Renderer {
    factories: Factories,
    _apartment: Apartment,
}
struct Bitmap {
    frame: Frame,
    pixels: Vec<u32>,
}
impl Renderer {
    fn new() -> Option<Self> {
        let apartment =
            Apartment(unsafe { CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) } >= 0);
        Some(Self {
            factories: Factories::new(DWRITE_FACTORY_TYPE_ISOLATED)?,
            _apartment: apartment,
        })
    }
    fn render(
        &self,
        style: i32,
        look: &Clock,
        time: &Time,
        dpi: u32,
        interactive: bool,
        corner: f32,
    ) -> Option<Bitmap> {
        let mut frame = Frame::default();
        if !face::frame(style, look, time, dpi, interactive, corner, &mut frame) {
            return None;
        }
        let [w, h] = frame.pixels;
        let mut surface = Surface::new(&self.factories, w, h, dpi)?;
        surface.start();
        let ok = face::draw(
            &Ink {
                factories: &self.factories,
                surface: &surface,
                stroke: Default::default(),
            },
            style,
            look,
            time,
            &frame,
        );
        if !surface.finish() || !ok {
            return None;
        }
        let mut pixels = vec![0u32; (w as usize).checked_mul(h as usize)?];
        // WIC copies tightly packed, premultiplied BGRA into initialized u32s.
        unsafe {
            let bytes =
                std::slice::from_raw_parts_mut(pixels.as_mut_ptr().cast(), pixels.len() * 4);
            surface.bitmap.CopyPixels(null(), w * 4, bytes).ok()?;
        }
        face::mask(&frame, &mut pixels);
        Some(Bitmap { frame, pixels })
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_clock_renderer_new() -> *mut Renderer {
    Renderer::new().map_or(null_mut(), |r| Box::into_raw(Box::new(r)))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_clock_renderer_free(ptr: *mut Renderer) {
    if !ptr.is_null() {
        unsafe { drop(Box::from_raw(ptr)) }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_clock_render(
    renderer: &Renderer,
    style: i32,
    look: &Clock,
    time: &Time,
    dpi: u32,
    interactive: bool,
    corner: f32,
    output: *mut c_void,
    publish: extern "C" fn(*mut c_void, u32, u32, bool, f32, *const u32) -> bool,
) -> bool {
    let Some(b) = renderer.render(style, look, time, dpi, interactive, corner) else {
        return false;
    };
    let [w, h] = b.frame.pixels;
    publish(
        output,
        w,
        h,
        b.frame.panel,
        b.frame.corner,
        b.pixels.as_ptr(),
    )
}

//! Reusable software Direct2D canvas. Keep device-dependent image caches
//! with their render target and text caches with the creating UI thread.
use super::*;
use ::windows::Win32::{
    Graphics::Imaging::*,
    System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
};
use std::{collections::HashMap, rc::Weak};

mod calendar;
mod clock;
mod desktop;
mod dib;
mod images;
mod labels;
mod menu;
mod motion;
pub(crate) mod notice;
mod pickers;
mod placement;
mod rounded;
mod shapes;
mod weather;
mod window;
use images::{Image, Resource};
use labels::TextCache;

#[repr(C)]
#[derive(Clone, Copy)]
struct Rect {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}
impl Rect {
    fn valid(self) -> bool {
        self.width > 0. && self.height > 0. && self.finite()
    }
    fn finite(self) -> bool {
        [
            self.x,
            self.y,
            self.width,
            self.height,
            self.x + self.width,
            self.y + self.height,
        ]
        .iter()
        .all(|v| v.is_finite())
    }
    fn raw(self) -> D2D_RECT_F {
        D2D_RECT_F {
            left: self.x,
            top: self.y,
            right: self.x + self.width,
            bottom: self.y + self.height,
        }
    }
    fn rounded(self, r: f32) -> D2D1_ROUNDED_RECT {
        D2D1_ROUNDED_RECT {
            rect: self.raw(),
            radiusX: r,
            radiusY: r,
        }
    }
}

struct Factories {
    draw: ID2D1Factory,
    write: IDWriteFactory,
    imaging: IWICImagingFactory,
}
impl Factories {
    fn new(kind: DWRITE_FACTORY_TYPE) -> Option<Self> {
        Some(unsafe {
            Self {
                draw: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?,
                write: DWriteCreateFactory(kind).ok()?,
                imaging: CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                    .ok()?,
            }
        })
    }
    fn acquire() -> Option<Rc<Self>> {
        // WIC and the single-threaded D2D factory cannot cross apartments.
        // A weak entry allows release when the last active canvas is dropped.
        thread_local! { static SHARED:RefCell<Weak<Factories>>=const{RefCell::new(Weak::new())}; }
        if let Some(shared) = SHARED.with(|slot| slot.borrow().upgrade()) {
            return Some(shared);
        }
        let shared = Rc::new(Self::new(DWRITE_FACTORY_TYPE_SHARED)?);
        SHARED.with(|slot| slot.replace(Rc::downgrade(&shared)));
        Some(shared)
    }
}

struct Surface {
    width: u32,
    height: u32,
    dpi: u32,
    icons: Vec<Image>,
    frames: Vec<Image>,
    resources: HashMap<u32, Resource>,
    brush: ID2D1SolidColorBrush,
    target: ID2D1RenderTarget,
    bitmap: IWICBitmap,
    transform: Matrix3x2,
    offset: Vector2,
    clips: u32,
    drawing: bool,
}

impl Surface {
    fn new(f: &Factories, width: u32, height: u32, dpi: u32) -> Option<Self> {
        unsafe {
            let bitmap = f
                .imaging
                .CreateBitmap(
                    width,
                    height,
                    &GUID_WICPixelFormat32bppPBGRA,
                    WICBitmapCacheOnLoad,
                )
                .ok()?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                dpiX: dpi as f32,
                dpiY: dpi as f32,
                ..dc_properties(D2D1_ALPHA_MODE_PREMULTIPLIED)
            };
            let target = f.draw.CreateWicBitmapRenderTarget(&bitmap, &props).ok()?;
            let brush = target
                .CreateSolidColorBrush(&color(0xffffff, 255), None)
                .ok()?;
            Some(Self {
                width,
                height,
                dpi,
                icons: Vec::new(),
                frames: Vec::new(),
                resources: HashMap::new(),
                brush,
                target,
                bitmap,
                transform: Matrix3x2::default(),
                offset: Vector2::default(),
                clips: 0,
                drawing: false,
            })
        }
    }
    fn transform(&mut self, scale: f32, offset: Vector2) {
        self.offset = offset;
        self.transform = Matrix3x2 {
            M11: scale,
            M22: scale,
            M31: offset.X * scale,
            M32: offset.Y * scale,
            ..Default::default()
        };
        unsafe { self.target.SetTransform(&self.transform) }
    }
    fn start(&mut self) {
        self.drawing = true;
        unsafe {
            self.target.BeginDraw();
            self.transform(1., Vector2::default());
            self.target.Clear(Some(&D2D1_COLOR_F::default()));
            self.target
                .SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        }
        for image in self.icons.iter_mut().chain(&mut self.frames) {
            image.used = false
        }
    }
    fn finish(&mut self) -> bool {
        while self.clips > 0 {
            self.pop()
        }
        self.drawing = false;
        if unsafe { self.target.EndDraw(None, None) }.is_err() {
            return false;
        }
        self.icons.retain(|i| i.used);
        self.frames.retain(|i| i.used);
        true
    }
    fn ink(&self, rgb: u32, alpha: f32) -> &ID2D1SolidColorBrush {
        let channel = |v: u32| (v & 255) as f32 / 255.;
        let value = D2D1_COLOR_F {
            r: channel(rgb >> 16),
            g: channel(rgb >> 8),
            b: channel(rgb),
            a: alpha.clamp(0., 1.),
        };
        unsafe { self.brush.SetColor(&value) }
        &self.brush
    }
    fn push(&mut self, r: Rect) {
        unsafe {
            self.target
                .PushAxisAlignedClip(&r.raw(), D2D1_ANTIALIAS_MODE_ALIASED);
        }
        self.clips += 1;
    }
    fn pop(&mut self) {
        if self.clips > 0 {
            unsafe {
                self.target.PopAxisAlignedClip();
            }
            self.clips -= 1;
        }
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        if self.drawing {
            self.finish();
        }
    }
}

#[derive(Default)]
struct Canvas {
    surface: Option<Surface>,
    text: TextCache,
    stroke: Option<ID2D1StrokeStyle>,
    factories: Option<Rc<Factories>>,
    generation: u64,
}
impl Canvas {
    fn active(&mut self) -> Option<&mut Surface> {
        self.surface.as_mut().filter(|s| s.drawing)
    }
    fn begin(&mut self, width: f32, height: f32, dpi: u32) -> Option<()> {
        if self.active().is_some() || !(1..=768).contains(&dpi) {
            return None;
        }
        let pixels = |value: f32| (value as f64 * dpi as f64 / 96.).round() as u32;
        let (w, h) = (pixels(width), pixels(height));
        if !(1..=8192).contains(&w) || !(1..=8192).contains(&h) || w * h > 16_777_216 {
            return None;
        }
        if self.factories.is_none() {
            self.factories = Factories::acquire()
        }
        if !self
            .surface
            .as_ref()
            .is_some_and(|s| (s.width, s.height, s.dpi) == (w, h, dpi))
        {
            self.surface = None;
            self.surface = Some(Surface::new(self.factories.as_ref()?, w, h, dpi)?);
            self.generation += 1;
        }
        self.surface.as_mut()?.start();
        Some(())
    }
    fn parts(&mut self) -> Option<(&mut Surface, &Factories, &mut TextCache)> {
        Some((
            self.surface.as_mut().filter(|s| s.drawing)?,
            self.factories.as_deref()?,
            &mut self.text,
        ))
    }
}

// Opaque instance owned by the host's UI-thread WidgetCanvas. No drawing
// operation re-enters the host except immutable bitmap lifetime callbacks.
#[unsafe(no_mangle)]
extern "C" fn lens_canvas_new() -> *mut Canvas {
    Box::into_raw(Box::default())
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_canvas_drop(ptr: *mut Canvas) {
    unsafe { drop(Box::from_raw(ptr)) }
}
#[unsafe(no_mangle)]
extern "C" fn lens_canvas_begin(c: &mut Canvas, w: f32, h: f32, dpi: u32) -> bool {
    c.begin(w, h, dpi).is_some()
}
#[unsafe(no_mangle)]
extern "C" fn lens_canvas_release(c: &mut Canvas) {
    if c.active().is_none() {
        c.surface = None;
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_canvas_end(c: &mut Canvas, width: &mut u32, height: &mut u32) -> bool {
    let Some(s) = c.active() else { return false };
    if !s.finish() {
        c.surface = None;
        return false;
    }
    *width = s.width;
    *height = s.height;
    true
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_canvas_read(c: &Canvas, ptr: *mut u8, len: usize) -> bool {
    let Some(s) = &c.surface else { return false };
    if s.drawing || ptr.is_null() || len != (s.width * s.height * 4) as usize {
        return false;
    }
    // A freshly created DIB can contain uninitialized bytes. Hand the
    // validated output pointer directly to WIC, without a Rust slice that
    // would assume initialized pixels before CopyPixels fills the buffer.
    use ::windows::core::Interface;
    unsafe {
        (s.bitmap.vtable().base__.CopyPixels)(
            s.bitmap.as_raw(),
            null(),
            s.width * 4,
            len as u32,
            ptr,
        )
        .is_ok()
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_canvas_generation(c: &Canvas) -> u64 {
    c.generation
}
#[unsafe(no_mangle)]
extern "C" fn lens_canvas_clip(c: &mut Canvas, r: Rect) -> bool {
    let Some(s) = c.active() else { return false };
    if !r.finite() || r.width < 0. || r.height < 0. {
        return false;
    }
    s.push(r);
    true
}
#[unsafe(no_mangle)]
extern "C" fn lens_canvas_pop(c: &mut Canvas) {
    if let Some(s) = c.active() {
        s.pop()
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_canvas_offset(c: &mut Canvas, x: f32, y: f32) {
    if x.is_finite()
        && y.is_finite()
        && let Some(s) = c.active()
    {
        s.transform(s.transform.M11, Vector2 { X: x, Y: y })
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_canvas_scale(c: &mut Canvas, value: f32) {
    if value.is_finite()
        && value > 0.
        && let Some(s) = c.active()
    {
        s.transform(value, s.offset)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Com::{
        COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize,
    };
    #[test]
    fn rejects_invalid_dimensions_and_reads_only_complete_frames() {
        let mut c = Canvas::default();
        for (w, h, dpi) in [
            (0., 1., 96),
            (1., 1., 0),
            (10., 10., 769),
            (10000., 1., 96),
            (4096., 4097., 96),
            (f32::INFINITY, 96., 96),
            (f32::NAN, 1., 96),
        ] {
            assert!(!lens_canvas_begin(&mut c, w, h, dpi));
        }
        assert!(c.factories.is_none());
        unsafe {
            assert!(CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) >= 0);
            assert!(lens_canvas_begin(&mut c, 2., 2., 144));
            let mut pixels = [255u8; 37];
            let ptr = pixels.as_mut_ptr();
            assert!(!lens_canvas_read(&c, ptr, 36));
            let (mut w, mut h) = (0, 0);
            assert!(lens_canvas_end(&mut c, &mut w, &mut h));
            assert_eq!((w, h), (3, 3));
            assert!(!lens_canvas_read(&c, ptr, 35));
            assert!(!lens_canvas_read(&c, ptr, 37));
            assert!(!lens_canvas_read(&c, null_mut(), 36));
            assert!(lens_canvas_read(&c, ptr, 36));
            assert_eq!(&pixels[..36], &[0; 36]);
            assert_eq!(pixels[36], 255);
            lens_canvas_release(&mut c);
            assert!(!lens_canvas_read(&c, ptr, 36));
            assert!(lens_canvas_begin(&mut c, 2., 2., 144));
            assert_eq!(lens_canvas_generation(&c), 2);
            drop(c);
            CoUninitialize()
        }
    }
}

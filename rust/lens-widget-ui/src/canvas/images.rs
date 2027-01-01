use super::*;
use ::windows::core::Interface;
use windows_sys::Win32::System::LibraryLoader::*;

#[repr(C)]
struct Pixels {
    identity: *const c_void,
    owner: *const c_void,
    retain: unsafe extern "C" fn(*const c_void) -> *mut c_void,
    release: unsafe extern "C" fn(*mut c_void),
    data: *const u32,
    len: usize,
    width: u32,
    height: u32,
}

pub(super) struct Image {
    bitmap: ID2D1Bitmap,
    key: *const c_void,
    owner: *mut c_void,
    release: unsafe extern "C" fn(*mut c_void),
    pub used: bool,
}
impl Drop for Image {
    fn drop(&mut self) {
        unsafe { (self.release)(self.owner) }
    }
}
struct Variant {
    size: (u32, u32),
    bitmap: ID2D1Bitmap,
}
pub(super) struct Resource {
    width: u32,
    height: u32,
    variants: Vec<Variant>,
}

fn properties() -> D2D1_BITMAP_PROPERTIES {
    D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.,
        dpiY: 96.,
    }
}
fn fit(r: Rect, width: u32, height: u32) -> (Rect, f32) {
    let scale = (r.width / width as f32).min(r.height / height as f32);
    let width = width as f32 * scale;
    let height = height as f32 * scale;
    (
        Rect {
            x: r.x + (r.width - width) / 2.,
            y: r.y + (r.height - height) / 2.,
            width,
            height,
        },
        scale,
    )
}
fn fitted_size(r: Rect, w: u32, h: u32, dpi: u32) -> (Rect, (u32, u32)) {
    let (dest, _) = fit(r, w, h);
    let pixels =
        |value: f32, limit: u32| ((value as f64 * dpi as f64 / 96.).ceil() as u32).clamp(1, limit);
    (dest, (pixels(dest.width, w), pixels(dest.height, h)))
}
fn prepare<'a>(
    target: &ID2D1RenderTarget,
    images: &'a mut Vec<Image>,
    limit: usize,
    src: &Pixels,
) -> Option<&'a ID2D1Bitmap> {
    let index = if let Some(i) = images.iter().position(|i| i.key == src.identity) {
        i
    } else {
        if images.len() >= limit {
            let unused = images.iter().position(|i| !i.used)?;
            images.remove(unused);
        }
        unsafe {
            let size = D2D_SIZE_U {
                width: src.width,
                height: src.height,
            };
            let bitmap = target
                .CreateBitmap(size, Some(src.data.cast()), src.width * 4, &properties())
                .ok()?;
            // The host retains shared_ptr ownership only on insertion, so an
            // immutable bitmap's address cannot be recycled during cache use.
            let owner = (src.retain)(src.owner);
            if owner.is_null() {
                return None;
            }
            images.push(Image {
                bitmap,
                key: src.identity,
                owner,
                release: src.release,
                used: true,
            });
        }
        images.len() - 1
    };
    images[index].used = true;
    Some(&images[index].bitmap)
}
#[unsafe(no_mangle)]
extern "C" fn lens_canvas_image(
    c: &mut Canvas,
    src: &Pixels,
    r: Rect,
    opacity: f32,
    radius: f32,
    frame: bool,
    hq: bool,
) -> bool {
    let Some(s) = c.active() else { return false };
    let limit = if frame { 8192 } else { 256 };
    if !r.valid()
        || !opacity.is_finite()
        || src.identity.is_null()
        || src.data.is_null()
        || !(1..=limit).contains(&src.width)
        || !(1..=limit).contains(&src.height)
        || src.width * src.height > 16_777_216
        || src.len != (src.width * src.height) as usize
    {
        return false;
    }
    let (cache, count) = if frame {
        (&mut s.frames, 3)
    } else {
        (&mut s.icons, 128)
    };
    let Some(bitmap) = prepare(&s.target, cache, count, src) else {
        return false;
    };
    let opacity = opacity.clamp(0., 1.);
    let (dest, scale) = if frame {
        (r, 1.)
    } else {
        fit(r, src.width, src.height)
    };
    unsafe {
        if !frame && radius > 0. {
            let props = D2D1_BRUSH_PROPERTIES {
                opacity,
                transform: Matrix3x2 {
                    M11: scale,
                    M22: scale,
                    M31: dest.x,
                    M32: dest.y,
                    ..Default::default()
                },
            };
            if let Ok(brush) = s.target.CreateBitmapBrush(bitmap, None, Some(&props)) {
                let radius = radius.min(dest.width.min(dest.height) / 2.);
                s.target.FillRoundedRectangle(&dest.rounded(radius), &brush);
                return true;
            }
        }
        if hq && let Ok(context) = s.target.cast::<ID2D1DeviceContext>() {
            context.DrawBitmap(
                bitmap,
                Some(&dest.raw()),
                opacity,
                D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                None,
                None,
            );
        } else {
            s.target.DrawBitmap(
                bitmap,
                Some(&dest.raw()),
                opacity,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
        }
    }
    true
}

impl Surface {
    fn resource(&mut self, f: &Factories, id: u32, r: Rect) -> Option<()> {
        let cached = self.resources.get(&id);
        if cached.is_none() && self.resources.len() >= 16 {
            return None;
        }
        if let Some(res) = cached {
            let (dest, size) = fitted_size(r, res.width, res.height, self.dpi);
            if let Some(v) = res.variants.iter().find(|v| v.size == size) {
                unsafe {
                    self.target.DrawBitmap(
                        &v.bitmap,
                        Some(&dest.raw()),
                        1.,
                        D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                        None,
                    )
                }
                return Some(());
            }
        }
        unsafe {
            let module = GetModuleHandleW(null());
            let handle = FindResourceW(module, id as usize as _, 10usize as _); // RT_RCDATA
            if handle.is_null() {
                return None;
            }
            let size = SizeofResource(module, handle);
            if !(1..=1_048_576).contains(&size) {
                return None;
            }
            let loaded = LoadResource(module, handle);
            if loaded.is_null() {
                return None;
            }
            let bytes = LockResource(loaded);
            if bytes.is_null() {
                return None;
            }
            let stream = f.imaging.CreateStream().ok()?;
            stream
                .InitializeFromMemory(std::slice::from_raw_parts(bytes.cast(), size as usize))
                .ok()?;
            let decoder = f
                .imaging
                .CreateDecoderFromStream(&stream, null(), WICDecodeMetadataCacheOnLoad)
                .ok()?;
            let frame = decoder.GetFrame(0).ok()?;
            let (mut w, mut h) = (0, 0);
            frame.GetSize(&mut w, &mut h).ok()?;
            if !(1..=1024).contains(&w) || !(1..=1024).contains(&h) {
                return None;
            }
            let converter = f.imaging.CreateFormatConverter().ok()?;
            converter
                .Initialize(
                    &frame,
                    &GUID_WICPixelFormat32bppPBGRA,
                    WICBitmapDitherTypeNone,
                    None,
                    0.,
                    WICBitmapPaletteTypeCustom,
                )
                .ok()?;
            let (dest, size) = fitted_size(r, w, h, self.dpi);
            // Premultiply first; then integrate source coverage with Fant.
            let bitmap = if size.0 < w || size.1 < h {
                let scaler = f.imaging.CreateBitmapScaler().ok()?;
                scaler
                    .Initialize(&converter, size.0, size.1, WICBitmapInterpolationModeFant)
                    .ok()?;
                self.target
                    .CreateBitmapFromWicBitmap(&scaler, Some(&properties()))
                    .ok()?
            } else {
                self.target
                    .CreateBitmapFromWicBitmap(&converter, Some(&properties()))
                    .ok()?
            };
            let res = self.resources.entry(id).or_insert_with(|| Resource {
                width: w,
                height: h,
                variants: Vec::new(),
            });
            if res.variants.len() >= 2 {
                res.variants.remove(0);
            }
            self.target.DrawBitmap(
                &bitmap,
                Some(&dest.raw()),
                1.,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
            res.variants.push(Variant { size, bitmap });
        }
        Some(())
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_canvas_resource(c: &mut Canvas, id: u32, r: Rect) -> bool {
    if !r.valid() || !(1..=65535).contains(&id) {
        return false;
    }
    c.parts()
        .is_some_and(|(s, f, _)| s.resource(f, id, r).is_some())
}
#[unsafe(no_mangle)]
extern "C" fn lens_canvas_images(c: &Canvas) -> usize {
    c.surface.as_ref().map_or(0, |s| s.resources.len())
}
#[unsafe(no_mangle)]
extern "C" fn lens_canvas_variants(c: &Canvas) -> usize {
    c.surface
        .as_ref()
        .map_or(0, |s| s.resources.values().map(|r| r.variants.len()).sum())
}
#[unsafe(no_mangle)]
extern "C" fn lens_canvas_bitmaps(c: &Canvas) -> usize {
    c.surface.as_ref().map_or(0, |s| s.icons.len())
}

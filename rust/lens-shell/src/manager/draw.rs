//! Paint once to a premultiplied top-down DIB. The native manager submits
//! per-pixel alpha over the material window. Tests share the same pixels.
use crate::ui::Draw;
use std::collections::HashMap;
use std::os::windows::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};
use std::ptr::null_mut;
use std::rc::Rc;
use windows_sys::Win32::Graphics::{Gdi::*, GdiPlus::*};

mod labels;

const PARGB_32: i32 = 0x000e_200b;

struct Surface {
    dc: HDC,
    dib: HBITMAP,
    old: HGDIOBJ,
    bitmap: *mut GpBitmap,
    width: i32,
    height: i32,
}

impl Surface {
    fn new(width: i32, height: i32) -> Option<Self> {
        if width <= 0 || height <= 0 || width.checked_mul(height)? > i32::MAX / 4 {
            return None;
        }
        unsafe {
            let mut info = BITMAPINFO::default();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biBitCount: 32,
                biPlanes: 1,
                ..Default::default()
            };
            let mut pixels = null_mut();
            let mut surface = Self {
                dc: CreateCompatibleDC(null_mut()),
                dib: null_mut(),
                old: null_mut(),
                bitmap: null_mut(),
                width,
                height,
            };
            if surface.dc.is_null() {
                return None;
            }
            surface.dib = CreateDIBSection(
                surface.dc,
                &info,
                DIB_RGB_COLORS,
                &mut pixels,
                null_mut(),
                0,
            );
            if surface.dib.is_null() {
                return None;
            }
            surface.old = SelectObject(surface.dc, surface.dib);
            if surface.old.is_null()
                || GdipCreateBitmapFromScan0(
                    width,
                    height,
                    width * 4,
                    PARGB_32,
                    pixels.cast(),
                    &mut surface.bitmap,
                ) != Ok
            {
                return None;
            }
            Some(surface)
        }
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            if !self.bitmap.is_null() {
                GdipDisposeImage(self.bitmap.cast());
            }
            if !self.old.is_null() {
                SelectObject(self.dc, self.old);
            }
            if !self.dib.is_null() {
                DeleteObject(self.dib);
            }
            if !self.dc.is_null() {
                DeleteDC(self.dc);
            }
        }
    }
}

/// Keep the source bitmap alive until USER32 finishes the upload. Moving or
/// showing the window can synchronously enter our window procedure again.
pub(super) struct Layer(Rc<Surface>);
impl Layer {
    pub(super) fn submit(self, hwnd: windows_sys::Win32::Foundation::HWND) -> bool {
        use windows_sys::Win32::{
            Foundation::{POINT, SIZE},
            UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow},
        };
        let image = &self.0;
        let size = SIZE {
            cx: image.width,
            cy: image.height,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // Use the current screen location. In particular, never reapply a
        // stale position after a cross-monitor DPI or resize notification.
        unsafe {
            UpdateLayeredWindow(
                hwnd,
                null_mut(),
                std::ptr::null(),
                &size,
                image.dc,
                &POINT::default(),
                0,
                &blend,
                ULW_ALPHA,
            ) != 0
        }
    }
}

pub(super) struct Renderer {
    startup: usize,
    surface: Option<Rc<Surface>>,
    labels: labels::Cache,
    fonts: HashMap<(String, u32, bool), *mut GpFont>,
    images: HashMap<String, *mut GpImage>,
    assets: PathBuf,
    format: *mut GpStringFormat,
}

impl Drop for Renderer {
    fn drop(&mut self) {
        unsafe {
            self.surface.take();
            self.labels.clear();
            for font in self.fonts.values() {
                if !font.is_null() {
                    GdipDeleteFont(*font);
                }
            }
            for image in self.images.values() {
                if !image.is_null() {
                    GdipDisposeImage(*image);
                }
            }
            if !self.format.is_null() {
                GdipDeleteStringFormat(self.format);
            }
            GdiplusShutdown(self.startup);
        }
    }
}

fn asset_path(root: &Path, path: &str) -> Option<PathBuf> {
    let relative = Path::new(path);
    if !relative
        .components()
        .all(|part| matches!(part, Component::Normal(_)))
        || path.contains([':', '\0'])
        || !matches!(relative.extension()?.to_str()?, "png" | "jpg" | "jpeg")
    {
        return None;
    }
    Some(root.join(relative))
}

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

fn font_for(name: &str, size: f32, bold: bool) -> *mut GpFont {
    unsafe {
        for family in [name, "Microsoft YaHei UI", "Segoe UI"] {
            if family.is_empty() {
                continue;
            }
            let mut face = null_mut();
            let name: Vec<_> = family.encode_utf16().chain([0]).collect();
            if GdipCreateFontFamilyFromName(name.as_ptr(), null_mut(), &mut face) != Ok {
                continue;
            }
            let mut font = null_mut();
            let status = GdipCreateFont(face, size, bold as i32, UnitPixel, &mut font);
            GdipDeleteFontFamily(face);
            if status == Ok {
                return font;
            }
        }
        null_mut()
    }
}

fn path(rect: RectF, r: f32) -> *mut GpPath {
    let RectF {
        X: x,
        Y: y,
        Width: w,
        Height: h,
    } = rect;
    let d = (r * 2.).min(w).min(h);
    let mut shape = null_mut();
    unsafe {
        if w <= 0. || h <= 0. || GdipCreatePath(FillModeAlternate, &mut shape) != Ok {
            return null_mut();
        }
        if d > 0. {
            for (left, top, angle) in [
                (x, y, 180.),
                (x + w - d, y, 270.),
                (x + w - d, y + h - d, 0.),
                (x, y + h - d, 90.),
            ] {
                GdipAddPathArc(shape, left, top, d, d, angle, 90.);
            }
        } else {
            GdipAddPathRectangle(shape, x, y, w, h);
        }
        GdipClosePathFigure(shape);
    }
    shape
}

// A textured antialiased path preserves coverage at fractional DPI. A
// rectangular image followed by a GDI+ clip leaves jagged corner pixels.
fn rounded_image(g: *mut GpGraphics, image: *mut GpImage, rect: RectF, radius: f32) {
    let shape = path(rect, radius);
    if shape.is_null() {
        return;
    }
    let mut texture = null_mut();
    let (mut width, mut height) = (0, 0);
    unsafe {
        if GdipGetImageWidth(image, &mut width) == Ok
            && GdipGetImageHeight(image, &mut height) == Ok
            && width > 0
            && height > 0
            && GdipCreateTexture(image, WrapModeTileFlipXY, &mut texture) == Ok
        {
            if GdipTranslateTextureTransform(texture, rect.X, rect.Y, MatrixOrderPrepend) == Ok
                && GdipScaleTextureTransform(
                    texture,
                    rect.Width / width as f32,
                    rect.Height / height as f32,
                    MatrixOrderPrepend,
                ) == Ok
            {
                GdipFillPath(g, texture.cast(), shape);
            }
            GdipDeleteBrush(texture.cast());
        }
        GdipDeletePath(shape);
    }
}

fn stroke(color: u32, width: f32, draw: impl FnOnce(*mut GpPen)) {
    let mut pen = null_mut();
    unsafe {
        if color >> 24 != 0 && width > 0. && GdipCreatePen1(color, width, UnitPixel, &mut pen) == Ok
        {
            GdipSetPenStartCap(pen, LineCapRound);
            GdipSetPenEndCap(pen, LineCapRound);
            draw(pen);
            GdipDeletePen(pen);
        }
    }
}

fn solid(color: u32, draw: impl FnOnce(*mut GpBrush)) {
    let mut brush = null_mut();
    unsafe {
        if color >> 24 != 0 && GdipCreateSolidFill(color, &mut brush) == Ok {
            draw(brush.cast());
            GdipDeleteBrush(brush.cast());
        }
    }
}

impl Renderer {
    pub(super) fn new(assets: PathBuf) -> Option<Self> {
        unsafe {
            let mut startup = 0;
            let config = GdiplusStartupInput {
                GdiplusVersion: 1,
                SuppressExternalCodecs: 1,
                ..Default::default()
            };
            if GdiplusStartup(&mut startup, &config, null_mut()) != Ok {
                return None;
            }
            let mut renderer = Self {
                startup,
                assets,
                surface: None,
                labels: labels::Cache::default(),
                fonts: HashMap::new(),
                images: HashMap::new(),
                format: null_mut(),
            };
            if GdipCreateStringFormat(StringFormatFlagsNoWrap, 0, &mut renderer.format) != Ok {
                return None;
            }
            GdipSetStringFormatLineAlign(renderer.format, StringAlignmentCenter);
            GdipSetStringFormatTrimming(renderer.format, StringTrimmingEllipsisCharacter);
            Some(renderer)
        }
    }

    pub(super) fn paint(&mut self, width: i32, height: i32, scale: f32, commands: &[Draw]) -> bool {
        if self
            .surface
            .as_ref()
            .is_none_or(|s| s.width != width || s.height != height || Rc::strong_count(s) != 1)
        {
            self.surface = Surface::new(width, height).map(Rc::new);
        }
        let Some(surface) = &self.surface else {
            return false;
        };
        unsafe {
            // Complete any previous BitBlt before writing into the DIB again.
            GdiFlush();
            let mut g = null_mut();
            if GdipGetImageGraphicsContext(surface.bitmap.cast(), &mut g) != Ok {
                return false;
            }
            GdipGraphicsClear(g, 0);
            GdipSetPageUnit(g, UnitPixel);
            GdipScaleWorldTransform(g, scale, scale, MatrixOrderPrepend);
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            GdipSetTextRenderingHint(g, TextRenderingHintAntiAliasGridFit);
            GdipSetInterpolationMode(g, InterpolationModeHighQualityBicubic);
            self.labels.begin();
            let mut clips = Vec::new();
            for command in commands {
                match *command {
                    Draw::Rect {
                        x,
                        y,
                        w,
                        h,
                        r,
                        fill,
                        stroke: color,
                        thickness,
                    } => {
                        let shape = path(
                            RectF {
                                X: x,
                                Y: y,
                                Width: w,
                                Height: h,
                            },
                            r,
                        );
                        if shape.is_null() {
                            continue;
                        }
                        solid(fill, |brush| {
                            GdipFillPath(g, brush, shape);
                        });
                        stroke(color, thickness, |pen| {
                            GdipDrawPath(g, pen, shape);
                        });
                        GdipDeletePath(shape);
                    }
                    Draw::Gradient {
                        x,
                        y,
                        w,
                        h,
                        r,
                        first,
                        last,
                        angle,
                    } => {
                        let rect = RectF {
                            X: x,
                            Y: y,
                            Width: w,
                            Height: h,
                        };
                        let shape = path(rect, r);
                        if shape.is_null() {
                            continue;
                        }
                        let mut brush = null_mut();
                        if GdipCreateLineBrushFromRectWithAngle(
                            &rect,
                            first,
                            last,
                            angle,
                            1,
                            WrapModeTileFlipXY,
                            &mut brush,
                        ) == Ok
                        {
                            GdipFillPath(g, brush.cast(), shape);
                            GdipDeleteBrush(brush.cast());
                        }
                        GdipDeletePath(shape);
                    }
                    Draw::Text {
                        x,
                        y,
                        w,
                        h,
                        ref text,
                        size,
                        color,
                        bold,
                        align,
                        ref font,
                    } => {
                        if text.is_empty() || w <= 0. || h <= 0. || color >> 24 == 0 {
                            continue;
                        }
                        let font = labels::family(text, font);
                        if self.labels.draw(
                            g,
                            [x, y, w, h],
                            scale,
                            text,
                            size,
                            color,
                            bold,
                            align,
                            font,
                        ) {
                            continue;
                        }
                        // Keep labels legible if DirectWrite or its software
                        // render target is unavailable on this system.
                        let face = *self
                            .fonts
                            .entry((font.to_owned(), size.to_bits(), bold))
                            .or_insert_with(|| font_for(font, size, bold));
                        if face.is_null() {
                            continue;
                        }
                        let string: Vec<_> = text.encode_utf16().collect();
                        let rect = RectF {
                            X: x,
                            Y: y,
                            Width: w,
                            Height: h,
                        };
                        GdipSetStringFormatAlign(self.format, align.min(2) as i32);
                        solid(color, |brush| {
                            GdipDrawString(
                                g,
                                string.as_ptr(),
                                string.len() as i32,
                                face,
                                &rect,
                                self.format,
                                brush,
                            );
                        });
                    }
                    Draw::Line {
                        x1,
                        y1,
                        x2,
                        y2,
                        color,
                        thickness,
                    } => {
                        stroke(color, thickness, |pen| {
                            GdipDrawLine(g, pen, x1, y1, x2, y2);
                        });
                    }
                    Draw::Thumbnail {
                        x,
                        y,
                        w,
                        h,
                        width,
                        height,
                        ref pixels,
                    } => {
                        if !(1..=64).contains(&width)
                            || !(1..=64).contains(&height)
                            || pixels.len() != (width * height) as usize
                        {
                            continue;
                        }
                        // Never cache personal thumbnails with application assets.
                        let mut bitmap = null_mut();
                        if GdipCreateBitmapFromScan0(
                            width as i32,
                            height as i32,
                            (width * 4) as i32,
                            PARGB_32,
                            pixels.as_ptr().cast(),
                            &mut bitmap,
                        ) == Ok
                        {
                            GdipDrawImageRect(g, bitmap.cast(), x, y, w, h);
                            GdipDisposeImage(bitmap.cast());
                        }
                    }
                    Draw::Image {
                        x,
                        y,
                        w,
                        h,
                        ref path,
                        radius,
                        reflection,
                    } => {
                        let image = *self.images.entry(path.clone()).or_insert_with(|| {
                            let Some(file) = asset_path(&self.assets, path) else {
                                return null_mut();
                            };
                            let mut image = null_mut();
                            if GdipLoadImageFromFile(wide(&file).as_ptr(), &mut image) != Ok {
                                return null_mut();
                            }
                            image
                        });
                        if !image.is_null() {
                            if radius > 0. {
                                rounded_image(
                                    g,
                                    image,
                                    RectF {
                                        X: x,
                                        Y: y,
                                        Width: w,
                                        Height: h,
                                    },
                                    radius,
                                );
                            } else {
                                GdipDrawImageRect(g, image, x, y, w, h);
                            }
                            if let Some((ratio, opacity)) =
                                reflection.filter(|(r, a)| *r > 0. && *a > 0.)
                            {
                                let mut attribute = null_mut();
                                if GdipCreateImageAttributes(&mut attribute) == Ok {
                                    let mut matrix = ColorMatrix::default();
                                    for j in [0, 6, 12, 24] {
                                        matrix.m[j] = 1.;
                                    }
                                    matrix.m[18] = opacity;
                                    let mut state = 0;
                                    let (mut iw, mut ih) = (0, 0);
                                    if GdipGetImageWidth(image, &mut iw) == Ok
                                        && GdipGetImageHeight(image, &mut ih) == Ok
                                        && GdipSetImageAttributesColorMatrix(
                                            attribute,
                                            ColorAdjustTypeBitmap,
                                            1,
                                            &matrix,
                                            null_mut(),
                                            ColorMatrixFlagsDefault,
                                        ) == Ok
                                        && GdipSaveGraphics(g, &mut state) == Ok
                                    {
                                        GdipTranslateWorldTransform(
                                            g,
                                            x,
                                            y + h + 1. + h * ratio,
                                            MatrixOrderPrepend,
                                        );
                                        GdipScaleWorldTransform(g, 1., -1., MatrixOrderPrepend);
                                        GdipDrawImageRectRect(
                                            g,
                                            image,
                                            0.,
                                            0.,
                                            w,
                                            h * ratio,
                                            0.,
                                            ih as f32 * (1. - ratio),
                                            iw as f32,
                                            ih as f32 * ratio,
                                            UnitPixel,
                                            attribute,
                                            0,
                                            null_mut(),
                                        );
                                        GdipRestoreGraphics(g, state);
                                    }
                                    GdipDisposeImageAttributes(attribute);
                                }
                            }
                        }
                    }
                    Draw::Clip { x, y, w, h } => {
                        let mut state = 0;
                        if GdipSaveGraphics(g, &mut state) == Ok {
                            clips.push(state);
                            GdipSetClipRect(g, x, y, w, h, CombineModeIntersect);
                        }
                    }
                    Draw::PopClip => {
                        if let Some(state) = clips.pop() {
                            GdipRestoreGraphics(g, state);
                        }
                    }
                }
            }
            GdipDeleteGraphics(g);
            self.labels.finish();
        }
        true
    }

    pub(super) fn discard_surface(&mut self) {
        self.labels.clear();
        self.surface.take();
    }
    pub(super) fn layer(&self) -> Option<Layer> {
        self.surface.as_ref().map(|s| Layer(Rc::clone(s)))
    }

    pub(super) fn present(&self, target: HDC) -> bool {
        self.surface.as_ref().is_some_and(|s| unsafe {
            // A completely occluded or hidden window can have a valid BeginPaint
            // DC but no drawable pixels. On a non-input desktop BitBlt then
            // reports failure. Preserve the frame and accept the next repaint.
            // An invalid DC returns RGN_ERROR and remains a hard failure.
            BitBlt(target, 0, 0, s.width, s.height, s.dc, 0, 0, SRCCOPY) != 0
                || GetClipBox(target, &mut Default::default()) == NULLREGION
        })
    }

    #[cfg(test)]
    pub(super) fn pixel(&self, x: i32, y: i32) -> u32 {
        let mut pixel = 0;
        unsafe {
            let bitmap = self.surface.as_ref().unwrap().bitmap;
            assert_eq!(GdipBitmapGetPixel(bitmap, x, y, &mut pixel), Ok);
        }
        pixel
    }

    #[cfg(test)]
    pub(super) fn save(&self, file: &Path) {
        let encoder = windows_sys::core::GUID::from_u128(0x557cf406_1a04_11d3_9a73_0000f81ef32e);
        unsafe {
            let bitmap = self.surface.as_ref().unwrap().bitmap;
            assert_eq!(
                GdipSaveImageToFile(
                    bitmap.cast(),
                    wide(file).as_ptr(),
                    &encoder,
                    std::ptr::null()
                ),
                Ok
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transparent_dib_and_clip() {
        let mut draw = Renderer::new(PathBuf::new()).unwrap();
        let commands = [
            Draw::Clip {
                x: 0.,
                y: 0.,
                w: 4.,
                h: 8.,
            },
            Draw::Rect {
                x: 0.,
                y: 0.,
                w: 8.,
                h: 8.,
                r: 0.,
                fill: 0x80204060,
                stroke: 0,
                thickness: 0.,
            },
            Draw::PopClip,
        ];
        assert!(draw.paint(16, 16, 2., &commands));
        unsafe {
            let bitmap = draw.surface.as_ref().unwrap().bitmap;
            let mut pixel = 0;
            assert_eq!(GdipBitmapGetPixel(bitmap, 4, 4, &mut pixel), Ok);
            assert_eq!(pixel >> 24, 128);
            assert_eq!(GdipBitmapGetPixel(bitmap, 12, 4, &mut pixel), Ok);
            assert_eq!(pixel, 0);
        }
    }
    #[test]
    fn empty_clip_keeps_the_frame_but_missing_surface_or_invalid_dc_fails() {
        let mut draw = Renderer::new(PathBuf::new()).unwrap();
        let target = Surface::new(8, 8).unwrap();
        assert!(!draw.present(target.dc));
        assert!(draw.paint(8, 8, 1., &[]));
        unsafe {
            let empty = CreateRectRgn(0, 0, 0, 0);
            assert!(!empty.is_null());
            let result = SelectClipRgn(target.dc, empty);
            DeleteObject(empty);
            assert_ne!(result, RGN_ERROR);
            assert_eq!(GetClipBox(target.dc, &mut Default::default()), NULLREGION);
            assert!(draw.present(target.dc));
            assert_ne!(SelectClipRgn(target.dc, null_mut()), RGN_ERROR);
        }
        assert!(draw.present(target.dc));
        assert!(!draw.present(null_mut()));
    }

    #[test]
    fn packaged_rasters_only() {
        let root = Path::new("ui/assets");
        assert_eq!(
            asset_path(root, "icons/clock.png"),
            Some(root.join("icons/clock.png"))
        );
        for path in [
            "../other.png",
            "D:\\other.png",
            "//server/share/image.jpg",
            "i.png:file.png",
            "icon.js",
        ] {
            assert!(asset_path(root, path).is_none());
        }
    }
}

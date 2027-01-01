use super::{
    Wide,
    ipc::MAX_SIDE,
    shell::{self, Shortcut},
};
use std::ptr;
use windows::Win32::{
    Foundation::SIZE,
    Graphics::{
        Gdi::{DeleteObject, HBITMAP, HPALETTE},
        Imaging::*,
    },
    System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
    UI::{
        Shell::{
            IShellItemImageFactory, SHCreateItemFromParsingName, SHDefExtractIconW,
            SIIGBF_ICONONLY, SIIGBF_RESIZETOFIT,
        },
        WindowsAndMessaging::{DestroyIcon, HICON},
    },
};

pub(super) struct Frame {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Crop {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub out_width: u32,
    pub out_height: u32,
}

impl Frame {
    pub(super) fn valid(&self) -> bool {
        if !(1..=MAX_SIDE).contains(&self.width)
            || !(1..=MAX_SIDE).contains(&self.height)
            || self.data.len() != (self.width * self.height * 4) as usize
        {
            return false;
        }
        let mut visible = false;
        for pixel in self.data.chunks_exact(4) {
            if pixel[..3].iter().any(|&channel| channel > pixel[3]) {
                return false;
            }
            visible |= pixel[3] != 0;
        }
        visible
    }

    pub(super) fn crop(&self, side: u32) -> Option<Crop> {
        let (w, h) = (self.width, self.height);
        let (mut left, mut top, mut right, mut bottom) = (w, h, 0, 0);
        for (i, pixel) in self.data.chunks_exact(4).enumerate() {
            if pixel[3] < 48 {
                continue;
            }
            let (x, y) = (i as u32 % w, i as u32 / w);
            left = left.min(x);
            top = top.min(y);
            right = right.max(x + 1);
            bottom = bottom.max(y + 1);
        }
        if right <= left || bottom <= top {
            return None;
        }
        let artwork = (right - left).max(bottom - top);
        if artwork * 100 >= w.max(h) * 86 {
            return None;
        }
        let pad = (artwork / 32).max(1);
        left = left.saturating_sub(pad);
        top = top.saturating_sub(pad);
        let width = (right + pad).min(w) - left;
        let height = (bottom + pad).min(h) - top;
        let longest = width.max(height);
        let scaled = |n: u32| ((n * side + longest / 2) / longest).max(1);
        Some(Crop {
            x: left,
            y: top,
            width,
            height,
            out_width: scaled(width),
            out_height: scaled(height),
        })
    }
}

pub(super) trait Source {
    fn settings(&self, path: &Wide) -> bool;
    fn shortcut(&self, path: &Wide) -> Option<Shortcut>;
    fn internet(&self, path: &Wide) -> Option<(Wide, i32)>;
    fn resource(&self, path: &Wide, index: i32, local_only: bool) -> Option<Frame>;
    fn shell(&self, path: &Wide) -> Option<Frame>;
}

// A custom resource index takes precedence over the shortcut image. Retain
// the Shell's own folder artwork and avoid baking shortcut arrows into icons.
pub(super) fn lookup(source: &impl Source, path: &Wide) -> Option<Frame> {
    if source.settings(path) {
        let app = Wide::from_str(
            r"shell:AppsFolder\windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel",
        );
        if let Some(frame) = source.shell(&app) {
            return Some(frame);
        }
    }
    if path.ends(".lnk") {
        if let Some(link) = source.shortcut(path) {
            let first = match &link.custom {
                Some((custom, index)) => source.resource(custom, *index, false),
                None => link
                    .target
                    .as_ref()
                    .filter(|p| p.native())
                    .and_then(|p| source.resource(p, 0, false)),
            };
            return first.or_else(|| source.shell(path)).or_else(|| {
                let target = link.target.as_ref()?;
                source
                    .shell(target)
                    .or_else(|| source.resource(target, 0, false))
            });
        }
    }
    if path.ends(".url") {
        if let Some((icon, index)) = source.internet(path) {
            if let Some(frame) = source.resource(&icon, index, true) {
                return Some(frame);
            }
        }
    }
    if path.native() {
        if let Some(frame) = source.resource(path, 0, false) {
            return Some(frame);
        }
    }
    source
        .shell(path)
        .or_else(|| source.resource(path, 0, false))
}

struct Bitmap(HBITMAP);
impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.0.into());
        }
    }
}
struct Icon(HICON);
impl Drop for Icon {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyIcon(self.0);
        }
    }
}

pub(super) struct Decoder {
    factory: IWICImagingFactory,
    side: u32,
}
impl Decoder {
    pub(super) fn new(side: u32) -> Option<Self> {
        if !(1..=MAX_SIDE).contains(&side) {
            return None;
        }
        let factory =
            unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()? };
        Some(Self { factory, side })
    }
    fn copy(&self, bitmap: &IWICBitmap) -> Option<Frame> {
        let (mut width, mut height) = (0, 0);
        unsafe {
            bitmap.GetSize(&mut width, &mut height).ok()?;
            if !(1..=MAX_SIDE).contains(&width) || !(1..=MAX_SIDE).contains(&height) {
                return None;
            }
            let converted = self.factory.CreateFormatConverter().ok()?;
            converted
                .Initialize(
                    bitmap,
                    &GUID_WICPixelFormat32bppPBGRA,
                    WICBitmapDitherTypeNone,
                    None,
                    0.0,
                    WICBitmapPaletteTypeCustom,
                )
                .ok()?;
            let mut data = vec![0; (width * height * 4) as usize];
            converted
                .CopyPixels(ptr::null(), width * 4, &mut data)
                .ok()?;
            let frame = Frame {
                width,
                height,
                data,
            };
            frame.valid().then_some(frame)
        }
    }
    pub(super) fn normalize(&self, frame: &Frame) -> Option<Frame> {
        let crop = frame.crop(self.side)?;
        let (width, height) = (crop.out_width, crop.out_height);
        unsafe {
            let bitmap = self
                .factory
                .CreateBitmapFromMemory(
                    frame.width,
                    frame.height,
                    &GUID_WICPixelFormat32bppPBGRA,
                    frame.width * 4,
                    &frame.data,
                )
                .ok()?;
            let clip = self.factory.CreateBitmapClipper().ok()?;
            let rect = WICRect {
                X: crop.x as i32,
                Y: crop.y as i32,
                Width: crop.width as i32,
                Height: crop.height as i32,
            };
            clip.Initialize(&bitmap, &rect).ok()?;
            let scaler = self.factory.CreateBitmapScaler().ok()?;
            scaler
                .Initialize(&clip, width, height, WICBitmapInterpolationModeFant)
                .ok()?;
            let mut data = vec![0; (width * height * 4) as usize];
            scaler.CopyPixels(ptr::null(), width * 4, &mut data).ok()?;
            Some(Frame {
                width,
                height,
                data,
            })
        }
    }
}
impl Source for Decoder {
    fn settings(&self, path: &Wide) -> bool {
        shell::settings(path)
    }
    fn shortcut(&self, path: &Wide) -> Option<Shortcut> {
        shell::shortcut(path)
    }
    fn internet(&self, path: &Wide) -> Option<(Wide, i32)> {
        shell::internet(path)
    }
    fn resource(&self, path: &Wide, index: i32, local_only: bool) -> Option<Frame> {
        let expanded = shell::expand(path, local_only)?;
        unsafe {
            let mut handle = HICON::default();
            let result =
                SHDefExtractIconW(expanded.ptr(), index, 0, Some(&mut handle), None, self.side);
            if handle.is_invalid() {
                return None;
            }
            let icon = Icon(handle);
            result.ok().ok()?;
            self.copy(&self.factory.CreateBitmapFromHICON(icon.0).ok()?)
        }
    }
    fn shell(&self, path: &Wide) -> Option<Frame> {
        #[cfg(feature = "fixture")]
        if String::from_utf16_lossy(path.units()).contains("shell-unavailable") {
            return None;
        }
        let flags = if shell::directory(path) == Some(true) {
            SIIGBF_RESIZETOFIT
        } else {
            SIIGBF_ICONONLY
        };
        let side = self.side as i32;
        unsafe {
            let image: IShellItemImageFactory =
                SHCreateItemFromParsingName(path.ptr(), None).ok()?;
            let handle = image.GetImage(SIZE { cx: side, cy: side }, flags).ok()?;
            if handle.is_invalid() {
                return None;
            }
            let bitmap = Bitmap(handle);
            // Some thumbnail providers give straight alpha instead of PBGRA.
            for alpha in [WICBitmapUsePremultipliedAlpha, WICBitmapUseAlpha] {
                if let Ok(source) =
                    self.factory
                        .CreateBitmapFromHBITMAP(bitmap.0, HPALETTE::default(), alpha)
                {
                    if let Some(frame) = self.copy(&source) {
                        return Some(frame);
                    }
                }
            }
            None
        }
    }
}

pub(super) fn extract(path: &Wide, side: u32) -> Option<Frame> {
    let decoder = Decoder::new(side)?;
    let frame = lookup(&decoder, path)?;
    Some(decoder.normalize(&frame).unwrap_or(frame))
}

#[test]
fn memory_only_wic_converts_straight_alpha_and_rejects_invalid_pbgra() {
    let _sta = super::Apartment::init(false).unwrap();
    let decoder = Decoder::new(64).unwrap();
    let input = [255, 0, 0, 128, 0, 255, 0, 0];
    let load = |format| unsafe {
        let bitmap = decoder
            .factory
            .CreateBitmapFromMemory(2, 1, format, 8, &input)
            .unwrap();
        decoder.copy(&bitmap)
    };
    assert!(load(&GUID_WICPixelFormat32bppPBGRA).is_none());
    let converted = load(&GUID_WICPixelFormat32bppBGRA).unwrap();
    assert_eq!(converted.data, [128, 0, 0, 128, 0, 0, 0, 0]);
}

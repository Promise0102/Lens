//! WIC decoding and encoding stay on the caller's COM apartment.
//! Memory streams never outlive their backing bytes.
use super::{HEIGHT, WIDTH};
use std::{
    ptr::{null, null_mut},
    slice,
};
use windows::{
    Win32::{
        Foundation::{GENERIC_READ, HGLOBAL},
        Graphics::Imaging::*,
        System::{
            Com::{StructuredStorage::*, *},
            Variant::VARIANT,
        },
    },
    core::{PCWSTR, PWSTR, w},
};
use windows_sys::Win32::Security::Cryptography::{
    CRYPT_STRING_BASE64, CRYPT_STRING_NOCRLF, CRYPT_STRING_STRICT, CryptBinaryToStringA,
    CryptStringToBinaryA,
};

const MIB: usize = 1024 * 1024;
pub(crate) fn data_url(bytes: &[u8], jpeg: bool) -> Option<String> {
    if !(1..=2 * MIB).contains(&bytes.len()) {
        return None;
    }
    let mut n = 0;
    let write = |p, count: &mut u32| unsafe {
        CryptBinaryToStringA(
            bytes.as_ptr(),
            bytes.len() as u32,
            CRYPT_STRING_BASE64 | CRYPT_STRING_NOCRLF,
            p,
            count,
        ) != 0
    };
    if !write(null_mut(), &mut n) {
        return None;
    }
    let mut out = if jpeg {
        b"data:image/jpeg;base64,".to_vec()
    } else {
        b"data:image/png;base64,".to_vec()
    };
    let prefix = out.len();
    out.resize(prefix + n as usize, 0);
    if !write(out[prefix..].as_mut_ptr(), &mut n) {
        return None;
    }
    out.truncate(prefix + n as usize);
    String::from_utf8(out).ok()
}
fn decode_url(url: &[u8]) -> Option<Vec<u8>> {
    if url.len() > 2_800_000 {
        return None;
    }
    let b64 = url
        .strip_prefix(b"data:image/png;base64,")
        .or_else(|| url.strip_prefix(b"data:image/jpeg;base64,"))?;
    if b64.is_empty() {
        return None;
    }
    let mut n = 0;
    let decode = |ptr, count: &mut u32| unsafe {
        CryptStringToBinaryA(
            b64.as_ptr(),
            b64.len() as u32,
            CRYPT_STRING_BASE64 | CRYPT_STRING_STRICT,
            ptr,
            count,
            null_mut(),
            null_mut(),
        ) != 0
    };
    if !decode(null_mut(), &mut n) || !(1..=2 * MIB).contains(&(n as usize)) {
        return None;
    }
    let mut bytes = vec![0; n as usize];
    if !decode(bytes.as_mut_ptr(), &mut n) {
        return None;
    }
    bytes.truncate(n as usize);
    Some(bytes)
}
pub(super) fn factory() -> Option<IWICImagingFactory> {
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok() }
}
fn dimensions(src: &IWICBitmapFrameDecode, limit: u32) -> Option<(u32, u32)> {
    let (mut w, mut h) = (0, 0);
    unsafe {
        src.GetSize(&mut w, &mut h).ok()?;
    }
    ((1..=limit).contains(&w) && (1..=limit).contains(&h)).then_some((w, h))
}
fn convert(
    factory: &IWICImagingFactory,
    src: &IWICBitmapFrameDecode,
    crop: WICRect,
    w: u32,
    h: u32,
    premultiplied: bool,
) -> Option<Vec<u32>> {
    unsafe {
        let clip = factory.CreateBitmapClipper().ok()?;
        clip.Initialize(src, &crop).ok()?;
        let scale = factory.CreateBitmapScaler().ok()?;
        scale
            .Initialize(&clip, w, h, WICBitmapInterpolationModeFant)
            .ok()?;
        let convert = factory.CreateFormatConverter().ok()?;
        let format = if premultiplied {
            GUID_WICPixelFormat32bppPBGRA
        } else {
            GUID_WICPixelFormat32bppBGRA
        };
        convert
            .Initialize(
                &scale,
                &format,
                WICBitmapDitherTypeNone,
                None,
                0.,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        let mut out = vec![0u32; (w * h) as usize];
        let bytes = slice::from_raw_parts_mut(out.as_mut_ptr().cast(), out.len() * 4);
        convert.CopyPixels(null(), 4 * w, bytes).ok()?;
        Some(out)
    }
}
pub(super) fn artwork(url: &[u8]) -> Option<(u32, Vec<u32>)> {
    let bytes = decode_url(url)?;
    let f = factory()?;
    unsafe {
        let stream = f.CreateStream().ok()?;
        stream.InitializeFromMemory(&bytes).ok()?;
        let d = f
            .CreateDecoderFromStream(&stream, null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let src = d.GetFrame(0).ok()?;
        let (w, h) = dimensions(&src, 2048)?;
        let side = w.min(h);
        let crop = WICRect {
            X: ((w - side) / 2) as i32,
            Y: ((h - side) / 2) as i32,
            Width: side as i32,
            Height: side as i32,
        };
        let output = side.min(128);
        Some((output, convert(&f, &src, crop, output, output, true)?))
    }
}
fn backdrop_crop(w: u32, h: u32) -> WICRect {
    let factor = (WIDTH as f64 / w as f64).max(HEIGHT as f64 / h as f64);
    let cw = w.min((WIDTH as f64 / factor).ceil() as u32);
    let ch = h.min((HEIGHT as f64 / factor).ceil() as u32);
    WICRect {
        X: ((w - cw) / 2) as i32,
        Y: ((h - ch) as f64 * 0.45) as i32,
        Width: cw as i32,
        Height: ch as i32,
    }
}
pub(super) fn background(path: &[u16]) -> Option<Vec<u32>> {
    if path.is_empty() {
        return None;
    }
    let f = factory()?;
    let mut name = path.to_vec();
    name.push(0);
    unsafe {
        let d = f
            .CreateDecoderFromFilename(
                PCWSTR(name.as_ptr()),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )
            .ok()?;
        let src = d.GetFrame(0).ok()?;
        let (w, h) = dimensions(&src, 16384)?;
        convert(&f, &src, backdrop_crop(w, h), WIDTH, HEIGHT, false)
    }
}
pub(super) fn encode(pixels: &[u32], w: u32, h: u32, jpeg: bool) -> Option<Vec<u8>> {
    if !(1..=WIDTH).contains(&w) || !(1..=HEIGHT).contains(&h) || pixels.len() != (w * h) as usize {
        return None;
    }
    let factory = factory()?;
    let (input, mut output, kind, limit) = if jpeg {
        (
            GUID_WICPixelFormat32bppBGR,
            GUID_WICPixelFormat24bppBGR,
            GUID_ContainerFormatJpeg,
            MIB,
        )
    } else {
        (
            GUID_WICPixelFormat32bppPBGRA,
            GUID_WICPixelFormat32bppBGRA,
            GUID_ContainerFormatPng,
            2 * MIB,
        )
    };
    unsafe {
        let raw = slice::from_raw_parts(pixels.as_ptr().cast(), size_of_val(pixels));
        let bitmap = factory
            .CreateBitmapFromMemory(w, h, &input, w * 4, raw)
            .ok()?;
        let stream = CreateStreamOnHGlobal(HGLOBAL::default(), true).ok()?;
        let encoder = factory.CreateEncoder(&kind, null()).ok()?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache).ok()?;
        let (mut frame, mut options) = (None, None);
        encoder
            .CreateNewFrame(&mut frame, if jpeg { &mut options } else { null_mut() })
            .ok()?;
        if let Some(bag) = &options {
            let property = PROPBAG2 {
                pstrName: PWSTR(w!("ImageQuality").0.cast_mut()),
                ..Default::default()
            };
            let _ = bag.Write(1, &property, &VARIANT::from(0.84f32));
        }
        let frame = frame?;
        frame.Initialize(options.as_ref()).ok()?;
        frame.SetSize(w, h).ok()?;
        frame.SetPixelFormat(&mut output).ok()?;
        frame.WriteSource(&bitmap, null()).ok()?;
        frame.Commit().ok()?;
        encoder.Commit().ok()?;
        let mut stat = STATSTG::default();
        stream.Stat(&mut stat, STATFLAG_NONAME).ok()?;
        let count = usize::try_from(stat.cbSize).ok()?;
        if !(1..=limit).contains(&count) {
            return None;
        }
        stream.Seek(0, STREAM_SEEK_SET, None).ok()?;
        let mut bytes = vec![0; count];
        let mut read = 0;
        stream
            .Read(bytes.as_mut_ptr().cast(), count as u32, Some(&mut read))
            .ok()
            .ok()?;
        (read as usize == count).then_some(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cover_crop_limits_and_round_trip() {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
        }
        let pixels = vec![0xff998877u32; 256 * 130];
        for jpg in [false, true] {
            let bytes = encode(&pixels, 256, 130, jpg).unwrap();
            let url = data_url(&bytes, jpg).unwrap();
            assert_eq!(decode_url(url.as_bytes()), Some(bytes));
            let (side, p) = artwork(url.as_bytes()).unwrap();
            assert_eq!((side, p.len()), (128, 128 * 128));
            if !jpg {
                assert_eq!(p[0], pixels[0]);
            }
        }
        let small = encode(&pixels[..6], 2, 3, false).unwrap();
        assert_eq!(
            artwork(data_url(&small, false).unwrap().as_bytes())
                .unwrap()
                .0,
            2
        );
        assert!(encode(&pixels, 0, 0, false).is_none());
        assert!(encode(&pixels, 257, 130, false).is_none());
        assert!(artwork(b"data:image/png;base64,dGVzdA==").is_none());
        unsafe {
            CoUninitialize();
        }
    }
    #[test]
    fn malformed_or_unbounded_url_is_rejected() {
        assert!(decode_url(b"data:image/gif;base64,dGVzdA==").is_none());
        assert!(decode_url(b"data:image/png;base64,").is_none());
        assert!(decode_url(b"data:image/jpeg;base64,??!").is_none());
        assert!(data_url(&vec![1; 2 * MIB + 1], false).is_none());
        assert!(decode_url(&vec![1; 2_800_001]).is_none());
        assert_eq!(backdrop_crop(1911, 300).X, 475);
        assert_eq!(backdrop_crop(960, 1300).Y, 450);
    }
}

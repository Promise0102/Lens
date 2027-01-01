//! Battery warning badge painted with the same premultiplied canvas as the island.
use super::{Canvas, Rect, lens_canvas_end, lens_canvas_read, shapes::lens_canvas_rounded};

pub(crate) fn battery() -> Option<(u32, u32, Vec<u32>)> {
    let mut c = Canvas::default();
    c.begin(32., 32., 384)?;
    let red = 0xe94a41;
    for (x, y, width, height, radius, rgb) in [
        (0., 0., 32., 32., 8., red),
        (4., 10., 22., 12., 3., 0xffffff),
        (6., 12., 18., 8., 1.5, red),
        (7., 13., 4., 6., 1., 0xffffff),
        (27., 14., 2., 4., 1., 0xffffff),
    ] {
        lens_canvas_rounded(
            &mut c,
            Rect {
                x,
                y,
                width,
                height,
            },
            radius,
            rgb,
            1.,
        );
    }
    let (mut w, mut h) = (0, 0);
    if !lens_canvas_end(&mut c, &mut w, &mut h) || (w, h) != (128, 128) {
        return None;
    }
    let mut pixels = vec![0u32; (w * h) as usize];
    if unsafe { lens_canvas_read(&c, pixels.as_mut_ptr().cast(), pixels.len() * 4) } {
        Some((w, h, pixels))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
    #[test]
    fn battery_body_and_red_inset() {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
        }
        let (w, h, p) = battery().unwrap();
        assert_eq!((w, h, p.len()), (128, 128, 128 * 128));
        assert_eq!(p[0], 0);
        assert_eq!(p[16 * 128 + 64], 0xffe94a41);
        assert_eq!(p[64 * 128 + 32], 0xffffffff);
        assert_eq!(p[64 * 128 + 64], 0xffe94a41);
        unsafe {
            CoUninitialize();
        }
    }
}

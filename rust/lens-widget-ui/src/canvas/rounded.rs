//! A physical-pixel backing surface shared by native editor windows. The
//! interior stays opaque for child controls; only the DWM rim needs alpha.
use super::{dib::Dib, *};
use crate::tooltip::{def_subclass, remove_subclass, set_subclass};
use windows_sys::Win32::Graphics::Dwm::*;

fn distance(x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    (r - x)
        .max(x - (w - r))
        .max(0.)
        .hypot((r - y).max(y - (h - r)).max(0.))
}
unsafe extern "system" fn hit(
    w: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    id: usize,
    data: usize,
) -> isize {
    unsafe {
        if msg == WM_NCDESTROY {
            remove_subclass(w, Some(hit), id);
        }
        let result = def_subclass(w, msg, wp, lp);
        if msg == WM_NCHITTEST && result == HTCLIENT as isize && data != 0 {
            let mut client = RECT::default();
            let mut pt = POINT {
                x: lp as i16 as i32,
                y: (lp >> 16) as i16 as i32,
            };
            let r = data as f32 / 1024.;
            if GetClientRect(w, &mut client) != 0
                && ScreenToClient(w, &mut pt) != 0
                && distance(
                    pt.x as f32 + 0.5,
                    pt.y as f32 + 0.5,
                    client.right as f32,
                    client.bottom as f32,
                    r,
                ) > r + 0.5
            {
                return HTTRANSPARENT as isize;
            }
        }
        result
    }
}
pub(super) fn corners(w: HWND, mode: i32) {
    unsafe {
        DwmSetWindowAttribute(
            w,
            DWMWA_WINDOW_CORNER_PREFERENCE as _,
            (&raw const mode).cast(),
            size_of::<i32>() as _,
        );
    }
}
#[unsafe(no_mangle)]
pub(super) extern "C" fn lens_rounded_window(w: HWND, radius: f32, full: bool) {
    let radius = radius.max(0.);
    let rim = if full {
        -1
    } else {
        (radius.ceil() as i32).saturating_add(1)
    };
    unsafe {
        DwmExtendFrameIntoClientArea(
            w,
            &MARGINS {
                cxLeftWidth: rim,
                cxRightWidth: rim,
                cyTopHeight: rim,
                cyBottomHeight: rim,
            },
        );
        corners(w, DWMWCP_DONOTROUND);
        set_subclass(w, Some(hit), 0x4c756d65, (radius * 1024.) as usize);
    }
}

fn mask(pixels: &mut [u32], w: usize, h: usize, radius: f32) {
    for p in pixels.iter_mut() {
        *p |= 0xff000000;
    }
    let r = radius.clamp(0., w.min(h) as f32 * 0.5);
    let edge = r.ceil() as usize;
    // Visit the center row and column only once even for an odd-sized circle.
    for y in 0..edge {
        for x in 0..edge {
            let d = distance(x as f32 + 0.5, y as f32 + 0.5, w as f32, h as f32, r);
            let alpha = (255. * (r + 0.5 - d).clamp(0., 1.)).round() as u32;
            let apply = |p: &mut u32| {
                let channel = |shift: u32| (((*p >> shift) & 255) * alpha + 127) / 255;
                *p = alpha << 24 | channel(16) << 16 | channel(8) << 8 | channel(0);
            };
            for row in [y, h - 1 - y]
                .into_iter()
                .take(if y == h - 1 - y { 1 } else { 2 })
            {
                apply(&mut pixels[row * w + x]);
                if x != w - 1 - x {
                    apply(&mut pixels[row * w + w - 1 - x]);
                }
            }
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_rounded_begin(w: i32, h: i32, dc: &mut HDC) -> *mut Dib {
    let Some(dib) = Dib::new(w, h) else {
        return null_mut();
    };
    *dc = dib.dc;
    Box::into_raw(Box::new(dib))
}
#[unsafe(no_mangle)]
pub(super) extern "C" fn lens_rounded_present(dib: Option<&Dib>, dc: HDC, radius: f32) {
    let Some(dib) = dib else {
        return;
    };
    let SIZE { cx, cy } = dib.size;
    unsafe {
        GdiFlush();
        // The DIB owns exactly cx * cy BGRA words until dropped by this UI thread.
        let pixels = std::slice::from_raw_parts_mut(dib.pixels, cx as usize * cy as usize);
        mask(pixels, cx as usize, cy as usize, radius);
        BitBlt(dc, 0, 0, cx, cy, dib.dc, 0, 0, SRCCOPY);
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_rounded_end(ptr: *mut Dib) {
    if !ptr.is_null() {
        unsafe {
            drop(Box::from_raw(ptr));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rounded_coverage_is_symmetric_and_premultiplied_once() {
        for (width, height, r) in [
            (55, 39, 7.),
            (105, 78, 10.5),
            (49, 29, 14.),
            (9, 9, 30.),
            (10, 7, 0.),
            (1, 1, 5.),
        ] {
            let mut words = vec![0x0080ff01; width * height];
            mask(&mut words, width, height, r);
            assert_eq!(words[height / 2 * width + width / 2], 0xff80ff01);
            assert!(words.iter().eq(words.iter().rev()));
            for p in words {
                let a = p >> 24;
                assert_eq!((p >> 8) & 255, a);
                assert_eq!(p & 255, (a + 127) / 255);
                assert_eq!((p >> 16) & 255, (a * 128 + 127) / 255);
            }
        }
    }
}

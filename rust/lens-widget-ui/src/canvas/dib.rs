//! Top-down premultiplied BGRA DIB, owned by a single UI thread.
use super::*;
pub(super) struct Dib {
    pub(super) dc: HDC,
    map: HBITMAP,
    previous: HGDIOBJ,
    pub(super) pixels: *mut u32,
    pub(super) size: SIZE,
}

impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            if !self.previous.is_null() {
                SelectObject(self.dc, self.previous);
            }
            DeleteObject(self.map);
            DeleteDC(self.dc);
        }
    }
}

impl Dib {
    pub(super) fn new(cx: i32, cy: i32) -> Option<Self> {
        if cx <= 0 || cy <= 0 || (cx as usize).checked_mul(cy as usize)? > isize::MAX as usize / 4 {
            return None;
        }
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return None;
            }
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: cx,
                    biHeight: -cy,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = null_mut();
            let map = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if map.is_null() {
                DeleteDC(dc);
                return None;
            }
            let previous = SelectObject(dc, map);
            if previous.is_null() || previous as isize == -1 {
                DeleteObject(map);
                DeleteDC(dc);
                return None;
            }
            let image = Self {
                dc,
                map,
                previous,
                pixels: bits.cast(),
                size: SIZE { cx, cy },
            };
            (!bits.is_null()).then_some(image)
        }
    }
    pub(super) fn display(&self, window: HWND, destination: Option<&POINT>) -> bool {
        self.compose(window, destination, 255)
    }

    pub(super) fn compose(&self, window: HWND, destination: Option<&POINT>, alpha: u8) -> bool {
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: alpha,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            UpdateLayeredWindow(
                window,
                null_mut(),
                destination.map_or(null(), |p| p),
                &self.size,
                self.dc,
                &POINT::default(),
                0,
                &blend,
                ULW_ALPHA,
            ) != 0
        }
    }
}

pub(super) fn blend(front: &mut [u32], back: &[u32]) {
    for (fg, &bg) in front.iter_mut().zip(back) {
        let visibility = 255 - (*fg >> 24);
        if visibility == 0 || bg == 0 {
            continue;
        }
        if *fg == 0 {
            *fg = bg;
            continue;
        }
        for shift in [0, 8, 16, 24] {
            *fg = fg.wrapping_add(((((bg >> shift) & 255) * visibility + 127) / 255) << shift);
        }
    }
}

//! Calendar task windows retain their HWND input tree. Render it into one
//! opaque or two matte passes, then composite using lens-core's coverage rules.
use super::{layer::Layer, *};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;

use crate::canvas::dib::Dib as Image;

pub(super) fn frame(window: HWND, width: u32, height: u32, pixels: &[u32]) -> bool {
    if width as u64 * height as u64 != pixels.len() as u64 {
        return false;
    }
    let Some(image) = Image::new(width as i32, height as i32) else {
        return false;
    };
    unsafe {
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), image.pixels, pixels.len());
    }
    image.display(window, None)
}

fn print(window: HWND, dc: HDC, dpi: u32, opaque: bool) {
    unsafe {
        let mut client = RECT::default();
        if GetClientRect(window, &mut client) == 0 {
            return;
        }
        let saved = SaveDC(dc);
        if saved == 0 {
            return;
        }
        let paint = || {
            IntersectClipRect(dc, 0, 0, client.right, client.bottom);
            SendMessageW(
                window,
                WM_PRINTCLIENT,
                dc as usize,
                (PRF_CLIENT | PRF_ERASEBKGND) as isize,
            );
        };
        if !opaque && controls::is_edit(window) {
            let mut outer = RECT::default();
            GetWindowRect(window, &mut outer);
            let mut origin = POINT::default();
            ClientToScreen(window, &mut origin);
            let frame = RECT {
                left: 0,
                top: 0,
                right: outer.right - outer.left,
                bottom: outer.bottom - outer.top,
            };
            let style = forms::input(window);
            let diameter = style.radius * 2. * dpi as f32 / 96.;
            IntersectClipRect(dc, 0, 0, frame.right, frame.bottom);
            forms::lens_todo_rounded(
                dc,
                frame,
                diameter.max(1.),
                style.fill,
                CLR_INVALID,
                style.opacity,
                255,
            );
            let edit = SaveDC(dc);
            if edit != 0 {
                OffsetViewportOrgEx(dc, origin.x - outer.left, origin.y - outer.top, null_mut());
                paint();
                RestoreDC(dc, edit);
            }
            // Title/notes frames belong to the form. Pickers replace the
            // native opaque non-client border with this translucent stroke.
            if style.border != 0 && GetDlgCtrlID(window) >= 200 {
                forms::lens_todo_rounded(
                    dc,
                    frame,
                    diameter,
                    CLR_INVALID,
                    0xffffff,
                    255,
                    style.border,
                );
            }
        } else {
            paint()
        }
        let mut child = GetWindow(window, GW_CHILD);
        while !child.is_null() {
            if GetWindowLongPtrW(child, GWL_STYLE) & WS_VISIBLE as isize != 0 {
                let mut rect = RECT::default();
                GetWindowRect(child, &mut rect);
                let mut point = POINT {
                    x: rect.left,
                    y: rect.top,
                };
                ScreenToClient(window, &mut point);
                let previous = SaveDC(dc);
                if previous != 0 {
                    OffsetViewportOrgEx(dc, point.x, point.y, null_mut());
                    print(child, dc, dpi, opaque);
                    RestoreDC(dc, previous);
                }
            }
            child = GetWindow(child, GW_HWNDNEXT);
        }
        RestoreDC(dc, saved);
    }
}

fn caret(window: HWND, dc: HDC, foreground: u32) {
    unsafe {
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        if GetGUIThreadInfo(GetCurrentThreadId(), &mut info) == 0
            || IsChild(window, info.hwndCaret) == 0
            || info.hwndCaret != GetFocus()
            || controls::lens_todo_composing(info.hwndCaret)
        {
            return;
        }
        let mut rect = info.rcCaret;
        MapWindowPoints(info.hwndCaret, window, (&raw mut rect).cast(), 2);
        // Clip against each nested viewport while the form is scrolling.
        let mut parent = info.hwndCaret;
        while !parent.is_null() && parent != window {
            let mut clip = RECT::default();
            GetClientRect(parent, &mut clip);
            MapWindowPoints(parent, window, (&raw mut clip).cast(), 2);
            let before = rect;
            if IntersectRect(&mut rect, &before, &clip) == 0 {
                return;
            }
            parent = GetParent(parent);
        }
        let brush = CreateSolidBrush(foreground);
        FillRect(dc, &rect, brush);
        DeleteObject(brush);
    }
}

impl Layer {
    pub(super) fn present(&self) -> bool {
        let window = self.window;
        let mut rect = RECT::default();
        unsafe {
            GetClientRect(window, &mut rect);
        }
        let (width, height) = (rect.right, rect.bottom);
        let Some(black) = Image::new(width, height) else {
            return false;
        };
        let white = if self.config.opaque {
            None
        } else {
            let Some(image) = Image::new(width, height) else {
                return false;
            };
            Some(image)
        };
        let pass = |image: &Image, matte: u32| {
            self.matte.set(Some(matte));
            if !self.config.opaque {
                unsafe {
                    PatBlt(
                        image.dc,
                        0,
                        0,
                        width,
                        height,
                        if matte == 0 { BLACKNESS } else { WHITENESS },
                    );
                }
            }
            print(window, image.dc, self.dpi.get(), self.config.opaque);
            if self.active.get() && self.caret_visible.get() {
                caret(window, image.dc, self.foreground.get());
            }
            self.matte.set(None);
        };
        pass(&black, 0);
        if let Some(ref white) = white {
            if !self.active.get() {
                return false;
            }
            pass(white, 0xffffff);
        }
        if !self.active.get() {
            return false;
        }
        unsafe {
            GdiFlush();
        }
        let cfg = &self.config;
        let radius = if cfg.opaque { cfg.radius } else { 8. };
        (cfg.composite)(
            black.pixels,
            white.as_ref().map_or(null(), |i| i.pixels),
            width as u32,
            height as u32,
            self.dpi.get() as f32 / 96.,
            radius * self.dpi.get() as f32 / 96.,
            cfg.shadow && !cfg.opaque,
        );
        unsafe {
            let style = GetWindowLongPtrW(window, GWL_EXSTYLE);
            if style & WS_EX_LAYERED as isize == 0 {
                SetWindowLongPtrW(window, GWL_EXSTYLE, style | WS_EX_LAYERED as isize);
            }
        }
        self.active.get() && black.display(window, None)
    }

    pub(super) fn paint_shadow(
        &self,
        window: HWND,
        destination: POINT,
        width: i32,
        height: i32,
        padding: i32,
    ) -> bool {
        let Some(image) = Image::new(width + 2 * padding, height + 2 * padding) else {
            return false;
        };
        (self.config.paint_shadow)(
            image.pixels,
            image.size.cx,
            image.size.cy,
            padding,
            self.dpi.get() as f32 / 96.,
        );
        image.display(window, Some(&destination))
    }
}

//! Native modal controls for widget settings. The application owns the
//! referenced values; write them only after the dialog completes successfully.
use super::{
    rounded,
    window::{self, Form},
    *,
};
use lens_core::widgets::picker::*;
use windows_sys::Win32::{
    Graphics::Dwm::DWMWCP_ROUND,
    System::{Diagnostics::Debug::MessageBeep, LibraryLoader::GetModuleHandleW},
    UI::HiDpi::GetDpiForWindow,
};
mod palette;
mod position;
mod wheel;

type Register = extern "C" fn(HWND, HWND);
type Attach = extern "C" fn(HWND) -> bool;
struct Font(HFONT);
impl Font {
    fn new(size: f64, chinese: bool) -> Self {
        let sample: &[u16] = if chinese { &[0x4f4d, 0x7f6e] } else { &[] };
        Self(unsafe {
            CreateFontW(
                -(size.round() as i32),
                0,
                0,
                0,
                FW_NORMAL as _,
                0,
                0,
                0,
                DEFAULT_CHARSET as _,
                OUT_DEFAULT_PRECIS as _,
                CLIP_DEFAULT_PRECIS as _,
                ANTIALIASED_QUALITY as _,
                DEFAULT_PITCH as _,
                text::family(sample).0,
            )
        })
    }
}
impl Drop for Font {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                DeleteObject(self.0);
            }
        }
    }
}

fn bounds(r: RECT) -> Bounds {
    Bounds {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}
fn monitor(h: HMONITOR) -> Option<Bounds> {
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as _,
        ..Default::default()
    };
    (unsafe { GetMonitorInfoW(h, &mut mi) } != 0).then(|| bounds(mi.rcWork))
}
fn read<const N: usize, const M: usize>(
    w: HWND,
    first: i32,
    load: bool,
    buffers: &mut [[u16; M]; N],
) -> [&[u16]; N] {
    if load {
        for (i, buf) in buffers.iter_mut().enumerate() {
            unsafe {
                GetWindowTextW(GetDlgItem(w, first + i as i32), buf.as_mut_ptr(), M as _);
            }
        }
    }
    buffers
        .each_ref()
        .map(|b| &b[..b.iter().position(|c| *c == 0).unwrap_or(M)])
}
fn write(w: HWND, first: i32, fields: &[[u16; 16]]) {
    for (i, buf) in fields.iter().enumerate() {
        unsafe {
            SetDlgItemTextW(w, first + i as i32, buf.as_ptr());
        }
    }
}

struct Control {
    class: PCWSTR,
    label: PCWSTR,
    id: i32,
    style: u32,
    ex: u32,
}
impl Control {
    fn create(
        &self,
        parent: HWND,
        b: SizeBox,
        font: &Font,
        theme: bool,
        attach: Attach,
    ) -> Option<HWND> {
        unsafe {
            let child = CreateWindowExW(
                self.ex,
                self.class.0,
                self.label.0,
                WS_CHILD | WS_VISIBLE | self.style,
                b.x,
                b.y,
                b.w,
                b.h,
                parent,
                self.id as usize as _,
                GetModuleHandleW(null()),
                null(),
            );
            if child.is_null() {
                return None;
            }
            SendMessageW(child, WM_SETFONT, font.0 as usize, 1);
            if theme {
                SetWindowTheme(child, w!("Explorer").0, null());
            }
            attach(child).then_some(child)
        }
    }
}

trait Dialog: Form {
    const CLASS: PCWSTR;
    const TITLE: PCWSTR;
    const DIALOG_KEYS: bool;
    fn configure(&self, w: HWND);
    fn done(&self) -> bool;
}

fn show<T: Dialog>(dialog: &Rc<T>, owner: HWND, b: SizeBox, register: Register) -> bool {
    let r = RECT {
        left: b.x,
        top: b.y,
        right: b.x + b.w,
        bottom: b.y + b.h,
    };
    let style = WS_POPUP
        | if T::DIALOG_KEYS {
            WS_CAPTION | WS_SYSMENU
        } else {
            0
        };
    unsafe {
        let w = window::create::<T, false>(
            dialog,
            GetModuleHandleW(null()),
            T::CLASS,
            T::TITLE,
            owner,
            r,
            style,
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
        );
        if w.is_null() {
            return false;
        }
        register(w, owner);
        let restore = !owner.is_null() && IsWindow(owner) != 0 && IsWindowEnabled(owner) != 0;
        if restore {
            EnableWindow(owner, 0);
        }
        if dialog.window().get() == w {
            dialog.configure(w);
            ShowWindow(w, SW_SHOWNORMAL);
            if dialog.window().get() == w {
                SetForegroundWindow(w);
            }
        }
        let mut msg = MSG::default();
        while dialog.window().get() == w && !dialog.done() {
            let result = GetMessageW(&mut msg, null_mut(), 0, 0);
            if result <= 0 {
                if result == 0 {
                    PostQuitMessage(msg.wParam as i32);
                }
                break;
            }
            if !T::DIALOG_KEYS || dialog.window().get() != w || IsDialogMessageW(w, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        if dialog.window().get() == w {
            DestroyWindow(w);
        }
        if restore && IsWindow(owner) != 0 {
            EnableWindow(owner, 1);
        }
        true
    }
}

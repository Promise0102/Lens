//! Shared task forms. The owner holds one Rc until its native adapter closes
//! the form. Win32 reentry borrows another while handling each message.
use super::*;
use lens_core::productivity::desktop_calendar::{Command as Draw, Rect as BoxDip};

pub(super) const ACTION: u32 = WM_APP + 539;
pub(super) fn px(n: f32, dpi: u32) -> i32 {
    (n * dpi as f32 / 96.).round() as i32
}
pub(super) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
pub(super) fn set_text(hwnd: HWND, s: &str) {
    unsafe {
        SetWindowTextW(hwnd, wide(s).as_ptr());
    }
}
pub(super) fn move_to(hwnd: HWND, r: BoxDip, dpi: u32) {
    unsafe {
        MoveWindow(
            hwnd,
            px(r.x, dpi),
            px(r.y, dpi),
            px(r.w, dpi),
            px(r.h, dpi),
            1,
        );
    }
}
pub(super) fn number(hwnd: HWND, min: i32, max: i32) -> Option<i32> {
    let mut n = 0;
    controls::lens_todo_number(hwnd, min, max, &mut n).then_some(n)
}
pub(super) fn restore(hwnd: HWND) {
    unsafe {
        if IsWindow(hwnd) != 0 && IsWindowEnabled(hwnd) != 0 {
            SetFocus(hwnd);
        }
    }
}
pub(super) fn focus(tabs: &RefCell<Vec<HWND>>, source: HWND) {
    let items = tabs.borrow().clone();
    unsafe {
        controls::lens_todo_focus(
            items.as_ptr(),
            items.len(),
            source,
            GetKeyState(VK_SHIFT as i32) < 0,
        );
    }
}
pub(super) fn command(op: &Draw, send: impl FnOnce(&Command) -> f32) -> f32 {
    let label = op.label();
    let cmd = Command {
        kind: op.kind,
        bounds: Rect {
            x: op.bounds.x,
            y: op.bounds.y,
            width: op.bounds.w,
            height: op.bounds.h,
        },
        ink: Ink {
            rgb: op.ink.rgb,
            opacity: op.ink.opacity,
        },
        size: op.size,
        stroke: op.stroke,
        weight: op.weight,
        flags: op.flags,
        text: label.as_ptr(),
        len: label.len(),
    };
    send(&cmd)
}
pub(super) fn draw(dc: HDC, dpi: u32, op: &Draw) -> f32 {
    command(op, |cmd| unsafe {
        forms::lens_todo_paint(&forms::Painter { dc, dpi }, cmd)
    })
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Surface {
    pub context: *mut c_void,
    font: HFONT,
    attach_edit: extern "C" fn(HWND) -> bool,
    attach: extern "C" fn(*mut c_void, HWND, bool, f32, bool),
    show: extern "C" fn(*mut c_void, HWND),
    refresh: extern "C" fn(*mut c_void),
    background: extern "C" fn(*mut c_void, HDC, RECT),
    color: extern "C" fn(*mut c_void, HDC, HWND) -> isize,
    pub button: extern "C" fn(*mut c_void, *const DRAWITEMSTRUCT, bool, u32, i32, bool, bool, i32),
    pub register: extern "C" fn(HWND, HWND),
    pub round: extern "C" fn(HWND, f32),
    pub foreground: u32,
}
impl Surface {
    pub fn add(
        &self,
        parent: HWND,
        target: HWND,
        kind: PCWSTR,
        label: &str,
        id: i32,
        style: u32,
    ) -> HWND {
        unsafe {
            controls::lens_todo_add(
                parent,
                target,
                self.font,
                kind.0,
                wide(label).as_ptr(),
                id,
                style,
                self.attach_edit,
            )
        }
    }
    pub fn attach(&self, w: HWND, opaque: bool, radius: f32, popover: bool) {
        (self.attach)(self.context, w, opaque, radius, popover)
    }
    pub fn show(&self, focus: HWND) {
        (self.show)(self.context, focus)
    }
    pub fn refresh(&self) {
        (self.refresh)(self.context)
    }
    pub fn background(&self, hwnd: HWND, dc: HDC) {
        let mut client = RECT::default();
        unsafe {
            GetClientRect(hwnd, &mut client);
        }
        (self.background)(self.context, dc, client)
    }
    pub fn color(&self, dc: HDC, ctrl: HWND) -> isize {
        (self.color)(self.context, dc, ctrl)
    }
    pub fn button(&self, item: &DRAWITEMSTRUCT, selected: bool, today: bool, muted: bool) {
        (self.button)(
            self.context,
            item,
            selected,
            CLR_INVALID,
            0,
            today,
            muted,
            13,
        );
    }
}

pub(super) use crate::canvas::window::{Form, create, keep};

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Panel {
    pub surface: Surface,
    pub make: extern "C" fn(*mut c_void, u32) -> Surface,
    pub dispose: extern "C" fn(*mut c_void),
    pub register: extern "C" fn(HWND, HWND),
    clear: extern "C" fn(*mut c_void, HDC, RECT),
    capturing: extern "C" fn(*mut c_void) -> bool,
}
impl Panel {
    pub fn clear(&self, hwnd: HWND, dc: HDC) {
        let mut client = RECT::default();
        unsafe {
            GetClientRect(hwnd, &mut client);
        }
        (self.clear)(self.surface.context, dc, client)
    }
    pub fn capturing(&self) -> bool {
        (self.capturing)(self.surface.context)
    }
}
pub(super) fn control_text(w: HWND) -> String {
    unsafe {
        let n = GetWindowTextLengthW(w).max(0);
        let mut buf = vec![0u16; n as usize + 1];
        let count = GetWindowTextW(w, buf.as_mut_ptr(), n + 1);
        String::from_utf16_lossy(&buf[..count.max(0) as usize])
    }
}
pub(super) fn clear_child(w: HWND) {
    if !w.is_null() {
        unsafe {
            SetWindowLongPtrW(w, GWLP_USERDATA, 0);
        }
    }
}
pub(super) fn wheel(wp: usize) -> f32 {
    -((wp >> 16) as i16 as f32) / 120. * 48.
}

//! Shared Win32 monitor and peer queries. EnumWindows never inspects
//! windows in another process beyond checking the process id.
use super::*;
use lens_core::{
    geometry::{self, Rect as Area},
    widgets::snap,
};
pub(crate) const WIDGET: PCWSTR = w!("LumeDesktopWidget");
pub(crate) const CAPABILITY: PCWSTR = w!("LumeWidgetSnapProtocol");
pub(crate) const EDGES: PCWSTR = w!("LumeWidgetSnapEdges");
use windows_sys::Win32::{
    System::Threading::{GetCurrentProcessId, GetCurrentThreadId},
    UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
};
pub(crate) const SNAP: u32 = crate::messages::SNAP;
pub(crate) const CANCEL: u32 = SNAP + 1;
pub(crate) const LEFT: u32 = 1;
pub(crate) const RIGHT: u32 = 2;
pub(crate) const TOP: u32 = 4;
pub(crate) const BOTTOM: u32 = 8;
pub(crate) const LINGER: usize = 16;
pub(crate) fn monitor_info(m: HMONITOR) -> Option<MONITORINFO> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as _,
        ..Default::default()
    };
    (unsafe { GetMonitorInfoW(m, &mut info) } != 0).then_some(info)
}
pub(crate) fn scale(m: HMONITOR, r: RECT) -> f64 {
    let (mut x, mut y) = (96, 96);
    if unsafe { GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y) } < 0 || x == 0 || y == 0 {
        x = 96;
        y = 96;
    }
    geometry::lens_fit_scale(
        (r.right - r.left) as f64 * 96. / x as f64,
        (r.bottom - r.top) as f64 * 96. / y as f64,
    )
}
pub(crate) fn to_area(r: RECT) -> Area {
    Area {
        x: r.left,
        y: r.top,
        width: r.right - r.left,
        height: r.bottom - r.top,
    }
}
pub(crate) fn to_snap(r: RECT) -> snap::Rect {
    snap::Rect {
        x: r.left as _,
        y: r.top as _,
        w: (r.right - r.left) as _,
        h: (r.bottom - r.top) as _,
    }
}
pub(crate) fn bounds(w: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    (unsafe { GetWindowRect(w, &mut r) } != 0).then_some(r)
}
pub(crate) fn neighbors() -> Vec<HWND> {
    unsafe extern "system" fn append(w: HWND, lp: isize) -> i32 {
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(w, &mut pid);
            if pid == GetCurrentProcessId() {
                (&mut *(lp as *mut Vec<HWND>)).push(w);
            }
        }
        1
    }
    let mut items = Vec::<HWND>::new();
    unsafe {
        EnumWindows(Some(append), (&raw mut items) as isize);
    }
    items
}
pub(crate) fn compatible(w: HWND) -> bool {
    unsafe { !GetPropW(w, CAPABILITY.0).is_null() }
}
pub(crate) fn widget(w: HWND) -> bool {
    unsafe {
        if !GetPropW(w, WIDGET.0).is_null() {
            return true;
        }
        let mut name = [0u16; 96];
        let n = GetClassNameW(w, name.as_mut_ptr(), 96);
        String::from_utf16_lossy(&name[..n.max(0) as usize]).starts_with("LumeNativeDesktop")
    }
}
pub(crate) fn occupied(owner: HWND, m: HMONITOR) -> Vec<Area> {
    neighbors()
        .into_iter()
        .filter_map(|w| unsafe {
            if w == owner || IsWindowVisible(w) == 0 || !widget(w) {
                return None;
            }
            let r = bounds(w)?;
            (r.right > r.left
                && r.bottom > r.top
                && MonitorFromRect(&r, MONITOR_DEFAULTTONULL) == m)
                .then_some(to_area(r))
        })
        .collect()
}
pub(crate) fn begin(owner: HWND) {
    for w in neighbors().into_iter().filter(|&w| compatible(w)) {
        unsafe {
            if GetWindowThreadProcessId(w, null_mut()) == GetCurrentThreadId() {
                drain(w, SNAP);
                SendMessageW(w, CANCEL, 0, owner as _);
            } else {
                PostMessageW(w, CANCEL, 0, owner as _);
            }
        }
    }
}
pub(crate) fn drain(w: HWND, msg: u32) {
    let mut pending = MSG::default();
    unsafe { while PeekMessageW(&mut pending, w, msg, msg, PM_REMOVE) != 0 {} }
}
pub(crate) fn notify(target: HWND, source: HWND, edges: u32, linger: bool) {
    if compatible(target) {
        unsafe {
            PostMessageW(
                target,
                SNAP,
                edges as usize | if linger { LINGER } else { 0 },
                source as _,
            );
        }
    }
}
pub(crate) fn same(a: RECT, b: RECT) -> bool {
    unsafe { EqualRect(&a, &b) != 0 }
}
pub(crate) fn from_edge(edge: u32) -> u32 {
    match edge {
        WMSZ_LEFT => LEFT,
        WMSZ_RIGHT => RIGHT,
        WMSZ_TOP => TOP,
        WMSZ_BOTTOM => BOTTOM,
        WMSZ_TOPLEFT => TOP | LEFT,
        WMSZ_TOPRIGHT => TOP | RIGHT,
        WMSZ_BOTTOMLEFT => BOTTOM | LEFT,
        WMSZ_BOTTOMRIGHT => BOTTOM | RIGHT,
        _ => 0,
    }
}

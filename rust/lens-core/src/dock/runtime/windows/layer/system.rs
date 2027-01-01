//! Raw Win32 calls used by the Dock-only desktop policy. Hooks are out of
//! context: Windows delivers them on the thread that installed them.
use super::super::{
    DwmGetWindowAttribute, GetAncestor, GetClassNameW, GetCurrentProcessId, GetCurrentThreadId,
    GetWindow, GetWindowLongPtrW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    PostMessageW, ShowWindow,
};
use super::{Hwnd, event};

type Event = extern "system" fn(usize, u32, Hwnd, i32, i32, u32, u32);
#[link(name = "user32")]
unsafe extern "system" {
    fn GetShellWindow() -> Hwnd;
    fn GetDesktopWindow() -> Hwnd;
    fn IsWindow(hwnd: Hwnd) -> i32;
    fn GetWindowRect(hwnd: Hwnd, rect: *mut i32) -> i32;
    fn EnumWindows(callback: extern "system" fn(Hwnd, isize) -> i32, data: isize) -> i32;
    fn SetWinEventHook(
        first: u32,
        last: u32,
        module: usize,
        callback: Event,
        pid: u32,
        tid: u32,
        flags: u32,
    ) -> usize;
    fn UnhookWinEvent(hook: usize) -> i32;
    fn SetTimer(hwnd: Hwnd, id: usize, delay: u32, callback: usize) -> usize;
    fn KillTimer(hwnd: Hwnd, id: usize) -> i32;
}
pub(super) fn desktop() -> Hwnd {
    unsafe { GetDesktopWindow() }
}
pub(super) fn valid(hwnd: Hwnd) -> bool {
    unsafe { IsWindow(hwnd) != 0 }
}
pub(super) fn local(hwnd: Hwnd) -> bool {
    unsafe { GetWindowThreadProcessId(hwnd, std::ptr::null_mut()) == GetCurrentThreadId() }
}
pub(super) fn visible(hwnd: Hwnd) -> bool {
    unsafe { IsWindowVisible(hwnd) != 0 }
}
pub(super) fn minimized(hwnd: Hwnd) -> bool {
    unsafe { IsIconic(hwnd) != 0 }
}
pub(super) fn restore_bar(hwnd: Hwnd) {
    unsafe {
        ShowWindow(hwnd, 4);
    }
}
pub(super) fn topmost(hwnd: Hwnd) -> bool {
    unsafe { GetWindowLongPtrW(hwnd, -20) & 8 != 0 }
}
pub(super) fn root(hwnd: Hwnd) -> Hwnd {
    unsafe { GetAncestor(hwnd, 2) }
}
pub(super) fn owner(hwnd: Hwnd) -> Hwnd {
    unsafe { GetWindow(hwnd, 4) }
}
pub(super) fn previous(hwnd: Hwnd) -> Hwnd {
    unsafe { GetWindow(hwnd, 3) }
}
pub(super) fn next(hwnd: Hwnd) -> Hwnd {
    unsafe { GetWindow(hwnd, 2) }
}
fn pid(hwnd: Hwnd) -> u32 {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut pid);
    }
    pid
}
pub(super) fn same_process(hwnd: Hwnd) -> bool {
    pid(hwnd) == unsafe { GetCurrentProcessId() }
}
pub(super) fn shell_pid() -> u32 {
    pid(unsafe { GetShellWindow() })
}
pub(super) fn shell_desktop(hwnd: Hwnd, shell: u32) -> bool {
    if shell == 0 || pid(hwnd) != shell {
        return false;
    }
    let mut name = [0u16; 32];
    let count =
        unsafe { GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as i32) }.max(0) as usize;
    let class = &name[..count];
    class.iter().copied().eq("WorkerW".encode_utf16())
        || class.iter().copied().eq("Progman".encode_utf16())
}
pub(super) fn drawn(hwnd: Hwnd) -> bool {
    let mut r = [0; 4];
    let mut cloaked = 0;
    // SAFETY: RECT is four consecutive LONGs, DWMWA_CLOAKED returns a DWORD.
    unsafe {
        GetWindowRect(hwnd, r.as_mut_ptr()) != 0
            && r[0] < r[2]
            && r[1] < r[3]
            && (DwmGetWindowAttribute(hwnd, 14, &mut cloaked, 4) < 0 || cloaked == 0)
    }
}
pub(super) fn enumerate<F: FnMut(Hwnd) -> bool>(mut scan: F) {
    extern "system" fn visit<F: FnMut(Hwnd) -> bool>(hwnd: Hwnd, data: isize) -> i32 {
        // SAFETY: EnumWindows visits sequentially and does not retain the closure.
        unsafe { (&mut *(data as *mut F))(hwnd) as i32 }
    }
    unsafe {
        EnumWindows(visit::<F>, (&mut scan as *mut F) as isize);
    }
}
pub(super) fn install(first: u32, last: u32) -> usize {
    unsafe { SetWinEventHook(first, last, 0, event, 0, 0, 0) }
}
pub(super) fn remove(hook: usize) {
    unsafe {
        UnhookWinEvent(hook);
    }
}
pub(super) fn timer(hwnd: Hwnd, id: usize, ms: u32) -> bool {
    if ms == 0 {
        unsafe {
            KillTimer(hwnd, id);
        }
        true
    } else {
        unsafe { SetTimer(hwnd, id, ms, 0) != 0 }
    }
}
pub(super) fn post(hwnd: Hwnd, message: u32, token: usize) -> bool {
    unsafe { PostMessageW(hwnd, message, token, 0) != 0 }
}

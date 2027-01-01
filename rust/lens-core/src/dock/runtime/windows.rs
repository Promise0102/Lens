//! Dock window selection and dispatch. Capture the producing PID and GUI thread
//! before COM resolves shell locations. Recheck after nested restore requests.
//! Closing a preview means one WM_CLOSE, never terminating the process or
//! substituting another window if the user closed the selected thumbnail.
mod layer;
use super::{Text, View, cycle};

type Hwnd = usize;
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Window {
    handle: u64,
    pid: u32,
    thread: u32,
}
#[repr(C)]
struct Row {
    key: Text,
    window: Window,
}
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq)]
enum Command {
    Focus,
    Toggle,
    Cycle,
    CloseOne,
    CloseAll,
}
const _: () = assert!(
    Command::Focus as u32 == 0
        && Command::Toggle as u32 == 1
        && Command::Cycle as u32 == 2
        && Command::CloseOne as u32 == 3
        && Command::CloseAll as u32 == 4
);

trait Ui {
    fn window(&self, h: u64) -> Option<Window>;
    fn foreground(&self) -> u64;
    fn iconic(&self, w: Window) -> bool;
    fn popup(&self, w: Window) -> Option<Window>;
    fn enabled(&self, w: Window) -> bool;
    fn minimize(&self, w: Window, animate: bool);
    fn prepare(&self, w: Window, message: u32);
    fn restore(&self, w: Window, animate: bool);
    fn activate(&self, w: Window, target: Window) -> bool;
    fn close(&self, w: Window) -> bool;
    fn live(&self, w: Window) -> bool {
        self.window(w.handle) == Some(w)
    }
}

fn dispatch(ui: &impl Ui, command: Command, id: u64, windows: &[Window], message: u32) -> bool {
    use Command::*;
    let animate = message != 0;
    let w = match command {
        CloseAll => {
            let mut posted = false;
            for &w in windows {
                if ui.window(w.handle) == Some(w) {
                    posted |= ui.close(w);
                }
            }
            return posted;
        }
        CloseOne => {
            let Some(&w) = windows.iter().find(|w| id == 0 || w.handle == id) else {
                return false;
            };
            return ui.enabled(w) && ui.window(w.handle) == Some(w) && ui.close(w);
        }
        Cycle => {
            let foreground = ui.foreground();
            let handles: Vec<_> = windows.iter().map(|w| w.handle).collect();
            let next = cycle(&handles, foreground);
            let Some(&w) = windows.iter().find(|w| w.handle == next) else {
                return false;
            };
            if ui.window(w.handle) != Some(w) {
                return false;
            }
            if w.handle == foreground {
                ui.minimize(w, animate);
                return true;
            }
            w
        }
        Focus | Toggle => {
            let Some(w) = ui.window(id) else {
                return false;
            };
            if command == Toggle && !ui.iconic(w) && ui.foreground() == w.handle {
                ui.minimize(w, animate);
                return true;
            }
            w
        }
    };
    let target = ui.popup(w).unwrap_or(w);
    if animate && (ui.iconic(w) || ui.iconic(target) || ui.foreground() != target.handle) {
        ui.prepare(w, message);
        if !ui.live(w) {
            return false;
        }
    }
    if ui.iconic(w) {
        ui.restore(w, animate);
    }
    if !ui.live(w) || !ui.live(target) {
        return false;
    }
    if target != w && ui.iconic(target) {
        ui.restore(target, animate);
    }
    ui.live(w) && ui.live(target) && ui.activate(w, target)
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcessId() -> u32;
    fn GetCurrentThreadId() -> u32;
    fn ProcessIdToSessionId(process: u32, session: *mut u32) -> i32;
}
#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmGetWindowAttribute(hwnd: Hwnd, attribute: u32, value: *mut u32, size: u32) -> i32;
}
#[link(name = "user32")]
unsafe extern "system" {
    fn GetWindowThreadProcessId(hwnd: Hwnd, pid: *mut u32) -> u32;
    fn GetWindowLongPtrW(hwnd: Hwnd, index: i32) -> isize;
    fn GetWindow(hwnd: Hwnd, command: u32) -> Hwnd;
    fn GetPropW(hwnd: Hwnd, name: *const u16) -> Hwnd;
    fn GetWindowTextLengthW(hwnd: Hwnd) -> i32;
    fn GetClassNameW(hwnd: Hwnd, name: *mut u16, size: i32) -> i32;
    fn IsWindowEnabled(hwnd: Hwnd) -> i32;
    fn IsWindowVisible(hwnd: Hwnd) -> i32;
    fn IsIconic(hwnd: Hwnd) -> i32;
    fn GetForegroundWindow() -> Hwnd;
    fn GetLastActivePopup(hwnd: Hwnd) -> Hwnd;
    fn SetForegroundWindow(hwnd: Hwnd) -> i32;
    fn ShowWindow(hwnd: Hwnd, cmd: i32) -> i32;
    fn PostMessageW(hwnd: Hwnd, msg: u32, w: usize, l: isize) -> i32;
    fn SendMessageTimeoutW(
        hwnd: Hwnd,
        msg: u32,
        w: usize,
        l: isize,
        flags: u32,
        timeout: u32,
        result: *mut usize,
    ) -> isize;
    fn AttachThreadInput(from: u32, to: u32, attach: i32) -> i32;
    fn BringWindowToTop(hwnd: Hwnd) -> i32;
    fn GetAncestor(hwnd: Hwnd, flags: u32) -> Hwnd;
}
fn candidate(handle: u64, pid: u32, thread: u32, current: u32) -> Option<Window> {
    (handle != 0 && thread != 0 && pid != 0 && pid != current).then_some(Window {
        handle,
        pid,
        thread,
    })
}
fn identity(handle: u64) -> Option<Window> {
    if handle == 0 {
        return None;
    }
    let mut pid = 0;
    let thread = unsafe { GetWindowThreadProcessId(handle as Hwnd, &mut pid) };
    candidate(handle, pid, thread, unsafe { GetCurrentProcessId() })
}
fn eligible(ex: isize, owned: bool) -> bool {
    const APP: isize = 0x40000;
    const TOOL: isize = 0x80;
    const NO_ACTIVATE: isize = 0x08000000;
    ex & APP != 0 || (!owned && ex & (TOOL | NO_ACTIVATE) == 0)
}
fn shell(name: &[u16]) -> bool {
    [
        "Progman",
        "WorkerW",
        "Shell_TrayWnd",
        "Shell_SecondaryTrayWnd",
    ]
    .iter()
    .any(|s| name.iter().copied().eq(s.encode_utf16()))
}
fn hidden(cloak: u32, animated: bool) -> bool {
    // DWM_CLOAKED_APP is allowed only for our own animation. A shell cloak
    // (such as an app on another desktop) always wins.
    cloak != 0 && (cloak != 1 || !animated)
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_dock_task_window(handle: u64, animation_owner: *const u16) -> Window {
    let h = handle as Hwnd;
    let none = Window::default();
    let Some(w) = identity(handle) else {
        return none;
    };
    // The host lends the NUL-terminated property name. Windows owns h.
    unsafe {
        if IsWindowVisible(h) == 0 || !eligible(GetWindowLongPtrW(h, -20), GetWindow(h, 4) != 0) {
            return none;
        }
        let mut cloak = 0;
        if DwmGetWindowAttribute(h, 14, &mut cloak, 4) >= 0
            && hidden(cloak, cloak == 1 && GetPropW(h, animation_owner) != 0)
        {
            return none;
        }
        if GetWindowTextLengthW(h) == 0 {
            return none;
        }
        let mut name = [0u16; 64];
        let n = GetClassNameW(h, name.as_mut_ptr(), 64).max(0) as usize;
        if shell(&name[..n]) {
            return none;
        }
    }
    w
}
const WM_SYSCOMMAND: u32 = 0x112;
const SMTO_ABORTIFHUNG: u32 = 2;
struct Desktop;
impl Ui for Desktop {
    fn window(&self, h: u64) -> Option<Window> {
        let w = identity(h)?;
        let (mut current, mut target) = (0, 0);
        unsafe {
            if ProcessIdToSessionId(GetCurrentProcessId(), &mut current) == 0
                || ProcessIdToSessionId(w.pid, &mut target) == 0
                || current != target
            {
                return None;
            }
        }
        Some(w)
    }
    // Session membership is checked at selection time. Revalidate the
    // handle and producing thread after each potentially reentrant call.
    fn live(&self, w: Window) -> bool {
        identity(w.handle) == Some(w)
    }
    fn foreground(&self) -> u64 {
        unsafe { GetForegroundWindow() as u64 }
    }
    fn iconic(&self, w: Window) -> bool {
        unsafe { IsIconic(w.handle as Hwnd) != 0 }
    }
    fn enabled(&self, w: Window) -> bool {
        unsafe { IsWindowEnabled(w.handle as Hwnd) != 0 }
    }
    fn popup(&self, w: Window) -> Option<Window> {
        let h = unsafe { GetLastActivePopup(w.handle as Hwnd) };
        if h == 0
            || h == w.handle as Hwnd
            || unsafe { IsWindowVisible(h) == 0 || IsWindowEnabled(h) == 0 }
        {
            None
        } else {
            self.window(h as u64)
        }
    }
    fn close(&self, w: Window) -> bool {
        unsafe { PostMessageW(w.handle as Hwnd, 0x10, 0, 0) != 0 }
    }
    fn minimize(&self, w: Window, animate: bool) {
        let h = w.handle as Hwnd;
        unsafe {
            if !animate || PostMessageW(h, WM_SYSCOMMAND, 0xf020, 0) == 0 {
                ShowWindow(h, 6);
            }
        }
    }
    fn prepare(&self, w: Window, message: u32) {
        unsafe {
            SendMessageTimeoutW(
                w.handle as Hwnd,
                message,
                0,
                0,
                SMTO_ABORTIFHUNG,
                200,
                std::ptr::null_mut(),
            );
        }
    }
    fn restore(&self, w: Window, animate: bool) {
        let h = w.handle as Hwnd;
        unsafe {
            if animate {
                SendMessageTimeoutW(
                    h,
                    WM_SYSCOMMAND,
                    0xf120,
                    0,
                    SMTO_ABORTIFHUNG,
                    250,
                    std::ptr::null_mut(),
                );
                if !self.live(w) || !self.iconic(w) {
                    return;
                }
            }
            ShowWindow(h, 9);
        }
    }
    fn activate(&self, w: Window, target: Window) -> bool {
        let h = target.handle as Hwnd;
        unsafe {
            if SetForegroundWindow(h) != 0 || GetForegroundWindow() == h {
                return true;
            }
            // Retry with the foreground input queue. Always detach, even
            // when the target went away during the first activation.
            let current = GetCurrentThreadId();
            let owner = GetWindowThreadProcessId(GetForegroundWindow(), std::ptr::null_mut());
            let joined =
                owner != 0 && owner != current && AttachThreadInput(current, owner, 1) != 0;
            if self.live(target) {
                BringWindowToTop(h);
                if self.live(target) {
                    SetForegroundWindow(h);
                }
            }
            if joined {
                AttachThreadInput(current, owner, 0);
            }
            if !self.live(w) || !self.live(target) {
                return false;
            }
            let foreground = GetForegroundWindow();
            foreground == h
                || GetAncestor(foreground, 3) == w.handle as Hwnd
                || (IsWindowVisible(h) != 0 && !self.iconic(target) && !self.iconic(w))
        }
    }
}

fn matching(rows: View<Row>, key: Text) -> Vec<Window> {
    rows.slice()
        .iter()
        .filter(|r| r.key.slice() == key.slice())
        .map(|r| r.window)
        .collect()
}
#[unsafe(no_mangle)]
extern "C" fn lens_dock_control(
    command: Command,
    id: u64,
    rows: View<Row>,
    key: Text,
    message: u32,
) -> bool {
    // COM and nested activation can change the host window list. Complete
    // all key comparisons first. Only numeric identities cross dispatch.
    if key.slice().is_empty() && !matches!(command, Command::Toggle | Command::Focus) {
        return false;
    }
    let targets = matching(rows, key);
    dispatch(&Desktop, command, id, &targets, message)
}
#[cfg(test)]
mod tests {
    use super::*;
    use Command::*;
    use std::cell::{Cell, RefCell};
    const W: Window = Window {
        handle: 7,
        pid: 17,
        thread: 27,
    };
    const OTHER: Window = Window {
        handle: 9,
        pid: 17,
        thread: 29,
    };
    const POPUP: Window = Window {
        handle: 8,
        pid: 17,
        thread: 28,
    };
    #[derive(Default)]
    struct Mock {
        foreground: u64,
        modal: bool,
        minimized: bool,
        different_session: bool,
        replace: bool,
        reused: Cell<bool>,
        log: RefCell<Vec<(&'static str, u64)>>,
    }
    impl Mock {
        fn record(&self, action: &'static str, w: Window) {
            self.log.borrow_mut().push((action, w.handle));
        }
        fn take(&self) -> Vec<(&'static str, u64)> {
            std::mem::take(&mut *self.log.borrow_mut())
        }
    }
    impl Ui for Mock {
        fn window(&self, h: u64) -> Option<Window> {
            if self.different_session {
                return None;
            }
            match h {
                7 if self.reused.get() => Some(Window { pid: 77, ..W }),
                7 => Some(W),
                8 => Some(POPUP),
                9 => Some(OTHER),
                _ => None,
            }
        }
        fn foreground(&self) -> u64 {
            self.foreground
        }
        fn iconic(&self, _: Window) -> bool {
            self.minimized
        }
        fn popup(&self, _: Window) -> Option<Window> {
            self.modal.then_some(POPUP)
        }
        fn enabled(&self, w: Window) -> bool {
            !self.modal || w != W
        }
        fn minimize(&self, w: Window, animate: bool) {
            self.record(
                if animate {
                    "animate-minimize"
                } else {
                    "minimize"
                },
                w,
            );
        }
        fn prepare(&self, w: Window, _: u32) {
            self.record("prepare", w);
            if self.replace {
                self.reused.set(true);
            }
        }
        fn restore(&self, w: Window, _: bool) {
            self.record("restore", w);
        }
        fn activate(&self, _: Window, target: Window) -> bool {
            self.record("focus", target);
            true
        }
        fn close(&self, w: Window) -> bool {
            self.record("WM_CLOSE", w);
            true
        }
    }
    #[test]
    fn close_only_current_matching_thumbnail_and_leave_prompts_to_owner() {
        let mut ui = Mock::default();
        let key = |s: &'static str| Text {
            data: s.as_ptr(),
            len: s.len(),
        };
        let rows = [
            Row {
                key: key("a"),
                window: W,
            },
            Row {
                key: key("b"),
                window: POPUP,
            },
            Row {
                key: key("a"),
                window: OTHER,
            },
        ];
        let targets = matching(
            View {
                data: rows.as_ptr(),
                len: rows.len(),
            },
            key("a"),
        );
        assert!(!dispatch(&ui, CloseOne, 8, &targets, 0));
        assert!(!dispatch(&ui, CloseOne, 11, &targets, 0));
        ui.modal = true;
        assert!(!dispatch(&ui, CloseOne, 7, &targets, 0));
        assert!(!dispatch(&ui, CloseOne, 0, &targets, 0));
        ui.modal = false;
        ui.reused.set(true);
        assert!(!dispatch(&ui, CloseOne, 7, &targets, 0));
        ui.reused.set(false);
        ui.different_session = true;
        assert!(!dispatch(&ui, CloseOne, 7, &targets, 0));
        ui.different_session = false;
        assert!(ui.take().is_empty());
        assert!(dispatch(&ui, CloseOne, 9, &targets, 0));
        assert_eq!(ui.take(), [("WM_CLOSE", 9)]);
        assert!(dispatch(&ui, CloseAll, 0, &targets, 0));
        assert_eq!(ui.take(), [("WM_CLOSE", 7), ("WM_CLOSE", 9)]);
    }
    #[test]
    fn foreground_toggle_is_not_a_preview_and_reentrant_restore_is_checked() {
        let mut ui = Mock {
            foreground: 7,
            ..Default::default()
        };
        assert!(dispatch(&ui, Toggle, 7, &[], 50));
        assert_eq!(ui.take(), [("animate-minimize", 7)]);
        assert!(dispatch(&ui, Focus, 7, &[], 0));
        assert_eq!(ui.take(), [("focus", 7)]);
        assert!(dispatch(&ui, Cycle, 0, &[W, OTHER], 0));
        assert_eq!(ui.take(), [("focus", 9)]);
        assert!(dispatch(&ui, Cycle, 0, &[W], 0));
        assert_eq!(ui.take(), [("minimize", 7)]);
        ui.modal = true;
        ui.minimized = true;
        assert!(dispatch(&ui, Toggle, 7, &[], 99));
        assert_eq!(
            ui.take(),
            [("prepare", 7), ("restore", 7), ("restore", 8), ("focus", 8)]
        );
        ui.replace = true;
        assert!(!dispatch(&ui, Toggle, 7, &[], 99));
        assert_eq!(ui.take(), [("prepare", 7)]);
    }
    #[test]
    fn shell_windows_owner_and_animation_cloak() {
        assert!(candidate(1, 5, 3, 5).is_none());
        assert!(candidate(1, 0, 3, 5).is_none());
        assert!(candidate(1, 5, 0, 4).is_none());
        assert!(!eligible(0, true));
        assert!(!eligible(0x80, false));
        assert!(!eligible(0x08000000, false));
        assert!(eligible(0x40080, true));
        assert!(shell(
            &"Shell_SecondaryTrayWnd".encode_utf16().collect::<Vec<_>>()
        ));
        assert!(!shell(&"CabinetWClass".encode_utf16().collect::<Vec<_>>()));
        assert!(hidden(1, false));
        assert!(!hidden(1, true));
        assert!(hidden(3, true));
    }
}

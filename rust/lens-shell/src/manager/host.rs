//! Production manager host. C++ lends a resource checker, material lease and
//! desktop callbacks until Run returns. Browser verification has no entry here.
//! Modal callbacks may dispatch nested messages, including close. Hold only
//! shared references across a Win32 call and keep the renderer alive until
//! the outer pump exits.
mod geometry;

use super::*;
use geometry::{Geometry, bounds};
use std::{
    cell::OnceCell,
    ffi::{OsString, c_char, c_void},
    os::windows::ffi::OsStringExt,
    ptr::null_mut,
};
use windows_sys::{
    Win32::Foundation::{GetLastError, HINSTANCE},
    w,
};

const INTEGRITY_POLL: usize = 3;
const DRAG: u32 = WM_APP + 21;
const FULLSCREEN: u32 = WM_APP + 22;
const MATERIAL_CHANGED: u32 = lens_widget_ui::messages::MATERIAL;
const READY: i32 = 1;
const MANAGER_HOME: i32 = 5_908_212;

type Context = *mut c_void;
#[repr(C)]
struct Services {
    context: Context,
    start: extern "C" fn(Context) -> bool,
    poll: extern "C" fn(Context, *mut *const u16, *mut usize) -> i32,
    log: extern "C" fn(Context, *const c_char),
    paint_error: extern "C" fn(HDC, RECT, *const u16, usize, f32),
    round: extern "C" fn(HWND, f32),
    glass: extern "C" fn(Context, HWND, f32, bool, bool),
    selected: extern "C" fn(),
    restack: extern "C" fn(),
    wake: extern "C" fn(Context),
    visibility: extern "C" fn(Context, bool),
    parse: extern "C" fn(*const u16, usize) -> i32,
    page: extern "C" fn(Context, i32),
    application: extern "C" fn(Context, *const u16, usize),
}

const _: () = assert!(size_of::<Services>() == 14 * size_of::<Context>());

#[derive(Clone, Copy, Debug, PartialEq)]
enum Material {
    None,
    Liquid,
    Frosted,
}

impl Material {
    unsafe fn read(text: *const u8, len: usize) -> Self {
        if text.is_null() || len == 0 {
            return Self::None;
        }
        match unsafe { std::slice::from_raw_parts(text, len) } {
            b"none" => Self::None,
            b"liquid-glass" => Self::Liquid,
            _ => Self::Frosted,
        }
    }
}

struct Host<'a> {
    api: &'a Services,
    hwnd: Cell<HWND>,
    geometry: Cell<Geometry>,
    material: Cell<Material>,
    checking: Cell<bool>,
    resizing: Cell<bool>,
    covered: Cell<bool>,
    closing: Cell<bool>,
    ending: Cell<bool>,
    error: OnceCell<Vec<u16>>,
    manager: OnceCell<Manager>,
}

impl<'a> Host<'a> {
    fn new(api: &'a Services, geometry: Geometry, material: Material) -> Self {
        Self {
            api,
            geometry: Cell::new(geometry),
            material: Cell::new(material),
            hwnd: Cell::new(null_mut()),
            checking: Cell::new(false),
            resizing: Cell::new(false),
            covered: Cell::new(false),
            closing: Cell::new(false),
            ending: Cell::new(false),
            error: OnceCell::new(),
            manager: OnceCell::new(),
        }
    }

    fn active(&self) -> Option<&Manager> {
        if self.closing.get() {
            None
        } else {
            self.manager.get()
        }
    }

    fn failed(&self) -> bool {
        self.error.get().is_some()
    }

    fn fail(&self, description: &str, hr: u32, hint: &str) {
        if self.closing.get() || self.failed() {
            return;
        }
        let text = format!("{description} (0x{hr:08X})\n{hint}\n按 Alt+F4 关闭窗口。");
        self.error.set(text.encode_utf16().collect()).ok();
        (self.api.log)(self.api.context, c"failed".as_ptr());
        let hwnd = self.hwnd.get();
        if !hwnd.is_null() {
            layer_style(hwnd, false);
            unsafe {
                KillTimer(hwnd, INTEGRITY_POLL);
                InvalidateRect(hwnd, null(), 1);
                ShowWindow(hwnd, SW_SHOWNORMAL);
                UpdateWindow(hwnd);
            }
        }
    }

    fn start(&self) {
        if self.closing.get() {
            return;
        }
        let hwnd = self.hwnd.get();
        (self.api.log)(self.api.context, c"integrity-check".as_ptr());
        let hint = "请检查安装包内的 ui 目录。";
        if !(self.api.start)(self.api.context) {
            self.fail("无法启动界面文件检查", 0x80004005, hint);
        } else if unsafe { SetTimer(hwnd, INTEGRITY_POLL, 50, None) } == 0 {
            let error = unsafe { GetLastError() };
            self.fail("无法等待界面文件检查", 0x80070000 | (error & 0xffff), hint);
        } else {
            self.checking.set(true);
            self.poll();
        }
    }

    fn checked_assets(&self) -> Option<Result<PathBuf, String>> {
        let mut text = null();
        let mut len = 0;
        let result = (self.api.poll)(self.api.context, &mut text, &mut len);
        if result == 0 {
            return None;
        }
        // The checker retains ownership of this path until the end of Run.
        let words = if text.is_null() {
            &[][..]
        } else {
            unsafe { std::slice::from_raw_parts(text, len) }
        };
        if result != 1 || words.is_empty() {
            return Some(Err(String::from_utf16_lossy(words)));
        }
        Some(Ok(PathBuf::from(OsString::from_wide(words)).join("assets")))
    }

    fn poll(&self) {
        // Ignore stale/reentrant WM_TIMER messages before the check starts,
        // while processing a completion, and after failure or close.
        if !self.checking.replace(false) {
            return;
        }
        let Some(result) = self.checked_assets() else {
            self.checking.set(!self.closing.get());
            return;
        };
        if self.closing.get() {
            return;
        }
        let hwnd = self.hwnd.get();
        unsafe {
            KillTimer(hwnd, INTEGRITY_POLL);
        }
        let path = match result {
            Ok(path) => path,
            Err(file) => {
                self.fail(
                    &format!("界面文件损坏或缺失：{file}"),
                    0x80070017,
                    "自动恢复未完成，请从本地版压缩包重新解压程序和界面文件。请保留 Data 和 Wallpapers 目录。",
                );
                return;
            }
        };
        let Some(mut manager) = Manager::new(path) else {
            self.fail(
                "无法初始化 Lens 管理界面",
                0x80004005,
                "请检查系统可用内存与图形组件后重新启动 Lens。",
            );
            return;
        };
        manager.layered = true;
        if self.closing.get() || self.manager.set(manager).is_err() {
            return;
        }
        self.layout();
        let Some(manager) = self.active() else { return };
        set_visible(manager, hwnd, true);
        self.notify_window();
        (self.api.page)(self.api.context, READY);
        if self.closing.get() {
            return;
        }
        (self.api.log)(self.api.context, c"page-ready".as_ptr());
        // Ready can synchronously publish the complete first frame. Only
        // after its handlers unwind may the taskbar and compositor see it.
        unsafe {
            ShowWindow(hwnd, SW_SHOWNORMAL);
            if self.closing.get() {
                return;
            }
            self.sync_glass(false);
            UpdateWindow(hwnd);
            if self.covered.get() || IsIconic(hwnd) != 0 {
                self.visibility(IsIconic(hwnd) != 0);
            } else if !self.closing.get() && GetForegroundWindow() == hwnd {
                SetFocus(hwnd);
            }
        }
    }

    fn notify_window(&self) {
        if let Some(manager) = self.active() {
            manager.ui.borrow_mut().apply_snapshot(
                &json!({"version":1,"type":"window","fullscreen":self.geometry.get().fullscreen()}),
            );
            unsafe {
                InvalidateRect(self.hwnd.get(), null(), 0);
            }
        }
    }

    fn visibility(&self, minimized: bool) {
        let Some(manager) = self.active() else { return };
        let show = !self.covered.get() && !minimized;
        self.sync_glass(!show);
        if !self.closing.get()
            && set_visible(manager, self.hwnd.get(), show)
            && (show || !self.covered.get())
        {
            // A game has already sent its own pause. Always refresh on resume.
            (self.api.visibility)(self.api.context, show);
        }
    }

    fn close(&self) {
        if self.closing.replace(true) {
            return;
        }
        self.checking.set(false);
        let hwnd = self.hwnd.get();
        if !hwnd.is_null() {
            unsafe {
                KillTimer(hwnd, INTEGRITY_POLL);
            }
            if let Some(manager) = self.manager.get() {
                set_visible(manager, hwnd, false);
                manager.pending.borrow_mut().clear();
            }
        }
        self.sync_glass(true);
    }

    fn destroyed(&self) {
        self.close();
        self.hwnd.set(null_mut());
    }

    fn sync_glass(&self, hidden: bool) {
        let hwnd = self.hwnd.get();
        let material = self.material.get();
        if hidden
            || self.covered.get()
            || self.active().is_none()
            || material == Material::None
            || hwnd.is_null()
            || unsafe { IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 }
        {
            (self.api.glass)(self.api.context, null_mut(), 0., false, false);
            return;
        }
        let mut animation = 1i32;
        unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                (&mut animation as *mut i32).cast(),
                0,
            );
        }
        let dip = if self.geometry.get().fullscreen() {
            0.01
        } else {
            self.radius().0
        };
        (self.api.glass)(
            self.api.context,
            hwnd,
            dip,
            material == Material::Frosted,
            animation == 0,
        );
    }

    // Material takes DIP, DWM takes physical pixels.
    fn radius(&self) -> (f32, f32) {
        let hwnd = self.hwnd.get();
        let geometry = self.geometry.get();
        if geometry.fullscreen() {
            return (0., 0.);
        }
        let mut rect = RECT::default();
        unsafe {
            GetClientRect(hwnd, &mut rect);
        }
        let dpi = unsafe { GetDpiForWindow(hwnd) } as f64 / 96.;
        let zoom = (f64::from(geometry.percent) / 75.)
            .min(f64::from(rect.right) / (f64::from(MIN_WIDTH) * dpi))
            .min(f64::from(rect.bottom) / (f64::from(MIN_HEIGHT) * dpi))
            .max(0.1);
        let dip = f64::from(crate::ui::WINDOW_RADIUS) * zoom;
        (dip as f32, (dip * dpi) as f32)
    }

    fn layout(&self) {
        let hwnd = self.hwnd.get();
        if hwnd.is_null() || self.closing.get() || unsafe { IsIconic(hwnd) != 0 } {
            return;
        }
        (self.api.round)(hwnd, self.radius().1);
        self.sync_glass(false);
        if self.active().is_some() {
            unsafe {
                InvalidateRect(hwnd, null(), 0);
            }
        }
    }

    fn scale(&self, percent: i32) -> bool {
        let hwnd = self.hwnd.get();
        if self.closing.get() || hwnd.is_null() {
            return false;
        }
        let previous = self.geometry.get();
        if previous.percent == percent {
            return true;
        }
        let mut geometry = previous;
        let size = geometry.rescale(percent, unsafe { GetDpiForWindow(hwnd) } as i32);
        self.geometry.set(geometry);
        let Some(size) = size else { return true };
        self.resizing.set(true);
        let applied = unsafe {
            SetWindowPos(
                hwnd,
                null_mut(),
                0,
                0,
                size.width,
                size.height,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            )
        } != 0;
        self.resizing.set(false);
        if !applied {
            self.geometry.set(previous);
        }
        self.layout();
        applied
    }

    fn monitor(&self) -> Option<MONITORINFO> {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let monitor = unsafe { MonitorFromWindow(self.hwnd.get(), MONITOR_DEFAULTTONEAREST) };
        (unsafe { GetMonitorInfoW(monitor, &mut info) } != 0).then_some(info)
    }

    fn toggle(&self) {
        let hwnd = self.hwnd.get();
        let Some(info) = self.monitor() else { return };
        let mut current = RECT::default();
        if unsafe { GetWindowRect(hwnd, &mut current) } == 0 {
            return;
        }
        let old = self.geometry.get();
        let mut geometry = old;
        let target = geometry.toggle(
            bounds(current),
            bounds(info.rcWork),
            bounds(info.rcMonitor),
            unsafe { GetDpiForWindow(hwnd) } as i32,
        );
        self.geometry.set(geometry);
        let flags = if geometry.fullscreen() {
            SWP_NOOWNERZORDER
        } else {
            SWP_NOZORDER | SWP_NOOWNERZORDER
        };
        if unsafe {
            SetWindowPos(
                hwnd,
                HWND_TOP,
                target.x,
                target.y,
                target.width,
                target.height,
                flags,
            )
        } == 0
        {
            self.geometry.set(old);
        }
        self.layout();
        self.notify_window();
    }

    fn reposition(&self, rect: RECT, dpi: i32) {
        let mut geometry = self.geometry.get();
        let rect = bounds(rect);
        if !geometry.fullscreen() {
            geometry.remember(rect, dpi);
            self.geometry.set(geometry);
        }
        unsafe {
            SetWindowPos(
                self.hwnd.get(),
                null_mut(),
                rect.x,
                rect.y,
                rect.width,
                rect.height,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    fn action(&self) {
        let Some(item) = self.active().and_then(Manager::next) else {
            return;
        };
        // Pop before calling the desktop. A native editor can run a nested
        // modal loop which handles another action or destroys this window.
        let item = match item {
            Pending::Post(data) => {
                match (self.api.parse)(data.as_ptr(), data.len()) {
                    0 => {
                        (self.api.application)(self.api.context, data.as_ptr(), data.len());
                        return;
                    }
                    2 => Pending::Minimize,
                    3 => Pending::Maximize,
                    4 => Pending::Close,
                    5 => Pending::Drag,
                    // Ready is a host transition. Drop zone/file commands
                    // require verified WebView event arguments, never a wire.
                    READY | 6..=10 | MANAGER_HOME => return,
                    command => {
                        (self.api.page)(self.api.context, command);
                        return;
                    }
                }
            }
            Pending::Preview(data) => {
                (self.api.application)(self.api.context, data.as_ptr(), data.len());
                return;
            }
            window => window,
        };
        let hwnd = self.hwnd.get();
        unsafe {
            match item {
                Pending::Minimize => {
                    ShowWindow(hwnd, SW_MINIMIZE);
                }
                Pending::Maximize => {
                    PostMessageW(hwnd, FULLSCREEN, 0, 0);
                }
                Pending::Close => {
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                }
                Pending::Drag if !self.geometry.get().fullscreen() => {
                    PostMessageW(hwnd, DRAG, 0, 0);
                }
                _ => {}
            }
        }
    }

    fn paint_startup(&self) {
        let hwnd = self.hwnd.get();
        let mut paint = PAINTSTRUCT::default();
        let mut rect = RECT::default();
        unsafe {
            let target = BeginPaint(hwnd, &mut paint);
            GetClientRect(hwnd, &mut rect);
            if let Some(error) = self.error.get() {
                (self.api.paint_error)(target, rect, error.as_ptr(), error.len(), self.radius().1);
            } else {
                FillRect(target, &rect, GetStockObject(BLACK_BRUSH));
            }
            EndPaint(hwnd, &paint);
        }
    }

    unsafe fn dispatch(&self, hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
        if msg != WM_NCCREATE && (hwnd.is_null() || hwnd != self.hwnd.get()) {
            return unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
        }
        let geometry = self.geometry.get();
        let mut result = 0;
        if let Some(manager) = self.active() {
            if unsafe {
                input_message(
                    manager,
                    hwnd,
                    msg,
                    wp,
                    lp,
                    geometry.percent,
                    geometry.fullscreen(),
                    &mut result,
                )
            } {
                return result;
            }
        }
        unsafe {
            match msg {
                WM_NCCREATE => self.hwnd.set(hwnd),
                WM_NCCALCSIZE => return 0,
                WM_ERASEBKGND => return 1,
                WM_PAINT => {
                    self.paint_startup();
                    return 0;
                }
                WM_TIMER if wp == INTEGRITY_POLL => {
                    self.poll();
                    return 0;
                }
                ACTION => {
                    self.action();
                    return 0;
                }
                MATERIAL_CHANGED => {
                    if self.active().is_some()
                        && !self.covered.get()
                        && IsWindowVisible(hwnd) != 0
                        && IsIconic(hwnd) == 0
                    {
                        self.sync_glass(false);
                        InvalidateRect(hwnd, null(), 0);
                    }
                    return 0;
                }
                WM_EXITSIZEMOVE if self.active().is_some() && !geometry.fullscreen() => {
                    let mut client = RECT::default();
                    if GetClientRect(hwnd, &mut client) != 0 {
                        let mut geometry = geometry;
                        geometry.remember(bounds(client), GetDpiForWindow(hwnd) as i32);
                        self.geometry.set(geometry);
                        self.layout();
                    }
                }
                WM_SIZE => {
                    if !self.resizing.get() {
                        self.visibility(wp == SIZE_MINIMIZED as usize);
                    }
                    self.layout();
                    return 0;
                }
                WM_DPICHANGED | WM_DISPLAYCHANGE => {
                    if geometry.fullscreen() {
                        if let Some(info) = self.monitor() {
                            self.reposition(info.rcMonitor, 0);
                        }
                    } else if msg == WM_DPICHANGED && lp != 0 {
                        self.reposition(*(lp as *const RECT), (wp >> 16) as u16 as i32);
                    }
                    if msg == WM_DPICHANGED {
                        self.layout();
                    }
                    return 0;
                }
                WM_MOUSEACTIVATE | WM_ACTIVATE
                    if msg == WM_MOUSEACTIVATE || wp as u16 != WA_INACTIVE as u16 =>
                {
                    (self.api.selected)()
                }
                WM_WINDOWPOSCHANGED if lp != 0 => {
                    let flags = (*(lp as *const WINDOWPOS)).flags;
                    if flags & (SWP_SHOWWINDOW | SWP_HIDEWINDOW) != 0 {
                        self.sync_glass(flags & SWP_HIDEWINDOW != 0);
                    }
                    if flags & SWP_NOZORDER == 0 || flags & SWP_SHOWWINDOW != 0 {
                        (self.api.restack)();
                    }
                    // DefWindowProc publishes the corresponding WM_SIZE.
                }
                FULLSCREEN if self.active().is_some() => {
                    self.toggle();
                    return 0;
                }
                DRAG if self.active().is_some() => {
                    if !geometry.fullscreen() && GetAsyncKeyState(VK_LBUTTON as i32) < 0 {
                        ReleaseCapture();
                        if !self.closing.get() {
                            SendMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION as usize, 0);
                        }
                    }
                    return 0;
                }
                WM_CLOSE => {
                    self.close();
                    DestroyWindow(hwnd);
                    return 0;
                }
                WM_DESTROY => {
                    self.close();
                    if !self.ending.get() {
                        PostQuitMessage(self.failed() as i32);
                    }
                    return 0;
                }
                WM_NCDESTROY => self.destroyed(),
                _ => {}
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
    }

    fn pump(&self, wake: u32) -> i32 {
        let mut msg = MSG::default();
        unsafe {
            let result = loop {
                match GetMessageW(&mut msg, null_mut(), 0, 0) {
                    -1 => break 1,
                    0 => break self.failed() as i32,
                    _ => {}
                }
                if msg.hwnd.is_null() && wake != 0 && msg.message == wake {
                    (self.api.wake)(self.api.context);
                } else {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            };
            // An external WM_QUIT can end the nested loop with a live HWND.
            // Do not post a second quit into the outer desktop service loop.
            self.ending.set(true);
            self.close();
            let hwnd = self.hwnd.get();
            if !hwnd.is_null() && DestroyWindow(hwnd) == 0 && self.hwnd.get() == hwnd {
                // Even an unexpected failed teardown must not retain the C++
                // owner in a window whose Rust host is about to leave scope.
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                self.hwnd.set(null_mut());
                return 1;
            }
            result
        }
    }
}

// The owner uses this borrowed pointer only while Run is on the UI thread.
// GWLP_USERDATA contains the C++ owner shared with the verification class
// thunk, never the Rust host or any queued command/data pointer.
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_manager_run<'a>(
    slot: *mut *const Host<'a>,
    api: &'a Services,
    owner: Context,
    instance: HINSTANCE,
    class_name: *const u16,
    work: RECT,
    dpi: u32,
    percent: i32,
    wake: u32,
    material: *const u8,
    len: usize,
) -> i32 {
    let (geometry, rect) = Geometry::open(bounds(work), dpi, percent);
    let host = Host::new(api, geometry, unsafe { Material::read(material, len) });
    unsafe {
        slot.write(&host);
        let hwnd = CreateWindowExW(
            WS_EX_APPWINDOW | WS_EX_LAYERED,
            class_name,
            w!("Lens"),
            WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX | WS_THICKFRAME,
            rect.x,
            rect.y,
            rect.width,
            rect.height,
            null_mut(),
            null_mut(),
            instance,
            owner,
        );
        let result = if hwnd.is_null() {
            1
        } else if host.hwnd.get() != hwnd {
            // An unexpected registered class must never run without our
            // WM_NCCREATE binding or create an unowned thread timer.
            DestroyWindow(hwnd);
            1
        } else {
            host.layout();
            host.start();
            host.pump(wake)
        };
        slot.write(null());
        result
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lens_manager_proc(
    host: &Host,
    hwnd: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
) -> isize {
    unsafe { host.dispatch(hwnd, msg, wp, lp) }
}

#[unsafe(no_mangle)]
extern "C" fn lens_manager_ready(host: &Host) -> bool {
    host.active().is_some()
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lens_manager_post(host: &Host, text: *const u16, len: usize) {
    if let Some(manager) = host.active() {
        if text.is_null() || len == 0 {
            return;
        }
        let data = unsafe { std::slice::from_raw_parts(text, len) };
        // Native-only previews reach just this renderer, never a browser,
        // deferred session replay or a replacement manager.
        snapshot(
            manager,
            host.hwnd.get(),
            data.strip_prefix(&[b'@' as u16]).unwrap_or(data),
        );
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_manager_scale(host: Option<&Host>, percent: i32) -> bool {
    (50..=75).contains(&percent) && host.is_none_or(|host| host.scale(percent))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lens_manager_material(host: &Host, text: *const u8, len: usize) {
    host.material.set(unsafe { Material::read(text, len) });
    host.sync_glass(false);
    if host.active().is_some() {
        unsafe {
            InvalidateRect(host.hwnd.get(), null(), 0);
        }
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_manager_covered(host: &Host, covered: bool) {
    let hwnd = host.hwnd.get();
    if !hwnd.is_null() && host.covered.replace(covered) != covered {
        host.visibility(unsafe { IsIconic(hwnd) != 0 });
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_manager_present(host: &Host) {
    let hwnd = host.hwnd.get();
    if hwnd.is_null() || host.closing.get() || (host.active().is_none() && !host.failed()) {
        return;
    }
    unsafe {
        ShowWindow(
            hwnd,
            if IsIconic(hwnd) != 0 {
                SW_RESTORE
            } else {
                SW_SHOW
            },
        );
        if host.closing.get() {
            return;
        }
        SetForegroundWindow(hwnd);
        (host.api.selected)();
        host.visibility(IsIconic(hwnd) != 0);
    }
}

#[cfg(test)]
mod tests;

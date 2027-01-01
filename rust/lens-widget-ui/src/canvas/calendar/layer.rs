//! Own the calendar popup's readiness, blinking caret, shadow, delivery
//! and fallback. The host lends its material lease and workspace policies.
//! Keep a local Rc through every operation which can call back into Win32.
//! Activation, printing and focus changes may synchronously close the owner.
use super::*;
use crate::tooltip::{def_subclass, remove_subclass, set_subclass};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;

const SUBCLASS: usize = 0x544f444f;
const CARET_TIMER: usize = 0x544f444f;
const FIRST_FRAME: usize = 0x544f4450;
const PRESENT: u32 = WM_APP + 542;
const STATUS_CHANGED: u32 = crate::messages::MATERIAL;
const ACTIVE: PCWSTR = w!("LumeTodoGlassActive");

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Config {
    context: *mut c_void,
    metrics: extern "C" fn(*mut c_void, *mut u32, *mut u32),
    attach: extern "C" fn(*mut c_void, HWND, HWND, bool, bool) -> bool,
    detach: extern "C" fn(*mut c_void),
    status: extern "C" fn(*mut c_void) -> i32,
    register: extern "C" fn(HWND, HWND),
    round_window: extern "C" fn(HWND, f32),
    clear_margins: extern "C" fn(HWND),
    pub composite: extern "C" fn(*mut u32, *const u32, u32, u32, f32, f32, bool),
    pub paint_shadow: extern "C" fn(*mut u32, i32, i32, i32, f32),
    pub radius: f32,
    pub opaque: bool,
    pub shadow: bool,
}

#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<Config>() == 88);
pub(super) struct Layer {
    pub config: Config,
    pub window: HWND,
    pub active: Cell<bool>,
    pub caret_visible: Cell<bool>,
    pub matte: Cell<Option<u32>>,
    pub dpi: Cell<u32>,
    pub foreground: Cell<u32>,
    shadow: Cell<HWND>,
    shadow_size: Cell<(i32, i32, u32)>,
    caret: Cell<(HWND, u32)>,
    show: Cell<Option<HWND>>,
    pending: Cell<bool>,
    glass: Cell<bool>,
    failed: Cell<bool>,
    lease: Cell<bool>,
}

fn light_foreground(rgb: u32) -> bool {
    299 * (rgb & 255) + 587 * ((rgb >> 8) & 255) + 114 * ((rgb >> 16) & 255) >= 128000
}
fn interval(editable: bool, blink: u32) -> u32 {
    if editable && blink != 0 && blink != u32::MAX {
        blink.max(250)
    } else {
        0
    }
}
impl Layer {
    fn metrics(&self) {
        let (mut dpi, mut foreground) = (96, 0);
        (self.config.metrics)(self.config.context, &mut dpi, &mut foreground);
        self.dpi.set(dpi);
        self.foreground.set(foreground);
    }
    fn attach(&self) {
        let w = self.window;
        unsafe {
            if set_subclass(w, Some(window_proc), SUBCLASS, self as *const Self as usize) == 0 {
                self.failed.set(true);
                return;
            }
            if self.config.opaque {
                return;
            }
            self.metrics();
            let mut ancestor = GetWindow(w, GW_OWNER);
            let mut anchor = null_mut();
            while !ancestor.is_null() {
                if !GetPropW(ancestor, w!("LumeGlassOwner").0).is_null() {
                    anchor = ancestor;
                }
                ancestor = GetWindow(ancestor, GW_OWNER);
            }
            let mut animate = 1i32;
            SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut animate).cast(), 0);
            self.lease.set(true);
            let ok = (self.config.attach)(
                self.config.context,
                w,
                anchor,
                light_foreground(self.foreground.get()),
                animate == 0,
            );
            if !ok {
                self.failed.set(true)
            }
        }
    }
    fn release(&self) {
        if self.lease.replace(false) {
            (self.config.detach)(self.config.context);
        }
    }
    fn detach(&self) {
        if !self.active.replace(false) {
            return;
        }
        let w = self.window;
        unsafe {
            remove_subclass(w, Some(window_proc), SUBCLASS);
            KillTimer(w, CARET_TIMER);
            KillTimer(w, FIRST_FRAME);
            RemovePropW(w, ACTIVE.0);
            self.show.set(None);
            self.release();
            let shadow = self.shadow.replace(null_mut());
            if !shadow.is_null() && IsWindow(shadow) != 0 {
                DestroyWindow(shadow);
            }
        }
    }
    fn request(&self, reset: bool) {
        if !self.active.get() || self.matte.get().is_some() {
            return;
        }
        if reset {
            self.caret_visible.set(true);
        }
        if !self.pending.replace(true) && unsafe { PostMessageW(self.window, PRESENT, 0, 0) } == 0 {
            self.pending.set(false);
        }
    }
    fn show(&self, focus: HWND) {
        if !self.active.get() {
            return;
        }
        self.show.set(Some(focus));
        if !self.config.opaque && unsafe { SetTimer(self.window, FIRST_FRAME, 3000, None) } == 0 {
            self.failed.set(true);
        }
        self.refresh();
    }
    fn reveal(&self) {
        let Some(focus) = self.show.take() else {
            return;
        };
        let w = self.window;
        unsafe {
            KillTimer(w, FIRST_FRAME);
            self.request(false);
            ShowWindow(w, SW_SHOW);
            if self.active.get()
                && IsWindow(w) != 0
                && IsWindow(focus) != 0
                && IsChild(w, focus) != 0
                && IsWindowEnabled(focus) != 0
            {
                SetFocus(focus);
            }
        }
    }
    fn caret(&self) {
        let w = self.window;
        unsafe {
            let focus = GetFocus();
            let editable = self.glass.get()
                && IsWindowVisible(w) != 0
                && IsChild(w, focus) != 0
                && controls::is_edit(focus)
                && !controls::lens_todo_composing(focus);
            let ms = interval(editable, GetCaretBlinkTime());
            if self.caret.replace((focus, ms)) != (focus, ms) {
                KillTimer(w, CARET_TIMER);
                self.caret_visible.set(true);
                if ms != 0 {
                    SetTimer(w, CARET_TIMER, ms, None);
                }
            }
        }
    }
    fn fallback(&self) {
        if !self.active.get() {
            return;
        }
        self.failed.set(true);
        self.release();
        if !self.active.get() {
            return;
        }
        let w = self.window;
        self.glass.set(false);
        unsafe {
            if !self.shadow.get().is_null() {
                ShowWindow(self.shadow.get(), SW_HIDE);
            }
            KillTimer(w, CARET_TIMER);
            self.caret.set((null_mut(), 0));
            RemovePropW(w, ACTIVE.0);
            let style = GetWindowLongPtrW(w, GWL_EXSTYLE);
            if style & WS_EX_LAYERED as isize != 0 {
                SetWindowLongPtrW(w, GWL_EXSTYLE, style & !(WS_EX_LAYERED as isize));
                SetWindowPos(
                    w,
                    null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
                if !self.active.get() {
                    return;
                }
                (self.config.round_window)(w, 8. * self.dpi.get() as f32 / 96.);
                RedrawWindow(
                    w,
                    null(),
                    null_mut(),
                    RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
                );
            }
            if self.active.get() && self.config.opaque {
                (self.config.clear_margins)(w);
            }
        }
        self.reveal();
    }
    fn update_shadow(&self) {
        if !self.config.shadow || !self.active.get() {
            return;
        }
        let w = self.window;
        unsafe {
            if IsWindowVisible(w) == 0 {
                if !self.shadow.get().is_null() {
                    ShowWindow(self.shadow.get(), SW_HIDE);
                }
                return;
            }
            let mut rect = RECT::default();
            if GetWindowRect(w, &mut rect) == 0 {
                return;
            }
            let width = rect.right - rect.left;
            let height = rect.bottom - rect.top;
            let mut shadow = self.shadow.get();
            if shadow.is_null() {
                let name = w!("LumeTodoCssShadow");
                let wc = WNDCLASSW {
                    hInstance: GetModuleHandleW(null()),
                    lpfnWndProc: Some(shadow_proc),
                    lpszClassName: name.0,
                    ..Default::default()
                };
                RegisterClassW(&wc);
                // Exclude the shadow from the glass capture and from input.
                shadow = CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    name.0,
                    w!("").0,
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    w,
                    null_mut(),
                    wc.hInstance,
                    null(),
                );
                if shadow.is_null() {
                    return;
                }
                if !self.active.get() {
                    DestroyWindow(shadow);
                    return;
                }
                self.shadow.set(shadow);
                (self.config.register)(shadow, w);
            }
            if !self.active.get() {
                return;
            }
            let dpi = self.dpi.get();
            let scale = dpi as f32 / 96.;
            let padding = (36. * scale).ceil() as i32 + (8. * scale).ceil() as i32 + 1;
            let dest = POINT {
                x: rect.left - padding,
                y: rect.top - padding,
            };
            let first = self.shadow_size.get().0 == 0;
            if self.shadow_size.get() != (width, height, dpi) {
                if !self.paint_shadow(shadow, dest, width, height, padding) {
                    return;
                }
                self.shadow_size.set((width, height, dpi));
            }
            if self.active.get() {
                SetWindowPos(
                    shadow,
                    w,
                    dest.x,
                    dest.y,
                    0,
                    0,
                    SWP_NOSIZE
                        | SWP_NOACTIVATE
                        | SWP_SHOWWINDOW
                        | if first { 0 } else { SWP_NOZORDER },
                );
            }
        }
    }
    fn refresh(&self) {
        self.pending.set(false);
        if !self.active.get() || self.matte.get().is_some() {
            return;
        }
        self.metrics();
        if self.failed.get() {
            self.fallback();
            return;
        }
        if !self.config.opaque {
            match (self.config.status)(self.config.context) {
                1 => {}
                0 => return, // The original opaque background must stay hidden until ready.
                _ => {
                    self.fallback();
                    return;
                }
            }
        }
        if !self.active.get() {
            return;
        }
        self.glass.set(true);
        self.caret();
        if !self.present() {
            self.fallback();
            return;
        }
        if !self.active.get() {
            return;
        }
        if !self.config.opaque {
            unsafe {
                SetPropW(self.window, ACTIVE.0, 1usize as HANDLE);
            }
            self.update_shadow();
        }
        self.reveal();
    }
}

unsafe extern "system" fn shadow_proc(window: HWND, msg: u32, w: usize, l: isize) -> isize {
    match msg {
        WM_NCHITTEST => HTTRANSPARENT as isize,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
        _ => unsafe { DefWindowProcW(window, msg, w, l) },
    }
}

unsafe fn keep(ptr: *const Layer) -> Rc<Layer> {
    // The Surface holds one strong reference until lens_todo_layer_free,
    // which unregisters this subclass before dropping that reference.
    unsafe {
        Rc::increment_strong_count(ptr);
        Rc::from_raw(ptr)
    }
}
unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    w: usize,
    l: isize,
    _id: usize,
    data: usize,
) -> isize {
    let layer = unsafe { keep(data as *const Layer) };
    match msg {
        WM_NCDESTROY => layer.detach(),
        PRESENT => {
            layer.refresh();
            return 0;
        }
        controls::SURFACE_CHANGED => {
            layer.request(w != WM_PAINT as usize);
            return 0;
        }
        STATUS_CHANGED => {
            layer.request(false);
            return 0;
        }
        WM_TIMER if w == CARET_TIMER => {
            layer.caret_visible.set(!layer.caret_visible.get());
            layer.request(false);
            return 0;
        }
        WM_TIMER if w == FIRST_FRAME => {
            unsafe {
                KillTimer(hwnd, FIRST_FRAME);
            }
            if layer.show.get().is_some() {
                layer.fallback();
            }
            return 0;
        }
        WM_PAINT if layer.matte.get().is_none() && layer.glass.get() => {
            unsafe {
                let mut ps = PAINTSTRUCT::default();
                BeginPaint(hwnd, &mut ps);
                EndPaint(hwnd, &ps);
            }
            layer.request(false);
            return 0;
        }
        WM_COMMAND | WM_SETFOCUS | WM_KILLFOCUS | WM_ACTIVATE | WM_WINDOWPOSCHANGED
        | WM_SHOWWINDOW | WM_ENABLE => layer.request(matches!(msg, WM_COMMAND | WM_SETFOCUS)),
        _ => {}
    }
    unsafe { def_subclass(hwnd, msg, w, l) }
}

#[unsafe(no_mangle)]
extern "C" fn lens_todo_layer_new(config: &Config, window: HWND) -> *const Layer {
    let layer = Rc::new(Layer {
        config: *config,
        window,
        active: Cell::new(true),
        caret_visible: Cell::new(true),
        matte: Cell::new(None),
        dpi: Cell::new(96),
        foreground: Cell::new(0),
        shadow: Cell::new(null_mut()),
        shadow_size: Cell::new((0, 0, 0)),
        caret: Cell::new((null_mut(), 0)),
        show: Cell::new(None),
        pending: Cell::new(false),
        glass: Cell::new(false),
        failed: Cell::new(false),
        lease: Cell::new(false),
    });
    Rc::into_raw(layer)
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_todo_layer_attach(layer: *const Layer) {
    unsafe { keep(layer) }.attach()
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_todo_layer_free(layer: *const Layer) {
    if !layer.is_null() {
        unsafe { Rc::from_raw(layer) }.detach()
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_todo_layer_show(layer: *const Layer, focus: HWND) {
    unsafe { keep(layer) }.show(focus)
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_todo_layer_request(layer: *const Layer) {
    unsafe { keep(layer) }.request(false)
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_todo_layer_matte(layer: *const Layer) -> i32 {
    if layer.is_null() {
        return -1;
    }
    unsafe { (*layer).matte.get() }.map_or(-1, |m| m as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blink_settings_and_luminance() {
        assert_eq!(interval(false, 510), 0);
        assert_eq!(interval(true, u32::MAX), 0);
        assert_eq!(interval(true, 0), 0);
        assert_eq!(interval(true, 125), 250);
        assert_eq!(interval(true, 750), 750);
        assert!(!light_foreground(0x7f7f7f));
        assert!(light_foreground(0x808080));
        assert!(light_foreground(0x00ff00));
        assert!(!light_foreground(0xff0000));
    }
}

#[cfg(test)]
mod hidden_window_tests {
    use super::*;

    #[derive(Default)]
    struct Probe {
        state: Cell<i32>,
        leased: Cell<usize>,
        released: Cell<usize>,
        dpi: Cell<u32>,
        destroy_on_status: Cell<HWND>,
    }
    extern "C" fn metrics(raw: *mut c_void, dpi: *mut u32, fg: *mut u32) {
        unsafe {
            *dpi = (*raw.cast::<Probe>()).dpi.get();
            *fg = 0xeeeeee;
        }
    }
    extern "C" fn attach(raw: *mut c_void, _: HWND, _: HWND, _: bool, _: bool) -> bool {
        let probe = unsafe { &*raw.cast::<Probe>() };
        probe.leased.set(probe.leased.get() + 1);
        true
    }
    extern "C" fn status(raw: *mut c_void) -> i32 {
        let probe = unsafe { &*raw.cast::<Probe>() };
        let close = probe.destroy_on_status.take();
        if !close.is_null() {
            unsafe {
                DestroyWindow(close);
            }
        }
        probe.state.get()
    }
    extern "C" fn detach(raw: *mut c_void) {
        let probe = unsafe { &*raw.cast::<Probe>() };
        probe.released.set(probe.released.get() + 1);
    }
    extern "C" fn register(_: HWND, _: HWND) {}
    extern "C" fn round(_: HWND, _: f32) {}
    extern "C" fn margins(_: HWND) {}
    extern "C" fn compose(_: *mut u32, _: *const u32, _: u32, _: u32, _: f32, _: f32, _: bool) {}
    extern "C" fn shadow(_: *mut u32, _: i32, _: i32, _: i32, _: f32) {}
    #[test]
    fn hidden_popup_waits_for_ready_and_releases_exactly_once_on_reentry() {
        unsafe {
            for (opaque, fail) in [(false, false), (true, false), (false, true)] {
                let p = Probe::default();
                p.dpi.set(96);
                let window = CreateWindowExW(
                    WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                    w!("STATIC").0,
                    w!("").0,
                    WS_POPUP,
                    -32000,
                    -32000,
                    140,
                    80,
                    null_mut(),
                    null_mut(),
                    GetModuleHandleW(null()),
                    null(),
                );
                assert!(!window.is_null());
                let cfg = Config {
                    context: (&raw const p).cast_mut().cast(),
                    metrics,
                    attach,
                    detach,
                    status,
                    register,
                    round_window: round,
                    clear_margins: margins,
                    composite: compose,
                    paint_shadow: shadow,
                    radius: 8.,
                    opaque,
                    shadow: false,
                };
                let ptr = lens_todo_layer_new(&cfg, window);
                lens_todo_layer_attach(ptr);
                let guard = keep(ptr);
                SendMessageW(window, PRESENT, 0, 0);
                assert_eq!(p.leased.get(), usize::from(!opaque));
                assert_eq!(guard.glass.get(), opaque);
                p.state.set(1);
                p.dpi.set(144);
                SendMessageW(window, PRESENT, 0, 0);
                assert!(guard.glass.get());
                assert_eq!(guard.dpi.get(), 144);
                assert_eq!(lens_todo_layer_matte(ptr), -1);
                assert_eq!(IsWindowVisible(window), 0);
                if fail {
                    p.state.set(-1);
                    SendMessageW(window, PRESENT, 0, 0);
                    assert!(guard.failed.get());
                    assert!(!guard.glass.get());
                    assert_eq!(p.released.get(), 1);
                    assert!(GetPropW(window, ACTIVE.0).is_null());
                    assert_eq!(
                        GetWindowLongPtrW(window, GWL_EXSTYLE) & WS_EX_LAYERED as isize,
                        0
                    );
                    DestroyWindow(window);
                } else if opaque {
                    DestroyWindow(window);
                } else {
                    assert!(!GetPropW(window, ACTIVE.0).is_null());
                    p.destroy_on_status.set(window);
                    SendMessageW(window, PRESENT, 0, 0);
                }
                assert!(!guard.active.get());
                lens_todo_layer_free(ptr);
                assert_eq!(p.leased.get(), p.released.get());
            }
        }
    }
}

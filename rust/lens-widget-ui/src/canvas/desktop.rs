//! UI-thread desktop widgets. State and surfaces belong to the Rust controller.
//! The C++ adapter retains feature std::functions and the material lease until
//! the last in-flight window message drops its reference.
use super::{
    dib::Dib,
    placement::*,
    window::{self, Form},
    *,
};
use lens_core::{
    geometry,
    widgets::{self, Limits, Motion, Window as Preferences, snap},
};
use windows_sys::Win32::UI::{
    HiDpi::GetDpiForWindow,
    Shell::{DragAcceptFiles, DragFinish},
};

mod events;
mod guides;
mod paint;
mod panels;
pub(super) use guides::Drag;
use paint::Glass;

const CLASS: PCWSTR = w!("LumeNativeDesktopWidget");
const DISPLAY: PCWSTR = w!("LumeWidgetDisplaySurface");
const COMPANION: PCWSTR = w!("LumeDesktopCompanionOwner");
const BOTTOM_PROP: PCWSTR = w!("LumeDesktopBottom");
const SHELF: PCWSTR = w!("LumeDesktopShelf");
const DROP: PCWSTR = w!("LumeFileDrop");
const UPDATE: u32 = WM_APP + 0x620;
const ACRYLIC: u32 = crate::messages::ACRYLIC;
const MATERIAL: u32 = crate::messages::MATERIAL;
const SNAP_TIMER: usize = 0x6a41;
const REMOTE_TIMER: usize = 0x6a42;
use super::motion::{self, MOTION_TIMER};
#[repr(i32)]
#[derive(Clone, Copy)]
enum Action {
    Close = 0,
    Settings = 1,
    Reset = 2,
    Lock = 3,
    Liquid = 4,
    Frosted = 5,
    Bounds = 6,
    Refresh = 7,
    Transparent = 9,
    Create = 10,
    Acrylic = 11,
}
type Context = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct Host {
    data: Context,
    instance: HINSTANCE,
    title: *const u16,
    limits: Limits,
    scope: u32,
    layer_message: u32,
    visibility_message: u32,
    corner_message: u32,
    bottom: bool,
    shelf: bool,
    files: bool,
    close: bool,
    glass: bool,
    hover: bool,
    split: bool,
    custom_menu: bool,
    dispose: extern "C" fn(Context),
    layer_register: extern "C" fn(HWND, HWND) -> bool,
    place: extern "C" fn(HWND, bool),
    placing: extern "C" fn(HWND) -> bool,
    suppressed: extern "C" fn(HWND) -> bool,
    visible: extern "C" fn(HWND) -> bool,
    render_paused: extern "C" fn(HWND) -> bool,
    changing: extern "C" fn(isize),
    select: extern "C" fn(HWND),
    forget: extern "C" fn(HWND),
    acrylic_clear: extern "C" fn(HWND),
    wallpaper: extern "C" fn(),
    monitor: Option<extern "C" fn(Context, HMONITOR, &mut MONITORINFO) -> bool>,
    action: Option<extern "C" fn(Context, Action, &Preferences)>,
    update: Option<extern "C" fn(Context)>,
    changed: Option<extern "C" fn(Context)>,
    visibility: Option<extern "C" fn(Context, bool)>,
    event: Option<extern "C" fn(Context, HWND, u32, usize, isize, &mut isize) -> bool>,
    interactive: Option<extern "C" fn(Context, f32, f32) -> bool>,
    menu: extern "C" fn(Context, HWND, POINT, &Preferences) -> u32,
    command: Option<extern "C" fn(Context, u32, &Preferences)>,
    radius: extern "C" fn(Context, u32, f32, f32) -> f32,
    bottom_inset: Option<extern "C" fn(Context, f32, f32) -> u32>,
    reveal: Option<extern "C" fn(Context, f32, f32, &mut Rect) -> bool>,
    acrylic: extern "C" fn(*mut Canvas, HWND, u32, Rect, f32),
    draw: Option<extern "C" fn(Context, *mut Canvas, f32, f32)>,
    hit_mask: Option<extern "C" fn(Context, f32, f32, Context, extern "C" fn(Context, Rect))>,
    material: extern "C" fn(Context, HWND, *const Glass, f32, f32),
    material_state: extern "C" fn(Context) -> i32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Visibility {
    Visible,
    Paused,
    Covered,
}

struct Widget {
    h: Host,
    panel: panels::Link<panels::Session>,
    alive: Cell<bool>,
    window: Cell<HWND>,
    display: Cell<HWND>,
    dpi: Cell<u32>,
    scope: Cell<u32>,
    prefs: Cell<Preferences>,
    configuring: Cell<bool>,
    stopping: Cell<bool>,
    failed: Cell<bool>,
    visible: Cell<Option<Visibility>>,
    pending: Cell<bool>,
    hit_dirty: Cell<bool>,
    menu: Cell<bool>,
    hover: Cell<bool>,
    close_hover: Cell<bool>,
    pressed: Cell<bool>,
    motion: Cell<Motion>,
    drag: Drag,
    canvas: Cell<Option<Box<Canvas>>>,
    surface: RefCell<Option<Rc<Dib>>>,
    display_surface: RefCell<Option<Rc<Dib>>>,
    shell_image: u32,
}

impl Drop for Widget {
    fn drop(&mut self) {
        (self.h.dispose)(self.h.data);
    }
}

impl Widget {
    fn live(&self) -> bool {
        self.alive.get() && !self.stopping.get() && !self.window.get().is_null()
    }
    fn current(&self, w: HWND) -> bool {
        self.live() && self.window.get() == w
    }
    fn content_visible(&self) -> bool {
        self.live() && (self.h.visible)(self.window.get())
    }
    fn render_paused(&self) -> bool {
        self.live() && (self.h.render_paused)(self.window.get())
    }
    fn publish(&self, force: bool) {
        let state = if self.content_visible() {
            Visibility::Visible
        } else if self.render_paused() {
            Visibility::Paused
        } else {
            Visibility::Covered
        };
        let previous = self.visible.replace(Some(state));
        let changed = previous != Some(state);
        let visible = state == Visibility::Visible;
        if !visible && (changed || force) {
            // A rule pause retains the renderer, both layered-window images
            // and the material lease. Only ordinary occlusion may trim the
            // scratch surface. A real stop still tears everything down below.
            self.pending.set(self.live());
            if state == Visibility::Covered
                && let Some(mut c) = self.canvas.take()
            {
                lens_canvas_release(&mut c);
                self.canvas.set(Some(c));
            }
        }
        // A rapid pause/resume can coalesce its two visibility messages.
        // Flush a deferred frame even when the final Boolean did not change.
        if visible && self.pending.get() && !self.configuring.get() {
            self.paint();
        }
        if !changed && !force {
            return;
        }
        if self.alive.get() && self.visible.get() == Some(state) {
            self.panel.route(
                |panel| panel.visible(state),
                || {
                    // Feature callbacks observe the Boolean visible edge only.
                    if (force || previous.is_none_or(|v| (v == Visibility::Visible) != visible))
                        && let Some(call) = self.h.visibility
                    {
                        call(self.h.data, visible)
                    }
                },
            );
        }
    }
    fn current_bounds(&self) -> Preferences {
        let mut p = self.prefs.get();
        if !self.window.get().is_null()
            && let Some(r) = bounds(self.window.get())
        {
            p.placed = true;
            p.x = r.left;
            p.y = r.top;
            p.width = geometry::lens_physical_to_logical(r.right - r.left, self.dpi.get());
            p.height = geometry::lens_physical_to_logical(r.bottom - r.top, self.dpi.get());
        }
        p
    }
    fn action(&self, action: Action) {
        if !self.live() {
            return;
        }
        if matches!(action, Action::Bounds) {
            self.prefs.set(self.current_bounds())
        }
        self.panel.route(
            |panel| panel.action(action, &self.prefs.get()),
            || {
                if let Some(call) = self.h.action {
                    call(self.h.data, action, &self.prefs.get())
                }
            },
        );
    }
    fn placement(&self, mut p: Preferences) -> Option<RECT> {
        if !self.live() {
            return None;
        }
        let w = self.window.get();
        let m = unsafe {
            if p.placed {
                MonitorFromPoint(POINT { x: p.x, y: p.y }, MONITOR_DEFAULTTONEAREST)
            } else {
                MonitorFromWindow(w, MONITOR_DEFAULTTOPRIMARY)
            }
        };
        let info = if let Some(read) = self.h.monitor {
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as _,
                ..Default::default()
            };
            if !read(self.h.data, m, &mut info) || !self.current(w) {
                return None;
            }
            info
        } else {
            monitor_info(m)?
        };
        let lim = self.h.limits;
        if !p.placed && lim.fit {
            let fit = monitor_info(m).map_or(1., |info| scale(m, info.rcMonitor));
            p.width = geometry::lens_fit_length(p.width, fit, lim.min_w);
            p.height = geometry::lens_fit_length(p.height, fit, lim.min_h)
        }
        let px = |n| geometry::lens_logical_to_physical(n, self.dpi.get());
        let work = to_area(info.rcWork);
        let mut rect = geometry::Rect {
            x: p.x,
            y: p.y,
            width: px(p.width),
            height: px(p.height),
        };
        if !p.placed {
            rect = geometry::free_slot(
                work,
                rect.width,
                rect.height,
                px(32),
                px(16),
                &occupied(w, m),
            )
        }
        let r = geometry::lens_fit_inside(rect, work, px(lim.min_w), px(lim.min_h));
        Some(RECT {
            left: r.x,
            top: r.y,
            right: r.x + r.width,
            bottom: r.y + r.height,
        })
    }
    fn place(&self) -> bool {
        let w = self.window.get();
        let Some(r) = self.placement(self.prefs.get()) else {
            return false;
        };
        if unsafe {
            SetWindowPos(
                w,
                null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOACTIVATE | SWP_NOZORDER,
            )
        } == 0
            || !self.current(w)
        {
            return false;
        }
        if !self.prefs.get().placed {
            self.prefs.set(self.current_bounds());
        }
        true
    }
    fn work_area_changed(&self) {
        if !self.live() || self.configuring.get() {
            return;
        }
        let w = self.window.get();
        let old = bounds(w);
        self.configuring.set(true);
        self.place();
        self.configuring.set(false);
        if self.current(w) && old.zip(bounds(w)).is_some_and(|(a, b)| !same(a, b)) {
            self.hit_dirty.set(true);
            self.paint();
        }
    }
    fn configure(&self, next: Preferences) -> bool {
        self.failed.set(false);
        if !self.alive.get() || !next.valid(self.h.limits) {
            return false;
        }
        let old = self.prefs.replace(next);
        if !self.live() {
            return true;
        }
        if next.locked {
            self.drag.move_anchor.set(None);
            self.clear_guides()
        }
        self.hit_dirty.set(true);
        let outer = self.configuring.replace(true);
        let ok = self.place() && self.paint();
        if !ok {
            self.prefs.set(old);
            if self.live() {
                self.place();
                self.paint();
            }
        }
        self.configuring.set(outer);
        ok
    }
    fn start(self: &Rc<Self>) -> bool {
        self.failed.set(false);
        if self.live() {
            return true;
        }
        if self.stopping.get() || !self.alive.get() {
            return false;
        }
        self.configuring.set(true);
        let p = self.prefs.get();
        let w = window::create::<_, false>(
            self,
            self.h.instance,
            CLASS,
            PCWSTR(self.h.title),
            null_mut(),
            RECT {
                left: p.x,
                top: p.y,
                right: p.x + 1,
                bottom: p.y + 1,
            },
            WS_POPUP,
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | if self.h.bottom { WS_EX_NOACTIVATE } else { 0 },
        );
        let ready = self.current(w) && self.initialize(w);
        self.configuring.set(false);
        if !ready || !self.current(w) {
            self.stop();
            return false;
        }
        (self.h.place)(w, true);
        if !self.current(w) {
            return false;
        }
        if unsafe { IsWindowVisible(w) } == 0 && !(self.h.suppressed)(w) {
            self.failed.set(true);
            self.stop();
            return false;
        }
        self.publish(true);
        self.current(w)
    }
    fn initialize(&self, w: HWND) -> bool {
        if !(self.h.layer_register)(w, null_mut()) || !self.current(w) {
            return false;
        }
        unsafe {
            if self.h.files {
                DragAcceptFiles(w, 1);
            }
            for (prop, enabled) in [
                (DROP, self.h.files),
                (BOTTOM_PROP, self.h.bottom),
                (SHELF, self.h.shelf),
                (WIDGET, true),
                (CAPABILITY, true),
            ] {
                if enabled {
                    SetPropW(w, prop.0, 1usize as _);
                }
            }
            let dpi = GetDpiForWindow(w);
            self.dpi.set(if dpi == 0 { 96 } else { dpi });
        }
        if self.h.split && !self.create_display(w) {
            return false;
        }
        self.canvas.set(Some(Box::default()));
        self.hit_dirty.set(true);
        if !self.h.bottom && !self.h.split {
            self.animate(-1, true)
        }
        self.place() && self.paint()
    }
    fn stop(&self) {
        if self.stopping.replace(true) {
            return;
        }
        self.finish_animation();
        self.publish(false);
        self.drag.reset();
        self.clear_guides();
        (self.h.material)(self.h.data, null_mut(), null(), 0., 0.);
        let w = self.window.replace(null_mut());
        let display = self.display.replace(null_mut());
        unsafe {
            if !w.is_null() {
                if GetCapture() == w {
                    ReleaseCapture();
                }
                DestroyWindow(w);
            }
            if !display.is_null() {
                RemovePropW(display, COMPANION.0);
                DestroyWindow(display);
            }
        }
        self.surface.borrow_mut().take();
        self.display_surface.borrow_mut().take();
        self.canvas.take();
        self.hover.set(false);
        self.close_hover.set(false);
        self.pressed.set(false);
        self.stopping.set(false);
    }
    fn create_display(&self, w: HWND) -> bool {
        unsafe {
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as _,
                hInstance: self.h.instance,
                lpfnWndProc: Some(DefWindowProcW),
                lpszClassName: DISPLAY.0,
                ..Default::default()
            };
            if RegisterClassExW(&wc) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return false;
            }
            let p = self.prefs.get();
            let display = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW,
                DISPLAY.0,
                self.h.title,
                WS_POPUP,
                p.x,
                p.y,
                1,
                1,
                null_mut(),
                null_mut(),
                self.h.instance,
                null_mut(),
            );
            if display.is_null() {
                return false;
            }
            self.display.set(display);
            (self.h.layer_register)(display, w);
            SetPropW(display, COMPANION.0, w);
        }
        true
    }
    fn sync_display(&self) {
        let w = self.window.get();
        let d = self.display.get();
        if !self.live() || d.is_null() {
            return;
        }
        unsafe {
            if IsWindowVisible(w) == 0 {
                if IsWindowVisible(d) != 0 {
                    ShowWindow(d, SW_HIDE);
                }
                return;
            }
            let Some(r) = bounds(w) else { return };
            let mut flags = SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
            if GetWindow(w, GW_HWNDNEXT) == d {
                flags |= SWP_NOZORDER
            }
            if IsWindowVisible(d) == 0 {
                if self.display_surface.borrow().is_none() {
                    return;
                }
                flags |= SWP_SHOWWINDOW;
            }
            SetWindowPos(d, w, r.left, r.top, 0, 0, flags);
        }
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_widget_host_new(h: &Host) -> *const Widget {
    let mut motion = Motion::default();
    widgets::lens_surface_start(&mut motion, -1, true, false, 0);
    Rc::into_raw(Rc::new(Widget {
        h: *h,
        panel: panels::Link::default(),
        alive: Cell::new(true),
        window: Cell::default(),
        display: Cell::default(),
        dpi: Cell::new(96),
        scope: Cell::new(h.scope),
        prefs: Cell::new(Preferences::defaults(h.limits)),
        configuring: Cell::default(),
        stopping: Cell::default(),
        failed: Cell::default(),
        visible: Cell::default(),
        pending: Cell::default(),
        hit_dirty: Cell::new(true),
        menu: Cell::default(),
        hover: Cell::default(),
        close_hover: Cell::default(),
        pressed: Cell::default(),
        motion: Cell::new(motion),
        drag: Drag::default(),
        canvas: Cell::default(),
        surface: RefCell::default(),
        display_surface: RefCell::default(),
        shell_image: unsafe { RegisterWindowMessageW(w!("ShellGetDragImage").0) },
    }))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_widget_host_free(ptr: *const Widget) {
    let owner = unsafe { Rc::from_raw(ptr) };
    owner.alive.set(false);
    owner.stop();
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_widget_host_start(ptr: *const Widget) -> bool {
    unsafe { window::keep(ptr) }.start()
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_widget_host_configure(ptr: *const Widget, next: &Preferences) -> bool {
    unsafe { window::keep(ptr) }.configure(*next)
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_widget_host_stop(ptr: *const Widget) {
    unsafe { window::keep(ptr) }.stop()
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_widget_host_paint(ptr: *const Widget) -> bool {
    unsafe { window::keep(ptr) }.paint()
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_widget_host_scope(ptr: *const Widget, value: u32) {
    let owner = unsafe { window::keep(ptr) };
    if owner.scope.replace(value) != value && owner.live() {
        owner.paint();
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_widget_host_visible(s: &Widget) -> bool {
    s.content_visible()
}
#[unsafe(no_mangle)]
extern "C" fn lens_widget_host_failed(s: &Widget) -> bool {
    s.failed.get()
}
#[unsafe(no_mangle)]
extern "C" fn lens_widget_host_hwnd(s: &Widget) -> HWND {
    s.window.get()
}
#[unsafe(no_mangle)]
extern "C" fn lens_widget_host_material(s: &Widget) -> i32 {
    (s.h.material_state)(s.h.data)
}
#[unsafe(no_mangle)]
extern "C" fn lens_widget_host_bounds(s: &Widget, preferred: bool) -> Preferences {
    if preferred {
        s.prefs.get()
    } else {
        s.current_bounds()
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_widget_host_placement(
    ptr: *const Widget,
    p: &Preferences,
    out: &mut RECT,
) -> bool {
    let owner = unsafe { window::keep(ptr) };
    if let Some(r) = owner.placement(*p) {
        *out = r;
        true
    } else {
        false
    }
}

const _: () = {
    assert!(size_of::<Preferences>() == 32);
    assert!(size_of::<Limits>() == 28);
    assert!(size_of::<Host>() == 312);
};

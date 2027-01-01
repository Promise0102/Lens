//! Controller of the native layered clock. No borrow of window state is held
//! across a native draw, callback, child menu or synchronous resize message.
use super::*;
use crate::canvas::{
    desktop::Drag,
    dib::{self, Dib},
    motion,
    placement::*,
    window::{self, Form},
};
use lens_core::widgets::{
    clock::{self as clock_core, Action, geometry as geom},
    snap,
};
use windows_sys::Win32::{System::SystemInformation::GetLocalTime, UI::HiDpi::GetDpiForWindow};
mod events;
mod resize;
use resize::{Move, Resize};

type Context = *mut c_void;
const TIMER: usize = 1;
const REMOTE: usize = 2;
const LOCAL: usize = 3;
const REFRESH_DPI: u32 = WM_APP + 0x471;
const ACRYLIC: i32 = 3;
#[repr(C)]
#[derive(Clone, Copy)]
struct Host {
    data: Context,
    instance: HINSTANCE,
    layer: u32,
    visibility: u32,
    corner: u32,
    has_handler: bool,
    dispose: extern "C" fn(Context),
    clear: extern "C" fn(Context),
    action: extern "C" fn(Context, &Action),
    register: extern "C" fn(HWND) -> bool,
    place: extern "C" fn(HWND, bool),
    defer_render: extern "C" fn(HWND, bool) -> bool,
    visible: extern "C" fn(HWND) -> bool,
    changing: extern "C" fn(isize),
    select: extern "C" fn(HWND),
    forget: extern "C" fn(HWND),
    hide: extern "C" fn(HWND),
    clear_acrylic: extern "C" fn(HWND),
    wallpaper: extern "C" fn(),
    radius: extern "C" fn(u32) -> f32,
    acrylic: extern "C" fn(*mut Canvas, HWND, u32, Rect, f32, &POINT, u32),
    attached: extern "C" fn(Context) -> bool,
    detach: extern "C" fn(Context),
    material: extern "C" fn(Context, HWND, bool, u32, f32, bool, bool),
    menu: extern "C" fn(HWND, POINT, &Clock, i32, i32) -> u32,
    position: extern "C" fn(HWND, &mut i32, &mut i32) -> bool,
    color: extern "C" fn(HWND, &mut [u8; 4]) -> bool,
}
const _: () =
    assert!(size_of::<Host>() == 200 && size_of::<Clock>() == 40 && size_of::<Action>() == 24);
#[derive(Clone, Copy, PartialEq)]
struct Glass {
    kind: i32,
    scope: u32,
    size: [i32; 2],
    radius: f32,
}
struct Controller {
    host: Host,
    window: Cell<HWND>,
    style: Cell<i32>,
    profile: Cell<Clock>,
    renderer: RefCell<Option<Rc<Renderer>>>,
    acrylic: Cell<Option<Canvas>>,
    scope: Cell<u32>,
    glass: Cell<Option<Glass>>,
    paused: Cell<bool>,
    disposed: Cell<bool>,
    stopping: Cell<bool>,
    menu: Cell<bool>,
    moving: Cell<Option<Move>>,
    resize: Cell<Option<Resize>>,
    size: Cell<[i32; 2]>,
    radius: Cell<f32>,
    dpi: Cell<u32>,
    remote: Cell<(HWND, u32)>,
    guides: Drag,
}
impl Drop for Controller {
    fn drop(&mut self) {
        (self.host.dispose)(self.host.data)
    }
}
fn now() -> Time {
    let mut t = SYSTEMTIME::default();
    unsafe {
        GetLocalTime(&mut t);
    }
    Time {
        year: t.wYear,
        month: t.wMonth,
        weekday: t.wDayOfWeek,
        day: t.wDay,
        hour: t.wHour,
        minute: t.wMinute,
        second: t.wSecond,
        ms: t.wMilliseconds,
    }
}
impl Controller {
    fn current(&self, w: HWND) -> bool {
        !w.is_null() && self.window.get() == w && !self.disposed.get() && !self.stopping.get()
    }
    fn running(&self) -> bool {
        self.current(self.window.get()) && !self.paused.get()
    }
    fn card(&self) -> bool {
        self.style.get() >= 7
    }
    fn dispatch(&self, a: Action) {
        if !self.disposed.get() && self.host.has_handler {
            (self.host.action)(self.host.data, &a)
        }
    }
    fn configure(&self, style: i32, look: Clock) -> bool {
        if self.disposed.get() || !(0..12).contains(&style) || !clock_core::lens_clock_valid(&look)
        {
            return false;
        }
        let previous = self.profile.replace(look);
        let old = self.style.replace(style);
        let w = self.window.get();
        if !w.is_null() && (look.locked || self.resize.get().is_some()) {
            self.release_drag(w);
        }
        if self.running() && !self.paint(true) {
            self.profile.set(previous);
            self.style.set(old);
            return false;
        }
        if old != style {
            self.arm();
        }
        true
    }
    fn start(self: &Rc<Self>) -> bool {
        if self.disposed.get() || self.stopping.get() {
            return false;
        }
        if !self.window.get().is_null() {
            self.resume();
            return self.running();
        }
        let Some(renderer) = Renderer::new() else {
            return false;
        };
        self.renderer.replace(Some(Rc::new(renderer)));
        self.paused.set(false);
        let look = self.profile.get();
        let r = RECT {
            left: look.x,
            top: look.y,
            right: look.x + 1,
            bottom: look.y + 1,
        };
        let w = window::create::<_, false>(
            self,
            self.host.instance,
            w!("LumeNativeDesktopClock"),
            w!("Lens · 时钟"),
            null_mut(),
            r,
            WS_POPUP,
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        );
        if w.is_null() || !(self.host.register)(w) || !self.current(w) {
            self.stop();
            return false;
        }
        unsafe {
            SetPropW(w, CAPABILITY.0, 1usize as HANDLE);
            let dpi = GetDpiForWindow(w);
            self.dpi.set(if dpi == 0 { 96 } else { dpi });
        }
        if !self.paint(true) {
            self.stop();
            return false;
        }
        (self.host.place)(w, true);
        self.arm();
        self.running()
    }
    fn stop(&self) {
        if self.stopping.replace(true) {
            return;
        }
        let w = self.window.get();
        if !w.is_null() {
            self.release_drag(w);
            unsafe {
                KillTimer(w, TIMER);
            }
            (self.host.detach)(self.host.data);
            if w == self.window.get() {
                // WM_NCDESTROY unregisters the layer and clears guide properties.
                unsafe {
                    DestroyWindow(w);
                }
                if self.window.get() == w {
                    self.destroy();
                }
            }
        }
        self.glass.set(None);
        self.acrylic.take();
        self.renderer.take();
        self.paused.set(false);
        self.stopping.set(false);
    }
    fn dispose(&self) {
        if !self.disposed.replace(true) {
            self.stop();
            (self.host.clear)(self.host.data);
        }
    }
    // Explicit widget lifecycle suspension releases the renderer. Performance
    // rules only defer paint and disarm TIMER, retaining this entire host.
    fn suspend(&self) {
        if !self.running() {
            return;
        }
        let w = self.window.get();
        self.release_drag(w);
        self.paused.set(true);
        (self.host.clear_acrylic)(w);
        self.acrylic.take();
        unsafe {
            RemovePropW(w, EDGES.0);
            KillTimer(w, TIMER);
            (self.host.hide)(w);
            ShowWindow(w, SW_HIDE);
        }
        (self.host.detach)(self.host.data);
        self.glass.set(None);
        self.renderer.take();
    }
    fn resume(&self) {
        let w = self.window.get();
        if !self.current(w) || !self.paused.get() {
            return;
        }
        let Some(renderer) = Renderer::new() else {
            return;
        };
        self.renderer.replace(Some(Rc::new(renderer)));
        self.paused.set(false);
        if !self.paint(true) {
            self.paused.set(true);
            self.renderer.take();
            return;
        }
        (self.host.place)(w, true);
        self.arm();
    }
    fn arm(&self) {
        let w = self.window.get();
        if !self.running() || (self.host.defer_render)(w, false) {
            return;
        }
        let t = now();
        unsafe {
            SetTimer(
                w,
                TIMER,
                geom::delay(self.style.get(), t.second, t.ms),
                None,
            );
        }
    }
    fn glass(&self, w: HWND, radius: f32) {
        let h = self.host;
        let next = Glass {
            kind: self.profile.get().material,
            scope: self.scope.get(),
            size: self.size.get(),
            radius,
        };
        let attached = (h.attached)(h.data);
        if next.kind == 0 || next.kind == ACRYLIC {
            if attached {
                (h.detach)(h.data);
            }
            self.glass.set(None);
        } else if !attached || self.glass.get() != Some(next) {
            self.glass.set(Some(next));
            (h.material)(
                h.data,
                w,
                next.kind == 2,
                next.scope,
                radius,
                !motion::animations(true),
                attached,
            );
        }
    }
    fn backdrop(&self, w: HWND, at: &POINT, b: &mut Bitmap) {
        let mut canvas = self.acrylic.take().unwrap_or_default();
        let [width, height] = b.frame.pixels;
        let dpi = self.dpi.get();
        let dip = 96. / dpi as f32;
        let r = Rect {
            x: 0.,
            y: 0.,
            width: width as f32 * dip,
            height: height as f32 * dip,
        };
        if canvas.begin(r.width, r.height, dpi).is_some() {
            (self.host.acrylic)(&mut canvas, w, self.scope.get(), r, b.frame.corner, at, dpi);
            let (mut x, mut y) = (0, 0);
            if lens_canvas_end(&mut canvas, &mut x, &mut y) && [x, y] == [width, height] {
                let mut under = vec![0u32; b.pixels.len()];
                if unsafe { lens_canvas_read(&canvas, under.as_mut_ptr().cast(), under.len() * 4) }
                {
                    dib::blend(&mut b.pixels, &under);
                }
            }
        }
        if self.current(w) {
            self.acrylic.set(Some(canvas));
        }
    }
    fn paint(&self, placement: bool) -> bool {
        let w = self.window.get();
        if !self.running() {
            return false;
        }
        if (self.host.defer_render)(w, placement) {
            return true;
        }
        let Some(renderer) = self.renderer.borrow().clone() else {
            return false;
        };
        let resize = self.resize.get();
        let look = resize.map_or(self.profile.get(), |s| s.preview);
        let dpi = self.dpi.get();
        let Some(mut bitmap) = renderer.render(
            self.style.get(),
            &look,
            &now(),
            dpi,
            true,
            (self.host.radius)(self.scope.get()),
        ) else {
            return false;
        };
        let size = bitmap.frame.pixels.map(|n| n as i32);
        let edges = self.guides.edges() | self.remote.get().1;
        if edges != 0 {
            let thickness = ((dpi * 2 + 48) / 96).max(1) as usize;
            let [width, height] = size.map(|n| n as usize);
            for (y, row) in bitmap.pixels.chunks_exact_mut(width).enumerate() {
                if edges & TOP != 0 && y < thickness
                    || edges & BOTTOM != 0 && y + thickness >= height
                {
                    row.fill(0xe60977e6);
                } else {
                    let n = thickness.min(width);
                    if edges & LEFT != 0 {
                        row[..n].fill(0xe60977e6);
                    }
                    if edges & RIGHT != 0 {
                        row[width - n..].fill(0xe60977e6);
                    }
                }
            }
            unsafe {
                SetPropW(w, EDGES.0, edges as usize as HANDLE);
            }
        } else {
            unsafe {
                RemovePropW(w, EDGES.0);
            }
        }
        let at = if let Some(gesture) = resize {
            self.constrain(gesture.position(size), size)
        } else if self.moving.get().is_some() {
            let r = bounds(w).unwrap_or_default();
            POINT {
                x: r.left,
                y: r.top,
            }
        } else {
            self.constrain([look.x, look.y], size)
        };
        if look.material == ACRYLIC {
            self.backdrop(w, &at, &mut bitmap);
        } else if self.acrylic.take().is_some() {
            (self.host.clear_acrylic)(w);
        }
        let Some(image) = Dib::new(size[0], size[1]) else {
            return false;
        };
        unsafe {
            std::ptr::copy_nonoverlapping(
                bitmap.pixels.as_ptr(),
                image.pixels,
                bitmap.pixels.len(),
            );
        }
        if !self.current(w) || !image.display(w, Some(&at)) || !self.current(w) {
            return false;
        }
        self.size.set(size);
        self.radius.set(bitmap.frame.corner);
        self.glass(w, bitmap.frame.corner);
        true
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_clock_host_new(host: &Host, defaults: &Clock) -> *const Controller {
    Rc::into_raw(Rc::new(Controller {
        host: *host,
        window: Cell::default(),
        style: Cell::default(),
        profile: Cell::new(*defaults),
        renderer: RefCell::default(),
        acrylic: Cell::default(),
        scope: Cell::new(12),
        glass: Cell::default(),
        paused: Cell::default(),
        disposed: Cell::default(),
        stopping: Cell::default(),
        menu: Cell::default(),
        moving: Cell::default(),
        resize: Cell::default(),
        size: Cell::default(),
        radius: Cell::default(),
        dpi: Cell::new(96),
        remote: Cell::default(),
        guides: Drag::default(),
    }))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_clock_host_free(ptr: *const Controller) {
    unsafe { Rc::from_raw(ptr) }.dispose();
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_clock_host_configure(
    ptr: *const Controller,
    style: i32,
    look: &Clock,
) -> bool {
    unsafe { window::keep(ptr) }.configure(style, *look)
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_clock_host_start(ptr: *const Controller) -> bool {
    unsafe { window::keep(ptr) }.start()
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_clock_host_stop(ptr: *const Controller) {
    unsafe { window::keep(ptr) }.stop();
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_clock_host_suspend(ptr: *const Controller) {
    unsafe { window::keep(ptr) }.suspend();
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_clock_host_resume(ptr: *const Controller) {
    unsafe { window::keep(ptr) }.resume();
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_clock_host_dispose(ptr: *const Controller) {
    unsafe { window::keep(ptr) }.dispose();
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_clock_host_scope(ptr: *const Controller, scope: u32) {
    let c = unsafe { window::keep(ptr) };
    if c.scope.replace(scope) != scope && c.running() {
        c.paint(false);
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_clock_host_center(ptr: *const Controller, horizontal: bool) {
    unsafe { window::keep(ptr) }.center(horizontal);
}
#[unsafe(no_mangle)]
extern "C" fn lens_clock_host_hwnd(c: &Controller) -> HWND {
    c.window.get()
}
#[unsafe(no_mangle)]
extern "C" fn lens_clock_host_running(c: &Controller) -> bool {
    c.running()
}

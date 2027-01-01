//! Session lifetime, timer, worker delivery and input for the two panel windows.
//! Only the UI thread touches the model and the window. The sampler holds a
//! pointer to the separate atomic mailbox until stop() has joined its worker.
use super::*;
use crate::performance::{Monitor, Timed, lens_monitor_running, lens_monitor_set_active};
use lens_core::widgets::panel::{self, Look, Model, PathArg, Reply, Store, Surface};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicPtr, Ordering},
};

const DATE_TIMER: usize = 0xa11;
const READY: i32 = 1;

#[repr(C)]
struct Callbacks {
    ctx: Context,
    notify: extern "C" fn(Context, *const u16, usize, bool),
    request: extern "C" fn(Context, i32, i32, HWND) -> bool,
    date: Option<extern "C" fn(Context, &mut SYSTEMTIME) -> bool>,
    input: Option<extern "C" fn(Context, i32, i32, f32, f32) -> i32>,
}
#[derive(Default)]
struct Target {
    hwnd: AtomicPtr<c_void>,
    pending: AtomicBool,
}
extern "C" fn post(ctx: Context) {
    let target = unsafe { &*ctx.cast::<Target>() };
    let hwnd = target.hwnd.load(Ordering::Acquire);
    if !hwnd.is_null()
        && !target.pending.swap(true, Ordering::AcqRel)
        && unsafe { PostMessageW(hwnd, UPDATE, 0, 0) } == 0
    {
        target.pending.store(false, Ordering::Release);
    }
}
struct Sampler {
    // Fields drop in declaration order. Stop callbacks before freeing target.
    monitor: Monitor,
    target: Arc<Target>,
    sample: Cell<Option<Timed>>,
    failed: Cell<bool>,
}
impl Sampler {
    fn new() -> Self {
        let target = Arc::<Target>::default();
        let monitor = Monitor::new(Arc::as_ptr(&target).cast_mut().cast(), post);
        Self {
            monitor,
            target,
            sample: Cell::default(),
            failed: Cell::default(),
        }
    }
    fn stop(&self, hwnd: HWND) {
        self.target
            .hwnd
            .store(std::ptr::null_mut(), Ordering::Release);
        self.monitor.stop();
        self.target.pending.store(false, Ordering::Release);
        self.sample.set(None);
        self.failed.set(false);
        if !hwnd.is_null() {
            let mut m = MSG::default();
            unsafe { while PeekMessageW(&mut m, hwnd, UPDATE, UPDATE, PM_REMOVE) != 0 {} }
        }
    }
}
struct Session {
    h: Callbacks,
    w: Rc<Widget>,
    model: Model,
    perf: Option<Sampler>,
    focused: Cell<i32>,
    timer: Cell<bool>,
    stopped: Cell<bool>,
    applying: Cell<bool>,
}
impl Surface for Session {
    fn run(&self, prefs: Preferences) -> bool {
        if !prefs.enabled {
            self.stop_runtime();
            return self.w.configure(prefs);
        }
        // First paint must already have today's data.
        if let Some(date) = self.h.date {
            date(self.h.ctx, &mut SYSTEMTIME::default());
        }
        if !self.w.configure(prefs) || !self.w.start() {
            return false;
        }
        let started = if let Some(p) = &self.perf {
            p.target.hwnd.store(self.w.window.get(), Ordering::Release);
            p.monitor.start()
        } else {
            self.check_date()
        };
        if !started {
            self.stop_runtime();
        }
        started
    }
    fn preferred(&self) -> Preferences {
        self.w.prefs.get()
    }
    fn failed(&self) -> bool {
        self.w.failed.get()
    }
    fn repaint(&self) {
        if !self.w.window.get().is_null() {
            self.w.paint();
        }
    }
}
impl Session {
    fn busy(&self) -> bool {
        self.stopped.get() || self.applying.get()
    }
    fn running(&self) -> bool {
        !self.w.window.get().is_null()
            && self
                .perf
                .as_ref()
                .map_or_else(|| self.timer.get(), |p| lens_monitor_running(&p.monitor))
    }
    fn state(&self, saved: Option<bool>) -> Vec<u16> {
        self.model
            .state(self.running(), lens_widget_host_material(&self.w), saved)
    }
    fn notify(&self, error: bool) {
        if !self.stopped.get() {
            let data = self.state(None);
            (self.h.notify)(self.h.ctx, data.as_ptr(), data.len(), error);
        }
    }
    fn stop_runtime(&self) {
        let hwnd = self.w.window.get();
        if let Some(p) = &self.perf {
            p.stop(hwnd);
        } else {
            if !hwnd.is_null() {
                unsafe {
                    KillTimer(hwnd, DATE_TIMER);
                }
            }
            self.timer.set(false);
            self.focused.set(-1);
        }
        self.w.stop();
        if let Some(input) = self.h.input {
            input(self.h.ctx, 3, 0, 0., 0.);
        }
    }
    fn shutdown(&self) {
        if !self.stopped.replace(true) {
            self.stop_runtime();
        }
    }
    fn check_date(&self) -> bool {
        let Some(date) = self.h.date else {
            return false;
        };
        let mut t = SYSTEMTIME::default();
        let changed = date(self.h.ctx, &mut t);
        let delay = panel::midnight(t.wHour, t.wMinute, t.wSecond, t.wMilliseconds);
        let hwnd = self.w.window.get();
        self.timer
            .set(!hwnd.is_null() && unsafe { SetTimer(hwnd, DATE_TIMER, delay, None) } != 0);
        if changed {
            self.repaint();
        }
        self.timer.get()
    }
    fn apply(&self, action: impl FnOnce() -> Option<bool>) -> Option<bool> {
        if self.busy() {
            return None;
        }
        self.applying.set(true);
        let result = action();
        self.applying.set(false);
        result
    }
    fn event(&self, hwnd: HWND, msg: u32, w: usize, l: isize) -> Option<isize> {
        if self.stopped.get() {
            return None;
        }
        let input = self.h.input?;
        let ctx = self.h.ctx;
        match msg {
            WM_TIMER if w != DATE_TIMER => return None,
            WM_TIMECHANGE | WM_SETTINGCHANGE | WM_POWERBROADCAST | WM_TIMER => {
                if self.timer.get() && !self.check_date() {
                    self.model.error(false);
                    self.notify(false);
                }
                return Some(isize::from(msg == WM_POWERBROADCAST));
            }
            WM_KILLFOCUS => {
                self.focused.set(-1);
                input(ctx, 1, -1, 0., 0.);
                self.repaint();
            }
            WM_LBUTTONDOWN | WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                let mut p = POINT {
                    x: l as i16 as i32,
                    y: (l >> 16) as i16 as i32,
                };
                if msg != WM_LBUTTONDOWN {
                    unsafe {
                        ScreenToClient(hwnd, &mut p);
                    }
                }
                let dpi = unsafe { GetDpiForWindow(hwnd) };
                let scale = 96. / if dpi == 0 { 96. } else { dpi as f32 };
                let row = input(ctx, 0, 0, p.x as f32 * scale, p.y as f32 * scale);
                if row < 0 {
                    return None;
                }
                if msg == WM_LBUTTONDOWN {
                    self.focused.set(row);
                    input(ctx, 1, row, 0., 0.);
                    unsafe {
                        SetFocus(hwnd);
                    }
                    self.repaint();
                } else if let Some((delta, _)) = panel::scroll(msg, 0, (w >> 16) as i16 as i32)
                    && input(ctx, 2, row, delta, 0.) != 0
                {
                    self.repaint();
                }
            }
            WM_KEYDOWN if self.focused.get() >= 0 => {
                let (delta, absolute) = panel::scroll(msg, w as u32, 0)?;
                if input(
                    ctx,
                    2,
                    self.focused.get(),
                    delta,
                    if absolute { 1. } else { 0. },
                ) != 0
                {
                    self.repaint();
                }
            }
            _ => return None,
        }
        Some(0)
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lens_panel_new(
    window: *const Widget,
    h: Callbacks,
    path: PathArg,
    store: Store,
) -> *const Session {
    let w = unsafe { window::keep(window) };
    let performance = h.date.is_none();
    let model = Model::new(performance, path, store, w.h.limits);
    Rc::into_raw(Rc::new(Session {
        h,
        w,
        model,
        perf: performance.then(Sampler::new),
        focused: Cell::new(-1),
        timer: Cell::default(),
        stopped: Cell::default(),
        applying: Cell::default(),
    }))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_panel_drop(ptr: *const Session) {
    unsafe { Rc::from_raw(ptr) }.shutdown();
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_panel_shutdown(ptr: *const Session) {
    unsafe { window::keep(ptr) }.shutdown();
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_panel_restore(ptr: *const Session) -> bool {
    let s = unsafe { window::keep(ptr) };
    s.apply(|| {
        let ok = s.run(s.model.window());
        if !ok {
            let layer = s.failed();
            s.stop_runtime();
            s.model.error(layer);
        }
        Some(ok)
    })
    .unwrap_or(false)
}
#[unsafe(no_mangle)]
extern "C" fn lens_panel_running(s: &Session) -> bool {
    s.running()
}
#[unsafe(no_mangle)]
extern "C" fn lens_panel_busy(s: &Session) -> bool {
    s.busy()
}
#[unsafe(no_mangle)]
extern "C" fn lens_panel_snapshot(s: &Session) -> Preferences {
    s.model.window()
}
#[unsafe(no_mangle)]
extern "C" fn lens_panel_look(s: &Session) -> Look {
    s.model.look()
}
#[unsafe(no_mangle)]
extern "C" fn lens_panel_state(s: &Session, out: Reply) {
    out.send(&s.state(None));
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_panel_page(ptr: *const Session, id: i32, out: Reply) -> bool {
    let s = unsafe { window::keep(ptr) };
    if s.busy() {
        return false;
    }
    if id == READY {
        out.send(&s.state(None));
        return true;
    }
    let Some(ok) = s.apply(|| s.model.page(&*s, id)) else {
        return false;
    };
    out.send(&s.state(Some(ok)));
    true
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_panel_color(ptr: *const Session, rgb: u32, alpha: u8, out: Reply) {
    let s = unsafe { window::keep(ptr) };
    let saved = s.apply(|| Some(s.model.color(&*s, rgb, alpha)));
    out.send(&s.state(saved));
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_panel_action(ptr: *const Session, id: i32, bounds: &Preferences) {
    let s = unsafe { window::keep(ptr) };
    if s.busy() {
        return;
    }
    let material = s.model.material(id);
    if (id == Action::Create as i32 || id == Action::Settings as i32 || material != 0)
        && (s.h.request)(s.h.ctx, id, material, s.w.window.get())
    {
        return;
    }
    if let Some(ok) = s.apply(|| s.model.native(&*s, id, bounds)) {
        s.notify(!ok);
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_panel_menu(ptr: *const Session, id: u32) {
    let s = unsafe { window::keep(ptr) };
    if let Some(ok) = s.apply(|| s.model.menu(&*s, id)) {
        s.notify(!ok);
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_panel_changed(ptr: *const Session) {
    let s = unsafe { window::keep(ptr) };
    if !s.busy() {
        s.notify(false);
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_panel_event(
    ptr: *const Session,
    hwnd: HWND,
    msg: u32,
    w: usize,
    l: isize,
    result: &mut isize,
) -> bool {
    let s = unsafe { window::keep(ptr) };
    let Some(r) = s.event(hwnd, msg, w, l) else {
        return false;
    };
    *result = r;
    true
}
#[unsafe(no_mangle)]
extern "C" fn lens_panel_visible(s: &Session, visible: bool) {
    if let Some(p) = &s.perf {
        lens_monitor_set_active(&p.monitor, visible);
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_panel_sample(s: &Session, out: &mut Timed, failed: &mut bool) -> bool {
    let Some(p) = &s.perf else { return false };
    *failed = p.failed.get();
    let Some(sample) = p.sample.get() else {
        return false;
    };
    *out = sample;
    true
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_panel_update(ptr: *const Session) {
    let s = unsafe { window::keep(ptr) };
    let Some(p) = &s.perf else { return };
    p.target.pending.store(false, Ordering::Release);
    if s.stopped.get() || !s.w.content_visible() {
        return;
    }
    let value = p.monitor.latest();
    p.sample.set(value);
    let changed = p.failed.replace(value.is_none()) != value.is_none();
    s.repaint();
    if changed {
        s.notify(false);
    }
}

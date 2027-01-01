//! Session lifetime, timer, worker delivery and input for the two panel windows.
//! Only the UI thread touches the model and the window. The sampler holds a
//! pointer to the separate atomic mailbox until stop() has joined its worker.
use super::*;
use crate::performance::{Monitor, Timed, lens_monitor_running};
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
/// The session owns the widget. Keep only a weak back-reference, and drop
/// the borrow before dispatch: a callback can destroy the owning panel or
/// re-enter the same window synchronously.
pub(super) struct Link<T>(RefCell<Weak<T>>);
impl<T> Default for Link<T> {
    fn default() -> Self {
        Self(RefCell::default())
    }
}
impl<T> Link<T> {
    fn bind(&self, session: &Rc<T>) {
        self.0.replace(Rc::downgrade(session));
    }
    fn unbind(&self, session: &T) {
        if std::ptr::eq(self.0.borrow().as_ptr(), session) {
            self.0.replace(Weak::new());
        }
    }
    pub(super) fn route<R>(&self, direct: impl FnOnce(&T) -> R, other: impl FnOnce() -> R) -> R {
        let session = self.0.borrow().upgrade();
        match session {
            Some(session) => direct(&session),
            None => other(),
        }
    }
}

pub(super) struct Session {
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
            self.w.panel.unbind(self);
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
    pub(super) fn event(&self, hwnd: HWND, msg: u32, w: usize, l: isize) -> Option<isize> {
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
    let session = Rc::new(Session {
        h,
        w,
        model,
        perf: performance.then(Sampler::new),
        focused: Cell::new(-1),
        timer: Cell::default(),
        stopped: Cell::default(),
        applying: Cell::default(),
    });
    session.w.panel.bind(&session);
    Rc::into_raw(session)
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
extern "C" fn lens_panel_sample(s: &Session, out: &mut Timed, failed: &mut bool) -> bool {
    let Some(p) = &s.perf else { return false };
    *failed = p.failed.get();
    let Some(sample) = p.sample.get() else {
        return false;
    };
    *out = sample;
    true
}

impl Session {
    pub(super) fn action(&self, action: Action, bounds: &Preferences) {
        if self.busy() {
            return;
        }
        let id = action as i32;
        let material = self.model.material(id);
        if (matches!(action, Action::Create | Action::Settings) || material != 0)
            && (self.h.request)(self.h.ctx, id, material, self.w.window.get())
        {
            return;
        }
        if let Some(ok) = self.apply(|| self.model.native(self, id, bounds)) {
            self.notify(!ok);
        }
    }
    pub(super) fn menu(&self, id: u32) {
        if let Some(ok) = self.apply(|| self.model.menu(self, id)) {
            self.notify(!ok);
        }
    }
    pub(super) fn changed(&self) {
        if !self.busy() {
            self.notify(false);
        }
    }
    pub(super) fn visible(&self, state: Visibility) {
        if let Some(p) = &self.perf {
            p.monitor
                .set_activity(state == Visibility::Visible, state == Visibility::Paused);
        }
    }
    pub(super) fn update(&self) {
        let Some(p) = &self.perf else { return };
        p.target.pending.store(false, Ordering::Release);
        if self.stopped.get() || !self.w.content_visible() {
            return;
        }
        let value = p.monitor.latest();
        p.sample.set(value);
        let changed = p.failed.replace(value.is_none()) != value.is_none();
        self.repaint();
        if changed {
            self.notify(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unbound_widgets_use_the_existing_host_and_panel_owners_are_not_retained() {
        let link = Link::default();
        let route = || link.route(|id| *id, || 0);
        assert_eq!(route(), 0);
        let panel = Rc::new(1);
        link.bind(&panel);
        assert_eq!(route(), 1);
        assert_eq!(Rc::strong_count(&panel), 1);
        drop(panel);
        assert_eq!(route(), 0);
        let second = Rc::new(2);
        link.bind(&second);
        assert_eq!(route(), 2);
        link.unbind(&second);
        assert_eq!(route(), 0);
    }

    #[test]
    fn destroying_or_replacing_a_panel_during_a_callback_is_reentrant() {
        let link = Link::default();
        let old = Rc::new(42);
        let new = Rc::new(99);
        link.bind(&old);
        link.route(
            |session| {
                drop(old);
                link.unbind(session);
                assert_eq!(link.route(|id| *id, || 0), 0);
                link.bind(&new);
                // Stale cleanup cannot detach the replacement.
                link.unbind(session);
                assert_eq!(link.route(|id| *id, || 0), 99);
                assert_eq!(*session, 42);
            },
            || panic!("attached panel skipped"),
        );
        assert_eq!(link.route(|id| *id, || 0), 99);
    }
}

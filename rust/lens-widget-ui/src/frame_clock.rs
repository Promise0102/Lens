//! One compositor clock per animated surface. Only the worker owns DXGI;
//! it never calls an owner pointer or keeps a borrowed HWND across callbacks.
use std::{
    ffi::c_void,
    ptr::null_mut,
    sync::{
        Arc, Condvar, Mutex, OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};
use windows::{
    Win32::Graphics::Dxgi::{IDXGIFactory1, IDXGIOutput},
    core::{GUID, HRESULT, Interface, w},
};
use windows_sys::Win32::{
    Foundation::{FreeLibrary, HMODULE, HWND},
    Graphics::{Dwm::DwmFlush, Gdi::*},
    System::{LibraryLoader::*, Performance::*, SystemInformation::GetTickCount64},
    UI::WindowsAndMessaging::PostMessageW,
};

fn counter() -> i64 {
    let mut n = 0;
    unsafe {
        QueryPerformanceCounter(&mut n);
    }
    n
}
fn frequency() -> i64 {
    static HZ: OnceLock<i64> = OnceLock::new();
    *HZ.get_or_init(|| {
        let mut n = 0;
        unsafe {
            QueryPerformanceFrequency(&mut n);
        }
        n.max(1)
    })
}

fn monitor(window: usize) -> usize {
    unsafe { MonitorFromWindow(window as HWND, MONITOR_DEFAULTTOPRIMARY) as usize }
}
fn mode(screen: usize) -> u32 {
    let mut monitor = MONITORINFOEXW::default();
    monitor.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    let mut mode = DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    unsafe {
        if GetMonitorInfoW(screen as _, &mut monitor.monitorInfo) != 0
            && EnumDisplaySettingsW(monitor.szDevice.as_ptr(), ENUM_CURRENT_SETTINGS, &mut mode)
                != 0
        {
            return mode.dmDisplayFrequency;
        }
    }
    0
}

#[derive(Default, Copy, Clone)]
struct Refresh {
    screen: usize,
    period: i64,
    retry: u64,
}
impl Refresh {
    // Do not query the display driver on every frame. Hot plug and resume may
    // temporarily fail enumeration, so a 60 Hz fallback expires in one second.
    fn update(&mut self, screen: usize, tick: u64, hz: i64, read: impl FnOnce(usize) -> u32) {
        if self.screen == screen && self.period > 0 && (self.retry == 0 || tick < self.retry) {
            return;
        }
        let rate = read(screen);
        self.screen = screen;
        self.period = (hz / if rate > 1 { rate as i64 } else { 60 }).max(1);
        self.retry = if rate > 1 {
            0
        } else {
            tick.saturating_add(1000)
        };
    }
    fn deadline(self, now: i64, sample: Sample) -> i64 {
        let last = if sample.screen == self.screen {
            sample.qpc
        } else {
            0
        };
        lens_core::island::lens_island_next_refresh(now, self.period, last)
    }
}

// Load DXGI on the first frame only. Keep the module loaded until both
// windows-rs COM interfaces have released their final references.
#[derive(Default)]
struct Outputs {
    module: HMODULE,
    factory: Option<IDXGIFactory1>,
    output: Option<IDXGIOutput>,
    screen: usize,
}
impl Drop for Outputs {
    fn drop(&mut self) {
        self.output = None;
        self.factory = None;
        if !self.module.is_null() {
            unsafe {
                FreeLibrary(self.module);
            }
        }
    }
}
impl Outputs {
    fn create_factory(&mut self) -> Option<IDXGIFactory1> {
        type Create = unsafe extern "system" fn(*const GUID, *mut *mut c_void) -> HRESULT;
        unsafe {
            if self.module.is_null() {
                self.module = LoadLibraryExW(
                    w!("dxgi.dll").as_ptr(),
                    null_mut(),
                    LOAD_LIBRARY_SEARCH_SYSTEM32,
                );
                if self.module.is_null() {
                    return None;
                }
            }
            let procedure = GetProcAddress(self.module, c"CreateDXGIFactory1".as_ptr().cast())?;
            let create: Create = std::mem::transmute(procedure);
            let mut raw = null_mut();
            if create(&IDXGIFactory1::IID, &mut raw).is_ok() && !raw.is_null() {
                Some(IDXGIFactory1::from_raw(raw))
            } else {
                None
            }
        }
    }
    fn select(&mut self, screen: usize) -> Option<IDXGIOutput> {
        if self.factory.is_none() {
            self.factory = self.create_factory();
        }
        let factory = self.factory.as_ref()?;
        unsafe {
            for a in 0.. {
                let Ok(adapter) = factory.EnumAdapters1(a) else {
                    break;
                };
                for o in 0.. {
                    let Ok(output) = adapter.EnumOutputs(o) else {
                        break;
                    };
                    if output
                        .GetDesc()
                        .is_ok_and(|d| d.Monitor.0 as usize == screen)
                    {
                        return Some(output);
                    }
                }
            }
        }
        None
    }
    fn wait(&mut self, window: usize) -> Sample {
        let screen = monitor(window);
        if self
            .factory
            .as_ref()
            .is_some_and(|f| unsafe { !f.IsCurrent().as_bool() })
        {
            self.output = None;
            self.factory = None;
        }
        if self.output.is_none() || screen != self.screen {
            self.output = self.select(screen);
            self.screen = screen;
        }
        if self
            .output
            .as_ref()
            .is_some_and(|o| unsafe { o.WaitForVBlank().is_ok() })
        {
            return Sample {
                screen,
                qpc: counter(),
            };
        }
        self.output = None;
        if unsafe { DwmFlush() } < 0 {
            thread::sleep(Duration::from_millis(8))
        }
        // A DWM composition on a faster display is not this display's vblank.
        Sample::default()
    }
}

#[derive(Clone, Copy, Default)]
struct Sample {
    screen: usize,
    qpc: i64,
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct Target {
    window: usize,
    message: u32,
    generation: usize,
}
fn ticket() -> usize {
    // Process-wide to distinguish recycled HWNDs owned by a new clock.
    static SERIAL: AtomicUsize = AtomicUsize::new(1);
    loop {
        let id = SERIAL.fetch_add(1, Ordering::Relaxed);
        if id != 0 {
            return id;
        }
    }
}
#[derive(Default)]
struct Queue {
    target: Option<Target>,
    pending: usize,
    sample: Sample,
    quit: bool,
}
impl Queue {
    fn retarget(&mut self, target: Option<Target>) {
        self.target = target;
        self.pending = 0;
        self.sample = Sample::default();
    }
    fn deliver(&mut self, target: Target, sample: Sample, post: impl FnOnce(usize) -> bool) {
        if self.quit || self.target != Some(target) {
            return;
        }
        self.sample = sample;
        if self.pending == 0 {
            let id = ticket();
            if post(id) {
                self.pending = id;
            }
        }
    }
    fn consume(&mut self, stamp: usize) -> bool {
        if self.pending == 0 || (stamp != 0 && stamp != self.pending) {
            return false;
        }
        self.pending = 0;
        true
    }
}
#[derive(Default)]
struct Control {
    queue: Mutex<Queue>,
    wake: Condvar,
}
impl Control {
    fn run(
        &self,
        mut wait: impl FnMut(usize) -> Sample,
        mut post: impl FnMut(Target, usize) -> bool,
    ) {
        let mut q = self.queue.lock().unwrap();
        loop {
            while !q.quit && q.target.is_none() {
                q = self.wake.wait(q).unwrap();
            }
            if q.quit {
                return;
            }
            let target = q.target.unwrap();
            drop(q);
            let sample = wait(target.window);
            q = self.queue.lock().unwrap();
            // PostMessage is asynchronous. Serialize just this final check and
            // post with Pause; never hold the queue during DXGI or DwmFlush.
            q.deliver(target, sample, |id| post(target, id));
        }
    }
}
#[derive(Default)]
struct Clock {
    control: Arc<Control>,
    worker: Option<JoinHandle<()>>,
    refresh: Refresh,
}
impl Clock {
    fn start(&mut self, window: usize, message: u32) -> bool {
        if self.worker.is_none() {
            let control = self.control.clone();
            self.worker = thread::Builder::new()
                .spawn(move || {
                    let mut outputs = Outputs::default();
                    control.run(
                        |w| outputs.wait(w),
                        |target, id| unsafe {
                            PostMessageW(target.window as HWND, target.message, 0, id as isize) != 0
                        },
                    );
                })
                .ok();
            if self.worker.is_none() {
                return false;
            }
        }
        self.control.queue.lock().unwrap().retarget(Some(Target {
            window,
            message,
            generation: ticket(),
        }));
        self.control.wake.notify_one();
        true
    }
}
impl Drop for Clock {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            {
                let mut q = self.control.queue.lock().unwrap();
                q.quit = true;
                q.retarget(None);
            }
            self.control.wake.notify_one();
            let _ = worker.join();
        }
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_frame_new() -> *mut Clock {
    Box::into_raw(Box::default())
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_frame_drop(p: *mut Clock) {
    drop(unsafe { Box::from_raw(p) })
}
#[unsafe(no_mangle)]
extern "C" fn lens_frame_start(clock: &mut Clock, window: HWND, message: u32) -> bool {
    clock.start(window as usize, message)
}
#[unsafe(no_mangle)]
extern "C" fn lens_frame_pause(clock: &Clock) {
    clock.control.queue.lock().unwrap().retarget(None);
}
#[unsafe(no_mangle)]
extern "C" fn lens_frame_consume(clock: &Clock, stamp: usize) -> bool {
    clock.control.queue.lock().unwrap().consume(stamp)
}
#[unsafe(no_mangle)]
extern "C" fn lens_frame_running(clock: &Clock) -> bool {
    clock.control.queue.lock().unwrap().target.is_some()
}
#[unsafe(no_mangle)]
extern "C" fn lens_frame_invalidate(clock: &mut Clock) {
    clock.refresh = Refresh::default();
    clock.control.queue.lock().unwrap().sample = Sample::default();
}
#[repr(C)]
struct Deadline {
    at: i64,
    frequency: i64,
}
#[unsafe(no_mangle)]
extern "C" fn lens_frame_deadline(clock: &mut Clock, window: HWND) -> Deadline {
    let now = counter();
    let hz = frequency();
    clock.refresh.update(
        monitor(window as usize),
        unsafe { GetTickCount64() },
        hz,
        mode,
    );
    let sample = clock.control.queue.lock().unwrap().sample;
    Deadline {
        at: clock.refresh.deadline(now, sample),
        frequency: hz,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn target(window: usize) -> Target {
        Target {
            window,
            message: 42,
            generation: ticket(),
        }
    }
    fn sample(screen: usize, qpc: i64) -> Sample {
        Sample { screen, qpc }
    }

    #[test]
    fn monitor_switch_unplug_resume_and_independent_fallback() {
        let mut r = Refresh::default();
        r.update(1, 10, 18000, |_| 180);
        assert_eq!(r.deadline(1090, sample(1, 1000)), 1100);
        r.update(1, 11, 18000, |_| panic!("driver queried on a cached frame"));
        r.update(2, 12, 18000, |_| 100);
        assert_eq!(r.deadline(1090, sample(1, 1000)), 1270);
        assert_eq!(r.deadline(1090, sample(2, 1000)), 1180);
        r.update(3, 20, 18000, |_| 1);
        assert_eq!(r.period, 300);
        r.update(3, 1019, 18000, |_| panic!("early retry"));
        r.update(3, 1020, 18000, |_| 120);
        assert_eq!(r.deadline(1090, sample(3, 1000)), 1150);
        // Waking after sleep, or using DwmFlush, must not align to old vblank.
        assert_eq!(r.deadline(9_000_001, sample(3, 1000)), 9_000_151);
        assert_eq!(r.deadline(1090, Sample::default()), 1240);
        r = Refresh::default();
        r.update(3, 1021, 18000, |_| 90);
        assert_eq!(r.period, 200);
    }
    #[test]
    fn pending_frame_coalesces_retries_and_ignores_old_callbacks() {
        let mut q = Queue::default();
        let old = target(1);
        q.retarget(Some(old));
        q.deliver(old, sample(2, 50), |_| false);
        assert_eq!(q.pending, 0);
        q.deliver(old, sample(2, 55), |_| true);
        let first = q.pending;
        assert_ne!(first, 0);
        q.deliver(old, sample(2, 60), |_| panic!("duplicate"));
        assert_eq!(q.sample.qpc, 60);
        assert!(q.consume(first));
        q.deliver(old, sample(2, 70), |_| true);
        let second = q.pending;
        assert!(!q.consume(first));
        q.retarget(None);
        assert!(!q.consume(second));
        let new = target(1);
        q.retarget(Some(new));
        q.deliver(old, sample(2, 80), |_| panic!("stale generation"));
        assert_eq!(q.sample.qpc, 0);
        q.deliver(new, sample(4, 100), |_| true);
        assert!(!q.consume(second));
        assert!(q.consume(q.pending));
    }

    #[test]
    fn worker_retarget_during_wait_callback_restart_idle_and_drop() {
        use std::sync::mpsc::channel;
        let (waiting, frames) = channel();
        let (tick, proceed) = channel();
        let (posted, messages) = channel();
        let mut clock = Clock::default();
        let control = clock.control.clone();
        let timeout = Duration::from_secs(2);
        clock.worker = Some(thread::spawn(move || {
            control.run(
                |window| {
                    waiting.send(window).unwrap();
                    proceed.recv_timeout(timeout).unwrap();
                    sample(window, 40)
                },
                |t, id| posted.send((t.window, id)).is_ok(),
            )
        }));
        assert!(!lens_frame_running(&clock));
        assert!(clock.start(11, 42));
        assert_eq!(frames.recv_timeout(timeout).unwrap(), 11);
        assert!(clock.start(12, 42)); // Retarget during the first wait.
        tick.send(()).unwrap();
        assert_eq!(frames.recv_timeout(timeout).unwrap(), 12);
        assert!(messages.try_recv().is_err());
        tick.send(()).unwrap();
        let (window, old) = messages.recv_timeout(timeout).unwrap();
        assert_eq!(window, 12);
        assert_eq!(frames.recv_timeout(timeout).unwrap(), 12);
        // Simulate the UI dispatch pausing and restarting the same HWND.
        assert!(lens_frame_consume(&clock, old));
        lens_frame_pause(&clock);
        assert!(!lens_frame_running(&clock));
        assert!(clock.start(12, 42));
        tick.send(()).unwrap();
        assert_eq!(frames.recv_timeout(timeout).unwrap(), 12);
        tick.send(()).unwrap();
        let (_, new) = messages.recv_timeout(timeout).unwrap();
        assert!(!lens_frame_consume(&clock, old));
        assert!(lens_frame_consume(&clock, new));
        assert_eq!(frames.recv_timeout(timeout).unwrap(), 12);
        lens_frame_pause(&clock);
        tick.send(()).unwrap();
        assert!(frames.recv_timeout(Duration::from_millis(10)).is_err());
        assert!(clock.start(14, 42));
        assert_eq!(frames.recv_timeout(timeout).unwrap(), 14);
        tick.send(()).unwrap();
        let (_, final_frame) = messages.recv_timeout(timeout).unwrap();
        assert_eq!(frames.recv_timeout(timeout).unwrap(), 14);
        assert!(lens_frame_consume(&clock, final_frame));
        // Destroy from the frame handler while a later vblank is in flight.
        let state = clock.control.clone();
        let delayed = thread::spawn(move || {
            while !state.queue.lock().unwrap().quit {
                thread::yield_now();
            }
            tick.send(()).unwrap();
        });
        drop(clock);
        delayed.join().unwrap();
        assert!(messages.try_recv().is_err());
    }
}

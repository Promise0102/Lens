//! Multiple visible widgets and the island share one set of counters. Each
//! subscription has its own wake and stop gate, with synchronous teardown.
use lens_core::widgets::performance::{Baseline, Snapshot, gpu_usage};
use std::{
    ffi::c_void,
    sync::{Arc, Condvar, Mutex, MutexGuard, Weak},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
mod sampler;
use sampler::{Reading, Sampler};

const PERIOD: Duration = Duration::from_secs(1);

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Timed {
    pub(crate) sample: Snapshot,
    pub(crate) millis: u64,
}

#[derive(Default)]
struct Cache {
    sampler: Sampler,
    previous: Option<Baseline>,
    latest: Option<Timed>,
    next: Option<Instant>,
}
impl Cache {
    fn read(&mut self, now: Instant, sample: impl FnOnce(&mut Sampler) -> Reading) -> Timed {
        if let Some(latest) = self.latest
            && self.next.is_some_and(|t| now < t)
        {
            return latest;
        }
        let r = sample(&mut self.sampler);
        let gpu = r.engines.as_ref().map(|g| gpu_usage(g.entries()));
        let value = Timed {
            sample: r
                .baseline
                .snapshot(self.previous.as_ref(), r.memory, r.available, gpu),
            millis: r.baseline.millis,
        };
        self.previous = Some(r.baseline);
        self.latest = Some(value);
        self.next = Some(now + PERIOD);
        value
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
fn acquire() -> Arc<Mutex<Cache>> {
    static LIVE: Mutex<Weak<Mutex<Cache>>> = Mutex::new(Weak::new());
    let mut weak = lock(&LIVE);
    if let Some(live) = weak.upgrade() {
        return live;
    }
    let live = Arc::new(Mutex::new(Cache::default()));
    *weak = Arc::downgrade(&live);
    live
}

struct State {
    active: bool,
    stopped: bool,
    latest: Option<Timed>,
}
impl State {
    fn publish(&mut self, value: Timed, resumed: bool) -> bool {
        if self.stopped || !self.active {
            return false;
        }
        // A fresh sampler needs two reads to compute CPU. Keep the previous
        // good frame for the first resumed read only, not on later failures.
        if !(resumed
            && !value.sample.cpu.is_finite()
            && self.latest.is_some_and(|p| p.sample.cpu.is_finite()))
        {
            self.latest = Some(value);
        }
        true
    }
}
struct Worker {
    state: Mutex<State>,
    wake: Condvar,
    owner: usize,
    notify: extern "C" fn(*mut c_void),
}
impl Worker {
    fn run(&self) {
        let mut source = None;
        loop {
            let mut state = lock(&self.state);
            if !state.active {
                source = None;
                state = self
                    .wake
                    .wait_while(state, |s| !s.active && !s.stopped)
                    .unwrap_or_else(|e| e.into_inner());
            }
            if state.stopped {
                return;
            }
            drop(state);
            let deadline = Instant::now() + PERIOD;
            let resumed = source.is_none();
            let cache = source.get_or_insert_with(acquire);
            let value = lock(cache).read(Instant::now(), Sampler::read);
            if lock(&self.state).publish(value, resumed) {
                // No mutex spans user code. The C++ callback only posts to
                // the UI; its lifetime ends after this worker has joined.
                (self.notify)(self.owner as *mut c_void);
            }
            let state = lock(&self.state);
            let wait = deadline.saturating_duration_since(Instant::now());
            let (state, _) = self
                .wake
                .wait_timeout_while(state, wait, |s| !s.stopped && s.active)
                .unwrap_or_else(|e| e.into_inner());
            if state.stopped {
                return;
            }
        }
    }
}
pub(crate) struct Monitor {
    worker: Arc<Worker>,
    handle: Mutex<Option<JoinHandle<()>>>,
}
impl Monitor {
    pub(crate) fn latest(&self) -> Option<Timed> {
        lock(&self.worker.state).latest
    }

    pub(crate) fn new(owner: *mut c_void, notify: extern "C" fn(*mut c_void)) -> Self {
        Self {
            worker: Arc::new(Worker {
                state: Mutex::new(State {
                    active: true,
                    stopped: true,
                    latest: None,
                }),
                wake: Condvar::new(),
                owner: owner as usize,
                notify,
            }),
            handle: Mutex::new(None),
        }
    }
    pub(crate) fn start(&self) -> bool {
        let mut handle = lock(&self.handle);
        if handle.is_some() {
            return true;
        }
        let worker = Arc::clone(&self.worker);
        lock(&worker.state).stopped = false;
        match thread::Builder::new()
            .name("Lens counters".into())
            .spawn(move || worker.run())
        {
            Ok(task) => {
                *handle = Some(task);
                true
            }
            Err(_) => {
                lock(&self.worker.state).stopped = true;
                false
            }
        }
    }
    pub(crate) fn stop(&self) {
        let mut handle = lock(&self.handle);
        {
            let mut state = lock(&self.worker.state);
            state.stopped = true;
            state.latest = None;
        }
        self.worker.wake.notify_all();
        if let Some(task) = handle.take() {
            let _ = task.join();
        }
    }
}
impl Drop for Monitor {
    fn drop(&mut self) {
        self.stop();
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_monitor_new(
    owner: *mut c_void,
    notify: extern "C" fn(*mut c_void),
) -> *mut Monitor {
    Box::into_raw(Box::new(Monitor::new(owner, notify)))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_monitor_drop(ptr: *mut Monitor) {
    if !ptr.is_null() {
        unsafe { drop(Box::from_raw(ptr)) }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_monitor_start(m: &Monitor) -> bool {
    m.start()
}
#[unsafe(no_mangle)]
extern "C" fn lens_monitor_stop(m: &Monitor) {
    m.stop()
}
#[unsafe(no_mangle)]
pub(crate) extern "C" fn lens_monitor_set_active(m: &Monitor, active: bool) {
    lock(&m.worker.state).active = active;
    m.worker.wake.notify_all();
}
#[unsafe(no_mangle)]
pub(crate) extern "C" fn lens_monitor_running(m: &Monitor) -> bool {
    !lock(&m.worker.state).stopped
}
#[unsafe(no_mangle)]
pub(crate) extern "C" fn lens_monitor_latest(m: &Monitor, out: &mut Timed) -> bool {
    let Some(latest) = lock(&m.worker.state).latest else {
        return false;
    };
    *out = latest;
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(n: u64) -> Reading {
        Reading {
            baseline: Baseline {
                millis: n,
                idle: n,
                total: 2 * n,
                processors: 2,
                network: None,
            },
            memory: 256,
            available: 128,
            engines: None,
        }
    }
    #[test]
    fn shared_cache_avoids_double_reads_and_drops_expired_lease() {
        let left = acquire();
        let right = acquire();
        assert!(Arc::ptr_eq(&left, &right));
        let weak = Arc::downgrade(&left);
        let t = Instant::now();
        assert!(lock(&left).read(t, |_| sample(12)).sample.cpu.is_nan());
        assert_eq!(
            lock(&right)
                .read(t + PERIOD / 2, |_| panic!("duplicate sample"))
                .millis,
            12
        );
        let next = lock(&right).read(t + PERIOD, |_| sample(20));
        assert_eq!(next.sample.cpu, 50.);
        drop((left, right));
        assert!(weak.upgrade().is_none());
    }
    #[test]
    fn resumed_baseline_keeps_one_frame_and_failed_sources_then_clear_it() {
        let t = Instant::now();
        let mut cache = Cache::default();
        let baseline = cache.read(t, |_| sample(10));
        let valid = cache.read(t + PERIOD, |_| sample(15));
        let mut state = State {
            stopped: false,
            active: true,
            latest: Some(valid),
        };
        assert!(state.publish(baseline, true));
        assert_eq!(state.latest.unwrap().millis, 15);
        assert!(state.publish(baseline, false));
        assert!(state.latest.unwrap().sample.cpu.is_nan());
        state.active = false;
        assert!(!state.publish(valid, true));
        state.active = true;
        state.stopped = true;
        assert!(!state.publish(valid, false));
        assert!(state.latest.unwrap().sample.cpu.is_nan());
    }
}

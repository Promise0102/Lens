//! One cancellable worker per enabled session. The UI owns the join handle.
//! All C++ backend operations except cancellation run on that worker.
use super::*;
use std::hash::{BuildHasher, RandomState};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

#[repr(C)]
struct Host {
    ctx: Ptr,
    open: extern "C" fn(Ptr) -> bool,
    close: extern "C" fn(Ptr),
    now: extern "C" fn(Ptr) -> i64,
    notify: extern "C" fn(Ptr),
    prepare: extern "C" fn(Ptr) -> bool,
    cancel: extern "C" fn(Ptr),
    load: extern "C" fn(Ptr, Str, Output),
    fetch: extern "C" fn(Ptr, Str, bool, Output, &mut i64, &mut bool) -> Error,
}
// SAFETY: ctx is the pinned native adapter that joins this thread before
// destruction. prepare, cancel and close are serialized by the mailbox mutex.
// Only cancel may overlap a fetch; the native token is atomic.
unsafe impl Send for Host {}
unsafe impl Sync for Host {}
#[derive(Default)]
struct Mailbox {
    city: String,
    generation: u64,
    running: bool,
    busy: bool,
    pending: bool,
    refresh: bool,
    status: Status,
    data: Option<Snapshot>,
}
impl Mailbox {
    fn switch(&mut self, city: &str) {
        self.city = city.to_owned();
        self.generation = self.generation.wrapping_add(1);
        self.data = None;
        self.status = Status {
            loading: true,
            ..Status::default()
        };
        self.pending = true;
        self.refresh = false;
    }
    fn trim(&mut self, now: i64) {
        if self
            .data
            .as_ref()
            .is_some_and(|s| !s.usable(&self.city, now))
        {
            self.data = None;
        }
    }
}
struct Shared {
    host: Host,
    mail: Mutex<Mailbox>,
    wake: Condvar,
    interval: i64,
}
fn delay(interval: i64, location_miss: bool, used: &mut bool, retry: i64, now: i64) -> i64 {
    if !location_miss {
        *used = false
    }
    let left = retry.saturating_sub(now).min(DAY);
    if left <= 0 {
        return interval;
    }
    if location_miss && !*used {
        *used = true;
        interval.min(left)
    } else {
        interval.max(left)
    }
}
impl Shared {
    fn run(&self) {
        let h = &self.host;
        if !(h.open)(h.ctx) {
            let mut m = self.mail.lock().unwrap();
            if m.running {
                m.running = false;
                m.status.loading = false;
                m.status.error = Error::Unavailable;
                drop(m);
                (h.notify)(h.ctx);
            }
            return;
        }
        let interval = if self.interval > 0 {
            self.interval
        } else {
            10 * MIN + (RandomState::new().hash_one(0u32) % 60000) as i64
        };
        let mut wait = Duration::ZERO;
        let mut loaded = None;
        let mut used = false;
        loop {
            let (mut m, _) = self
                .wake
                .wait_timeout_while(self.mail.lock().unwrap(), wait, |m| m.running && !m.pending)
                .unwrap();
            if !m.running {
                break;
            }
            if !(h.prepare)(h.ctx) {
                m.status.error = Error::Unavailable;
                m.status.loading = false;
                m.running = false;
                drop(m);
                (h.notify)(h.ctx);
                break;
            }
            let city = m.city.clone();
            let generation = m.generation;
            let refresh = std::mem::take(&mut m.refresh);
            m.pending = false;
            m.busy = true;
            m.status.loading = true;
            m.trim((h.now)(h.ctx));
            drop(m);
            if loaded != Some(generation) {
                let cache = Output::receive(|out| (h.load)(h.ctx, Str::new(&city), out));
                let mut m = self.mail.lock().unwrap();
                if !m.running {
                    break;
                }
                if m.generation != generation {
                    continue;
                }
                m.data = cache.filter(|s| s.usable(&city, (h.now)(h.ctx)));
                loaded = Some(generation);
                used = false;
            }
            (h.notify)(h.ctx);
            let (mut retry, mut failed, mut error) = (0, false, Error::Unavailable);
            let data = Output::receive(|out| {
                error = (h.fetch)(
                    h.ctx,
                    Str::new(&city),
                    refresh,
                    out,
                    &mut retry,
                    &mut failed,
                )
            });
            let mut m = self.mail.lock().unwrap();
            if !m.running {
                break;
            }
            // A backend may complete after being cancelled. Never publish its result.
            if m.generation != generation {
                continue;
            }
            let now = (h.now)(h.ctx);
            if let Some(s) = data.filter(|s| s.usable(&city, now)) {
                m.data = Some(s);
                error = Error::Ok
            } else {
                if error == Error::Ok {
                    error = Error::Unavailable
                }
                if error == Error::Invalid {
                    m.data = None
                }
                m.trim(now);
            }
            m.status = Status {
                error,
                failed,
                loading: false,
            };
            m.busy = false;
            let ms = delay(
                interval,
                city == "auto" && error == Error::Invalid,
                &mut used,
                retry,
                now,
            );
            wait = Duration::from_millis(ms as u64);
            drop(m);
            (h.notify)(h.ctx);
        }
        let _guard = self.mail.lock().unwrap();
        (h.close)(h.ctx);
    }
}
struct Worker {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}
impl Worker {
    fn stop(&mut self) {
        let s = &self.shared;
        {
            let mut m = s.mail.lock().unwrap();
            m.running = false;
            if m.busy {
                (s.host.cancel)(s.host.ctx);
            }
        }
        s.wake.notify_one();
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
        *s.mail.lock().unwrap() = Mailbox::default();
    }
    fn start(&mut self, city: &str, create: bool) -> bool {
        if !valid_city(city) {
            return false;
        }
        {
            let mut m = self.shared.mail.lock().unwrap();
            if m.running {
                if city != m.city {
                    if m.busy {
                        (self.shared.host.cancel)(self.shared.host.ctx);
                    }
                    m.switch(city);
                    self.shared.wake.notify_one();
                }
                return true;
            }
        }
        if !create {
            return false;
        }
        self.stop();
        let shared = self.shared.clone();
        let mut m = self.shared.mail.lock().unwrap();
        m.switch(city);
        m.running = true;
        match thread::Builder::new()
            .name("lens-weather".into())
            .spawn(move || shared.run())
        {
            Ok(handle) => {
                self.thread = Some(handle);
                true
            }
            Err(_) => {
                m.running = false;
                m.status.loading = false;
                m.status.error = Error::Unavailable;
                false
            }
        }
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.stop()
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_worker_new(host: Host, interval: i64) -> *mut Worker {
    let shared = Arc::new(Shared {
        host,
        mail: Mutex::default(),
        wake: Condvar::new(),
        interval,
    });
    Box::into_raw(Box::new(Worker {
        shared,
        thread: None,
    }))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_weather_worker_free(worker: *mut Worker) {
    // SAFETY: weather_worker.cpp returns the unique owned handle exactly once.
    unsafe { drop(Box::from_raw(worker)) }
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_worker_start(worker: &mut Worker, city: Str, create: bool) -> bool {
    city.get().is_some_and(|id| worker.start(id, create))
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_worker_stop(worker: &mut Worker) {
    worker.stop()
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_worker_running(worker: &Worker) -> bool {
    worker.shared.mail.lock().unwrap().running
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_worker_latest(worker: &Worker, out: Output, status: &mut Status) {
    let m = worker.shared.mail.lock().unwrap();
    *status = Status {
        error: m.status.error,
        loading: m.status.loading,
        failed: m.status.failed,
    };
    out.send(m.data.as_ref());
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_worker_refresh(worker: &Worker) {
    let mut m = worker.shared.mail.lock().unwrap();
    if m.running && !m.busy {
        m.pending = true;
        m.refresh = true;
        m.status.loading = true;
        worker.shared.wake.notify_one();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn early_retry_once() {
        let mut used = false;
        assert_eq!(delay(HOUR, true, &mut used, MIN, 0), MIN);
        assert_eq!(delay(HOUR, true, &mut used, MIN, 0), HOUR);
        assert_eq!(delay(HOUR, false, &mut used, 2 * DAY, 0), DAY);
        assert_eq!(delay(HOUR, true, &mut used, MIN, 0), MIN);
    }
}

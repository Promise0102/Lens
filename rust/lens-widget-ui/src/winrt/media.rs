//! Windows system media controls. Queries and commands share a lazy MTA;
//! callers only exchange immutable snapshots with its bounded mailbox.
use super::Apartment;
use state::{Action, Caps, FAST, Record, State, Target};
use std::{
    ffi::c_void,
    sync::{Arc, Condvar, Mutex, MutexGuard, mpsc},
    thread::{self, JoinHandle},
    time::Duration,
};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;

mod position;
mod provider;
mod source;
mod state;
#[cfg(test)]
mod tests;

fn now() -> u64 {
    unsafe { GetTickCount64() }
}
fn millis(ms: u64) -> Duration {
    Duration::from_millis(ms)
}
type Notify = extern "C" fn(usize, u32) -> bool;
// The retained C++ shared_ptr contains only a thread-safe PlaybackWake.
// Operation 2 releases it. No worker or event handler borrows its UI owner.
struct Wake(usize, Notify);
impl Drop for Wake {
    fn drop(&mut self) {
        (self.1)(self.0, 2);
    }
}
#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    event: Condvar,
    port: Mutex<Option<Arc<Wake>>>,
}
impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }
    fn notify(&self, op: u32) -> bool {
        let port = self.port.lock().unwrap().clone();
        port.is_some_and(|p| (p.1)(p.0, op))
    }
    fn playback_changed(&self) {
        if !self.notify(0) {
            return;
        }
        let mut state = self.lock();
        if !state.stop {
            state.changed = true;
            self.event.notify_one();
        }
    }
    fn run(self: &Arc<Self>) {
        let Ok(_apartment) = Apartment::enter() else {
            return;
        };
        let mut manager = None;
        let mut selection = None;
        let mut serial = 0;
        let mut issued = 0;
        loop {
            let mut s = self.lock();
            let interval = if now() < s.fast_until { 100 } else { 1000 };
            (s, _) = self
                .event
                .wait_timeout_while(s, millis(interval), |s| !s.urgent() && !s.changed)
                .unwrap();
            let age = now().saturating_sub(s.latest_at);
            if s.changed && age < 80 {
                (s, _) = self
                    .event
                    .wait_timeout_while(s, millis(80 - age), |s| !s.urgent())
                    .unwrap();
            }
            if s.stop {
                break;
            }
            let changed = std::mem::take(&mut s.changed);
            let tick = now();
            if tick.saturating_sub(s.lyric_at) > 3000 {
                s.netease = None;
                if !s.active(tick) && !s.urgent() {
                    let last = s.requested;
                    s.latest = None;
                    drop(s);
                    // Revocation and final COM releases can invoke other threads.
                    selection = None;
                    manager = None;
                    s = self
                        .event
                        .wait_while(self.lock(), |s| !s.urgent() && s.requested == last)
                        .unwrap();
                    if s.stop {
                        break;
                    }
                }
            }
            let pending = std::mem::take(&mut s.queue);
            let lyrics = pending.is_empty() && std::mem::take(&mut s.lyrics);
            let tick = now();
            let active = !pending.is_empty() || s.active(tick);
            if !active {
                s.latest = None;
            }
            let query = active
                && (changed
                    || !lyrics
                    || tick < s.fast_until
                    || tick.saturating_sub(s.latest_at) >= 750);
            drop(s);
            if !active {
                selection = None;
            }
            if manager.is_none() {
                manager = provider::manager().ok();
            }
            if lyrics {
                let sample = manager
                    .as_ref()
                    .and_then(|m| provider::passive(m).ok().flatten());
                self.lock().netease = sample;
            }
            if !query {
                continue;
            }
            if !pending.is_empty() {
                if let (Some(m), Some(held)) = (&manager, &selection) {
                    for request in pending {
                        if self.lock().stop {
                            return;
                        }
                        let _ = provider::dispatch(m, held, serial, &request, self);
                        if matches!(request.action, Action::Playing(_)) {
                            issued = request.revision;
                        }
                    }
                }
                self.lock().fast_until = now().saturating_add(FAST);
            }
            let row = manager
                .as_ref()
                .and_then(|m| provider::select(m, &mut selection, &mut serial, self).ok());
            if row.is_none() {
                selection = None;
                manager = None;
            }
            let mut s = self.lock();
            if s.stop {
                break;
            }
            let changed = s.publish(row.flatten(), now(), issued);
            drop(s);
            if changed {
                self.notify(1);
            }
        }
    }
}
struct Worker(Option<JoinHandle<()>>, mpsc::Receiver<()>);
impl Worker {
    fn ensure(
        slot: &Mutex<Option<Worker>>,
        name: &str,
        run: impl FnOnce() + Send + 'static,
    ) -> Option<()> {
        let mut worker = slot.lock().unwrap();
        if worker
            .as_ref()
            .and_then(|w| w.0.as_ref())
            .is_some_and(|h| !h.is_finished())
        {
            return Some(());
        }
        let (signal, done) = mpsc::channel();
        let handle = thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                run();
                let _ = signal.send(());
            })
            .ok()?;
        *worker = Some(Worker(Some(handle), done));
        Some(())
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        // Only the worker Arc survives a stalled system provider. Neither
        // worker borrows UI objects, timers or the owning client.
        if self.1.recv_timeout(millis(1500)).is_ok() {
            if let Some(handle) = self.0.take() {
                let _ = handle.join();
            }
        }
    }
}
#[derive(Default)]
struct Client {
    worker: Mutex<Option<Worker>>,
    shared: Arc<Shared>,
    position: position::Reader,
}
impl Client {
    fn snapshot(&self, passive: bool) -> Option<Record> {
        let shared = self.shared.clone();
        Worker::ensure(&self.worker, "Lens SMTC", move || shared.run())?;
        let mut s = self.shared.lock();
        let tick = now();
        if passive {
            if s.lyric_at == 0 || tick.saturating_sub(s.lyric_at) >= 350 {
                s.lyric_at = tick;
                s.lyrics = true;
                self.shared.event.notify_one();
            }
            return s.passive(tick);
        }
        if !s.active(tick) {
            s.changed = true;
            self.shared.event.notify_one();
        }
        s.requested = tick;
        let mut row = s.snapshot(tick, true)?;
        drop(s);
        self.position.fill(&mut row);
        Some(row)
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        self.shared.lock().stop = true;
        self.shared.event.notify_all();
        let port = self.shared.port.lock().unwrap().take();
        drop(port);
        self.position.stop();
        self.worker.get_mut().unwrap().take();
    }
}

#[repr(C)]
struct Slice<T> {
    ptr: *const T,
    len: usize,
}
impl<T> From<&[T]> for Slice<T> {
    fn from(value: &[T]) -> Self {
        Self {
            ptr: value.as_ptr(),
            len: value.len(),
        }
    }
}
#[repr(C)]
struct View {
    session: u64,
    id: Slice<u8>,
    app: Slice<u8>,
    art: Slice<u8>,
    title: Slice<u16>,
    artist: Slice<u16>,
    position: f64,
    duration: f64,
    caps: Caps,
    playing: bool,
    known: bool,
    can_toggle: bool,
}
type Emit = extern "C" fn(*mut c_void, &View);
fn emit(row: &Record, out: *mut c_void, write: Emit) {
    let t = row.timeline;
    let view = View {
        session: row.target.session,
        id: row.target.id.as_bytes().into(),
        app: row.app.as_bytes().into(),
        art: row.artwork.as_bytes().into(),
        title: row.title.as_ref().into(),
        artist: row.artist.as_ref().into(),
        position: t.position,
        duration: t.duration,
        caps: row.caps,
        playing: row.playing,
        known: t.known,
        can_toggle: row.caps.supports(Action::Playing(!row.playing)),
    };
    write(out, &view);
}

#[unsafe(no_mangle)]
extern "C" fn lens_smtc_new() -> *mut Client {
    Box::into_raw(Box::default())
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_smtc_free(client: *mut Client) {
    if !client.is_null() {
        drop(unsafe { Box::from_raw(client) });
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_smtc_wake(client: &Client, ctx: usize, notify: Notify) {
    let new = (ctx != 0).then(|| Arc::new(Wake(ctx, notify)));
    let old = std::mem::replace(&mut *client.shared.port.lock().unwrap(), new);
    drop(old);
}
#[unsafe(no_mangle)]
extern "C" fn lens_smtc_snapshot(client: &Client, passive: bool, out: *mut c_void, write: Emit) {
    if let Some(row) = client.snapshot(passive) {
        emit(&row, out, write);
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_smtc_source(app: *const u8, len: usize) -> u32 {
    if app.is_null() || len == 0 {
        return 0;
    }
    let Ok(app) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(app, len) }) else {
        return 0;
    };
    u32::from(source::netease(app)) | u32::from(source::lyric_player(app)) << 1
}
unsafe fn target(session: u64, id: *const u8, len: usize) -> Option<Target> {
    if id.is_null() || session == 0 || !(1..=1024).contains(&len) {
        return None;
    }
    let id = std::str::from_utf8(unsafe { std::slice::from_raw_parts(id, len) }).ok()?;
    Some(Target {
        session,
        id: id.into(),
    })
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_smtc_caps(
    client: &Client,
    session: u64,
    id: *const u8,
    len: usize,
) -> Caps {
    let Some(target) = (unsafe { target(session, id, len) }) else {
        return Caps::default();
    };
    client
        .shared
        .lock()
        .fresh(&target, now())
        .map(|row| row.caps)
        .unwrap_or_default()
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_smtc_control(
    client: &Client,
    op: u32,
    session: u64,
    id: *const u8,
    len: usize,
    value: f64,
    out: *mut c_void,
    write: Emit,
) -> bool {
    let action = match op {
        0 => Action::Playing(true),
        1 => Action::Playing(false),
        2 | 6 => Action::Previous,
        3 | 7 => Action::Next,
        4 => Action::Seek(value),
        5 if value.fract() == 0. && (0.0..=2.0).contains(&value) => Action::Repeat(value as i32),
        _ => return false,
    };
    let mut s = client.shared.lock();
    let target = if matches!(op, 6 | 7) {
        s.latest.as_ref().map(|m| m.target.clone())
    } else {
        unsafe { target(session, id, len) }
    };
    let Some(target) = target else {
        return false;
    };
    let tick = now();
    if s.accept(action, target, tick).is_none() {
        return false;
    }
    let snapshot = if op < 2 {
        s.snapshot(tick, false)
    } else {
        None
    };
    drop(s);
    client.shared.event.notify_one();
    if let Some(row) = snapshot {
        emit(&row, out, write);
    }
    true
}

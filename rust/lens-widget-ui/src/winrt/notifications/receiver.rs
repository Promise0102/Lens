//! One lifetime for the receiver, shell attention window, WinRT listener and
//! permitted fallback sources. No UI, WinRT or third-party callouts while
//! holding the shared queue lock except asynchronous cookie-only wakeups.
use super::{Envelope, Host, Poll, Thread, now, pump, utc};
use content::{Notice, Version};
use lens_core::island::notifications::{self as policy, Batch, Options, Seen, events, queue};
use serde_json::json;
use std::{
    collections::{HashMap, VecDeque},
    ffi::{CStr, c_void},
    sync::{Arc, Condvar, Mutex, MutexGuard},
    thread::JoinHandle,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{PostMessageW, PostThreadMessageW},
};

mod brim;
mod content;
mod desktop;
#[cfg(test)]
mod tests;
mod visible;
mod wechat;
mod worker;

#[derive(Default)]
struct Attention {
    timer: events::Attention,
    last: u64,
    placeholder: String,
}
#[derive(Default, PartialEq, Eq, Clone, Copy)]
struct Target {
    hwnd: usize,
    message: u32,
    cookie: usize,
}
#[derive(Clone, Copy)]
enum Origin {
    System,
    Popup,
    Summary,
    Attention,
}
#[derive(Default)]
struct Inbox {
    pending: VecDeque<Notice>,
    posted: bool,
    serial: u64,
    events: queue::Events,
    recent: [events::Recent; 3],
    attention: [Attention; 2],
    wechat: wechat::Updates,
    versions: HashMap<String, Version>,
}
impl Inbox {
    fn clear(&mut self) {
        self.pending.clear();
        self.posted = false;
        self.recent = Default::default();
        self.attention = Default::default();
        self.wechat = Default::default();
        self.versions.clear();
    }
    fn dismiss(&mut self, id: u32) {
        self.pending.retain(|item| {
            !item
                .system_key
                .as_deref()
                .is_some_and(|key| queue::matches_event((item.source, key), id))
        });
        self.wechat.dismiss(id);
        if self.pending.is_empty() {
            self.posted = false
        }
    }
    fn enqueue(&mut self, mut item: Notice, origin: Origin, at: u64) -> bool {
        let channel = match item.source {
            "qq" => 0,
            "wechat" => 1,
            "ai" => 2,
            _ => return false,
        };
        if matches!(origin, Origin::System) {
            item.system_key = Some(item.id.clone());
            item.normalize();
            if !item.title.is_empty() || !item.body.is_empty() {
                if self.versions.len() >= 128 && !self.versions.contains_key(&item.id) {
                    self.versions.clear()
                }
                let Some(label) = self
                    .versions
                    .entry(item.id.clone())
                    .or_default()
                    .update(&item, &mut self.serial)
                else {
                    return false;
                };
                item.id.push_str(&format!(":{label}"));
            }
        }
        if item.source == "wechat" {
            if !self.wechat.merge(&mut item, origin, at) {
                return false;
            }
            let timer = &mut self.attention[channel].timer;
            timer.due = 0;
            if !item.body.is_empty() && !item.placeholder() {
                timer.last_rich = at;
            }
        } else if !events::recent(&mut self.recent[channel], item.hash(), origin as u32, at) {
            return false;
        } else if let Some(slot) = self.attention.get_mut(channel) {
            match events::merge(
                &mut slot.timer,
                at,
                matches!(origin, Origin::Attention) || item.placeholder(),
            ) {
                events::Merge::Drop => return false,
                events::Merge::Save => slot.placeholder.clone_from(&item.id),
                events::Merge::Reuse => item.id = std::mem::take(&mut slot.placeholder),
                events::Merge::Keep => {}
            }
        }
        let plan = queue::push(self.pending.len(), |i| self.pending[i].key(), item.key());
        if let Some(row) = self.pending.get_mut(plan.slot) {
            *row = item
        } else {
            if plan.evict {
                self.pending.pop_front();
            }
            self.pending.push_back(item);
        }
        plan.wake
    }
}

#[derive(Default)]
struct State {
    options: Options,
    generation: u64,
    since: i64,
    stopped: bool,
    done: bool,
    labels: [&'static str; 3],
    realtime: bool,
    summary: bool,
    epoch: u64,
    target: Target,
    inbox: Inbox,
    allowed: bool,
    denied: bool,
    qq_attention: bool,
    requesting: bool,
    dirty: bool,
    thread_id: u32,
    last_flash: u64,
    flash_pid: u32,
    flash_pending: bool,
    log_active: bool,
    retry_log: u64,
    failures: VecDeque<String>,
}
impl State {
    fn disabled() -> Self {
        Self {
            labels: ["disabled"; 3],
            ..Default::default()
        }
    }
    fn configure(&mut self, next: Options, since: i64) {
        self.options = next;
        self.generation = self.generation.wrapping_add(1);
        self.since = since;
        self.inbox.clear();
        queue::events_clear(&mut self.inbox.events, true);
        self.allowed = false;
        self.qq_attention = false;
        self.realtime = false;
        self.summary = false;
        self.labels = policy::starting(&next, false);
        self.clear_flash();
    }
    fn clear_flash(&mut self) {
        self.last_flash = 0;
        self.flash_pid = 0;
        self.flash_pending = false;
    }
    fn current(&self, generation: u64) -> bool {
        !self.stopped && generation == self.generation && self.options.listening()
    }
    fn permit(&self, generation: u64, id: u32) -> bool {
        self.current(generation)
            && self.allowed
            && !self.denied
            && !queue::was_removed(&self.inbox.events, id)
    }
    fn push(&mut self, item: Notice, origin: Origin) {
        if self.inbox.enqueue(item, origin, now()) {
            self.post()
        }
    }
    fn post(&mut self) {
        let Target {
            hwnd,
            message,
            cookie,
        } = self.target;
        if queue::should_post(
            self.stopped,
            self.inbox.pending.len(),
            hwnd != 0,
            message,
            self.inbox.posted,
        ) {
            self.inbox.posted = unsafe { PostMessageW(hwnd as HWND, message, cookie, 0) != 0 }
        }
    }
    fn access(&mut self, code: u32) {
        let denied =
            code == 2 || code == 3 && (self.allowed || self.denied) || code == 4 && self.denied;
        if policy::revoked(self.allowed, self.denied, code == 1, denied) {
            self.epoch = self.epoch.wrapping_add(1);
            self.inbox.clear();
            self.clear_flash();
            self.summary = false;
        }
        self.denied = denied;
        self.allowed = code == 1 && !denied;
        if self.options.ai {
            self.labels[2] = if denied {
                "denied"
            } else if self.allowed {
                "connected"
            } else {
                "access-required"
            }
        }
        if code != 1 {
            queue::events_clear(&mut self.inbox.events, true);
            self.qq_attention = false;
            self.realtime = false;
            if self.options.qq && self.labels[0] != "requesting" {
                self.labels[0] = if denied { "denied" } else { "access-required" }
            }
        }
    }
    fn connection(&mut self, poll: Poll, window: bool) -> bool {
        let next = policy::connection(
            &self.options,
            poll.channel,
            self.allowed,
            self.denied,
            poll.realtime,
            poll.apartment,
            window,
            self.requesting,
        );
        self.realtime = next.realtime;
        self.qq_attention = next.attention;
        self.labels[0] = next.qq;
        if !next.wechat.is_empty() {
            self.labels[1] = next.wechat
        }
        if !next.ai.is_empty() {
            self.labels[2] = next.ai
        }
        if next.clear_qq {
            self.inbox.pending.retain(|n| n.source != "qq");
            if self.inbox.pending.is_empty() {
                self.inbox.posted = false
            }
        }
        next.system
    }
    fn can_request(&self) -> bool {
        !(self.stopped || self.requesting || self.allowed || self.denied)
            && self.options.listening()
    }
    fn stop(&mut self) {
        self.stopped = true;
        self.configure(Options::default(), 0);
        self.target = Target::default();
        self.epoch = 0;
    }
}
type Diagnostic = extern "C" fn(Bytes);
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    packaged: bool,
    log: Diagnostic,
}
impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }
    fn wake(&self) {
        self.changed.notify_all();
        let id = self.lock().thread_id;
        if id != 0 {
            unsafe {
                PostThreadMessageW(id, super::WAKE, 0, 0);
            }
        }
    }
    fn note(&self, text: &str) {
        (self.log)(Bytes::from(text))
    }
}
impl Host for Shared {
    fn gate(&self, generation: u64, id: u32, app: Option<&[u16]>) -> u32 {
        let s = self.lock();
        if !s.current(generation) {
            return 0;
        }
        let Some(app) = app else { return 1 };
        if !s.permit(generation, id) || content::source(s.options, app).is_none() {
            return 1;
        }
        if s.options.preview { 3 } else { 2 }
    }
    fn signal(&self, generation: u64, id: u32, removed: bool) {
        {
            let mut s = self.lock();
            if !s.current(generation) || !s.allowed || s.denied {
                return;
            }
            if removed {
                s.inbox.dismiss(id)
            }
            if queue::signal(&mut s.inbox.events, id, generation, removed) {
                s.dirty = true
            }
        }
        self.wake()
    }
    fn status(&self, generation: u64, code: u32) {
        let mut s = self.lock();
        if s.current(generation) {
            s.access(code)
        }
    }
    fn take(&self, generation: u64) -> Option<Batch> {
        let mut s = self.lock();
        if !s.current(generation) {
            return None;
        }
        queue::events_take(&mut s.inbox.events, generation)
    }
    fn publish(
        &self,
        generation: u64,
        id: u32,
        created: i64,
        app: &[u16],
        seen: &mut Seen,
        toast: Option<&dyn Envelope>,
    ) {
        let source = {
            let s = self.lock();
            if !s.permit(generation, id) {
                return;
            }
            let Some(source) = content::source(s.options, app) else {
                return;
            };
            source
        };
        let mut item = Notice::new(source, format!("{source}:{id}:{created}"));
        if let Some(toast) = toast.filter(|_| desktop::unlocked()) {
            let mut text = content::Content::default();
            let ok = toast
                .content(&mut |line, heading| {
                    text.add(line, heading, false);
                    text.body.len() < content::BODY
                })
                .is_ok();
            if ok && desktop::unlocked() && self.lock().permit(generation, id) {
                let name = match source {
                    "ai" => policy::content::ai_name(app),
                    "qq" => "QQ",
                    _ => "WeChat",
                };
                text.toast(&mut item, app, name);
                item.label_ai(name);
            }
        }
        let mut s = self.lock();
        if s.permit(generation, id)
            && s.options.selected(source)
            && events::seen_add(seen, id, created, true, item.hash())
        {
            s.push(item, Origin::System);
        }
    }
    fn failure(&self, stage: &CStr, code: i32) {
        let detail = format!("stage={} hr=0x{:08X}", stage.to_string_lossy(), code as u32);
        {
            let mut s = self.lock();
            if s.failures.contains(&detail) {
                return;
            }
            if s.failures.len() == 16 {
                s.failures.pop_front();
            }
            s.failures.push_back(detail.clone());
        }
        // Only the fixed stage and HRESULT can leave this worker.
        self.note(&format!("{detail} packaged={}", self.packaged))
    }
    fn log(&self, generation: u64, op: u32) -> bool {
        if op == 0 {
            self.stop_log();
            return false;
        }
        {
            let mut s = self.lock();
            if !s.current(generation) || !s.allowed || s.denied {
                return s.log_active;
            }
            if op == 1 {
                if s.log_active || now() < s.retry_log {
                    return s.log_active;
                }
                s.retry_log = now().saturating_add(60000);
            }
        }
        if op == 1 {
            let id = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
            let active = brim::invoke(json!({"op":"toastStart","thread":id,"wake":super::WAKE}))["running"]
                == true;
            self.lock().log_active = active;
            self.note(if active {
                "BrimDeck push events ready"
            } else {
                "using timed notification snapshots"
            });
            return active;
        }
        let result = brim::invoke(json!({"op":"toastPoll"}));
        if result["running"] != true {
            self.stop_log();
            self.lock().dirty = true;
            return false;
        }
        let mut s = self.lock();
        if !s.current(generation) || !s.allowed || s.denied {
            return s.log_active;
        }
        s.dirty |= result["reconcile"] == true;
        if let Some(rows) = result["items"].as_array() {
            for row in rows {
                let Some(id) = row["id"].as_u64().and_then(|v| u32::try_from(v).ok()) else {
                    continue;
                };
                let app = content::field(row, "app", 512);
                if content::source(s.options, &app).is_some()
                    && queue::brim_event(&mut s.inbox.events, id, generation, &app)
                {
                    s.dirty = true
                }
            }
        }
        s.log_active
    }
}
impl Shared {
    fn stop_log(&self) {
        let active = std::mem::take(&mut self.lock().log_active);
        if active {
            brim::invoke(json!({"op":"toastStop"}));
        }
    }
}

struct Receiver {
    shared: Arc<Shared>,
    worker: Mutex<Option<JoinHandle<()>>>,
}
impl Receiver {
    fn configure(&self, next: Options) {
        {
            let mut s = self.shared.lock();
            if s.stopped || s.options == next {
                return;
            }
            if next.listening() {
                let mut handle = self.worker.lock().unwrap();
                if handle.is_none() {
                    let shared = self.shared.clone();
                    let result = std::thread::Builder::new()
                        .name("island-notifications".into())
                        .spawn(move || worker::run(shared));
                    match result {
                        Ok(t) => *handle = Some(t),
                        Err(_) => {
                            s.labels = policy::starting(&next, true);
                            return;
                        }
                    }
                }
            }
            s.configure(next, utc());
        }
        self.shared.wake()
    }
    fn shutdown(&self) {
        {
            let mut s = self.shared.lock();
            if s.stopped {
                return;
            }
            s.stop();
        }
        let Some(handle) = self.worker.lock().unwrap().take() else {
            return;
        };
        self.shared.wake();
        let (state, _) = self
            .shared
            .changed
            .wait_timeout_while(self.shared.lock(), Duration::from_millis(750), |s| !s.done)
            .unwrap();
        if state.done {
            drop(state);
            let _ = handle.join();
        }
        // On timeout the MTA owns the final reference. No session or HWND
        // pointer can be dereferenced by a late completion after stop().
    }
}
#[repr(C)]
struct Bytes {
    ptr: *const u8,
    len: usize,
}
impl From<&str> for Bytes {
    fn from(s: &str) -> Self {
        Self {
            ptr: s.as_ptr(),
            len: s.len(),
        }
    }
}
#[repr(C)]
struct Wide {
    ptr: *const u16,
    len: usize,
}
impl From<&Vec<u16>> for Wide {
    fn from(s: &Vec<u16>) -> Self {
        Self {
            ptr: s.as_ptr(),
            len: s.len(),
        }
    }
}
#[repr(C)]
pub(super) struct Snapshot {
    labels: [Bytes; 3],
    epoch: u64,
    realtime: bool,
    summary: bool,
}
#[repr(C)]
pub(super) struct Row {
    source: Bytes,
    id: Bytes,
    title: Wide,
    body: Wide,
    conversation: Wide,
    app: Wide,
}
#[unsafe(no_mangle)]
extern "C" fn lens_receiver_new(log: Diagnostic) -> *mut Receiver {
    let shared = Arc::new(Shared {
        state: Mutex::new(State::disabled()),
        changed: Condvar::new(),
        packaged: desktop::packaged(),
        log,
    });
    Box::into_raw(Box::new(Receiver {
        shared,
        worker: Mutex::new(None),
    }))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_receiver_free(ptr: *mut Receiver) {
    if !ptr.is_null() {
        unsafe { Box::from_raw(ptr) }.shutdown()
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_receiver_stop(receiver: &Receiver) {
    receiver.shutdown()
}
#[unsafe(no_mangle)]
extern "C" fn lens_receiver_configure(receiver: &Receiver, options: &Options) {
    receiver.configure(*options)
}
#[unsafe(no_mangle)]
extern "C" fn lens_receiver_target(receiver: &Receiver, hwnd: usize, message: u32, cookie: usize) {
    let mut s = receiver.shared.lock();
    if s.stopped {
        return;
    }
    let target = if hwnd == 0 {
        Target::default()
    } else {
        Target {
            hwnd,
            message,
            cookie,
        }
    };
    if s.target != target {
        s.inbox.posted = false;
    }
    s.target = target;
    s.post();
}
#[unsafe(no_mangle)]
extern "C" fn lens_receiver_request(receiver: &Receiver, user_initiated: bool) -> bool {
    if !user_initiated {
        return false;
    }
    let weak = Arc::downgrade(&receiver.shared);
    {
        let mut s = receiver.shared.lock();
        if !s.can_request() {
            return false;
        }
        s.requesting = true;
    }
    super::request(move || {
        if let Some(shared) = weak.upgrade() {
            {
                let mut s = shared.lock();
                s.requesting = false;
                if s.stopped {
                    return;
                }
                s.dirty = true;
            }
            shared.wake()
        }
    })
}
#[unsafe(no_mangle)]
extern "C" fn lens_receiver_state(receiver: &Receiver) -> Snapshot {
    let s = receiver.shared.lock();
    Snapshot {
        labels: s.labels.map(Bytes::from),
        epoch: s.epoch,
        realtime: s.realtime,
        summary: s.summary,
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_receiver_drain(
    receiver: &Receiver,
    ctx: *mut c_void,
    append: extern "C" fn(*mut c_void, &Row),
) {
    let (generation, epoch, pending) = {
        let mut s = receiver.shared.lock();
        s.inbox.posted = false;
        (s.generation, s.epoch, std::mem::take(&mut s.inbox.pending))
    };
    if pending.is_empty() || !desktop::unlocked() {
        return;
    }
    for n in pending {
        {
            let s = receiver.shared.lock();
            if !s.current(generation) || s.epoch != epoch {
                return;
            }
        }
        append(
            ctx,
            &Row {
                source: n.source.into(),
                id: n.id.as_str().into(),
                title: (&n.title).into(),
                body: (&n.body).into(),
                conversation: (&n.conversation).into(),
                app: (&n.app).into(),
            },
        );
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_receiver_open(receiver: &Receiver, source: Bytes, history: bool) -> bool {
    if source.ptr.is_null() || !matches!(source.len, 2 | 6) {
        return false;
    }
    let source = match unsafe { std::slice::from_raw_parts(source.ptr, source.len) } {
        b"qq" => "qq",
        b"wechat" => "wechat",
        _ => return false,
    };
    {
        let s = receiver.shared.lock();
        if s.stopped || (!history && !s.options.selected(source)) {
            return false;
        }
    }
    desktop::open(source, history)
}

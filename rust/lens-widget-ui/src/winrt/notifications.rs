//! Windows UserNotificationListener adapter. Follows BrimDeck's consent model
//! (Apache-2.0, see licenses/BrimDeck-SOURCES.md). Only an explicit UI action
//! may ask for access. The MTA polls existing authorization without prompting.
use super::Apartment;
use lens_core::island::notifications::{
    Batch, Seen, lens_notice_channel, lens_notice_seen_can, lens_notice_seen_reset,
};
use std::{
    ffi::{CStr, c_char, c_void},
    sync::Arc,
};
use windows::{
    Foundation::TypedEventHandler,
    UI::Notifications::{
        KnownNotificationBindings,
        Management::{
            UserNotificationListener as Listener, UserNotificationListenerAccessStatus as Access,
        },
        NotificationKinds, UserNotification as Toast, UserNotificationChangedEventArgs as Args,
        UserNotificationChangedKind as Kind,
    },
    Win32::Foundation::{E_ABORT, E_ACCESSDENIED, ERROR_TIMEOUT},
};
use windows_core::{Error, HRESULT, Result};
use windows_future::{AsyncOperationCompletedHandler, AsyncStatus};
use windows_sys::Win32::{
    Foundation::FILETIME,
    System::SystemInformation::{GetSystemTimeAsFileTime, GetTickCount64},
    UI::WindowsAndMessaging::*,
};

#[cfg(test)]
mod tests;

const WAKE: u32 = WM_APP + 0x361;
const DENIED: u32 = 2;
const UNAVAILABLE: u32 = 3;
const FAULT: u32 = 4;
const MAX_ROWS: u32 = 4096;
const MAX_MATCHED: usize = 1024;

fn now() -> u64 {
    unsafe { GetTickCount64() }
}
#[unsafe(no_mangle)]
extern "C" fn lens_toast_utc() -> i64 {
    let mut time = FILETIME::default();
    unsafe { GetSystemTimeAsFileTime(&mut time) };
    ((time.dwHighDateTime as i64) << 32) | i64::from(time.dwLowDateTime)
}

#[derive(Clone, Copy)]
#[repr(C)]
struct Text {
    ptr: *const u16,
    size: usize,
}
impl From<&[u16]> for Text {
    fn from(v: &[u16]) -> Self {
        Self {
            ptr: v.as_ptr(),
            size: v.len(),
        }
    }
}
type Owner = *mut c_void;
type Signal = extern "C" fn(usize, u64, u32, bool, bool);
struct Events(usize, Signal);
impl Drop for Events {
    fn drop(&mut self) {
        (self.1)(self.0, 0, 0, false, true);
    }
}
#[repr(C)]
struct Host {
    owner: Owner,
    weak: usize,
    signal: Signal,
    // Gate returns 0 for stale settings, 1 to skip, 2 for header only or
    // 3 for a selected source with preview consent on an unlocked desktop.
    gate: extern "C" fn(Owner, u64, u32, Text) -> u32,
    status: extern "C" fn(Owner, u64, u32),
    take: extern "C" fn(Owner, u64) -> *mut Batch,
    publish: extern "C" fn(Owner, u64, u32, i64, Text, *mut Seen, *const c_void),
    log: extern "C" fn(Owner, u64, u32) -> bool,
    failure: extern "C" fn(Owner, *const c_char, i32),
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Poll {
    next: u64,
    channel: u32,
    realtime: bool,
    apartment: bool,
}

struct Subscription {
    listener: Listener,
    token: i64,
    // Dropping this key makes late callbacks harmless even if unregister fails.
    key: Option<Arc<()>>,
}
impl Drop for Subscription {
    fn drop(&mut self) {
        self.key = None;
        let _ = self.listener.RemoveNotificationChanged(self.token);
    }
}
trait Envelope {
    fn metadata(&self) -> Result<(u32, i64)>;
    fn identity(&self) -> Result<windows_core::HSTRING>;
    fn content(&self) -> *const c_void;
}
impl Envelope for Toast {
    fn metadata(&self) -> Result<(u32, i64)> {
        Ok((self.Id()?, self.CreationTime()?.UniversalTime))
    }
    fn identity(&self) -> Result<windows_core::HSTRING> {
        self.AppInfo()?.AppUserModelId()
    }
    fn content(&self) -> *const c_void {
        std::ptr::from_ref(self).cast()
    }
}

struct Thread {
    host: Host,
    events: Arc<Events>,
    generation: u64,
    listener: Option<Listener>,
    subscription: Option<Subscription>,
    no_events: bool,
    logged: bool,
    next: u64,
    system: bool,
    seen: Seen,
    stage: &'static CStr,
    // Drop after releasing all projected interfaces on the owning thread.
    apartment: Option<Apartment>,
}
impl Thread {
    fn valid(&self) -> bool {
        (self.host.gate)(
            self.host.owner,
            self.generation,
            0,
            Text {
                ptr: std::ptr::null(),
                size: 0,
            },
        ) != 0
    }
    fn status(&self, code: u32) {
        (self.host.status)(self.host.owner, self.generation, code);
    }
    fn report(&self, stage: &CStr, err: Error) {
        (self.host.failure)(self.host.owner, stage.as_ptr(), err.code().0);
    }
    fn log(&mut self, op: u32) {
        self.logged = (self.host.log)(self.host.owner, self.generation, op);
    }
    fn reset(&mut self) {
        self.subscription = None;
        self.listener = None;
        self.no_events = false;
        self.next = 0;
        self.system = false;
        if self.logged {
            self.log(0);
        }
        lens_notice_seen_reset(&mut self.seen, lens_toast_utc());
    }
    fn subscribe(&mut self, listener: &Listener) -> Result<()> {
        let key = Arc::new(());
        let active = Arc::downgrade(&key);
        let weak = Arc::downgrade(&self.events);
        let generation = self.generation;
        let token = listener.NotificationChanged(&TypedEventHandler::<Listener, Args>::new(
            move |_, args| {
                if let (Some(port), Some(args)) = (weak.upgrade(), args.as_ref()) {
                    let kind = args.ChangeKind()?;
                    if matches!(kind, Kind::Added | Kind::Removed) {
                        let id = args.UserNotificationId()?;
                        if active.upgrade().is_some() {
                            (port.1)(port.0, generation, id, kind == Kind::Removed, false);
                        }
                    }
                }
                Ok(())
            },
        ))?;
        self.subscription = Some(Subscription {
            listener: listener.clone(),
            token,
            key: Some(key),
        });
        Ok(())
    }
    fn authorized(&self, listener: &Listener) -> Result<()> {
        if !self.valid() {
            return Err(E_ABORT.into());
        }
        match listener.GetAccessStatus()? {
            Access::Allowed => Ok(()),
            Access::Denied => Err(E_ACCESSDENIED.into()),
            _ => {
                self.status(0);
                Err(E_ABORT.into())
            }
        }
    }
    fn fresh(&self, id: u32, created: i64, preview: bool, event: bool) -> bool {
        lens_notice_seen_can(&self.seen, id, created, false)
            || (preview
                && lens_notice_seen_can(&self.seen, id, created, true)
                && (event || lens_toast_utc().saturating_sub(created) <= 600_000_000))
    }
    fn receive(
        &mut self,
        check: impl FnOnce() -> Result<Access>,
        notification: &impl Envelope,
        event: Option<(u32, &[u16])>,
        preview: bool,
        matched: &mut usize,
    ) -> Result<()> {
        self.stage = c"snapshot-metadata";
        let (id, created) = notification.metadata()?;
        // Never inspect the app ID or text of an old or unrelated toast.
        if event.is_some_and(|(expected, _)| id != expected)
            || !self.fresh(id, created, preview, event.is_some())
        {
            return Ok(());
        }
        self.stage = c"snapshot-app-info";
        let identity = notification.identity()?;
        if let Some((_, expected)) = event {
            if !expected.is_empty() && !same_id(&identity, expected) {
                return Ok(());
            }
        }
        let app = Text::from(&identity[..]);
        let gate = (self.host.gate)(self.host.owner, self.generation, id, app);
        if gate == 0 {
            return Err(E_ABORT.into());
        }
        if gate == 1 {
            return Ok(());
        }
        *matched += 1;
        if *matched > MAX_MATCHED {
            return Ok(());
        }
        if !self.valid() {
            return Err(E_ABORT.into());
        }
        match check()? {
            Access::Allowed => {}
            Access::Denied => return Err(E_ACCESSDENIED.into()),
            _ => return Err(E_ABORT.into()),
        }
        // The host consumes this stack borrow synchronously. It rechecks
        // permission, generation, dismissal and lock state before publishing.
        let text = if gate == 3 && preview {
            notification.content()
        } else {
            std::ptr::null()
        };
        (self.host.publish)(
            self.host.owner,
            self.generation,
            id,
            created,
            app,
            &raw mut self.seen,
            text,
        );
        Ok(())
    }
    fn process(&mut self, listener: &Listener, preview: bool) -> Result<()> {
        let ptr = (self.host.take)(self.host.owner, self.generation);
        if ptr.is_null() {
            return Ok(());
        }
        // lens_notice_events_take detached this allocation under the host mutex.
        let batch = unsafe { Box::from_raw(ptr) };
        self.authorized(listener)?;
        for (id, removed, expected) in batch.entries() {
            if removed {
                continue;
            } // Dismissed synchronously in the signal handler.
            if !self.valid() {
                return Err(E_ABORT.into());
            }
            let result = listener.GetNotification(id).and_then(|notice| {
                self.receive(
                    || listener.GetAccessStatus(),
                    &notice,
                    Some((id, expected)),
                    preview,
                    &mut 0,
                )
            });
            if let Err(err) = result {
                // Dismissal between Added and GetNotification is ordinary.
                if matches!(err.code(), E_ACCESSDENIED | E_ABORT) {
                    return Err(err);
                }
            }
        }
        Ok(())
    }
    fn snapshot(&mut self, listener: &Listener, preview: bool) -> Result<bool> {
        self.stage = c"snapshot-request";
        let op = listener.GetNotificationsAsync(NotificationKinds::Toast)?;
        let deadline = now().saturating_add(10_000);
        self.stage = c"snapshot-wait";
        while op.Status()? == AsyncStatus::Started {
            if !self.valid() || now() >= deadline {
                let _ = op.Cancel();
                return Err(if !self.valid() {
                    E_ABORT.into()
                } else {
                    HRESULT::from_win32(ERROR_TIMEOUT.0).into()
                });
            }
            pump(50);
            if self.subscription.is_some() {
                if let Err(err) = self.process(listener, preview) {
                    let _ = op.Cancel();
                    return Err(err);
                }
            }
        }
        self.authorized(listener)?;
        self.stage = c"snapshot-results";
        let notices = op.GetResults()?;
        self.stage = c"snapshot-enumerate";
        let mut matched = 0;
        let mut unreadable = false;
        for index in 0..notices.Size()?.min(MAX_ROWS) {
            if self.subscription.is_some() {
                self.process(listener, preview)?;
            }
            if !self.valid() {
                return Err(E_ABORT.into());
            }
            let result = notices.GetAt(index).and_then(|n| {
                self.receive(
                    || listener.GetAccessStatus(),
                    &n,
                    None,
                    preview,
                    &mut matched,
                )
            });
            if let Err(err) = result {
                if matches!(err.code(), E_ACCESSDENIED | E_ABORT) {
                    return Err(err);
                }
                unreadable = true;
                self.report(self.stage, err);
            }
            if matched > MAX_MATCHED {
                break;
            }
        }
        self.authorized(listener)?;
        Ok(!unreadable || matched > 0)
    }
    fn cycle(&mut self, dirty: bool, preview: bool) -> Result<()> {
        if let Some(listener) = self.listener.clone() {
            if self.logged {
                self.log(2);
            }
            if self.subscription.is_some() || self.logged {
                self.process(&listener, preview)?;
            }
        }
        let started = now();
        if !dirty && started < self.next {
            return Ok(());
        }
        self.next = started.saturating_add(5000);
        self.stage = c"listener-current";
        if self.listener.is_none() {
            self.listener = Some(Listener::Current()?);
        }
        let listener = self.listener.as_ref().unwrap().clone();
        self.stage = c"access-status";
        let access = listener.GetAccessStatus()?;
        if !self.valid() {
            return Err(E_ABORT.into());
        }
        self.status(access.0 as u32);
        if access != Access::Allowed {
            self.subscription = None;
            if self.logged {
                self.log(0);
            }
            lens_notice_seen_reset(&mut self.seen, lens_toast_utc());
            self.system = false;
            return Ok(());
        }
        if self.subscription.is_none() && !self.no_events {
            if let Err(err) = self.subscribe(&listener) {
                self.no_events = true;
                self.report(c"subscribe", err);
            }
        }
        if self.no_events {
            self.log(1);
        }
        self.system = self.snapshot(&listener, preview)?;
        self.next = deadline(started, now(), self.no_events);
        Ok(())
    }
}
fn deadline(started: u64, finished: u64, fallback: bool) -> u64 {
    if fallback {
        started
            .saturating_add(1000)
            .max(finished.saturating_add(100))
    } else {
        finished.saturating_add(5000)
    }
}
fn same_id(a: &[u16], b: &[u16]) -> bool {
    use windows_sys::Win32::Globalization::{CSTR_EQUAL, CompareStringOrdinal};
    // Installed applications may use Unicode paths as IDs. Match the complete
    // UTF-16 spans and reject embedded NULs, even in BrimDeck handoffs.
    !a.is_empty()
        && a.len() == b.len()
        && a.len() <= 32767
        && !a.contains(&0)
        && !b.contains(&0)
        && unsafe {
            CompareStringOrdinal(a.as_ptr(), a.len() as i32, b.as_ptr(), b.len() as i32, 1)
                == CSTR_EQUAL
        }
}
fn pump(ms: u32) {
    unsafe {
        MsgWaitForMultipleObjectsEx(0, std::ptr::null(), ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            if msg.message != WAKE {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_toast_new(host: Host) -> *mut Thread {
    let events = Arc::new(Events(host.weak, host.signal));
    Box::into_raw(Box::new(Thread {
        host,
        events,
        generation: u64::MAX,
        listener: None,
        subscription: None,
        no_events: false,
        logged: false,
        next: 0,
        system: false,
        seen: Seen::with_capacity(2048),
        stage: c"listener-current",
        apartment: Apartment::enter().ok(),
    }))
}
#[unsafe(no_mangle)]
extern "C" fn lens_toast_reset(t: &mut Thread) {
    t.reset();
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_toast_drop(t: *mut Thread) {
    if !t.is_null() {
        let mut t = unsafe { Box::from_raw(t) };
        t.reset();
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_toast_poll(
    t: &mut Thread,
    generation: u64,
    since: i64,
    dirty: bool,
    preview: bool,
    packaged: bool,
) -> Poll {
    if t.generation != generation {
        t.reset();
        t.generation = generation;
        lens_notice_seen_reset(&mut t.seen, since);
    }
    let apartment = t.apartment.is_some();
    if apartment && t.valid() {
        if let Err(err) = t.cycle(dirty, preview) {
            let code = err.code();
            if t.valid() {
                if code != E_ABORT {
                    t.report(t.stage, err);
                }
                let access = if code == E_ACCESSDENIED {
                    if !packaged && t.stage == c"listener-current" {
                        UNAVAILABLE
                    } else {
                        DENIED
                    }
                } else if code == E_ABORT {
                    0
                } else {
                    FAULT
                };
                t.status(access);
            }
            t.reset();
            t.next = now().saturating_add(5000);
        }
    }
    Poll {
        next: t.next,
        channel: lens_notice_channel(true, t.system, t.system),
        realtime: t.subscription.is_some() || t.logged,
        apartment,
    }
}

type Append = extern "C" fn(Owner, Text, bool) -> bool;
fn lines(toast: &Toast, ctx: Owner, append: Append) -> Result<()> {
    let binding = toast
        .Notification()?
        .Visual()?
        .GetBinding(&KnownNotificationBindings::ToastGeneric()?)?;
    let elements = binding.GetTextElements()?;
    let n = elements.Size()?.min(64);
    for i in 0..n {
        let text = elements.GetAt(i)?.Text()?;
        if !append(ctx, Text::from(&text[..]), i == 0 && n > 1) {
            break;
        }
    }
    Ok(())
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_toast_lines(toast: *const Toast, ctx: Owner, append: Append) -> bool {
    unsafe { toast.as_ref() }.is_some_and(|toast| lines(toast, ctx, append).is_ok())
}

struct Finish(usize, extern "C" fn(usize));
impl Drop for Finish {
    fn drop(&mut self) {
        (self.1)(self.0);
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_toast_request(ctx: usize, done: extern "C" fn(usize)) -> bool {
    // UI thread only. Never ask if Windows already recorded a decision.
    let finish = Finish(ctx, done);
    let Ok(listener) = Listener::Current() else {
        return false;
    };
    if listener.GetAccessStatus().ok() != Some(Access::Unspecified) {
        return false;
    }
    let Ok(request) = listener.RequestAccessAsync() else {
        return false;
    };
    let once = std::sync::Mutex::new(Some(finish));
    let handler = AsyncOperationCompletedHandler::new(move |_, _| {
        let completed = once.lock().unwrap().take();
        drop(completed);
        Ok(())
    });
    request.SetCompleted(&handler).is_ok()
}

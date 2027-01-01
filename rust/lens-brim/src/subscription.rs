//! Windows fallback for an authorized listener when ordinary change events
//! are unavailable. Port of BrimDeck.Native/WindowsNoticeLog.cs (Apache-2.0).
//! The subscription yields only future identifiers. The native receiver still
//! checks access, selected sources, and the expected app on every delivery.
use crate::events::{self, Batch};
use serde_json::{Value, json};
use std::{
    mem::size_of,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::{null, null_mut},
    sync::{Arc, Mutex, mpsc},
    thread::{self, JoinHandle},
};
use windows_sys::{
    Win32::{
        Foundation::{
            ERROR_INSUFFICIENT_BUFFER, ERROR_NO_MORE_ITEMS, ERROR_TIMEOUT, GetLastError, LocalFree,
            WAIT_OBJECT_0, WAIT_TIMEOUT,
        },
        Security::{
            Authorization::ConvertSidToStringSidW, GetTokenInformation, TOKEN_QUERY, TOKEN_USER,
            TokenUser,
        },
        System::{EventLog::*, Threading::*},
        UI::WindowsAndMessaging::{PostThreadMessageW, WM_APP},
    },
    core::{PCWSTR, w},
};

const CHANNEL: PCWSTR = w!("Microsoft-Windows-PushNotification-Platform/Operational");
const FIELDS: [PCWSTR; 4] = [
    w!("Event/System/EventID"),
    w!("Event/EventData/Data[@Name='NotificationType']"),
    w!("Event/EventData/Data[@Name='AppUserModelId']"),
    w!("Event/EventData/Data[@Name='TrackingId']"),
];

struct EventHandle(EVT_HANDLE);
impl EventHandle {
    fn new(raw: EVT_HANDLE) -> Option<Self> {
        (raw != 0).then(|| Self(raw))
    }
}
impl Drop for EventHandle {
    fn drop(&mut self) {
        unsafe {
            EvtClose(self.0);
        }
    }
}

fn signal() -> Option<OwnedHandle> {
    let raw = unsafe { CreateEventW(null(), 1, 0, null()) };
    (!raw.is_null()).then(|| unsafe { OwnedHandle::from_raw_handle(raw) })
}

fn user_sid() -> Option<String> {
    let mut raw = null_mut();
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut raw) } == 0 {
        return None;
    }
    let token = unsafe { OwnedHandle::from_raw_handle(raw) };
    // Aligned space for TOKEN_USER and its SID. Failure leaves polling active.
    let mut user = [0usize; 64];
    let mut used = 0;
    if unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            user.as_mut_ptr().cast(),
            size_of::<[usize; 64]>() as u32,
            &mut used,
        )
    } == 0
    {
        return None;
    }
    let mut sid = null_mut();
    let user = unsafe { &*user.as_ptr().cast::<TOKEN_USER>() };
    if unsafe { ConvertSidToStringSidW(user.User.Sid, &mut sid) } == 0 || sid.is_null() {
        return None;
    }
    // ConvertSidToStringSidW supplies a NUL-terminated LocalAlloc string.
    unsafe {
        let mut length = 0;
        while length <= 184 && *sid.add(length) != 0 {
            length += 1;
        }
        let text = String::from_utf16(std::slice::from_raw_parts(sid, length)).ok();
        LocalFree(sid.cast());
        text
    }
}

fn enabled() -> Option<()> {
    let config = EventHandle::new(unsafe { EvtOpenChannelConfig(0, CHANNEL, 0) })?;
    let mut property = EVT_VARIANT::default();
    let mut used = 0;
    let ok = unsafe {
        EvtGetChannelConfigProperty(
            config.0,
            EvtChannelConfigEnabled,
            0,
            size_of::<EVT_VARIANT>() as u32,
            &mut property,
            &mut used,
        )
    };
    (ok != 0
        && property.Type == EvtVarTypeBoolean as u32
        && unsafe { property.Anonymous.BooleanVal } != 0)
        .then_some(())
}

// EvtRender places string data behind the aligned variants in the same buffer.
// Refuse unexpected types, arrays and pointers outside that buffer.
struct Fields<'a> {
    buffer: &'a [EVT_VARIANT],
    used: usize,
}
impl Fields<'_> {
    fn text(&self, index: usize) -> String {
        let field = &self.buffer[index];
        if field.Type != EvtVarTypeString as u32 {
            return String::new();
        }
        let ptr = unsafe { field.Anonymous.StringVal };
        let bytes = self.buffer.as_ptr().cast::<u8>();
        let offset = (ptr as usize).wrapping_sub(bytes as usize);
        if offset < FIELDS.len() * size_of::<EVT_VARIANT>()
            || offset >= self.used
            || offset % 2 != 0
        {
            return String::new();
        }
        let tail = unsafe {
            std::slice::from_raw_parts(bytes.add(offset).cast::<u16>(), (self.used - offset) / 2)
        };
        let Some(end) = tail.iter().position(|x| *x == 0) else {
            return String::new();
        };
        String::from_utf16(&tail[..end]).unwrap_or_default()
    }

    #[allow(non_upper_case_globals)]
    fn number(&self, index: usize) -> Option<u32> {
        let value = &self.buffer[index];
        let data = value.Anonymous;
        // TrackingId is signed on some systems. Preserve its 32-bit pattern.
        unsafe {
            match value.Type as i32 {
                EvtVarTypeUInt16 => Some(data.UInt16Val as u32),
                EvtVarTypeInt16 => data.Int16Val.try_into().ok(),
                EvtVarTypeInt32 => Some(data.Int32Val as u32),
                EvtVarTypeUInt32 | EvtVarTypeHexInt32 => Some(data.UInt32Val),
                EvtVarTypeInt64 => data.Int64Val.try_into().ok(),
                EvtVarTypeUInt64 | EvtVarTypeHexInt64 => data.UInt64Val.try_into().ok(),
                EvtVarTypeByte => Some(data.ByteVal.into()),
                EvtVarTypeSByte => data.SByteVal.try_into().ok(),
                EvtVarTypeString => events::tracking_id(&self.text(index)),
                _ => None,
            }
        }
    }

    fn enqueue(&self, batch: &mut Batch) -> bool {
        match self.number(0) {
            Some(event) => batch.add(event, &self.text(1), &self.text(2), self.number(3)),
            None => batch.add(events::CLEARED, "", "", None),
        }
    }
}

fn render<'a>(
    context: &EventHandle,
    event: &EventHandle,
    buffer: &'a mut Vec<EVT_VARIANT>,
) -> Option<Fields<'a>> {
    let mut used = 0;
    let mut count = 0;
    for _ in 0..2 {
        let available = buffer.len() * size_of::<EVT_VARIANT>();
        let ok = unsafe {
            EvtRender(
                context.0,
                event.0,
                EvtRenderEventValues,
                available as u32,
                buffer.as_mut_ptr().cast(),
                &mut used,
                &mut count,
            )
        };
        if ok != 0 {
            return (count as usize == FIELDS.len()
                && (used as usize) >= size_of::<EVT_VARIANT>() * FIELDS.len()
                && (used as usize) <= available)
                .then_some(Fields {
                    buffer,
                    used: used as usize,
                });
        }
        if unsafe { GetLastError() } != ERROR_INSUFFICIENT_BUFFER || used > 1_048_576 {
            break;
        }
        buffer.resize(
            (used as usize).div_ceil(size_of::<EVT_VARIANT>()),
            EVT_VARIANT::default(),
        );
    }
    None
}

struct Stream {
    // Close the subscription before the event object it may signal.
    source: EventHandle,
    context: EventHandle,
    ready: OwnedHandle,
}
impl Stream {
    fn open() -> Option<Self> {
        enabled()?;
        let query = events::query(&user_sid()?)?
            .encode_utf16()
            .chain([0])
            .collect::<Vec<_>>();
        let ready = signal()?;
        let context = EventHandle::new(unsafe {
            EvtCreateRenderContext(FIELDS.len() as u32, FIELDS.as_ptr(), EvtRenderContextValues)
        })?;
        let source = EventHandle::new(unsafe {
            EvtSubscribe(
                0,
                ready.as_raw_handle(),
                CHANNEL,
                query.as_ptr(),
                0,
                null(),
                None,
                EvtSubscribeToFutureEvents,
            )
        })?;
        Some(Self {
            source,
            context,
            ready,
        })
    }

    // A pull subscription keeps all event handles on one thread and has no
    // callbacks that could outlive stop. Reset before draining so a racing
    // arrival leaves the event signaled for the next pass.
    fn run(&self, stop: &OwnedHandle, batch: &Mutex<Option<Batch>>, wake: impl Fn()) -> Option<()> {
        let handles = [stop.as_raw_handle(), self.ready.as_raw_handle()];
        let mut buffer = vec![EVT_VARIANT::default(); 32];
        loop {
            let wait = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) };
            if wait == WAIT_OBJECT_0 {
                return Some(());
            }
            if wait != WAIT_OBJECT_0 + 1 || unsafe { ResetEvent(handles[1]) } == 0 {
                return None;
            }
            let mut pending = false;
            loop {
                if unsafe { WaitForSingleObject(handles[0], 0) } != WAIT_TIMEOUT {
                    return Some(());
                }
                let mut raw = 0;
                let mut count = 0;
                if unsafe { EvtNext(self.source.0, 1, &mut raw, 0, 0, &mut count) } == 0 {
                    match unsafe { GetLastError() } {
                        ERROR_NO_MORE_ITEMS | ERROR_TIMEOUT => break,
                        _ => return None,
                    }
                }
                let event = EventHandle::new(raw)?;
                let fields = render(&self.context, &event, &mut buffer);
                let mut lock = batch.lock().ok()?;
                let active = lock.as_mut()?;
                pending |= match fields {
                    Some(fields) => fields.enqueue(active),
                    None => active.add(events::CLEARED, "", "", None),
                };
            }
            if pending {
                wake();
            }
        }
    }
}

struct Worker {
    stop: Arc<OwnedHandle>,
    thread: Option<JoinHandle<()>>,
    batch: Arc<Mutex<Option<Batch>>>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        unsafe {
            SetEvent(self.stop.as_raw_handle());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Worker {
    fn start(thread_id: u32, message: u32) -> Option<Self> {
        // Only notify the calling listener's message queue.
        if thread_id != unsafe { GetCurrentThreadId() } || message != WM_APP + 0x361 {
            return None;
        }
        let stop = Arc::new(signal()?);
        let batch = Arc::new(Mutex::new(Some(Batch::default())));
        let ending = stop.clone();
        let events = batch.clone();
        let (send, receive) = mpsc::sync_channel(0);
        let thread = thread::Builder::new()
            .name("Lens toast events".into())
            .spawn(move || {
                let Some(stream) = Stream::open() else { return };
                if send.send(()).is_err() {
                    return;
                }
                let wake = || unsafe {
                    PostThreadMessageW(thread_id, message, 0, 0);
                };
                if stream.run(&ending, &events, wake).is_none() {
                    if let Ok(mut state) = events.lock() {
                        *state = None;
                    }
                    wake();
                }
            })
            .ok()?;
        let worker = Self {
            stop,
            batch,
            thread: Some(thread),
        };
        receive.recv().ok()?;
        Some(worker)
    }
}

static ACTIVE: Mutex<Option<Worker>> = Mutex::new(None);

pub fn start(thread: u32, wake: u32) -> Option<Value> {
    let mut active = ACTIVE.lock().ok()?;
    *active = None;
    *active = Some(Worker::start(thread, wake)?);
    Some(json!({"running":true}))
}

pub fn stop() -> Option<Value> {
    *ACTIVE.lock().ok()? = None;
    Some(json!({}))
}

pub fn poll() -> Option<Value> {
    let active = ACTIVE.lock().ok()?;
    let mut pending = active.as_ref()?.batch.lock().ok()?;
    Some(pending.as_mut()?.drain())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Only fabricated in-memory EVT_VARIANTs. No Windows calls or subscriptions.
    #[test]
    fn signed_tracking_ids_keep_their_bits_and_pointers_must_be_in_bounds() {
        let mut buffer = [EVT_VARIANT::default(); 8];
        buffer[0].Type = EvtVarTypeUInt16 as u32;
        buffer[0].Anonymous.UInt16Val = events::DELIVERED as u16;
        buffer[2].Type = EvtVarTypeString as u32;
        let text = buffer.as_mut_ptr().cast::<u16>();
        let start = unsafe { text.add(FIELDS.len() * size_of::<EVT_VARIANT>() / 2) };
        unsafe {
            std::ptr::copy_nonoverlapping([81u16, 81, 0].as_ptr(), start, 3);
        }
        buffer[2].Anonymous.StringVal = start;
        buffer[3].Type = EvtVarTypeInt32 as u32;
        buffer[3].Anonymous.Int32Val = -1;
        let mut batch = Batch::default();
        let used = size_of::<[EVT_VARIANT; 8]>();
        assert!(
            Fields {
                buffer: &buffer,
                used
            }
            .enqueue(&mut batch)
        );
        assert_eq!(batch.drain()["items"][0], json!({"app":"QQ","id":u32::MAX}));
        buffer[2].Anonymous.StringVal = null();
        assert!(
            Fields {
                buffer: &buffer,
                used
            }
            .enqueue(&mut batch)
        );
        assert_eq!(batch.drain()["reconcile"], true);
    }
}

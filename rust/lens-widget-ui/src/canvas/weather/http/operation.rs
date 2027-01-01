use super::*;
use std::{
    cell::UnsafeCell,
    sync::{Arc, Condvar, Mutex},
};

pub(super) struct Handle(pub(super) *mut c_void);
impl Handle {
    pub(super) fn new(raw: *mut c_void) -> Option<Self> {
        if raw.is_null() { None } else { Some(Self(raw)) }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
#[derive(Default)]
struct Event {
    complete: u32,
    bytes: u32,
    failed: bool,
    closed: bool,
}
#[derive(Default)]
struct Signal {
    event: Mutex<Event>,
    ready: Condvar,
}
const BUFFER_SIZE: usize = 16 * 1024;
pub(super) struct Operation {
    request: Option<Handle>,
    attached: bool,
    signal: Arc<Signal>,
    // The worker reads the buffer only after READ_COMPLETE. If a read is
    // interrupted this allocation survives until HANDLE_CLOSING.
    buffer: Box<UnsafeCell<[u8; BUFFER_SIZE]>>,
}
impl Drop for Operation {
    fn drop(&mut self) {
        drop(self.request.take());
        if self.attached {
            let state = self.signal.event.lock().unwrap_or_else(|p| p.into_inner());
            drop(
                self.signal
                    .ready
                    .wait_while(state, |s| !s.closed)
                    .unwrap_or_else(|p| p.into_inner()),
            );
        }
    }
}
unsafe extern "system" fn callback(
    _: *mut c_void,
    ctx: usize,
    status: u32,
    _: *mut c_void,
    length: u32,
) {
    if ctx == 0
        || !matches!(
            status,
            WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE
                | WINHTTP_CALLBACK_STATUS_HEADERS_AVAILABLE
                | WINHTTP_CALLBACK_STATUS_READ_COMPLETE
                | WINHTTP_CALLBACK_STATUS_REQUEST_ERROR
                | WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING
        )
    {
        return;
    }
    // WinHTTP invokes HANDLE_CLOSING last. The operation holds this allocation
    // until it observes closed after taking this same lock.
    let signal = unsafe { &*(ctx as *const Signal) };
    let mut state = signal.event.lock().unwrap_or_else(|p| p.into_inner());
    match status {
        WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING => state.closed = true,
        WINHTTP_CALLBACK_STATUS_REQUEST_ERROR => state.failed = true,
        _ => {
            state.complete = status;
            state.bytes = length;
        }
    }
    signal.ready.notify_all();
}
impl Operation {
    fn raw(&self) -> *mut c_void {
        self.request.as_ref().unwrap().0
    }
    fn ctx(&self) -> usize {
        Arc::as_ptr(&self.signal) as usize
    }
    pub(super) fn open(connection: &Handle, url: &Url) -> Option<Self> {
        let secure = if url.local { 0 } else { WINHTTP_FLAG_SECURE };
        let handle = Handle::new(unsafe {
            WinHttpOpenRequest(
                connection.0,
                w!("GET").0,
                url.path.as_ptr(),
                null(),
                null(),
                null(),
                secure,
            )
        })?;
        let mut op = Self {
            request: Some(handle),
            attached: false,
            signal: Arc::default(),
            buffer: Box::new(UnsafeCell::new([0; BUFFER_SIZE])),
        };
        let ctx = op.ctx();
        unsafe {
            if WinHttpSetOption(
                op.raw(),
                WINHTTP_OPTION_CONTEXT_VALUE,
                (&raw const ctx).cast(),
                size_of::<usize>() as _,
            ) == 0
            {
                return None;
            }
            let previous = WinHttpSetStatusCallback(
                op.raw(),
                Some(callback),
                WINHTTP_CALLBACK_FLAG_ALL_NOTIFICATIONS,
                0,
            );
            if previous.is_some_and(|f| f as usize == usize::MAX) {
                return None;
            }
            op.attached = true;
            for (name, value) in [
                (
                    WINHTTP_OPTION_REDIRECT_POLICY,
                    WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
                ),
                (WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_DISABLE_COOKIES),
                (
                    WINHTTP_OPTION_AUTOLOGON_POLICY,
                    WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH,
                ),
                (
                    WINHTTP_OPTION_DECOMPRESSION,
                    WINHTTP_DECOMPRESSION_FLAG_GZIP | WINHTTP_DECOMPRESSION_FLAG_DEFLATE,
                ),
            ] {
                if WinHttpSetOption(
                    op.raw(),
                    name,
                    (&raw const value).cast(),
                    size_of::<u32>() as _,
                ) == 0
                {
                    return None;
                }
            }
        }
        Some(op)
    }
    fn wait(
        &self,
        event: u32,
        client: &Client,
        deadline: Instant,
        start: impl FnOnce() -> i32,
    ) -> Option<usize> {
        {
            let mut state = self.signal.event.lock().ok()?;
            if state.failed || state.closed || client.stopped() || Instant::now() >= deadline {
                return None;
            }
            state.complete = 0;
            state.bytes = 0;
        }
        // Start without holding the callback lock. A synchronous completion
        // may notify us before the call itself returns.
        if start() == 0 && unsafe { GetLastError() } != ERROR_IO_PENDING {
            return None;
        }
        let mut state = self.signal.event.lock().ok()?;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if state.failed || state.closed || remaining.is_zero() || client.stopped() {
                return None;
            }
            if state.complete == event {
                return Some(state.bytes as usize);
            }
            (state, _) = self
                .signal
                .ready
                .wait_timeout(state, remaining.min(Duration::from_millis(20)))
                .ok()?;
        }
    }
    pub(super) fn send(&self, headers: &[u16], client: &Client, deadline: Instant) -> Option<u32> {
        unsafe {
            self.wait(
                WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE,
                client,
                deadline,
                || {
                    WinHttpSendRequest(
                        self.raw(),
                        headers.as_ptr(),
                        (headers.len() - 1) as _,
                        null(),
                        0,
                        0,
                        self.ctx(),
                    )
                },
            )?;
            self.wait(
                WINHTTP_CALLBACK_STATUS_HEADERS_AVAILABLE,
                client,
                deadline,
                || WinHttpReceiveResponse(self.raw(), null_mut()),
            )?;
            let mut code = 0u32;
            let mut bytes = size_of::<u32>() as u32;
            if WinHttpQueryHeaders(
                self.raw(),
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                (&raw mut code).cast(),
                &mut bytes,
                null_mut(),
            ) == 0
            {
                return None;
            }
            Some(code)
        }
    }
    pub(super) fn header(&self, query: u32) -> String {
        let mut n = 0;
        unsafe {
            WinHttpQueryHeaders(self.raw(), query, null(), null_mut(), &mut n, null_mut());
            if GetLastError() != ERROR_INSUFFICIENT_BUFFER || !(2..=8192).contains(&n) || n % 2 != 0
            {
                return String::new();
            }
            let mut text = vec![0u16; (n / 2) as usize];
            if WinHttpQueryHeaders(
                self.raw(),
                query,
                null(),
                text.as_mut_ptr().cast(),
                &mut n,
                null_mut(),
            ) == 0
            {
                return String::new();
            }
            text.truncate((n / 2) as usize);
            while text.last() == Some(&0) {
                text.pop();
            }
            String::from_utf16(&text).unwrap_or_default()
        }
    }
    pub(super) fn read(&self, limit: usize, client: &Client, deadline: Instant) -> Option<Vec<u8>> {
        let encoding = self.header(WINHTTP_QUERY_CONTENT_ENCODING);
        if !matches!(encoding.as_str(), "" | "gzip" | "deflate" | "identity") {
            return None;
        }
        let len = self.header(WINHTTP_QUERY_CONTENT_LENGTH);
        let expected = if len.len() <= 10 && len.bytes().all(|b| b.is_ascii_digit()) {
            len.parse::<usize>().ok()
        } else {
            None
        };
        if matches!(encoding.as_str(), "" | "identity") && expected.is_some_and(|n| n > limit) {
            return None;
        }
        let mut body = Vec::new();
        loop {
            let buffer = self.buffer.get().cast::<u8>();
            let n = self.wait(
                WINHTTP_CALLBACK_STATUS_READ_COMPLETE,
                client,
                deadline,
                || unsafe {
                    WinHttpReadData(self.raw(), buffer.cast(), BUFFER_SIZE as _, null_mut())
                },
            )?;
            if n == 0 {
                break;
            }
            if n > BUFFER_SIZE || n > limit - body.len() {
                return None;
            }
            body.extend_from_slice(unsafe { std::slice::from_raw_parts(buffer, n) });
        }
        if client.stopped() || (encoding.is_empty() && expected.is_some_and(|n| body.len() != n)) {
            return None;
        }
        Some(body)
    }
}

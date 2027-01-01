//! Synchronous WinHTTP transport on the existing background lookup workers.
//! The destination is fixed. Redirects are evaluated by the provider before
//! another request is sent. No cookies or automatic credentials are used.
use crate::provider::{LIMIT, Response};
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
    time::Instant,
};
use windows::{
    Win32::Networking::WinHttp::*,
    core::{HSTRING, PCWSTR, w},
};

struct Handle(*mut c_void);
impl Handle {
    fn new(ptr: *mut c_void) -> Option<Self> {
        (!ptr.is_null()).then_some(Self(ptr))
    }
    fn deadline(&self, end: Instant) -> Option<()> {
        let ms = end
            .checked_duration_since(Instant::now())?
            .as_millis()
            .clamp(1, 8000) as i32;
        unsafe { WinHttpSetTimeouts(self.0, ms, ms, ms, ms) }.ok()
    }
    fn number(&self, key: u32) -> Option<u32> {
        let mut number = 0u32;
        let mut n = 4;
        unsafe {
            WinHttpQueryHeaders(
                self.0,
                key | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some((&mut number as *mut u32).cast()),
                &mut n,
                null_mut(),
            )
        }
        .ok()?;
        Some(number)
    }
    fn location(&self) -> Option<String> {
        let mut buffer = [0u16; 4096];
        let mut n = size_of_val(&buffer) as u32;
        unsafe {
            WinHttpQueryHeaders(
                self.0,
                WINHTTP_QUERY_LOCATION,
                PCWSTR::null(),
                Some(buffer.as_mut_ptr().cast()),
                &mut n,
                null_mut(),
            )
        }
        .ok()?;
        String::from_utf16(buffer.get(..n as usize / 2)?).ok()
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

pub fn get(path: &str, deadline: Instant, detail: bool) -> Option<Response> {
    if !path.starts_with('/') || path.contains(['\n', '\r', '\0']) {
        return None;
    }
    // All handles are scoped to this synchronous call and closed by Drop in
    // reverse order. Each read is bounded by the remaining lookup budget.
    unsafe {
        let empty = PCWSTR::null();
        let session = Handle::new(WinHttpOpen(
            w!("Lens/1.1"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            empty,
            empty,
            0,
        ))?;
        session.deadline(deadline)?;
        let server = Handle::new(WinHttpConnect(
            session.0,
            w!("music.163.com"),
            INTERNET_DEFAULT_HTTPS_PORT,
            0,
        ))?;
        let referer = if detail {
            empty
        } else {
            w!("https://music.163.com/")
        };
        let packet = Handle::new(WinHttpOpenRequest(
            server.0,
            w!("GET"),
            &HSTRING::from(path),
            empty,
            referer,
            null(),
            WINHTTP_FLAG_SECURE | WINHTTP_FLAG_ESCAPE_DISABLE,
        ))?;
        let disabled =
            WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION;
        WinHttpSetOption(
            Some(packet.0),
            WINHTTP_OPTION_DISABLE_FEATURE,
            Some(&disabled.to_ne_bytes()),
        )
        .ok()?;
        let decompress = WINHTTP_DECOMPRESSION_FLAG_DEFLATE | WINHTTP_DECOMPRESSION_FLAG_GZIP;
        WinHttpSetOption(
            Some(packet.0),
            WINHTTP_OPTION_DECOMPRESSION,
            Some(&decompress.to_ne_bytes()),
        )
        .ok()?;
        packet.deadline(deadline)?;
        WinHttpSendRequest(packet.0, None, None, 0, 0, 0).ok()?;
        packet.deadline(deadline)?;
        WinHttpReceiveResponse(packet.0, null_mut()).ok()?;
        let status = packet.number(WINHTTP_QUERY_STATUS_CODE)?;
        let mut data = Response {
            status,
            location: None,
            body: Vec::new(),
        };
        if !(200..=299).contains(&status) {
            if (300..=399).contains(&status) && !detail {
                data.location = packet.location();
            }
            return Some(data);
        }
        if packet
            .number(WINHTTP_QUERY_CONTENT_LENGTH)
            .is_some_and(|length| length as usize > LIMIT)
        {
            data.status = 413;
            return Some(data);
        }
        let mut block = [0u8; 16 * 1024];
        loop {
            let mut n = 0;
            packet.deadline(deadline)?;
            WinHttpReadData(
                packet.0,
                block.as_mut_ptr().cast(),
                block.len() as u32,
                &mut n,
            )
            .ok()?;
            if n == 0 {
                return Some(data);
            }
            if data.body.len() + n as usize > LIMIT {
                data.status = 413;
                data.body.clear();
                return Some(data);
            }
            data.body.extend_from_slice(&block[..n as usize]);
        }
    }
}

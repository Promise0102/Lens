//! BrimDeck music and notice primitives used in-process by the Lens bridge.

/// Positions and elapsed time are expressed in seconds. Paused and buffering
/// states preserve the last reported position.
fn lens_brim_position(duration: f64, reported: f64, elapsed: f64, rate: f64, playing: bool) -> f64 {
    if !duration.is_finite() || duration <= 0.0 {
        return 0.0;
    }
    let rate = if rate.is_finite() { rate } else { 1.0 };
    let advance = if playing {
        elapsed.max(0.0) * rate
    } else {
        0.0
    };
    (reported + advance).clamp(0.0, duration)
}

mod chat;
#[cfg(windows)]
mod chat_source;
mod events;
#[cfg(windows)]
mod http;
mod lyrics;
mod matching;
mod notices;
mod playback;
mod provider;
#[cfg(windows)]
mod subscription;

use lyrics::Lyrics;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    ffi::{CString, c_char},
    slice,
};

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum Request {
    #[cfg(windows)]
    Track,
    #[cfg(windows)]
    Stop,
    #[cfg(windows)]
    Transport {
        pid: u32,
        #[serde(rename = "songId")]
        id: String,
        command: String,
        seconds: Option<f64>,
    },
    MusicTest,
    #[cfg(windows)]
    Lookup {
        #[serde(default)]
        title: String,
        #[serde(default)]
        artist: String,
        #[serde(default, rename = "songId")]
        id: String,
        #[serde(default, rename = "durationMs")]
        duration: f64,
    },
    #[cfg(windows)]
    Cover {
        #[serde(default, rename = "songId")]
        id: String,
    },
    ProviderTest,
    Toast {
        #[serde(rename = "appId")]
        app_id: String,
        lines: Vec<String>,
    },
    #[cfg(windows)]
    ToastStart {
        thread: u32,
        wake: u32,
    },
    #[cfg(windows)]
    ToastPoll,
    #[cfg(windows)]
    ToastStop,
    ToastTest,
    #[cfg(windows)]
    Wechat {
        #[serde(rename = "allowedPids", default)]
        allowed_pids: Vec<u32>,
        #[serde(default)]
        flash: bool,
        #[serde(default)]
        pid: u32,
    },
    #[cfg(windows)]
    ClearChat,
    ChatTest,
}

fn invoke(bytes: &[u8]) -> Option<Value> {
    let request = serde_json::from_slice::<Request>(bytes).ok()?;
    match request {
        #[cfg(windows)]
        Request::Track => playback::service::snapshot(),
        #[cfg(windows)]
        Request::Stop => playback::service::stop(),
        #[cfg(windows)]
        Request::Transport {
            pid,
            id,
            command,
            seconds,
        } => playback::service::control(pid, &id, &command, seconds),
        Request::MusicTest => Some(json!({"ok":playback::fixture() && lyrics::check()})),
        #[cfg(windows)]
        Request::Lookup {
            title,
            artist,
            id,
            duration,
        } => provider::lookup(&title, &artist, &id, duration, &mut http::get),
        #[cfg(windows)]
        Request::Cover { id } => {
            static COVERS: std::sync::LazyLock<provider::Covers> =
                std::sync::LazyLock::new(provider::Covers::default);
            Some(json!({"artwork":COVERS.get(&id,&mut http::get).unwrap_or_default()}))
        }
        Request::ProviderTest => Some(json!({"ok":provider::fixture()})),
        Request::Toast { app_id, lines } => Some(notices::identify(&app_id, &lines)),
        #[cfg(windows)]
        Request::ToastStart { thread, wake } => subscription::start(thread, wake),
        #[cfg(windows)]
        Request::ToastPoll => subscription::poll(),
        #[cfg(windows)]
        Request::ToastStop => subscription::stop(),
        Request::ToastTest => Some(events::fixture()),
        #[cfg(windows)]
        Request::Wechat {
            allowed_pids,
            flash,
            pid,
        } => chat_source::poll(&allowed_pids, flash, pid),
        #[cfg(windows)]
        Request::ClearChat => chat_source::clear(),
        Request::ChatTest => Some(json!({"ok":chat::fixture()})),
    }
}

/// # Safety
/// The caller lends length readable bytes. Release a non-null result once via
/// lens_brim_free.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_brim_invoke(input: *const u8, length: usize) -> *mut c_char {
    if input.is_null() || length > 16 * 1024 * 1024 {
        return std::ptr::null_mut();
    }
    let bytes = unsafe { slice::from_raw_parts(input, length) };
    output(invoke(bytes))
}

/// Local UTF-8 text goes straight from the shell to Rust, with no managed
/// runtime startup or JSON wrapper around the input.
///
/// # Safety
/// The caller lends length readable bytes. Free the result via lens_brim_free.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_brim_parse(input: *const u8, length: usize) -> *mut c_char {
    if input.is_null() || length == 0 || length > 3 * 2 * 1024 * 1024 {
        return std::ptr::null_mut();
    }
    let bytes = unsafe { slice::from_raw_parts(input, length) };
    output(std::str::from_utf8(bytes).ok().map(Lyrics::local))
}

fn output(value: Option<Value>) -> *mut c_char {
    value
        .and_then(|value| serde_json::to_vec(&value).ok())
        .and_then(|encoded| CString::new(encoded).ok())
        .map_or(std::ptr::null_mut(), CString::into_raw)
}

/// # Safety
/// The non-null pointer must have been returned by lens_brim_invoke or
/// lens_brim_parse and cannot be used after this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_brim_free(ptr: *mut c_char) {
    if !ptr.is_null() {
        unsafe {
            drop(CString::from_raw(ptr));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn position_respects_pause_buffer_negative_elapsed_and_duration() {
        assert_eq!(lens_brim_position(5., 2., 1., 1., false), 2.);
        assert_eq!(lens_brim_position(5., 2., 1., 0., true), 2.);
        assert_eq!(lens_brim_position(5., 2., 1., f64::NAN, true), 3.);
        assert_eq!(lens_brim_position(5., 2., -1., 1., true), 2.);
        assert_eq!(lens_brim_position(5., 2., 4., 1., true), 5.);
        assert_eq!(lens_brim_position(0., 2., 1., 1., true), 0.);
    }

    #[test]
    fn native_parse_lends_utf8_not_a_json_request() {
        let input = "[00:01]甲".as_bytes();
        unsafe {
            assert!(lens_brim_parse([0xff].as_ptr(), 1).is_null());
            assert!(lens_brim_parse(std::ptr::null(), 16).is_null());
            let ptr = lens_brim_parse(input.as_ptr(), input.len());
            assert!(!ptr.is_null());
            let data: Value =
                serde_json::from_slice(std::ffi::CStr::from_ptr(ptr).to_bytes()).unwrap();
            assert_eq!(data["lines"][0]["text"], "甲");
            lens_brim_free(ptr);
        }
    }

    #[test]
    fn ffi_rejects_invalid_json_and_frees_diagnostic_buffers() {
        assert!(unsafe { lens_brim_invoke(std::ptr::null(), 0) }.is_null());
        assert!(invoke(b"bad input").is_none());
        let input = br#"{"op":"musicTest"}"#;
        unsafe {
            let ptr = lens_brim_invoke(input.as_ptr(), input.len());
            assert!(!ptr.is_null());
            let result = std::ffi::CStr::from_ptr(ptr).to_bytes();
            assert_eq!(result, br#"{"ok":true}"#);
            lens_brim_free(ptr);
        }
    }
}

use super::Session;
use std::{
    ptr::{null, null_mut},
    sync::OnceLock,
};
use windows_sys::{
    Win32::{
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
            Environment::{GetEnvironmentVariableW, SetEnvironmentVariableW},
            Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
            Threading::GetCurrentThreadId,
        },
        UI::WindowsAndMessaging::{
            DispatchMessageW, GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostQuitMessage,
            TranslateMessage, WM_USER,
        },
    },
    core::w,
};

pub(super) trait Platform {
    fn queue(&self) -> u32;
    fn enter_com(&self) -> bool;
    fn leave_com(&self);
    fn resume_link(&self) -> bool;
    fn pump(&self, session: &Session) -> Result<bool, ()>;
    fn quit(&self);
}

pub(super) struct Win32;

// The installer sets this token only during an approved in-place upgrade.
const RESUME_VERSION: &str = "1.1.7.26";

fn approved_version(version: &[u16], n: u32) -> bool {
    version
        .get(..n as usize)
        .is_some_and(|v| v.iter().copied().eq(RESUME_VERSION.encode_utf16()))
}

#[cfg(test)]
#[test]
fn resume_token_matches_the_product_and_rejects_truncated_values() {
    let settings = include_str!(
        "../../../../Lumedesktop-1.1.7/native-rebuild/core/application_settings/application_settings.h"
    );
    assert!(settings.contains(&format!("CurrentVersion[] = \"{RESUME_VERSION}\";")));
    let token: Vec<_> = RESUME_VERSION.encode_utf16().collect();
    assert!(approved_version(&token, token.len() as u32));
    assert!(!approved_version(&token, 0));
    assert!(!approved_version(&token, token.len() as u32 - 1));
    assert!(!approved_version(&token, u32::MAX));
}

fn ticks() -> f64 {
    // Identical epoch and units to the native animation frame log.
    static FREQUENCY: OnceLock<f64> = OnceLock::new();
    let frequency = FREQUENCY.get_or_init(|| {
        let mut value = 0;
        unsafe {
            QueryPerformanceFrequency(&mut value);
        }
        value as f64
    });
    let mut counter = 0;
    unsafe {
        QueryPerformanceCounter(&mut counter);
    }
    counter as f64 * 1000.0 / frequency
}

impl Platform for Win32 {
    fn queue(&self) -> u32 {
        unsafe {
            PeekMessageW(
                &mut MSG::default(),
                null_mut(),
                WM_USER,
                WM_USER,
                PM_NOREMOVE,
            );
            GetCurrentThreadId()
        }
    }

    fn enter_com(&self) -> bool {
        unsafe { CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) >= 0 }
    }

    fn leave_com(&self) {
        unsafe {
            CoUninitialize();
        }
    }

    fn resume_link(&self) -> bool {
        // One installer-authorized restart only, never a saved auto-start flag.
        const RESUME: *const u16 = w!("LUMADESK_RESUME_ACTIVE_LINK");
        let mut version = [0; 16];
        let n =
            unsafe { GetEnvironmentVariableW(RESUME, version.as_mut_ptr(), version.len() as u32) };
        if n == 0 {
            return false;
        }
        unsafe {
            SetEnvironmentVariableW(RESUME, null());
        }
        approved_version(&version, n)
    }

    fn pump(&self, session: &Session) -> Result<bool, ()> {
        const SHELL_WAKE: u32 = lens_widget_ui::messages::SHELL_WAKE;
        let mut msg = MSG::default();
        match unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } {
            -1 => return Err(()),
            0 => return Ok(false),
            _ => {}
        }
        if msg.message == SHELL_WAKE {
            session.drain();
        } else {
            unsafe {
                TranslateMessage(&msg);
            }
            let start = ticks();
            unsafe {
                DispatchMessageW(&msg);
            }
            let elapsed = ticks() - start;
            if elapsed > 6.0 {
                (session.host.slow)(session.host.context, &msg, start, elapsed);
            }
        }
        Ok(true)
    }

    fn quit(&self) {
        unsafe {
            PostQuitMessage(0);
        }
    }
}

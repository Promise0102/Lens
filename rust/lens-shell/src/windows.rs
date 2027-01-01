use super::{Shell, desktop::Session, parse, start};
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HINSTANCE},
    System::Threading::{CreateEventW, CreateMutexW, OpenEventW, ReleaseMutex},
    UI::{
        HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
        WindowsAndMessaging::{FindWindowW, MB_ICONINFORMATION, MessageBoxW, PostMessageW},
    },
};
use windows_sys::core::w;

const MARKER: *const u16 = w!("Local\\LumaDeskWindow.135");
const TRAY_OPEN: u32 = lens_widget_ui::messages::TRAY_OPEN;

struct Instance {
    mutex: HANDLE,
    owner: bool,
}

impl Drop for Instance {
    fn drop(&mut self) {
        // Only a successful creator owns the mutex. Reopening it grants no ownership.
        unsafe {
            if self.owner {
                ReleaseMutex(self.mutex);
            }
            CloseHandle(self.mutex);
        }
    }
}

struct Host(HINSTANCE);

#[repr(C)]
struct Startup {
    hidden: bool,
    radial: bool,
    notes: bool,
    minimize: bool,
}

#[repr(C)]
struct OwnedDesktop {
    session: *mut c_void,
    owner: *mut c_void,
    destroy: Option<extern "C" fn(*mut c_void, i32)>,
}

unsafe extern "C" {
    fn lens_native_create_desktop(module: HINSTANCE, startup: Startup) -> OwnedDesktop;
}

impl Shell for Host {
    type Instance = Instance;

    fn claim(&self) -> Result<(Instance, bool), ()> {
        // Capture last error before making another system call.
        unsafe {
            let mutex = CreateMutexW(null(), 1, w!("Local\\LumeNativeShell1021"));
            let owner = GetLastError() != ERROR_ALREADY_EXISTS;
            if mutex.is_null() {
                return Err(());
            }
            Ok((Instance { mutex, owner }, owner))
        }
    }

    fn activate(&self) {
        unsafe {
            const SYNCHRONIZE: u32 = 0x0010_0000;
            let existing = FindWindowW(w!("LumeNativeApplicationTray"), null());
            let marker = OpenEventW(SYNCHRONIZE, 0, MARKER);
            if marker.is_null() {
                MessageBoxW(
                    null_mut(),
                    w!("请先退出当前运行的 Lume 或旧版，再打开 Lens。"),
                    w!("Lens"),
                    MB_ICONINFORMATION,
                );
            } else {
                if !existing.is_null() {
                    PostMessageW(existing, TRAY_OPEN, 0, 0);
                }
                CloseHandle(marker);
            }
        }
    }

    fn run(&self, hidden: bool) -> i32 {
        // The marker must outlive all native UI services, but not the mutex.
        unsafe {
            let marker = CreateEventW(null(), 1, 1, MARKER);
            // Temporarily disabled components keep their saved preferences.
            let desktop = lens_native_create_desktop(
                self.0,
                Startup {
                    hidden,
                    radial: false,
                    notes: false,
                    minimize: false,
                },
            );
            let result = if let Some(session) = desktop.session.cast::<Session>().as_ref() {
                super::desktop::lens_desktop_run(session)
            } else {
                1
            };
            if let Some(destroy) = desktop.destroy {
                destroy(desktop.owner, result);
            }
            if !marker.is_null() {
                CloseHandle(marker);
            }
            result
        }
    }
}

// The regular WinMainCRTStartup still initializes the CRT and native resources.
#[unsafe(no_mangle)]
pub extern "system" fn WinMain(instance: HINSTANCE, _: HINSTANCE, _: *mut u8, _: i32) -> i32 {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    start(&Host(instance), parse(std::env::args_os().skip(1)))
}

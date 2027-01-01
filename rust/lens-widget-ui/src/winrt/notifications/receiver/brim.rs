//! Local BrimDeck adapter (Apache-2.0, see licenses/BrimDeck-SOURCES.md).
//! Bind the companion beside the current executable, never the working directory.
use serde_json::Value;
use std::{
    ffi::{CStr, c_char},
    os::windows::ffi::OsStrExt,
    sync::OnceLock,
};
use windows_sys::Win32::System::LibraryLoader::*;

type Invoke = unsafe extern "C" fn(*const u8, usize) -> *mut c_char;
type Free = unsafe extern "C" fn(*mut c_char);
struct Api(Invoke, Free);
impl Api {
    fn bind() -> Option<Self> {
        let exe = std::env::current_exe().ok()?;
        let path = exe.parent()?.join("Brim").join("lens_brim.dll");
        let path: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        unsafe {
            let dll = LoadLibraryExW(
                path.as_ptr(),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            );
            if dll.is_null() {
                return None;
            }
            // The DLL owns process-wide workers and remains loaded for their lifetime.
            let run = GetProcAddress(dll, c"lens_brim_invoke".as_ptr().cast())?;
            let free = GetProcAddress(dll, c"lens_brim_free".as_ptr().cast())?;
            Some(Self(
                std::mem::transmute::<unsafe extern "system" fn() -> isize, Invoke>(run),
                std::mem::transmute::<unsafe extern "system" fn() -> isize, Free>(free),
            ))
        }
    }
}
pub(super) fn invoke(request: Value) -> Value {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    let Some(api) = API.get_or_init(Api::bind) else {
        return Value::Null;
    };
    let Ok(data) = serde_json::to_vec(&request) else {
        return Value::Null;
    };
    unsafe {
        let result = (api.0)(data.as_ptr(), data.len());
        if result.is_null() {
            return Value::Null;
        }
        let parsed = serde_json::from_slice(CStr::from_ptr(result).to_bytes()).unwrap_or_default();
        (api.1)(result);
        parsed
    }
}

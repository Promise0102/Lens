//! Windows ships ICU as an optional system library. Keep the loader and
//! calendar on the owning worker, and never silently replace an unknown zone.
use super::*;
use windows_sys::Win32::System::{
    LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
    Time::{
        DYNAMIC_TIME_ZONE_INFORMATION, FileTimeToSystemTime, GetDynamicTimeZoneInformation,
        SystemTimeToTzSpecificLocalTime,
    },
};

type Handle = *mut c_void;
type Open = unsafe extern "C" fn(*const u16, i32, *const u8, i32, &mut i32) -> Handle;
type Close = unsafe extern "C" fn(Handle);
type Set = unsafe extern "C" fn(Handle, f64, &mut i32);
type Get = unsafe extern "C" fn(Handle, i32, &mut i32) -> i32;
type Canonical = unsafe extern "C" fn(*const u16, i32, *mut u16, i32, &mut i8, &mut i32) -> i32;
type WindowsZone = unsafe extern "C" fn(*const u16, i32, *const u8, *mut u16, i32, &mut i32) -> i32;
struct Library(HMODULE);
impl Drop for Library {
    fn drop(&mut self) {
        unsafe {
            FreeLibrary(self.0);
        }
    }
}
struct Calendar {
    open: Open,
    close: Close,
    set: Set,
    get: Get,
    canonical: Canonical,
    current: Handle,
    name: String,
}
impl Drop for Calendar {
    fn drop(&mut self) {
        if !self.current.is_null() {
            unsafe {
                (self.close)(self.current);
            }
        }
    }
}
#[derive(Default)]
pub(super) struct Zone {
    calendar: Option<Calendar>,
    windows: Option<WindowsZone>,
    // Drop after Calendar so that ucal_close remains valid.
    _library: Option<Library>,
}
fn valid(name: &str) -> bool {
    (1..=128).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'+' | b'-'))
}
impl Zone {
    pub(super) fn new() -> Self {
        unsafe {
            let dll = LoadLibraryExW(w!("icu.dll").0, null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if dll.is_null() {
                return Self::default();
            }
            // Each entry uses the stable C ABI declared in the Windows ICU SDK.
            macro_rules! load {
                ($name:expr,$ty:ty) => {
                    GetProcAddress(dll, $name.as_ptr().cast()).map(|ptr| {
                        std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(ptr)
                    })
                };
            }
            let calendar = (|| {
                Some(Calendar {
                    open: load!(c"ucal_open", Open)?,
                    close: load!(c"ucal_close", Close)?,
                    set: load!(c"ucal_setMillis", Set)?,
                    get: load!(c"ucal_get", Get)?,
                    canonical: load!(c"ucal_getCanonicalTimeZoneID", Canonical)?,
                    current: null_mut(),
                    name: String::new(),
                })
            })();
            Self {
                calendar,
                windows: load!(c"ucal_getTimeZoneIDForWindowsID", WindowsZone),
                _library: Some(Library(dll)),
            }
        }
    }
    fn system(&self) -> Option<String> {
        let convert = self.windows?;
        let mut info = DYNAMIC_TIME_ZONE_INFORMATION::default();
        if unsafe { GetDynamicTimeZoneInformation(&mut info) } == u32::MAX {
            return None;
        }
        let n = info.TimeZoneKeyName.iter().position(|&c| c == 0)?;
        if n == 0 {
            return None;
        }
        let mut out = [0u16; 256];
        let mut err = 0;
        let n = unsafe {
            convert(
                info.TimeZoneKeyName.as_ptr(),
                n as i32,
                null(),
                out.as_mut_ptr(),
                out.len() as i32,
                &mut err,
            )
        };
        if err > 0 || !(1..256).contains(&n) {
            return None;
        }
        let name = String::from_utf16(&out[..n as usize]).ok()?;
        valid(&name).then_some(name)
    }
    pub(super) fn local(&mut self, utc: i64, name: &str) -> Option<String> {
        if !(0..=253402300799999).contains(&utc) || !valid(name) {
            return None;
        }
        let c = self.calendar.as_mut()?;
        unsafe {
            if name != c.name || c.current.is_null() {
                let input: Vec<_> = name.encode_utf16().collect();
                let mut out = [0u16; 256];
                let mut known = 0i8;
                let mut err = 0;
                (c.canonical)(
                    input.as_ptr(),
                    input.len() as _,
                    out.as_mut_ptr(),
                    out.len() as _,
                    &mut known,
                    &mut err,
                );
                if err > 0 || known == 0 {
                    return None;
                }
                let next = (c.open)(
                    input.as_ptr(),
                    input.len() as _,
                    c"en_US_POSIX".as_ptr().cast(),
                    1,
                    &mut err,
                );
                if err > 0 || next.is_null() {
                    if !next.is_null() {
                        (c.close)(next);
                    }
                    return None;
                }
                if !c.current.is_null() {
                    (c.close)(c.current);
                }
                c.current = next;
                c.name = name.to_owned();
            }
            let mut err = 0;
            (c.set)(c.current, utc as f64, &mut err);
            let base = (c.get)(c.current, 15, &mut err);
            let dst = (c.get)(c.current, 16, &mut err);
            let offset = i64::from(base) + i64::from(dst);
            if err > 0 || offset.abs() > 86_400_000 || offset % 60_000 != 0 {
                return None;
            }
            forecast::formatted(utc, (offset / 60_000) as i32)
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_zone_new() -> *mut Zone {
    Box::into_raw(Box::new(Zone::new()))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_weather_zone_free(zone: *mut Zone) {
    unsafe {
        drop(Box::from_raw(zone));
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_zone_system(zone: &Zone, out: Output) -> bool {
    zone.system().is_some_and(|s| out.send(s.as_bytes()))
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_zone_local(zone: &mut Zone, utc: i64, name: Bytes, out: Output) -> bool {
    if !(1..=128).contains(&name.len) {
        return false;
    }
    let Some(name) = name.bytes().and_then(|b| std::str::from_utf8(b).ok()) else {
        return false;
    };
    zone.local(utc, name)
        .is_some_and(|s| out.send(s.as_bytes()))
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_local_system(utc: i64, out: Output) -> bool {
    let Some(t) = utc
        .checked_add(11644473600000)
        .and_then(|v| u64::try_from(v).ok())
        .and_then(|v| v.checked_mul(10_000))
    else {
        return false;
    };
    let ticks = FILETIME {
        dwLowDateTime: t as u32,
        dwHighDateTime: (t >> 32) as u32,
    };
    let mut universal = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    unsafe {
        if FileTimeToSystemTime(&ticks, &mut universal) == 0
            || SystemTimeToTzSpecificLocalTime(null(), &universal, &mut local) == 0
        {
            return false;
        }
    }
    out.send(
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}",
            local.wYear, local.wMonth, local.wDay, local.wHour, local.wMinute
        )
        .as_bytes(),
    )
}

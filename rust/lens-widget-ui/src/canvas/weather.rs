//! Weather worker and owner-thread window adapters. All spans are synchronous
//! borrows. Outbound strings are copied by the caller before the callback returns.
use super::*;
use lens_core::weather as forecast;
use windows_sys::Win32::Globalization::{GetUserDefaultGeoName, GetUserDefaultLocaleName};
mod cache;
mod http;
mod tips;
mod zone;

#[repr(C)]
#[derive(Clone, Copy)]
struct Bytes {
    data: *const u8,
    len: usize,
}
impl Bytes {
    fn bytes(&self) -> Option<&[u8]> {
        if self.len == 0 {
            return Some(&[]);
        }
        if self.data.is_null() || self.len > isize::MAX as usize {
            return None;
        }
        Some(unsafe { std::slice::from_raw_parts(self.data, self.len) })
    }
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Output {
    ctx: *mut c_void,
    put: extern "C" fn(*mut c_void, Bytes) -> bool,
}
impl Output {
    fn send(&self, bytes: &[u8]) -> bool {
        (self.put)(
            self.ctx,
            Bytes {
                data: bytes.as_ptr(),
                len: bytes.len(),
            },
        )
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_weather_wall_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(-1, |d| d.as_millis() as i64)
}
fn country(data: &[u16]) -> Option<[u8; 2]> {
    let &[a, b] = data else {
        return None;
    };
    let code = [u8::try_from(a).ok()?, u8::try_from(b).ok()?];
    code.iter().all(u8::is_ascii_uppercase).then_some(code)
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_country_codes(out: Output) {
    let mut region = [0u16; 16];
    let mut locale = [0u16; 85];
    let first = if unsafe { GetUserDefaultGeoName(region.as_mut_ptr(), region.len() as _) } > 0 {
        country(region.split(|&c| c == 0).next().unwrap_or_default())
    } else {
        None
    };
    if let Some(code) = first {
        out.send(&code);
    }
    if unsafe { GetUserDefaultLocaleName(locale.as_mut_ptr(), locale.len() as _) } > 0 {
        let name = locale.split(|&c| c == 0).next().unwrap_or_default();
        if let Some(index) = name.iter().rposition(|&c| c == 45) {
            if let Some(code) = country(&name[index + 1..]).filter(|&c| Some(c) != first) {
                out.send(&code);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn region_requires_two_uppercase_ascii_letters() {
        assert_eq!(country(&[67, 78]), Some(*b"CN"));
        assert_eq!(country(&[67, 110]), None);
        assert_eq!(country(&[67, 78, 0]), None);
        assert_eq!(country(&[323, 78]), None);
    }
}

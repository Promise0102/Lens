//! Preserve Windows invariant path casing. Only search keys use NFKC and
//! linguistic casing: folding a lookup key can conflate distinct file names.
use super::{Text, Wide, bytes, c_void};
use crate::organizer::MAX_TEXT;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LCMapStringEx(
        locale: *const u16,
        flags: u32,
        src: *const u16,
        n: i32,
        dst: *mut u16,
        capacity: i32,
        version: *const (),
        reserved: *const (),
        sort: isize,
    ) -> i32;
    fn CompareStringOrdinal(a: *const u16, n: i32, b: *const u16, m: i32, insensitive: i32) -> i32;
}
#[link(name = "normaliz")]
unsafe extern "system" {
    fn NormalizeString(form: i32, src: *const u16, n: i32, dst: *mut u16, capacity: i32) -> i32;
}
pub(super) fn equal(a: &[u16], b: &[u16]) -> bool {
    if a.is_empty() || b.is_empty() || a.len() > MAX_TEXT || b.len() > MAX_TEXT {
        return false;
    }
    // CSTR_EQUAL. Use explicit lengths and never assume a trailing NUL.
    unsafe { CompareStringOrdinal(a.as_ptr(), a.len() as i32, b.as_ptr(), b.len() as i32, 1) == 2 }
}
fn nfkc(src: &[u16]) -> Option<Vec<u16>> {
    const NORMALIZATION_KC: i32 = 5;
    let convert = |out: &mut [u16]| {
        // Windows first estimates the length and may request a larger slice.
        let dst = if out.is_empty() {
            std::ptr::null_mut()
        } else {
            out.as_mut_ptr()
        };
        unsafe {
            NormalizeString(
                NORMALIZATION_KC,
                src.as_ptr(),
                src.len() as i32,
                dst,
                out.len() as i32,
            )
        }
    };
    let mut size = convert(&mut []);
    for _ in 0..3 {
        if !(1..=MAX_TEXT as i32).contains(&size) {
            return None;
        }
        let mut out = vec![0; size as usize];
        let n = convert(&mut out);
        if n > 0 {
            out.truncate(n as usize);
            return Some(out);
        }
        if n == 0 || std::io::Error::last_os_error().raw_os_error() != Some(122) {
            return None;
        }
        size = n.checked_neg()?;
    }
    None
}
pub(super) fn key(raw: &str, search: bool) -> Option<String> {
    if raw.is_empty() || raw.len() > MAX_TEXT {
        return None;
    }
    let mut src: Vec<u16> = raw.encode_utf16().collect();
    if search {
        src = nfkc(&src)?;
    }
    const LCMAP_LOWERCASE: u32 = 0x100;
    const LCMAP_LINGUISTIC_CASING: u32 = 0x1000000;
    let flags = LCMAP_LOWERCASE | if search { LCMAP_LINGUISTIC_CASING } else { 0 };
    let convert = |out: &mut [u16]| {
        let dst = if out.is_empty() {
            std::ptr::null_mut()
        } else {
            out.as_mut_ptr()
        };
        // LOCALE_NAME_INVARIANT is an empty, NUL-terminated wide string.
        unsafe {
            LCMapStringEx(
                [0u16].as_ptr(),
                flags,
                src.as_ptr(),
                src.len() as i32,
                dst,
                out.len() as i32,
                std::ptr::null(),
                std::ptr::null(),
                0,
            )
        }
    };
    let n = convert(&mut []);
    if !(1..=MAX_TEXT as i32).contains(&n) {
        return None;
    }
    let mut out = vec![0; n as usize];
    if convert(&mut out) != n {
        return None;
    }
    String::from_utf16(&out).ok()
}

#[unsafe(no_mangle)]
extern "C" fn lens_organizer_wide(
    raw: Text,
    ctx: *mut c_void,
    emit: extern "C" fn(*mut c_void, Wide),
) {
    if raw.slice().len() > MAX_TEXT {
        return;
    }
    if let Some(text) = raw.text() {
        emit(ctx, Wide::new(&text.encode_utf16().collect::<Vec<_>>()));
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_utf8(
    raw: Wide,
    ctx: *mut c_void,
    emit: extern "C" fn(*mut c_void, Text),
) {
    if raw.slice().len() > MAX_TEXT {
        return;
    }
    if let Ok(text) = String::from_utf16(raw.slice()) {
        emit(ctx, bytes(&text));
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_text_key(
    raw: Text,
    search: bool,
    ctx: *mut c_void,
    emit: extern "C" fn(*mut c_void, Text),
) {
    if let Some(text) = raw.text().and_then(|s| key(s, search)) {
        emit(ctx, bytes(&text));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filenames_and_search_have_different_equivalence_rules() {
        assert_eq!(key("𝐀😀Ｋ", true), Some("a😀k".into()));
        assert_ne!(key("𝐀😀Ｋ", false), key("a😀k", false));
        assert_eq!(key("e\u{301}桌面🧪", true), key("É桌面🧪", true));
        assert_ne!(key("e\u{301}桌面🧪", false), key("É桌面🧪", false));
        assert_ne!(key("甲\0乙", false), key("甲", false));
        assert_eq!(key("", true), None);
    }
}

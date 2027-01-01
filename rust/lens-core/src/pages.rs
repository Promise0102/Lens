//! Manager page protocols shared by the native host and WebView.
//! All borrowed UTF-16 inputs are bounded before decoding. The native side
//! owns the result buffers and no borrowed data crosses the return boundary.

#[repr(C)]
pub struct Input {
    data: *const u16,
    len: usize,
}
impl Input {
    unsafe fn read(self, max: usize) -> Option<String> {
        if self.len == 0 || self.len > max || self.data.is_null() {
            return None;
        }
        // SAFETY: each FFI caller lends the specified immutable UTF-16 slice.
        let units = unsafe { std::slice::from_raw_parts(self.data, self.len) };
        String::from_utf16(units).ok()
    }
}

#[repr(C)]
struct Text<const N: usize> {
    len: u16,
    bytes: [u8; N],
}
impl<const N: usize> Default for Text<N> {
    fn default() -> Self {
        Self {
            len: 0,
            bytes: [0; N],
        }
    }
}
impl<const N: usize> Text<N> {
    fn new(s: &str) -> Option<Self> {
        let mut text = Self::default();
        text.bytes.get_mut(..s.len())?.copy_from_slice(s.as_bytes());
        text.len = u16::try_from(s.len()).ok()?;
        Some(text)
    }
}

macro_rules! decoder {
    ($name:ident, $result:ty, $max:expr, $decode:ident) => {
        /// # Safety
        /// Non-null input must be readable for its stated length. Non-null
        /// output must point to writable, exclusive storage of the ABI type.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name(input: Input, out: *mut $result) -> bool {
            if out.is_null() {
                return false;
            }
            let Some(text) = (unsafe { input.read($max) }) else {
                return false;
            };
            let Some(value) = $decode(&text) else {
                return false;
            };
            unsafe {
                out.write(value);
            }
            true
        }
    };
}

mod controls;
pub use controls::{decode_layout, encode_layout, valid_radial_shortcut};
mod commands;
mod lifecycle;
mod protocol;
mod system;

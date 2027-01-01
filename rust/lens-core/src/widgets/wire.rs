//! Borrowed UTF-8 spans. Host and Rust copy all results synchronously.
use std::ffi::c_void;
pub(crate) type Ptr = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct Str {
    data: *const u8,
    size: usize,
}
impl Str {
    pub(crate) fn new(value: &str) -> Self {
        Self {
            data: value.as_ptr(),
            size: value.len(),
        }
    }
    pub(crate) fn get(&self) -> Option<&str> {
        if self.size == 0 {
            return Some("");
        }
        if self.data.is_null() || self.size > 4 * 1024 * 1024 + 16384 {
            return None;
        }
        // SAFETY: C++ and Rust both keep the referenced buffer alive for this call.
        std::str::from_utf8(unsafe { std::slice::from_raw_parts(self.data, self.size) }).ok()
    }
    pub(crate) fn owned(&self) -> Option<String> {
        self.get().map(str::to_owned)
    }
}
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Sink {
    context: Ptr,
    write: extern "C" fn(Ptr, Str) -> bool,
}
impl Sink {
    pub(crate) fn send(self, text: &str) -> bool {
        (self.write)(self.context, Str::new(text))
    }
    pub(crate) fn receive(call: impl FnOnce(Sink) -> bool) -> Option<String> {
        extern "C" fn accept(ctx: Ptr, v: Str) -> bool {
            if let Some(value) = v.get() {
                // SAFETY: ctx points to the local String below, for this synchronous invocation only.
                unsafe {
                    *ctx.cast::<String>() = value.to_owned();
                }
                true
            } else {
                false
            }
        }
        let mut value = String::new();
        call(Sink {
            context: (&raw mut value).cast(),
            write: accept,
        })
        .then_some(value)
    }
}

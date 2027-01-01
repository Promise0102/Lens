//! Physical-pixel screenshot editing. The Windows host owns the captured buffers,
//! native controls and graphics contexts. All borrows last for one synchronous call.
mod editor;
mod layout;
mod model;
mod paint;
mod pixels;

use editor::*;
use layout::*;
use model::*;

#[repr(C)]
#[derive(Clone, Copy)]
struct View<T> {
    ptr: *const T,
    len: usize,
}
impl<T> From<&[T]> for View<T> {
    fn from(s: &[T]) -> Self {
        Self {
            ptr: s.as_ptr(),
            len: s.len(),
        }
    }
}
impl<T> View<T> {
    fn slice(&self) -> &[T] {
        if self.len == 0 || self.ptr.is_null() {
            return &[];
        }
        // SAFETY: only built from live Rust slices or the adapter's const vector/string spans.
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }
}

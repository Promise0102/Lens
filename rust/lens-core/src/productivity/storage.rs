//! Synchronous file operations on the host's IFileStore. All paths and the
//! decision to commit, recover or isolate a file are owned by the Rust caller.
use super::text::Text;
use std::ffi::c_void;

#[repr(C)]
pub(super) struct Slice<T> {
    data: *const T,
    count: usize,
}
impl<T> Slice<T> {
    pub fn new(items: &[T]) -> Self {
        Self {
            data: items.as_ptr(),
            count: items.len(),
        }
    }
    pub fn get(&self) -> &[T] {
        if self.count == 0 {
            return &[];
        }
        // SAFETY: the caller borrows contiguous storage throughout this call.
        unsafe { std::slice::from_raw_parts(self.data, self.count) }
    }
}
pub(super) type Output = extern "C" fn(*mut c_void, Text) -> bool;

#[repr(C)]
pub(super) struct Files {
    ctx: *mut c_void,
    exists: extern "C" fn(*mut c_void, Text) -> i32,
    read: extern "C" fn(*mut c_void, Text, usize, &mut Text) -> bool,
    write: extern "C" fn(*mut c_void, Text, Text) -> bool,
    rename: extern "C" fn(*mut c_void, Text, Text) -> bool,
    remove: extern "C" fn(*mut c_void, Text) -> bool,
}
pub(super) enum Failure {
    Write,
    Replace,
}
impl Files {
    pub fn exists(&self, path: &str) -> Option<bool> {
        match (self.exists)(self.ctx, Text::new(path)) {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }
    pub fn read(&mut self, path: &str, limit: usize) -> Option<&[u8]> {
        let mut data = Text::default();
        if !(self.read)(self.ctx, Text::new(path), limit, &mut data) || data.len > limit {
            return None;
        }
        if data.len == 0 {
            return Some(&[]);
        }
        // SAFETY: the host owns the read buffer until the next read. The
        // mutable borrow prevents a second read while bytes are still in use.
        Some(unsafe { std::slice::from_raw_parts(data.data, data.len) })
    }
    pub fn rename(&self, from: &str, to: &str) -> bool {
        (self.rename)(self.ctx, Text::new(from), Text::new(to))
    }
    pub fn replace(&self, path: &str, value: &str) -> Result<(), (Failure, bool)> {
        let tmp = format!("{path}.tmp");
        let failure = if !(self.write)(self.ctx, Text::new(&tmp), Text::new(value)) {
            Failure::Write
        } else if !self.rename(&tmp, path) {
            Failure::Replace
        } else {
            return Ok(());
        };
        Err((failure, (self.remove)(self.ctx, Text::new(&tmp))))
    }
}

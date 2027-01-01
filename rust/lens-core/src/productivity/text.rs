//! Borrowed UTF-8 from the host, including malformed input for validation.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(super) struct Text {
    pub data: *const u8,
    pub len: usize,
}
impl Text {
    pub fn new(s: &str) -> Self {
        Self {
            data: s.as_ptr(),
            len: s.len(),
        }
    }
    pub fn bytes(&self) -> &[u8] {
        if self.len == 0 {
            return &[];
        }
        // SAFETY: host strings (or locally constructed slices) stay live
        // for the synchronous call; these views are never retained.
        unsafe { std::slice::from_raw_parts(self.data, self.len) }
    }
    pub fn read(&self) -> Option<&str> {
        std::str::from_utf8(self.bytes()).ok()
    }
    pub fn json(&self) -> Option<serde_json::Value> {
        let bytes = self.bytes();
        serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)).ok()
    }
    pub fn prefix(&self) -> &str {
        let bytes = self.bytes();
        std::str::from_utf8(bytes).unwrap_or_else(|err| {
            // SAFETY: valid_up_to is the UTF-8 decoder's complete prefix.
            unsafe { std::str::from_utf8_unchecked(&bytes[..err.valid_up_to()]) }
        })
    }
}
pub fn note_space(c: char) -> bool {
    matches!(c,'\t'..='\r'|' '|'\u{a0}'|'\u{3000}'|'\u{feff}'|'\u{2000}'..='\u{200a}'|'\u{2028}'|'\u{2029}')
}
pub(super) fn task_space(c: char) -> bool {
    note_space(c) || matches!(c, '\u{1680}' | '\u{202f}' | '\u{205f}')
}
#[unsafe(no_mangle)]
extern "C" fn lens_task_length(data: *const u8, len: usize, max: usize) -> bool {
    Text { data, len }
        .read()
        .is_some_and(|s| s.encode_utf16().count() <= max)
}
#[unsafe(no_mangle)]
extern "C" fn lens_task_trim(data: *const u8, len: usize, start: &mut usize, count: &mut usize) {
    let text = Text { data, len };
    if let Some(s) = text.read() {
        let head = s.trim_start_matches(task_space);
        *start = s.len() - head.len();
        *count = head.trim_end_matches(task_space).len();
    }
}

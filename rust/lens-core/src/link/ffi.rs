//! Mirrored by link_ffi.h. Each host call is synchronous, with no pointers
//! retained by either side. Modal operations are returned to the UI loop so
//! re-entrant messages cannot alias a mutable borrow of the session.
use super::*;

#[unsafe(export_name = "lens_link_port")]
pub(super) static PORT: u32 = 6779;

#[repr(C)]
pub(super) struct Text {
    ptr: *const u8,
    len: usize,
}
impl Text {
    pub(super) fn read(&self, max: usize) -> Option<&str> {
        if self.len == 0 {
            return Some("");
        }
        if self.len > max || self.ptr.is_null() {
            return None;
        }
        // SAFETY: all native views are borrowed through the outer call. The
        // result of a host query is copied before the next callback.
        std::str::from_utf8(unsafe { std::slice::from_raw_parts(self.ptr, self.len) }).ok()
    }
}
impl From<&str> for Text {
    fn from(value: &str) -> Self {
        Self {
            ptr: value.as_ptr(),
            len: value.len(),
        }
    }
}
#[repr(C)]
pub(super) struct Output {
    ctx: *mut c_void,
    write: extern "C" fn(*mut c_void, Text) -> bool,
}
impl Output {
    pub(super) fn emit(&self, s: &str) -> bool {
        (self.write)(self.ctx, s.into())
    }
}

#[repr(C)]
pub(super) struct Address {
    pub ip: Text,
    pub name: Text,
}
#[repr(i32)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Op {
    Active,
    HasDrop,
    ExitStatus,
    Stop,
    StartDrop,
    DropFailed,
    RefreshAddresses,
    ClearAddresses,
    Enqueue,
    Ordinary,
    Save,
    PasteEnabled,
    PasteEnable,
    PasteDisable,
    PasteClear,
    PasteCount,
    Limit,
    Configure,
    Scan,
    Watch,
    ProgressStop,
    OrdinaryDirectory,
    MissingConfig,
    OtherInstance,
    ValidFolder,
    SetFolder,
}
#[repr(i32)]
#[derive(Clone, Copy)]
pub(super) enum Query {
    Folder,
    Start,
}
#[repr(C)]
pub(super) struct Host {
    pub ctx: *mut c_void,
    pub invoke: extern "C" fn(*mut c_void, Op, Text, i32, *const Look) -> i32,
    pub query: extern "C" fn(*mut c_void, Query) -> Text,
}

impl Host {
    pub(super) fn call(&self, op: Op) -> i32 {
        (self.invoke)(self.ctx, op, "".into(), 0, std::ptr::null())
    }
    pub(super) fn do_op(&self, op: Op) -> bool {
        self.call(op) > 0
    }
    pub(super) fn text(&self, op: Op, s: &str) -> bool {
        (self.invoke)(self.ctx, op, s.into(), 0, std::ptr::null()) > 0
    }
    pub(super) fn ready(&self) -> bool {
        self.do_op(Op::Active) && self.do_op(Op::HasDrop)
    }
    pub(super) fn configure(&self, look: &Look) {
        (self.invoke)(self.ctx, Op::Configure, "".into(), 0, look);
    }
    pub(super) fn set_limit(&self, n: i32) {
        (self.invoke)(self.ctx, Op::Limit, "".into(), n, std::ptr::null());
    }
    pub(super) fn read(&self, q: Query) -> String {
        (self.query)(self.ctx, q)
            .read(32767 * 3)
            .unwrap_or(match q {
                Query::Folder => "",
                Query::Start => "start",
            })
            .to_owned()
    }
}

#[repr(i32)]
#[derive(PartialEq)]
pub(super) enum Dialog {
    Rejected,
    Handled,
    Pick,
    Open,
    Apk,
}
#[unsafe(no_mangle)]
extern "C" fn lens_link_new(verification: bool) -> *mut Session {
    Box::into_raw(Box::new(Session::new(verification)))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_link_free(s: *mut Session) {
    drop(unsafe { Box::from_raw(s) })
}
#[unsafe(no_mangle)]
extern "C" fn lens_link_shutdown(s: &mut Session, h: &Host) {
    h.do_op(Op::PasteDisable);
    s.stop(h);
    h.do_op(Op::ClearAddresses);
}
#[unsafe(no_mangle)]
extern "C" fn lens_link_restore(s: &mut Session, h: &Host, data: Text) {
    if let Some(data) = data.read(protocol::MAX_PREFS) {
        s.restore(h, data)
    }
}
#[repr(C)]
pub(super) struct Wide {
    pub ptr: *const u16,
    pub len: usize,
}
impl Wide {
    fn units(&self) -> &[u16] {
        if self.ptr.is_null() || self.len == 0 {
            return &[];
        }
        // The host lends each UTF-16 buffer through this synchronous call.
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_link_receive(s: &mut Session, h: &Host, raw: Wide) -> Dialog {
    if raw.len > 512 {
        return Dialog::Rejected;
    }
    String::from_utf16(raw.units())
        .ok()
        .and_then(|message| protocol::command(&message))
        .map_or(Dialog::Rejected, |cmd| s.receive(h, cmd))
}
#[unsafe(no_mangle)]
extern "C" fn lens_link_interface(name: Wide, tailscale: bool, out: Output) -> bool {
    let clean: Vec<_> = name
        .units()
        .iter()
        .copied()
        .filter(|unit| !matches!(unit,0..=31|127|0x202a..=0x202e|0x2066..=0x2069))
        .take(160)
        .collect();
    let value = String::from_utf16(&clean).unwrap_or_default();
    out.emit(if !value.is_empty() {
        &value
    } else if tailscale {
        "Tailscale"
    } else {
        "LAN"
    })
}
#[unsafe(no_mangle)]
extern "C" fn lens_link_path(s: &Session, out: Output) -> bool {
    out.emit(s.path())
}
#[unsafe(no_mangle)]
extern "C" fn lens_link_dialog(s: &mut Session, h: &Host, action: Dialog, ok: bool, pick: Text) {
    let done = ok
        && (action != Dialog::Pick || pick.read(32760 * 3).is_some_and(|path| s.choose(h, path)));
    s.error = if done {
        ""
    } else if action == Dialog::Apk {
        "folder"
    } else {
        "receiveConfig"
    }
    .into()
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_link_state(
    s: &Session,
    h: &Host,
    p: &Progress,
    ptr: *const Address,
    count: usize,
    out: Output,
) -> bool {
    if count > 128 || (count > 0 && ptr.is_null()) {
        return false;
    }
    let addresses = if count == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(ptr, count) }
    };
    out.emit(&s.state(h, p, addresses))
}

#[unsafe(no_mangle)]
extern "C" fn lens_link_frame(line: Text) -> *mut Frame {
    line.read(protocol::MAX_FRAME)
        .and_then(protocol::frame)
        .map_or(std::ptr::null_mut(), |v| Box::into_raw(Box::new(v)))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_link_frame_free(frame: *mut Frame) {
    drop(unsafe { Box::from_raw(frame) })
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_link_drain(
    s: &mut Session,
    h: &Host,
    failed: bool,
    frame: *mut Frame,
) -> bool {
    // A frame is consumed exactly once, even if the process exited meanwhile.
    let value = (!frame.is_null()).then(|| *unsafe { Box::from_raw(frame) });
    s.drain(h, failed, value)
}
#[unsafe(no_mangle)]
extern "C" fn lens_link_devices(
    s: &Session,
    ctx: *mut c_void,
    row: extern "C" fn(*mut c_void, Text, Text, bool) -> bool,
) -> bool {
    s.phones
        .iter()
        .all(|p| row(ctx, p.id.as_str().into(), p.name.as_str().into(), p.online))
}
#[unsafe(no_mangle)]
extern "C" fn lens_link_notify(s: &Session, h: &Host, kind: Text, app: Text) -> bool {
    h.ready()
        && kind
            .read(8)
            .zip(app.read(64))
            .and_then(|(k, a)| protocol::notification(k, a, s.codex))
            .is_some_and(|line| h.text(Op::Enqueue, &line))
}
#[unsafe(no_mangle)]
extern "C" fn lens_link_notify_failed(s: &mut Session) {
    s.error = "busy".into()
}
#[unsafe(no_mangle)]
pub(super) extern "C" fn lens_link_send(
    s: &Session,
    h: &Host,
    id: Text,
    ctx: *const c_void,
    count: usize,
    read: extern "C" fn(*const c_void, usize) -> Wide,
) -> bool {
    if s.verification || ctx.is_null() || !(1..=protocol::MAX_FILES).contains(&count) || !h.ready()
    {
        return false;
    }
    let Some(id) = id.read(32) else { return false };
    let mut paths = Vec::with_capacity(count);
    for i in 0..count {
        let view = read(ctx, i);
        if view.ptr.is_null() || !(4..=protocol::MAX_PATH_UNITS).contains(&view.len) {
            return false;
        }
        // The UI holds immutable path strings for this call. Never replace
        // malformed UTF-16 with a different, potentially valid file name.
        let Ok(path) = String::from_utf16(view.units()) else {
            return false;
        };
        paths.push(path);
    }
    protocol::send(h, &s.phones, id, &paths)
}
#[unsafe(no_mangle)]
extern "C" fn lens_link_local_address(a: u8, b: u8, tailscale: bool) -> bool {
    a == 10
        || (a == 172 && (16..=31).contains(&b))
        || (a == 192 && b == 168)
        || (tailscale && a == 100 && (64..=127).contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn adapter_labels_strip_controls_before_utf16_truncation() {
        extern "C" fn write(ctx: *mut c_void, data: Text) -> bool {
            let Some(s) = data.read(640) else {
                return false;
            };
            unsafe {
                *ctx.cast::<String>() = s.to_string();
            }
            true
        }
        for (name, tailscale, expected) in [
            ("\u{202a}网络\t\u{2069}", false, "网络"),
            ("\u{0007}", true, "Tailscale"),
            ("", false, "LAN"),
        ] {
            let data: Vec<_> = name.encode_utf16().collect();
            let mut label = String::new();
            assert!(lens_link_interface(
                Wide {
                    ptr: data.as_ptr(),
                    len: data.len()
                },
                tailscale,
                Output {
                    ctx: std::ptr::from_mut(&mut label).cast(),
                    write
                }
            ));
            assert_eq!(label, expected);
        }
    }
}

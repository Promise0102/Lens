//! No live listener, desktop, notification history or access request.
use super::*;
use std::cell::Cell;

#[derive(Default)]
struct Fixture {
    gate: u32,
    delivered: u32,
    preview: bool,
    released: u32,
}
extern "C" fn gate(ctx: Owner, generation: u64, _: u32, app: Text) -> u32 {
    let f = unsafe { &*ctx.cast::<Fixture>() };
    if generation != 7 {
        return 0;
    }
    if !app.ptr.is_null() {
        let app = unsafe { std::slice::from_raw_parts(app.ptr, app.size) };
        if !app.iter().copied().eq("QQ".encode_utf16()) {
            return 1;
        }
    }
    f.gate
}
extern "C" fn publish(
    ctx: Owner,
    _: u64,
    _: u32,
    _: i64,
    _: Text,
    _: *mut Seen,
    text: *const c_void,
) {
    let f = unsafe { &mut *ctx.cast::<Fixture>() };
    f.delivered += 1;
    f.preview = !text.is_null();
}
extern "C" fn signal(ctx: usize, _: u64, _: u32, _: bool, release: bool) {
    if release {
        unsafe {
            (*(ctx as *mut Fixture)).released += 1;
        }
    }
}
extern "C" fn status(_: Owner, _: u64, _: u32) {}
extern "C" fn take(_: Owner, _: u64) -> *mut Batch {
    std::ptr::null_mut()
}
extern "C" fn log(_: Owner, _: u64, _: u32) -> bool {
    false
}
extern "C" fn failure(_: Owner, _: *const c_char, _: i32) {}
fn thread(f: &mut Fixture) -> Thread {
    let ctx = std::ptr::from_mut(f);
    let host = Host {
        owner: ctx.cast(),
        weak: ctx as usize,
        signal,
        gate,
        status,
        take,
        publish,
        log,
        failure,
    };
    let mut seen = Seen::with_capacity(2048);
    lens_notice_seen_reset(&mut seen, 100);
    Thread {
        host,
        events: Arc::new(Events(ctx as usize, signal)),
        generation: 7,
        listener: None,
        subscription: None,
        no_events: false,
        logged: false,
        next: 0,
        system: false,
        seen,
        stage: c"test",
        apartment: None,
    }
}
struct Sample {
    id: u32,
    time: i64,
    name: &'static str,
    identities: Cell<u32>,
    content_reads: Cell<u32>,
}
impl Sample {
    fn new() -> Self {
        Self {
            id: 41,
            time: 101,
            name: "QQ",
            identities: Cell::new(0),
            content_reads: Cell::new(0),
        }
    }
}
impl Envelope for Sample {
    fn metadata(&self) -> Result<(u32, i64)> {
        Ok((self.id, self.time))
    }
    fn identity(&self) -> Result<windows_core::HSTRING> {
        self.identities.set(self.identities.get() + 1);
        Ok(self.name.into())
    }
    fn content(&self) -> *const c_void {
        self.content_reads.set(self.content_reads.get() + 1);
        std::ptr::from_ref(self).cast()
    }
}
#[test]
fn stale_unknown_unrelated_and_removed_rows_never_touch_text() {
    let mut fixture = Fixture {
        gate: 3,
        ..Default::default()
    };
    let mut t = thread(&mut fixture);
    let mut sample = Sample::new();
    sample.time = 99;
    t.receive(|| Ok(Access::Allowed), &sample, None, true, &mut 0)
        .unwrap();
    sample.time = 101;
    t.receive(
        || Ok(Access::Allowed),
        &sample,
        Some((77, &[])),
        true,
        &mut 0,
    )
    .unwrap();
    assert_eq!(sample.identities.get(), 0);
    t.receive(
        || Ok(Access::Allowed),
        &sample,
        Some((41, &[0x57])),
        true,
        &mut 0,
    )
    .unwrap();
    sample.name = "Chrome";
    t.receive(|| Ok(Access::Allowed), &sample, None, true, &mut 0)
        .unwrap();
    fixture.gate = 1;
    sample.name = "QQ";
    t.receive(|| Ok(Access::Allowed), &sample, None, true, &mut 0)
        .unwrap();
    assert_eq!(sample.content_reads.get(), 0);
    assert_eq!(fixture.delivered, 0);
    drop(t);
    assert_eq!(fixture.released, 1);
}
#[test]
fn revoked_or_reconfigured_during_read_never_publishes() {
    let mut fixture = Fixture {
        gate: 3,
        ..Default::default()
    };
    let mut t = thread(&mut fixture);
    let sample = Sample::new();
    for status in [Access::Denied, Access::Unspecified] {
        assert!(
            t.receive(|| Ok(status), &sample, None, true, &mut 0)
                .is_err()
        );
    }
    t.generation = 8;
    assert!(
        t.receive(|| Ok(Access::Allowed), &sample, None, true, &mut 0)
            .is_err()
    );
    assert_eq!(sample.content_reads.get(), 0);
    assert_eq!(fixture.delivered, 0);
}
#[test]
fn consent_and_final_gate_are_both_required_and_bounded() {
    let mut fixture = Fixture {
        gate: 2,
        ..Default::default()
    };
    let mut t = thread(&mut fixture);
    let sample = Sample::new();
    t.receive(|| Ok(Access::Allowed), &sample, None, true, &mut 0)
        .unwrap();
    fixture.gate = 3;
    t.receive(|| Ok(Access::Allowed), &sample, None, false, &mut 0)
        .unwrap();
    let mut full = MAX_MATCHED;
    t.receive(|| Ok(Access::Allowed), &sample, None, true, &mut full)
        .unwrap();
    assert_eq!(sample.content_reads.get(), 0);
    assert_eq!(fixture.delivered, 2);
    assert!(!fixture.preview);
    t.receive(
        || Ok(Access::Allowed),
        &sample,
        Some((41, &[0x71, 0x71])),
        true,
        &mut 0,
    )
    .unwrap();
    assert_eq!(fixture.delivered, 3);
    assert_eq!(sample.content_reads.get(), 1);
    assert!(fixture.preview);
}
#[test]
fn exact_brim_ids_and_bounded_polling() {
    let same = |a: &str, b: &str| {
        same_id(
            &a.encode_utf16().collect::<Vec<_>>(),
            &b.encode_utf16().collect::<Vec<_>>(),
        )
    };
    assert!(same(r"D:\目录\QQ.exe", r"d:\目录\qq.exe"));
    assert!(!same("QQ.exe", "QQ"));
    assert!(!same("QQ\0x", "QQ\0x"));
    assert_eq!(deadline(100, 110, false), 5110);
    assert_eq!(deadline(100, 110, true), 1100);
    assert_eq!(deadline(100, 2200, true), 2300);
    assert_eq!(size_of::<Host>(), 72);
    assert_eq!(size_of::<Poll>(), 16);
}

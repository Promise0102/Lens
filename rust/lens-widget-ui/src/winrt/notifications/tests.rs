//! No live listener, desktop, notification history or access request.
use super::*;
use std::cell::Cell;

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
#[derive(Default)]
struct Fixture {
    gate: AtomicU32,
    delivered: AtomicU32,
    preview: AtomicBool,
}
impl Host for Fixture {
    fn gate(&self, generation: u64, _: u32, app: Option<&[u16]>) -> u32 {
        if generation != 7 {
            return 0;
        }
        if app.is_some_and(|id| !id.iter().copied().eq("QQ".encode_utf16())) {
            return 1;
        }
        self.gate.load(Relaxed)
    }
    fn publish(
        &self,
        _: u64,
        _: u32,
        _: i64,
        _: &[u16],
        _: &mut Seen,
        toast: Option<&dyn Envelope>,
    ) {
        self.delivered.fetch_add(1, Relaxed);
        self.preview.store(toast.is_some(), Relaxed);
        if let Some(t) = toast {
            t.content(&mut |_, _| true).unwrap()
        }
    }
    fn signal(&self, _: u64, _: u32, _: bool) {}
    fn status(&self, _: u64, _: u32) {}
    fn take(&self, _: u64) -> Option<Batch> {
        None
    }
    fn log(&self, _: u64, _: u32) -> bool {
        false
    }
    fn failure(&self, _: &CStr, _: i32) {}
}
fn thread(f: &Arc<Fixture>) -> Thread<Fixture> {
    let mut seen = Seen::with_capacity(2048);
    seen_reset(&mut seen, 100);
    Thread {
        host: f.clone(),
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
    fn content(&self, _: &mut dyn FnMut(&[u16], bool) -> bool) -> Result<()> {
        self.content_reads.set(self.content_reads.get() + 1);
        Ok(())
    }
}
#[test]
fn stale_unknown_unrelated_and_removed_rows_never_touch_text() {
    let fixture = Arc::new(Fixture {
        gate: AtomicU32::new(3),
        ..Default::default()
    });
    let mut t = thread(&fixture);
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
    fixture.gate.store(1, Relaxed);
    sample.name = "QQ";
    t.receive(|| Ok(Access::Allowed), &sample, None, true, &mut 0)
        .unwrap();
    assert_eq!(sample.content_reads.get(), 0);
    assert_eq!(fixture.delivered.load(Relaxed), 0);
    assert_eq!(Arc::strong_count(&fixture), 2);
    drop(t);
    assert_eq!(Arc::strong_count(&fixture), 1);
}
#[test]
fn revoked_or_reconfigured_during_read_never_publishes() {
    let fixture = Arc::new(Fixture {
        gate: AtomicU32::new(3),
        ..Default::default()
    });
    let mut t = thread(&fixture);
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
    assert_eq!(fixture.delivered.load(Relaxed), 0);
}
#[test]
fn consent_and_final_gate_are_both_required_and_bounded() {
    let fixture = Arc::new(Fixture {
        gate: AtomicU32::new(2),
        ..Default::default()
    });
    let mut t = thread(&fixture);
    let sample = Sample::new();
    t.receive(|| Ok(Access::Allowed), &sample, None, true, &mut 0)
        .unwrap();
    fixture.gate.store(3, Relaxed);
    t.receive(|| Ok(Access::Allowed), &sample, None, false, &mut 0)
        .unwrap();
    let mut full = MAX_MATCHED;
    t.receive(|| Ok(Access::Allowed), &sample, None, true, &mut full)
        .unwrap();
    assert_eq!(sample.content_reads.get(), 0);
    assert_eq!(fixture.delivered.load(Relaxed), 2);
    assert!(!fixture.preview.load(Relaxed));
    t.receive(
        || Ok(Access::Allowed),
        &sample,
        Some((41, &[0x71, 0x71])),
        true,
        &mut 0,
    )
    .unwrap();
    assert_eq!(fixture.delivered.load(Relaxed), 3);
    assert_eq!(sample.content_reads.get(), 1);
    assert!(fixture.preview.load(Relaxed));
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
    // The 72-byte callback table has been retired. Only the externally exchanged records have ABI constraints.
    assert_eq!(size_of::<receiver::Snapshot>(), 64);
    assert_eq!(size_of::<receiver::Row>(), 96);
    assert_eq!(size_of::<Poll>(), 16);
}

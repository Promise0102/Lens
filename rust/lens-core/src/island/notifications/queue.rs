//! Receiver scheduling, independent of WinRT. The worker owns the mutex. Only
//! BrimDeck's per-event AUMID is copied, to verify the app after the async read.
//! Notification payloads stay on the host. A detached batch never borrows the
//! shared queue, so a removal can invalidate an in-flight GetNotification.
#[cfg(test)]
use super::borrow;
use super::{Bytes, Text, c_void};
use std::collections::VecDeque;

const MAX_EVENTS: usize = 64;
// One authenticated lens-brim/src/events.rs poll may return 256 distinct
// IDs. Reserve that batch independently of WinRT, even during handoff.
const MAX_BRIM: usize = 256;
const MAX_PENDING: usize = 20;

struct Event {
    id: u32,
    generation: u64,
    removed: bool,
    expected: Vec<u16>,
}
#[derive(Default)]
struct Events {
    items: Vec<Event>,
    removed: VecDeque<u32>,
}
impl Events {
    fn push(&mut self, event: Event) -> bool {
        let native = event.expected.is_empty();
        let limit = if native { MAX_EVENTS } else { MAX_BRIM };
        let mut matching = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| item.expected.is_empty() == native);
        let full = matching
            .next()
            .and_then(|(first, _)| (matching.count() >= limit - 1).then_some(first));
        if let Some(oldest) = full {
            self.items.remove(oldest);
        }
        self.items.push(event);
        full.is_some()
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_notice_events_new() -> *mut Events {
    Box::into_raw(Box::default())
}
// The host owns each queue/batch in a unique_ptr and drops it once.
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_notice_events_drop(queue: *mut Events) {
    if !queue.is_null() {
        drop(unsafe { Box::from_raw(queue) });
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_notice_events_clear(queue: &mut Events, reset: bool) {
    queue.items.clear();
    if reset {
        queue.removed.clear();
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_notice_was_removed(queue: &Events, id: u32) -> bool {
    queue.removed.contains(&id)
}
#[unsafe(no_mangle)]
extern "C" fn lens_notice_signal(
    queue: &mut Events,
    id: u32,
    generation: u64,
    removed: bool,
) -> bool {
    if removed {
        if !queue.removed.contains(&id) {
            if queue.removed.len() == MAX_EVENTS {
                queue.removed.pop_front();
            }
            queue.removed.push_back(id);
        }
    } else {
        queue.removed.retain(|&old| old != id);
    }
    // WinRT changes supersede outstanding events for this ID, including
    // unprocessed BrimDeck signals. Losing a change triggers a full snapshot.
    queue.items.retain(|event| event.id != id);
    queue.push(Event {
        id,
        generation,
        removed,
        expected: Vec::new(),
    })
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_notice_brim_event(
    queue: &mut Events,
    id: u32,
    generation: u64,
    app: Text,
) -> bool {
    // Push log rows must each be checked against their own AUMID. They
    // cannot resurrect a WinRT removal or supersede a different log row.
    if id == 0 || app.size == 0 || lens_notice_was_removed(queue, id) {
        return false;
    }
    queue.push(Event {
        id,
        generation,
        removed: false,
        expected: unsafe { app.units() }.to_vec(),
    })
}
pub struct Batch(Vec<Event>);
impl Batch {
    pub fn entries(&self) -> impl Iterator<Item = (u32, bool, &[u16])> {
        self.0
            .iter()
            .map(|e| (e.id, e.removed, e.expected.as_slice()))
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_notice_events_take(queue: &mut Events, generation: u64) -> *mut Batch {
    if queue.items.is_empty() {
        return std::ptr::null_mut();
    }
    let mut items = std::mem::take(&mut queue.items);
    items.retain(|event| event.generation == generation);
    Box::into_raw(Box::new(Batch(items)))
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Key {
    source: Bytes,
    id: Bytes,
}
#[repr(C)]
#[derive(Debug, PartialEq)]
struct Push {
    slot: usize,
    evict: bool,
    wake: bool,
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_notice_push(
    ctx: *const c_void,
    count: usize,
    key: unsafe extern "C" fn(*const c_void, usize) -> Key,
    new: Key,
) -> Push {
    // Sample only matching keys, never the title or body of pending messages.
    for slot in 0..count {
        let item = unsafe { key(ctx, slot) };
        if item.source.bytes() == new.source.bytes() && item.id.bytes() == new.id.bytes() {
            return Push {
                slot,
                evict: false,
                wake: true,
            };
        }
    }
    Push {
        slot: count,
        evict: count == MAX_PENDING,
        wake: count == 0,
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_notice_matches_event(key: Key, id: u32) -> bool {
    // Only canonical source:id:... matches. A popup, summary or "12" must
    // never be cancelled by a dismissal for ID 1.
    let Some(rest) = key
        .id
        .bytes()
        .strip_prefix(key.source.bytes())
        .and_then(|tail| tail.strip_prefix(b":"))
    else {
        return false;
    };
    let Some(end) = rest.iter().position(|&ch| ch == b':') else {
        return false;
    };
    let digits = &rest[..end];
    if digits.is_empty() || (digits.len() > 1 && digits[0] == b'0') {
        return false;
    }
    digits.iter().try_fold(0u32, |num, &c| {
        c.is_ascii_digit().then_some(())?;
        num.checked_mul(10)?.checked_add(u32::from(c - b'0'))
    }) == Some(id)
}
#[unsafe(no_mangle)]
extern "C" fn lens_notice_should_post(
    stopped: bool,
    count: usize,
    window: bool,
    message: u32,
    posted: bool,
) -> bool {
    !stopped && count != 0 && window && message != 0 && !posted
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn revoked_in_flight_and_later_reissued() {
        let mut events = Events::default();
        let mut app = [0xd83d, 0xde42, 0x6311];
        unsafe {
            lens_notice_brim_event(&mut events, 14, 2, borrow(&app));
            lens_notice_brim_event(&mut events, 17, 1, borrow(&app));
        }
        app.fill(0);
        let batch = unsafe { Box::from_raw(lens_notice_events_take(&mut events, 2)) };
        let mut rows = batch.entries();
        let (id, removed, expected) = rows.next().unwrap();
        assert!(rows.next().is_none());
        assert!(!removed && id == 14);
        assert!(!lens_notice_signal(&mut events, 14, 2, true));
        assert!(lens_notice_was_removed(&events, id));
        assert_eq!(expected, &[0xd83d, 0xde42, 0x6311]);
        assert!(!lens_notice_signal(&mut events, 14, 2, false));
        assert!(!lens_notice_was_removed(&events, id));
        assert_eq!(events.items.len(), 1);
        assert!(!events.items[0].removed);
        assert!(events.items[0].expected.is_empty());
    }
    #[test]
    fn detached_brim_identity_survives_a_concurrent_dismissal() {
        let mut q = Events::default();
        let app: Vec<_> = "synthetic.app".encode_utf16().collect();
        assert!(!unsafe { lens_notice_brim_event(&mut q, 8, 42, borrow(&app)) });
        let detached = lens_notice_events_take(&mut q, 42);
        assert!(!detached.is_null());
        let batch = unsafe { Box::from_raw(detached) };
        let (id, removed, expected) = batch.entries().next().unwrap();
        assert_eq!((id, removed), (8, false));
        assert!(!lens_notice_signal(&mut q, 8, 42, true));
        assert!(lens_notice_was_removed(&q, 8));
        assert_eq!(expected, app);
        drop(batch);
        lens_notice_events_clear(&mut q, true);
        assert!(!lens_notice_was_removed(&q, 8));
    }
    #[test]
    fn repeated_dismissals_do_not_extend_the_retention_window() {
        let mut q = Events::default();
        for id in 0..64 {
            assert!(!lens_notice_signal(&mut q, id, 1, true));
        }
        assert!(!lens_notice_signal(&mut q, 0, 1, true));
        assert!(lens_notice_signal(&mut q, 64, 1, true));
        assert!(!lens_notice_was_removed(&q, 0));
        assert_eq!(q.items[0].id, 2);
        assert_eq!(q.items.len(), 64);
        lens_notice_events_clear(&mut q, false);
        assert!(lens_notice_was_removed(&q, 64));
        assert!(lens_notice_events_take(&mut q, 1).is_null());
        lens_notice_events_clear(&mut q, true);
        assert!(!lens_notice_was_removed(&q, 64));
    }
    #[test]
    fn mixed_handoff_preserves_a_whole_log_batch_and_requests_reconciliation_on_loss() {
        let mut q = Events::default();
        let brim = |q: &mut Events, id| unsafe { lens_notice_brim_event(q, id, 3, borrow(&[65])) };
        for id in 1..=63 {
            assert!(!lens_notice_signal(&mut q, id, 3, false));
        }
        assert!(!brim(&mut q, 101));
        assert!(!brim(&mut q, 102));
        assert_eq!(q.items.len(), 65);
        assert!(!lens_notice_signal(&mut q, 64, 3, false));
        for id in 103..=356 {
            assert!(!brim(&mut q, id));
        }
        assert_eq!(q.items.len(), 320);
        assert_eq!(q.items[0].id, 1);
        assert_eq!(q.items[63].id, 101);
        assert_eq!(q.items.last().unwrap().id, 356);
        assert!(lens_notice_signal(&mut q, 65, 3, false));
        assert_eq!(q.items[0].id, 2);
        assert_eq!(q.items[62].id, 101);
        assert!(brim(&mut q, 357));
        assert_eq!(q.items[62].id, 102);
        assert_eq!(q.items.last().unwrap().id, 357);
        assert!(lens_notice_signal(&mut q, 102, 3, true));
        assert!(!brim(&mut q, 102));
        let dismissed: Vec<_> = q.items.iter().filter(|item| item.id == 102).collect();
        assert_eq!(dismissed.len(), 1);
        assert!(dismissed[0].removed);
        assert!(lens_notice_was_removed(&q, 102));
        // Flood both sources without a drain. No log signal may reauthorise 102.
        for id in 1_000..2_000 {
            lens_notice_signal(&mut q, id, 3, false);
            brim(&mut q, id + 3000);
        }
        assert!(lens_notice_was_removed(&q, 102));
        assert_eq!(q.items.len(), 320);
    }
    fn key(source: &'static str, id: &'static str) -> Key {
        Key {
            source: Bytes::new(source),
            id: Bytes::new(id),
        }
    }
    #[test]
    fn dismiss_only_canonical_source_and_id() {
        for value in ["qq:12:", "qq:12:1234:1"] {
            assert!(lens_notice_matches_event(key("qq", value), 12));
        }
        for value in [
            "wechat:12:",
            "qq:12",
            "qq:120:3",
            "qq:012:",
            "qq:4294967308:",
            "qq:+12:",
            "qq:summary:12:",
        ] {
            assert!(!lens_notice_matches_event(key("qq", value), 12));
        }
        assert!(lens_notice_matches_event(key("ai", "ai:0:"), 0));
        assert!(lens_notice_matches_event(
            key("ai", "ai:4294967295:"),
            u32::MAX
        ));
    }
    #[test]
    fn update_precedes_eviction_and_requires_both_keys() {
        unsafe extern "C" fn read(_: *const c_void, index: usize) -> Key {
            if index == 19 {
                key("qq", "1")
            } else {
                key("wechat", "1")
            }
        }
        let push = |n, k| unsafe { lens_notice_push(std::ptr::null(), n, read, k) };
        assert_eq!(
            push(20, key("qq", "1")),
            Push {
                slot: 19,
                evict: false,
                wake: true
            }
        );
        assert_eq!(
            push(20, key("qq", "2")),
            Push {
                slot: 20,
                evict: true,
                wake: false
            }
        );
        assert_eq!(
            push(19, key("qq", "1")),
            Push {
                slot: 19,
                evict: false,
                wake: false
            }
        );
        assert_eq!(
            push(0, key("qq", "1")),
            Push {
                slot: 0,
                evict: false,
                wake: true
            }
        );
        for mask in 0..32 {
            let on = |bit: i32| mask & (1 << bit) != 0;
            assert_eq!(
                lens_notice_should_post(on(0), on(1) as usize, on(2), on(3) as u32, on(4)),
                mask == 14
            );
        }
    }
}

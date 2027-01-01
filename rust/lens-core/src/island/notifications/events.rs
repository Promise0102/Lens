//! Event, snapshot and visible-surface deduplication. All caches here retain
//! only numeric identifiers, times and the host's existing fingerprints.
use super::Options;
use std::collections::{BTreeMap, VecDeque};
type Key = (u32, i64);
#[derive(Default)]
pub struct Seen {
    since: i64,
    discarded: i64,
    capacity: usize,
    order: VecDeque<Key>,
    versions: BTreeMap<Key, Option<usize>>,
}
impl Seen {
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            capacity,
            ..Self::default()
        }
    }
    fn current(&self, t: i64) -> bool {
        t >= self.since && t > self.discarded
    }
    fn can_accept(&self, k: Key) -> bool {
        self.current(k.1)
            && !self.versions.contains_key(&k)
            && (self.order.len() < self.capacity
                || self.order.front().is_some_and(|old| k.1 > old.1))
    }
    fn accept(&mut self, k: Key, version: Option<usize>) -> bool {
        if !self.current(k.1) {
            return false;
        }
        if let Some(old) = self.versions.get_mut(&k) {
            if old.is_none() || version.unwrap_or_default() == 0 || *old == version {
                return false;
            }
            *old = version;
            return true;
        }
        if !self.can_accept(k) {
            return false;
        }
        if self.order.len() == self.capacity
            && let Some(old) = self.order.pop_front()
        {
            self.discarded = self.discarded.max(old.1);
            self.versions.remove(&old);
        }
        self.order.push_back(k);
        self.versions.insert(k, version);
        true
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_notice_seen_new(capacity: usize) -> *mut Seen {
    Box::into_raw(Box::new(Seen::with_capacity(capacity)))
}
/// # Safety
/// The unique owner releases its handle once after the worker stops.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_notice_seen_drop(s: *mut Seen) {
    if !s.is_null() {
        drop(unsafe { Box::from_raw(s) })
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_notice_seen_reset(s: &mut Seen, since: i64) {
    *s = Seen {
        since,
        capacity: s.capacity,
        ..Seen::default()
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_notice_seen_can(s: &Seen, id: u32, at: i64, refresh: bool) -> bool {
    if refresh {
        s.current(at) && matches!(s.versions.get(&(id, at)), Some(Some(_)))
    } else {
        s.can_accept((id, at))
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_notice_seen_add(
    s: &mut Seen,
    id: u32,
    at: i64,
    versioned: bool,
    hash: usize,
) -> bool {
    s.accept((id, at), versioned.then_some(hash))
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Stamp {
    hash: usize,
    at: u64,
    origins: u32,
}
#[repr(C)]
#[derive(Default)]
pub struct Recent {
    rows: [Stamp; 16],
    count: usize,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_notice_recent(s: &mut Recent, hash: usize, origin: u32, now: u64) -> bool {
    if hash == 0 {
        return true;
    }
    let Some(bit) = 1u32.checked_shl(origin) else {
        return false;
    };
    let len = s.count.min(s.rows.len());
    let skip = s.rows[..len]
        .iter()
        .take_while(|r| now.wrapping_sub(r.at) > 3000)
        .count();
    s.rows.copy_within(skip..len, 0);
    s.count = len - skip;
    // Match each occurrence once per channel. A second message on the
    // same channel remains a distinct occurrence.
    for item in &mut s.rows[..s.count] {
        if item.hash == hash && item.origins & bit == 0 {
            item.origins |= bit;
            return false;
        }
    }
    if s.count == s.rows.len() {
        s.rows.copy_within(1.., 0);
        s.count -= 1
    }
    s.rows[s.count] = Stamp {
        hash,
        at: now,
        origins: bit,
    };
    s.count += 1;
    true
}

#[repr(C)]
#[derive(Default)]
pub struct Banner {
    heading: usize,
    body: usize,
    length: usize,
    label: u64,
}
#[repr(C)]
pub struct Version {
    heading: usize,
    body: usize,
    length: usize,
    prefix: usize,
    empty: usize,
    same_source: bool,
    has_title: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_notice_banner(old: &mut Banner, next: &Version, serial: &mut u64) -> bool {
    if !next.has_title && next.length == 0 {
        return false;
    }
    if !next.same_source {
        old.label = 0
    }
    if old.label != 0 && old.heading == next.heading && old.body == next.body {
        return false;
    }
    let extended =
        old.heading == next.heading && next.length > old.length && next.prefix == old.body;
    let filled = old.heading == next.empty && old.body == next.heading && next.has_title;
    if old.label == 0 || (!extended && !filled) {
        *serial = serial.wrapping_add(1);
        old.label = *serial
    }
    old.heading = next.heading;
    old.body = next.body;
    old.length = next.length;
    true
}
#[repr(C)]
#[derive(Default)]
pub struct Attention {
    due: u64,
    last_rich: u64,
    placeholder_at: u64,
}
fn recent(now: u64, then: u64, limit: u64) -> bool {
    then != 0 && now.wrapping_sub(then) <= limit
}
#[repr(u32)]
pub enum Merge {
    Drop,
    Save,
    Reuse,
    Keep,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_notice_merge(a: &mut Attention, now: u64, placeholder: bool) -> Merge {
    if placeholder {
        if recent(now, a.last_rich, 3000) || recent(now, a.placeholder_at, 3000) {
            return Merge::Drop;
        }
        a.due = 0;
        a.placeholder_at = now;
        Merge::Save
    } else {
        a.due = 0;
        a.last_rich = now;
        let reuse = recent(now, a.placeholder_at, 3500);
        a.placeholder_at = 0;
        if reuse { Merge::Reuse } else { Merge::Keep }
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_notice_flash(
    a: &mut Attention,
    last: &mut u64,
    now: u64,
    o: &Options,
    qq: bool,
    allowed: bool,
    denied: bool,
) -> bool {
    if recent(now, *last, 4999) {
        return false;
    }
    *last = now;
    if !qq && o.summary() || (o.preview || allowed) && !denied {
        if !recent(now, a.last_rich, 1800) {
            a.due = now.wrapping_add(1450)
        }
        false
    } else {
        true
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_notice_next_summary(now: u64, last: u64, flashed: bool) -> u64 {
    if flashed {
        now.wrapping_add(400)
    } else if recent(now, last, 1199) {
        last.wrapping_add(1200)
    } else {
        now.wrapping_add(2000)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn discarded_epochs_and_versions_do_not_replay() {
        let mut seen = Seen {
            since: 2,
            capacity: 2,
            ..Seen::default()
        };
        assert!(!seen.accept((1, 1), None));
        assert!(seen.accept((1, 2), None));
        assert!(!seen.accept((1, 2), Some(123)));
        assert!(seen.accept((2, 3), Some(0)));
        assert!(seen.accept((2, 3), Some(1)));
        assert!(!seen.accept((2, 3), Some(1)));
        assert!(!seen.accept((2, 3), Some(0)));
        assert!(!seen.accept((3, 2), Some(1)));
        assert!(seen.accept((3, 5), Some(1)));
        assert!(!seen.accept((1, 2), None));
        lens_notice_seen_reset(&mut seen, 2);
        assert!(seen.accept((1, 2), None));
    }
    #[test]
    fn channels_merge_once_per_occurrence_and_only_until_expiry() {
        let mut s = Recent::default();
        for channel in [0, 0, 1, 1, 2, 2] {
            assert_eq!(lens_notice_recent(&mut s, 123, channel, 1), channel == 0)
        }
        assert!(!lens_notice_recent(&mut s, 123, 3, 3001));
        assert!(lens_notice_recent(&mut s, 123, 3, 3002));
        let mut a = Attention::default();
        assert!(matches!(lens_notice_merge(&mut a, 10, true), Merge::Save));
        assert!(matches!(lens_notice_merge(&mut a, 3010, true), Merge::Drop));
        assert!(matches!(
            lens_notice_merge(&mut a, 3510, false),
            Merge::Reuse
        ));
        assert!(matches!(lens_notice_merge(&mut a, 6511, true), Merge::Save));
        assert!(matches!(
            lens_notice_merge(&mut a, 10012, false),
            Merge::Keep
        ));
    }
}

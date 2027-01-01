//! The UI and completion worker share one FIFO under their existing mutex.
//! Rust retains lookup metadata only. Native slots own the immutable display
//! payloads; workers retain their generation-based cancellation checks.
use super::{Bytes, Track, Writer, catalog};
use std::{collections::VecDeque, ffi::c_char};

const SLOTS: usize = 12;
const RETRY: u64 = 60_000;

fn safe_field(value: &[u16]) -> bool {
    value.len() <= 220
        && value.first() != Some(&47)
        && !value.iter().any(|&u| u < 32 || u == 92)
        && !value.windows(3).any(|w| w == [58, 47, 47])
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_metadata(track: &Track, catalog: Bytes, out: Writer) -> bool {
    if !track.available
        || !(0.0..=86400.0).contains(&track.position)
        || !(0.0..=86400.0).contains(&track.duration)
        || !safe_field(track.title.view())
        || !safe_field(track.artist.view())
        || catalog::normal(track.title.view()).is_empty()
        || catalog::catalog_id(catalog.bytes()).is_none()
            && if track.artist.size == 0 {
                track.duration <= 1.0
            } else {
                catalog::artists(track.artist.view()).is_empty()
            }
    {
        return false;
    }
    let title = String::from_utf16(track.title.view()).unwrap_or_default();
    let artist = String::from_utf16(track.artist.view()).unwrap_or_default();
    let duration = (track.duration.round() as u32).to_string();
    let key = [
        track.app.bytes(),
        track.id.bytes(),
        catalog.bytes(),
        title.as_bytes(),
        artist.as_bytes(),
        duration.as_bytes(),
    ]
    .join(&b'\n');
    out.write(&key);
    true
}

#[derive(Default)]
struct Entry {
    key: Vec<u8>,
    at: u64,
    failed: bool,
    cues: bool,
    slot: usize,
}
#[derive(Default)]
struct Cache {
    entries: VecDeque<Entry>,
    key: Vec<u8>,
    requested: bool,
}
impl Cache {
    fn current(&self) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.key == self.key)
    }
    fn put(&mut self, at: u64, failed: bool, cues: bool) -> usize {
        if let Some(e) = self.entries.iter_mut().find(|entry| entry.key == self.key) {
            e.at = at;
            e.failed = failed;
            e.cues = cues;
            return e.slot;
        }
        let slot = if self.entries.len() == SLOTS {
            self.entries.pop_front().unwrap().slot
        } else {
            // A retry may leave a hole in the middle of the FIFO.
            (0..SLOTS)
                .find(|slot| self.entries.iter().all(|e| e.slot != *slot))
                .unwrap()
        };
        self.entries.push_back(Entry {
            key: self.key.clone(),
            at,
            failed,
            cues,
            slot,
        });
        slot
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_cache_new() -> *mut Cache {
    Box::into_raw(Box::default())
}
/// # Safety
/// Released exactly once when the last worker and presentation owner exit.
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_island_cache_drop(cache: *mut Cache) {
    if !cache.is_null() {
        drop(unsafe { Box::from_raw(cache) })
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_cache_clear(cache: &mut Cache) -> bool {
    cache.requested = false;
    let changed = !cache.key.is_empty();
    cache.key.clear();
    changed
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_cache_current(cache: &Cache) -> usize {
    cache.current().map_or(SLOTS, |entry| entry.slot)
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_cache_store(
    cache: &mut Cache,
    at: u64,
    failed: bool,
    cues: bool,
) -> usize {
    cache.put(at, failed, cues)
}
#[repr(C)]
struct Plan {
    status: *const c_char,
    slot: usize,
    changed: bool,
    cancel: bool,
    cancel_cover: bool,
    request: bool,
    show: bool,
    cover: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_cache_select(
    cache: &mut Cache,
    key: Bytes,
    now: u64,
    playing: bool,
    known: bool,
    artwork: bool,
    busy: bool,
) -> Plan {
    let changed = cache.key != key.bytes();
    if changed {
        cache.key = key.bytes().to_vec();
        cache.requested = false;
    }
    let mut plan = Plan {
        status: c"waiting".as_ptr(),
        slot: SLOTS,
        changed,
        cancel: false,
        cancel_cover: busy && (!playing || artwork),
        request: false,
        show: false,
        cover: false,
    };
    if let Some(e) = cache.current() {
        let retry = e.failed && now.checked_sub(e.at).is_some_and(|age| age >= RETRY);
        if !retry {
            plan.slot = e.slot;
            plan.cover = !artwork;
            plan.show = e.cues && known;
            plan.status = match (e.cues, known, e.failed) {
                (true, true, _) => c"online",
                (true, false, _) => c"timing",
                (false, _, true) => c"offline",
                _ => c"nomatch",
            }
            .as_ptr();
            return plan;
        }
        plan.request = playing;
    }
    if playing {
        plan.request |= !cache.requested;
        plan.status = c"searching".as_ptr();
    } else if cache.requested {
        cache.requested = false;
        plan.cancel = true;
    }
    plan
}
// Only commit a lookup once the host has a worker. A failed start leaves
// the old failed entry intact and eligible to retry on the next UI tick.
#[unsafe(no_mangle)]
extern "C" fn lens_island_cache_begin(cache: &mut Cache) -> usize {
    cache.requested = true;
    let Some(i) = cache
        .entries
        .iter()
        .position(|entry| entry.key == cache.key)
    else {
        return SLOTS;
    };
    cache.entries.remove(i).unwrap().slot
}
#[repr(u32)]
#[derive(Debug, PartialEq)]
enum Cover {
    Wait,
    Use,
    Start,
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_album(same: bool, done: bool, has_art: bool, age: u64) -> Cover {
    if !same {
        Cover::Start
    } else if !done {
        Cover::Wait
    } else if has_art {
        Cover::Use
    } else if age < RETRY {
        Cover::Wait
    } else {
        Cover::Start
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pick(c: &mut Cache, k: &str, now: u64, playing: bool) -> Plan {
        lens_island_cache_select(c, Bytes::new(k), now, playing, true, false, false)
    }
    #[test]
    fn bounded_metadata_guards_paths_controls_and_unusual_lengths() {
        for field in ["x://y", "x\\y", "x\r", "/x", "x\u{0}", "x\ny"] {
            assert!(!safe_field(&field.encode_utf16().collect::<Vec<_>>()));
        }
        assert!(safe_field(&[65; 220]));
        assert!(!safe_field(&[65; 221]));
        assert!(safe_field(&[65, 47, 66]));
    }
    #[test]
    fn fifo_retries_reuse_vacant_slot_and_preserve_order() {
        let mut c = Cache::default();
        for i in 0..SLOTS {
            assert!(pick(&mut c, &i.to_string(), 100, true).request);
            assert_eq!(lens_island_cache_begin(&mut c), SLOTS);
            assert_eq!(c.put(100, i == 4, false), i);
        }
        assert!(!pick(&mut c, "4", 60099, true).request);
        assert!(!pick(&mut c, "4", 99, true).request);
        assert!(!pick(&mut c, "4", 60100, false).request);
        assert!(pick(&mut c, "4", 60100, true).request);
        assert!(pick(&mut c, "4", 60101, true).request);
        assert_eq!(lens_island_cache_begin(&mut c), 4);
        assert!(!pick(&mut c, "4", 60102, true).request);
        assert_eq!(c.put(60103, false, true), 4);
        assert!(pick(&mut c, "4", 60104, false).show);
        assert!(pick(&mut c, "x", 60105, true).request);
        lens_island_cache_begin(&mut c);
        assert_eq!(c.put(60106, false, false), 0);
        assert_eq!(c.entries.len(), SLOTS);
        assert!(pick(&mut c, "0", 60107, true).request);
        lens_island_cache_begin(&mut c);
        assert!(pick(&mut c, "0", 60108, false).cancel);
        assert!(lens_island_cache_clear(&mut c));
        assert!(!lens_island_cache_clear(&mut c));
    }
}

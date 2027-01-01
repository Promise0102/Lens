//! Finite icon extraction batches. The host only decodes the requested icon
//! and retains its native shared bitmap. Cache ownership, ordering, DPI changes,
//! cancellation, retry timing and eviction all live here.
use super::ffi::View;
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU32, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
type Path = Vec<u16>;
type Wide = View<u16>;
static WORKERS: AtomicU32 = AtomicU32::new(0);

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Api {
    shell: extern "C" fn(Wide) -> bool,
    cancel: extern "C" fn(usize, bool),
    open: extern "C" fn(usize) -> usize,
    close: extern "C" fn(usize),
    load: extern "C" fn(usize, usize, Wide, u32) -> Image,
    release: extern "C" fn(usize),
    copy: extern "C" fn(usize, usize),
    post: extern "C" fn(usize),
    forget: extern "C" fn(usize),
}
#[repr(C)]
#[derive(Default)]
pub struct Image {
    handle: usize,
    width: u32,
    height: u32,
    len: usize,
    capacity: usize,
}
struct Resource {
    handle: usize,
    release: extern "C" fn(usize),
}
impl Drop for Resource {
    fn drop(&mut self) {
        if self.handle != 0 {
            (self.release)(self.handle)
        }
    }
}
struct Pixels {
    data: Resource,
    bytes: usize,
}
impl Image {
    fn validate(self, release: extern "C" fn(usize)) -> Option<Arc<Pixels>> {
        let data = Resource {
            handle: self.handle,
            release,
        };
        if self.handle == 0
            || !(1..=256).contains(&self.width)
            || !(1..=256).contains(&self.height)
            || self.len != (self.width * self.height) as usize
            || self.capacity < self.len
        {
            return None;
        }
        Some(Arc::new(Pixels {
            data,
            bytes: self.capacity.saturating_mul(4),
        }))
    }
}
struct Entry {
    pixels: Option<Arc<Pixels>>,
    size: u32,
    retry: Instant,
    used: u64,
}
#[derive(Default)]
struct Batch {
    cache: BTreeMap<Path, Entry>,
    attempts: BTreeMap<Path, u32>,
    wanted: BTreeSet<Path>,
    queue: VecDeque<Path>,
    loading: Option<(Path, u32)>,
    notify: Option<Arc<Resource>>,
    size: u32,
    serial: u64,
    accepting: bool,
    cancelled: bool,
}
impl Batch {
    fn trim(&mut self, retired: &mut Vec<Entry>) {
        let limit = self.wanted.len().max(256);
        let mut bytes = 0usize;
        let mut cold = Vec::new();
        for (k, v) in &self.cache {
            if self.wanted.contains(k) {
                continue;
            }
            let n = v.pixels.as_ref().map_or(0, |p| p.bytes);
            bytes = bytes.saturating_add(n);
            cold.push((v.used, k.clone(), n));
        }
        cold.sort_unstable();
        for (_, k, n) in cold {
            if self.cache.len() <= limit && bytes <= 4 * 1024 * 1024 {
                break;
            }
            bytes = bytes.saturating_sub(n);
            self.attempts.remove(&k);
            if let Some(entry) = self.cache.remove(&k) {
                retired.push(entry)
            }
        }
    }
    fn select(&mut self, paths: Vec<Path>, size: u32, recent: bool, retired: &mut Vec<Entry>) {
        self.wanted = paths.iter().cloned().collect();
        if size != self.size {
            self.size = size;
            self.attempts.clear()
        }
        let mut remove = Vec::new();
        for (k, v) in &mut self.cache {
            if self.wanted.contains(k) {
                self.serial += 1;
                v.used = self.serial;
            } else if !recent {
                remove.push(k.clone())
            }
        }
        for k in remove {
            if let Some(entry) = self.cache.remove(&k) {
                retired.push(entry)
            }
        }
        if recent {
            self.trim(retired)
        }
        self.attempts.retain(|path, _| {
            self.wanted.contains(path) || recent && self.cache.contains_key(path)
        });
        self.queue.clear();
        for path in paths {
            if self.cache.get(&path).is_some_and(|v| v.size == size)
                || self
                    .loading
                    .as_ref()
                    .is_some_and(|(p, s)| *s == size && *p == path)
            {
                continue;
            }
            self.queue.push_back(path)
        }
    }
    fn next(&mut self) -> Option<(Path, u32)> {
        if !self.cancelled
            && let Some(k) = self.queue.pop_front()
        {
            *self.attempts.entry(k.clone()).or_default() += 1;
            self.loading = Some((k.clone(), self.size));
            Some((k, self.size))
        } else {
            self.accepting = false;
            None
        }
    }
    fn complete(
        &mut self,
        path: Path,
        size: u32,
        pixels: Option<Arc<Pixels>>,
        recent: bool,
        now: Instant,
        retired: &mut Vec<Entry>,
    ) -> bool {
        self.loading = None;
        let active = self.wanted.contains(&path);
        if self.cancelled || (!active && !recent) || size != self.size {
            return false;
        }
        let attempts = self.attempts.get(&path).copied().unwrap_or(0);
        if pixels.is_none() && active && attempts % 2 == 1 && attempts < 6 {
            self.queue.push_back(path);
            return false;
        }
        self.serial += 1;
        let pixels = pixels.or_else(|| self.cache.get(&path).and_then(|e| e.pixels.clone()));
        let retry = now + Duration::from_secs(if attempts <= 2 { 5 } else { 30 });
        if let Some(old) = self.cache.insert(
            path,
            Entry {
                pixels,
                size,
                retry,
                used: self.serial,
            },
        ) {
            retired.push(old)
        }
        if !active || self.cache.len() > self.wanted.len().max(256) {
            self.trim(retired)
        }
        active
    }
    fn retry(&mut self, now: Instant) -> bool {
        let mut dirty = false;
        for (k, v) in &mut self.cache {
            if self.wanted.contains(k)
                && v.pixels.is_none()
                && v.size == self.size
                && now >= v.retry
                && self.attempts.get(k).copied().unwrap_or(0) < 6
            {
                v.size = 0;
                dirty = true
            }
        }
        dirty
    }
}

struct Shared {
    api: Api,
    host: usize,
    recent: bool,
    limit: usize,
    batch: Mutex<Batch>,
}
impl Shared {
    fn lock(&self) -> MutexGuard<'_, Batch> {
        self.batch.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn run(&self) {
        let api = self.api;
        let loader = (api.open)(self.host);
        loop {
            let job = self.lock().next();
            let Some((path, size)) = job else { break };
            let pixels =
                (api.load)(self.host, loader, Wide::new(&path), size).validate(api.release);
            let mut retired = Vec::new();
            let callback = {
                let mut state = self.lock();
                if state.complete(
                    path,
                    size,
                    pixels.clone(),
                    self.recent,
                    Instant::now(),
                    &mut retired,
                ) {
                    state.notify.clone()
                } else {
                    None
                }
            };
            // No decoded bitmap or application callback is released under the lock.
            drop(retired);
            if let Some(cb) = callback {
                (api.post)(cb.handle)
            }
        }
        (api.close)(loader);
        WORKERS.fetch_sub(1, Ordering::SeqCst);
    }
}
pub struct Cache {
    shared: Arc<Shared>,
    worker: Mutex<Option<JoinHandle<()>>>,
}
impl Cache {
    fn join(&self) {
        let old = self.worker.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(old) = old {
            let _ = old.join();
        }
    }
    fn select(&self, paths: Vec<Path>, size: u32, notify: Option<Arc<Resource>>) -> bool {
        let s = &self.shared;
        if paths.is_empty() && !s.recent {
            self.suspend(Some(&BTreeSet::new()));
            return true;
        }
        let mut retired = Vec::new();
        let (reap, launch, old) = {
            let mut state = s.lock();
            let old = std::mem::replace(&mut state.notify, notify);
            state.select(paths, size, s.recent, &mut retired);
            let reap = !state.accepting;
            let launch = reap && !state.queue.is_empty();
            if launch {
                state.accepting = true;
                state.cancelled = false
            }
            (reap, launch, old)
        };
        drop((retired, old));
        if reap {
            self.join()
        }
        if launch {
            (s.api.cancel)(s.host, false);
            WORKERS.fetch_add(1, Ordering::SeqCst);
            let worker = s.clone();
            match thread::Builder::new().spawn(move || worker.run()) {
                Ok(handle) => *self.worker.lock().unwrap_or_else(|e| e.into_inner()) = Some(handle),
                Err(_) => {
                    WORKERS.fetch_sub(1, Ordering::SeqCst);
                    self.suspend(Some(&BTreeSet::new()));
                    return false;
                }
            }
        }
        true
    }
    fn suspend(&self, retain: Option<&BTreeSet<Path>>) {
        let s = &self.shared;
        s.lock().cancelled = true;
        (s.api.cancel)(s.host, true);
        self.join();
        let mut state = s.lock();
        state.wanted.clear();
        state.queue.clear();
        state.loading = None;
        state.accepting = false;
        let notify = state.notify.take();
        let mut retired = Vec::new();
        if let Some(keep) = retain {
            let state = &mut *state;
            let stale: Vec<_> = state
                .cache
                .keys()
                .filter(|k| !keep.contains(*k))
                .cloned()
                .collect();
            for k in stale {
                if let Some(entry) = state.cache.remove(&k) {
                    retired.push(entry)
                }
            }
            state.attempts.retain(|k, _| state.cache.contains_key(k));
        }
        drop(state);
        drop((notify, retired));
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_organizer_icon_pixels(dpi: u32) -> u32 {
    (dpi as u64 * 44).div_ceil(96).clamp(64, 256) as u32
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_organizer_cache_new(
    api: &Api,
    host: usize,
    recent: bool,
    limit: usize,
) -> Box<Cache> {
    Box::new(Cache {
        shared: Arc::new(Shared {
            api: *api,
            host,
            recent,
            limit,
            batch: Mutex::default(),
        }),
        worker: Mutex::default(),
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_organizer_cache_free(cache: Box<Cache>) {
    cache.suspend(None)
}
fn local(path: &[u16]) -> bool {
    (3..=32767).contains(&path.len())
        && matches!(path[0],65..=90|97..=122)
        && path[1] == 58
        && matches!(path[2], 47 | 92)
        && !path.contains(&0)
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_organizer_cache_set(
    cache: &Cache,
    paths: View<Wide>,
    notify: usize,
    size: u32,
) -> bool {
    let s = &cache.shared;
    let callback = (notify != 0).then(|| {
        Arc::new(Resource {
            handle: notify,
            release: s.api.forget,
        })
    });
    if !(1..=256).contains(&size) {
        return false;
    }
    let mut seen = BTreeSet::new();
    let mut order = Vec::new();
    for descriptor in paths.slice() {
        let path = descriptor.slice();
        if !local(path) && !(s.api.shell)(*descriptor) {
            return false;
        }
        if seen.insert(path) {
            if seen.len() > s.limit {
                return false;
            }
            order.push(path.to_vec());
        }
    }
    cache.select(order, size, callback)
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_organizer_cache_retry(cache: &Cache) -> bool {
    let (paths, size, notify) = {
        let mut state = cache.shared.lock();
        if !state.retry(Instant::now()) {
            return true;
        }
        (
            state.wanted.iter().cloned().collect(),
            state.size,
            state.notify.clone(),
        )
    };
    cache.select(paths, size, notify)
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_organizer_cache_find(cache: &Cache, path: Wide, out: usize) {
    let pixels = cache
        .shared
        .lock()
        .cache
        .get(path.slice())
        .and_then(|entry| entry.pixels.clone());
    if let Some(p) = pixels {
        (cache.shared.api.copy)(p.data.handle, out)
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_organizer_cache_count(cache: &Cache) -> usize {
    cache.shared.lock().cache.len()
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_organizer_cache_suspend(cache: &Cache, paths: View<Wide>, trim: bool) {
    let keep = trim.then(|| paths.slice().iter().map(|s| s.slice().to_vec()).collect());
    cache.suspend(keep.as_ref());
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_organizer_cache_workers() -> u32 {
    WORKERS.load(Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn release() -> extern "C" fn(usize) {
        extern "C" fn noop(_: usize) {}
        noop
    }
    #[test]
    fn dpi_switch_and_cancellation_never_publish_stale_completion() {
        let mut q = Batch::default();
        let mut trash = vec![];
        q.select(vec![vec![1], vec![2]], 64, false, &mut trash);
        let (first, size) = q.next().unwrap();
        q.select(vec![vec![2], vec![1]], 128, false, &mut trash);
        assert!(!q.complete(first, size, None, false, Instant::now(), &mut trash));
        assert_eq!(q.next(), Some((vec![2], 128)));
        q.cancelled = true;
        assert!(!q.complete(vec![2], 128, None, false, Instant::now(), &mut trash));
        assert!(q.next().is_none() && q.cache.is_empty());
    }
    #[test]
    fn missing_icons_take_only_three_batches_with_delayed_retry() {
        let mut q = Batch::default();
        let mut trash = vec![];
        let mut now = Instant::now();
        for delay in [5, 30, 30] {
            q.select(vec![vec![1]], 64, false, &mut trash);
            for second in [false, true] {
                let (p, size) = q.next().unwrap();
                assert_eq!(q.complete(p, size, None, false, now, &mut trash), second);
            }
            assert!(q.next().is_none());
            assert!(!q.retry(now + Duration::from_secs(delay - 1)));
            now += Duration::from_secs(delay);
            assert_eq!(q.retry(now), q.attempts[&vec![1]] < 6);
        }
        assert_eq!(q.attempts[&vec![1]], 6);
    }
    #[test]
    fn history_bytes_never_evict_active_icons_or_oversized_decoder_results() {
        let mut q = Batch::default();
        let mut trash = vec![];
        q.select((0..30).map(|i| vec![i]).collect(), 256, true, &mut trash);
        while let Some((k, size)) = q.next() {
            let image = Image {
                handle: 1,
                width: 256,
                height: 256,
                len: 65536,
                capacity: 65536,
            }
            .validate(release());
            assert!(q.complete(k, size, image, true, Instant::now(), &mut trash));
        }
        assert_eq!(q.cache.len(), 30);
        q.select(vec![vec![0]], 256, true, &mut trash);
        assert_eq!(q.cache.len(), 17);
        assert!(q.cache.contains_key(&vec![0]));
        assert!(
            Image {
                handle: 1,
                width: 257,
                height: 1,
                len: 257,
                capacity: 257
            }
            .validate(release())
            .is_none()
        );
        assert_eq!(lens_organizer_icon_pixels(192), 88);
        assert!(local(&[67, 58, 92, 49]));
        assert!(!local(&[67, 58, 92, 0]));
    }
}

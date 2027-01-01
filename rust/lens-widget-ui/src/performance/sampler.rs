//! The sampler is used only by the worker or a synchronous diagnostics
//! reader. OS tables and GPU engine names stay in the current read.
use super::{Baseline, c_void};
use std::ptr::{null, null_mut};
use windows_sys::{
    Win32::{
        Foundation::{ERROR_SUCCESS, FILETIME},
        NetworkManagement::{IpHelper::*, Ndis::IfOperStatusUp},
        System::{Performance::*, SystemInformation::*, Threading::*},
    },
    core::w,
};

fn ticks(t: FILETIME) -> u64 {
    (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64
}
fn cpu() -> Option<(u64, u64, u32)> {
    unsafe {
        // GetSystemTimes sees only the current processor group on large
        // machines. Restore the caller's affinity on every path.
        let thread = GetCurrentThread();
        let mut saved = GROUP_AFFINITY::default();
        if GetThreadGroupAffinity(thread, &mut saved) == 0 {
            return None;
        }
        let groups = GetActiveProcessorGroupCount();
        let (mut idle, mut total, mut count) = (0u64, 0u64, 0u32);
        let ok = (0..groups).all(|group| {
            let affinity = GROUP_AFFINITY {
                Mask: 1,
                Group: group,
                ..Default::default()
            };
            if groups > 1 && SetThreadGroupAffinity(thread, &affinity, null_mut()) == 0 {
                return false;
            }
            let [mut i, mut k, mut u] = [FILETIME::default(); 3];
            if GetSystemTimes(&mut i, &mut k, &mut u) == 0 {
                return false;
            }
            idle = idle.wrapping_add(ticks(i));
            total = total.wrapping_add(ticks(k)).wrapping_add(ticks(u));
            count += GetActiveProcessorCount(group);
            true
        });
        if groups > 1 && SetThreadGroupAffinity(thread, &saved, null_mut()) == 0 {
            return None;
        }
        (ok && count > 0).then_some((idle, total, count))
    }
}

fn physical(row: &MIB_IF_ROW2) -> bool {
    row.OperStatus == IfOperStatusUp
        && row.InterfaceAndOperStatusFlags._bitfield & 1 != 0
        && !matches!(row.Type, IF_TYPE_SOFTWARE_LOOPBACK | IF_TYPE_TUNNEL)
}
fn network() -> Option<Vec<[u64; 3]>> {
    unsafe {
        let mut ptr = null_mut();
        if GetIfTable2(&mut ptr) != ERROR_SUCCESS || ptr.is_null() {
            return None;
        }
        // GetIfTable2 returns one allocation with a trailing array. Only use
        // the local interface LUID to pair consecutive byte counters.
        let base = (&raw const (*ptr).Table).cast::<MIB_IF_ROW2>();
        let rows = std::slice::from_raw_parts(base, (*ptr).NumEntries as usize);
        let counters = rows
            .iter()
            .filter(|row| physical(row))
            .map(|row| [row.InterfaceLuid.Value, row.InOctets, row.OutOctets])
            .collect();
        FreeMibTable(ptr.cast());
        Some(counters)
    }
}

type Item = PDH_FMT_COUNTERVALUE_ITEM_W;
// PDH_FMT_NOCAP100 from pdh.h is absent from the generated PDH_FMT set.
const FORMAT: u32 = PDH_FMT_DOUBLE | 0x8000;
const RETRY: u64 = 30_000;
pub(super) struct Engines {
    storage: Vec<u64>,
    count: usize,
}
impl Engines {
    fn read(counter: PDH_HCOUNTER) -> Option<Self> {
        let (mut bytes, mut count) = (0, 0);
        let status = unsafe {
            PdhGetFormattedCounterArrayW(counter, FORMAT, &mut bytes, &mut count, null_mut())
        };
        if status == ERROR_SUCCESS && count == 0 {
            return Some(Self {
                storage: Vec::new(),
                count: 0,
            });
        }
        if status != PDH_MORE_DATA || bytes == 0 || bytes > 16 * 1024 * 1024 {
            return None;
        }
        // Both the item headers and strings live in the same aligned allocation.
        let mut storage = vec![0u64; (bytes as usize).div_ceil(8)];
        let status = unsafe {
            PdhGetFormattedCounterArrayW(
                counter,
                FORMAT,
                &mut bytes,
                &mut count,
                storage.as_mut_ptr().cast(),
            )
        };
        if status != ERROR_SUCCESS || count as usize > storage.len() * 8 / size_of::<Item>() {
            return None;
        }
        Some(Self {
            storage,
            count: count as usize,
        })
    }
    pub(super) fn entries(&self) -> impl Iterator<Item = (&[u16], f64)> {
        let begin = self.storage.as_ptr() as usize;
        let end = begin + self.storage.len() * 8;
        // A successful PDH read initializes every header. Reject truncated,
        // missing or unterminated names without scanning beyond the buffer.
        let items =
            unsafe { std::slice::from_raw_parts(self.storage.as_ptr().cast::<Item>(), self.count) };
        items.iter().filter_map(move |item| {
            if !matches!(
                item.FmtValue.CStatus,
                PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA
            ) {
                return None;
            }
            let addr = item.szName as usize;
            if addr < begin + self.count * size_of::<Item>() || addr >= end || addr % 2 != 0 {
                return None;
            }
            let units = unsafe { std::slice::from_raw_parts(item.szName, (end - addr) / 2) };
            let len = units.iter().position(|c| *c == 0)?;
            Some((&units[..len], unsafe {
                item.FmtValue.Anonymous.doubleValue
            }))
        })
    }
}
struct Query {
    raw: PDH_HQUERY,
    counter: PDH_HCOUNTER,
    warm: bool,
}
// These are PDH handles, not thread-affine pointers. Shared queries are
// protected by a single mutex from open until the last lease is released.
unsafe impl Send for Query {}
impl Query {
    fn open() -> Option<Self> {
        unsafe {
            let mut raw = null_mut();
            if PdhOpenQueryW(null(), 0, &mut raw) != ERROR_SUCCESS {
                return None;
            }
            let mut q = Self {
                raw,
                counter: null_mut(),
                warm: false,
            };
            let path = w!("\\GPU Engine(*)\\Utilization Percentage");
            (PdhAddEnglishCounterW(q.raw, path, 0, &mut q.counter) == ERROR_SUCCESS).then_some(q)
        }
    }
}
impl Drop for Query {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.raw);
        }
    }
}
#[derive(Default)]
pub(super) struct Sampler {
    query: Option<Query>,
    retry_at: u64,
}
pub(super) struct Reading {
    pub baseline: Baseline,
    pub memory: u64,
    pub available: u64,
    pub engines: Option<Engines>,
}
impl Sampler {
    fn gpu(&mut self, now: u64, open: impl FnOnce() -> Option<Query>) -> Option<Engines> {
        if self.query.is_none() {
            if now < self.retry_at {
                return None;
            }
            self.retry_at = now.saturating_add(RETRY);
            self.query = open();
        }
        let query = self.query.as_mut()?;
        if unsafe { PdhCollectQueryData(query.raw) } != ERROR_SUCCESS {
            self.retry_at = now.saturating_add(RETRY);
            self.query = None;
            return None;
        }
        if !std::mem::replace(&mut query.warm, true) {
            return None;
        }
        Engines::read(query.counter)
    }
    pub(super) fn read(&mut self) -> Reading {
        let millis = unsafe { GetTickCount64() };
        let (idle, total, processors) = cpu().unwrap_or_default();
        let mut mem = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as _,
            ..Default::default()
        };
        if unsafe { GlobalMemoryStatusEx(&mut mem) } == 0 {
            mem = MEMORYSTATUSEX::default();
        }
        Reading {
            baseline: Baseline {
                millis,
                idle,
                total,
                processors,
                network: network(),
            },
            memory: mem.ullTotalPhys,
            available: mem.ullAvailPhys,
            engines: self.gpu(millis, Query::open),
        }
    }
}

// Keep the original synchronous sampler API for diagnostics. The host copies
// these spans before returning. Production workers consume Reading directly.
#[repr(C)]
struct EngineView {
    ptr: *const u16,
    len: usize,
    usage: f64,
}
#[repr(C)]
struct View {
    millis: u64,
    idle: u64,
    total: u64,
    memory: u64,
    available: u64,
    network: *const [u64; 3],
    count: usize,
    engines: *const EngineView,
    len: usize,
    processors: u32,
    online: bool,
    gpu: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_sampler_new() -> *mut Sampler {
    Box::into_raw(Box::default())
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_sampler_drop(s: *mut Sampler) {
    if !s.is_null() {
        unsafe { drop(Box::from_raw(s)) }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_sampler_read(
    s: &mut Sampler,
    ctx: *mut c_void,
    copy: extern "C" fn(*mut c_void, &View),
) {
    let r = s.read();
    let b = &r.baseline;
    let network = b.network.as_deref().unwrap_or_default();
    let engines: Vec<_> = r
        .engines
        .iter()
        .flat_map(Engines::entries)
        .map(|(name, usage)| EngineView {
            ptr: name.as_ptr(),
            len: name.len(),
            usage,
        })
        .collect();
    let view = View {
        millis: b.millis,
        idle: b.idle,
        total: b.total,
        memory: r.memory,
        available: r.available,
        network: network.as_ptr(),
        count: network.len(),
        engines: engines.as_ptr(),
        len: engines.len(),
        processors: b.processors,
        online: b.network.is_some(),
        gpu: r.engines.is_some(),
    };
    copy(ctx, &view)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_gpu_queries_are_throttled_and_retried() {
        let mut s = Sampler::default();
        let mut calls = 0;
        for now in [0, 10, 29_999, 30_000, 30_001, 60_000] {
            assert!(
                s.gpu(now, || {
                    calls += 1;
                    None
                })
                .is_none()
            );
        }
        assert_eq!(calls, 3);
        assert!(s.query.is_none());
    }
    #[test]
    fn ignore_loopback_tunnels_and_virtual_or_disconnected_counters() {
        let mut row = MIB_IF_ROW2::default();
        row.OperStatus = IfOperStatusUp;
        assert!(!physical(&row));
        row.InterfaceAndOperStatusFlags._bitfield = 1;
        assert!(physical(&row));
        for ty in [IF_TYPE_SOFTWARE_LOOPBACK, IF_TYPE_TUNNEL] {
            row.Type = ty;
            assert!(!physical(&row));
        }
        row.Type = 6;
        row.OperStatus = 0;
        assert!(!physical(&row));
    }
    #[test]
    fn reject_truncated_and_missing_pdh_names() {
        let mut e = Engines {
            storage: vec![0; 4],
            count: 1,
        };
        assert_eq!(size_of::<Item>(), 24);
        unsafe {
            let bytes = e.storage.as_mut_ptr().cast::<u8>();
            (*bytes.cast::<Item>()).szName = bytes.add(24).cast();
        }
        e.storage[3] = u64::MAX;
        assert_eq!(e.entries().count(), 0);
        e.storage[3] = 0x42;
        assert_eq!(e.entries().next().unwrap().0, &[0x42]);
        e.storage[0] = 0;
        assert_eq!(e.entries().count(), 0);
    }
}

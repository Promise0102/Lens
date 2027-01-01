//! Bounded decoding of the immutable buffers acquired from the OLE host.
//! File operations and Windows code-page conversion stay in that host.
use super::ffi::View;
use std::ffi::c_void;
const PAYLOAD: usize = 64 * 1024 * 1024;
const MAX_UNITS: usize = 32767;
fn word(data: &[u8], pos: usize) -> Option<usize> {
    Some(u32::from_le_bytes(data.get(pos..pos + 4)?.try_into().ok()?) as usize)
}
fn shell_list(data: &[u8], entry_cost: usize) -> Option<()> {
    if !(8..=PAYLOAD).contains(&data.len()) {
        return None;
    }
    let n = word(data, 0)?;
    if n == 0 || n > (data.len() - 8) / 4 || n.checked_mul(entry_cost)? > PAYLOAD {
        return None;
    }
    let table = (n + 2) * 4;
    let mut budget = PAYLOAD;
    for i in 0..=n {
        let mut at = word(data, (i + 1) * 4)?;
        if at < table || at >= data.len() {
            return None;
        }
        // Parent and children each terminate with a zero-length SHITEMID.
        // Count repeated offsets against the same scan budget.
        loop {
            let size = u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?) as usize;
            budget = budget.checked_sub(size.max(2))?;
            if size == 0 {
                break;
            }
            if size < 2 {
                return None;
            }
            at += size;
        }
    }
    Some(())
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_cida(data: View<u8>, entry_cost: usize) -> bool {
    shell_list(data.slice(), entry_cost).is_some()
}
type Path = extern "C" fn(*mut c_void, View<u8>, bool) -> bool;
fn files(data: &[u8], ctx: *mut c_void, emit: Path) -> Option<usize> {
    if !(20..=PAYLOAD).contains(&data.len()) {
        return None;
    }
    let mut at = word(data, 0)?;
    let wide = word(data, 16)? != 0;
    if at < 20 || at >= data.len() || wide && at % 2 != 0 {
        return None;
    }
    let unit = if wide { 2 } else { 1 };
    let mut count = 0;
    loop {
        let start = at;
        loop {
            let part = data.get(at..at + unit)?;
            if part.iter().all(|&c| c == 0) {
                break;
            }
            at += unit;
            if at - start > MAX_UNITS * 2 {
                return None;
            }
        }
        if at == start {
            return (count > 0).then_some(count);
        }
        if !emit(ctx, View::new(&data[start..at]), wide) {
            return None;
        }
        count += 1;
        at += unit;
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_hdrop(data: View<u8>, ctx: *mut c_void, emit: Path) -> usize {
    files(data.slice(), ctx, emit).unwrap_or(0)
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_effect(allowed: u32) -> u32 {
    // A shelf receives references. Never advertise MOVE to the source.
    if allowed & 4 != 0 { 4 } else { allowed & 1 }
}

// WM_DROPFILES gives the shell an opaque HDROP. Query UTF-16 lengths first
// and charge UTF-8 bytes plus the native vector cost before accepting a batch.
type Read = extern "C" fn(*mut c_void, u32, u32) -> usize;
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_drop_files(
    ctx: *mut c_void,
    count: u32,
    cost: usize,
    read: Read,
) -> bool {
    let mut budget = super::store::LIMIT;
    for i in 0..count {
        let units = read(ctx, i, 0);
        if !(1..=MAX_UNITS).contains(&units) {
            return false;
        }
        let bytes = read(ctx, i, units as u32);
        if bytes == 0 || cost > budget || bytes > budget - cost {
            return false;
        }
        budget -= bytes + cost;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn queried_drop_rejects_overlong_paths_incomplete_reads_and_excess_bytes() {
        extern "C" fn path(_: *mut c_void, index: u32, length: u32) -> usize {
            match (index, length) {
                (2, 0) => 32768,
                (0, 0) => 32767,
                (_, 0) => 1,
                (3, _) => 0,
                _ => 3,
            }
        }
        let ctx = std::ptr::null_mut();
        assert!(lens_organizer_drop_files(ctx, 2, 65, path));
        assert!(!lens_organizer_drop_files(ctx, 3, 65, path));
        assert!(!lens_organizer_drop_files(
            ctx,
            2,
            super::super::store::LIMIT / 2,
            path
        ));
        assert!(!lens_organizer_drop_files(ctx, 1, usize::MAX, path));
        extern "C" fn incomplete(_: *mut c_void, _: u32, length: u32) -> usize {
            usize::from(length == 0)
        }
        assert!(!lens_organizer_drop_files(ctx, 1, 0, incomplete));
    }
    #[test]
    fn shell_snapshot_checks_tables_terminators_and_metadata_budget() {
        let mut data = vec![
            1, 0, 0, 0, 12, 0, 0, 0, 14, 0, 0, 0, 0, 0, 4, 0, 10, 11, 0, 0,
        ];
        assert!(shell_list(&data, 113).is_some());
        assert!(shell_list(&data, PAYLOAD + 1).is_none());
        for i in 0..data.len() {
            assert!(shell_list(&data[..i], 113).is_none());
        }
        for (pos, value) in [(0, 0), (4, 8), (8, 20), (14, 1), (14, 255)] {
            let prev = data[pos];
            data[pos] = value;
            assert!(shell_list(&data, 113).is_none());
            data[pos] = prev;
        }
    }
    #[test]
    fn hdrop_reads_only_complete_bounded_paths_and_never_advertises_move() {
        extern "C" fn collect(ctx: *mut c_void, path: View<u8>, wide: bool) -> bool {
            // SAFETY: the test always supplies a private, live vector.
            let all = unsafe { &mut *ctx.cast::<Vec<Vec<u8>>>() };
            if wide && path.slice().len() % 2 != 0 {
                return false;
            }
            all.push(path.slice().to_vec());
            true
        }
        let mut all: Vec<Vec<u8>> = Vec::new();
        let ctx = std::ptr::from_mut(&mut all).cast();
        for wide in [false, true] {
            let mut data = vec![0; 20];
            data[0] = 20;
            data[16] = u8::from(wide);
            for &byte in b"a.lnk\0b\0\0" {
                data.push(byte);
                if wide {
                    data.push(0);
                }
            }
            all.clear();
            assert_eq!(files(&data, ctx, collect), Some(2));
            assert_eq!(all.len(), 2);
            for i in 0..data.len() {
                assert_eq!(files(&data[..i], ctx, collect), None);
            }
            data[0] = 19;
            assert_eq!(files(&data, ctx, collect), None);
            if wide {
                data[0] = 21;
                assert_eq!(files(&data, ctx, collect), None);
            }
        }
        for (mask, expected) in [(2, 0), (3, 1), (5, 4), (7, 4), (0, 0)] {
            assert_eq!(lens_organizer_effect(mask), expected);
        }
    }
}

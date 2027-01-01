//! Per-worker cache limits and unchanged-write suppression. Files are
//! published only after a complete, flushed temporary copy is closed.
use super::*;
use std::{
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::OpenOptionsExt,
        io::IntoRawHandle,
    },
    path::PathBuf,
    sync::atomic::{AtomicU32, Ordering},
};
use windows_sys::Win32::Storage::FileSystem::{
    MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
};

const FILES: [(&str, usize); 3] = [
    ("weather-display.json", 128 * 1024),
    ("weather-providers.json", 8 * 512 * 1024 + 16384),
    ("weather-location.json", 4096),
];
fn path(root: *const u16, len: usize, index: usize) -> Option<(PathBuf, usize)> {
    if root.is_null() || !(1..32768).contains(&len) {
        return None;
    }
    let units = unsafe { std::slice::from_raw_parts(root, len) };
    if units.contains(&0) {
        return None;
    }
    let (name, max) = *FILES.get(index)?;
    Some((PathBuf::from(OsString::from_wide(units)).join(name), max))
}
fn read(file: PathBuf, max: usize) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    File::open(file)
        .ok()?
        .take(max as u64 + 1)
        .read_to_end(&mut data)
        .ok()?;
    (data.len() <= max).then_some(data)
}
fn write(file: PathBuf, data: &[u8]) -> bool {
    static SEQUENCE: AtomicU32 = AtomicU32::new(0);
    let Some(folder) = file.parent() else {
        return false;
    };
    if fs::create_dir_all(folder).is_err() {
        return false;
    }
    let mut temp = file.clone().into_os_string();
    temp.push(format!(
        ".tmp-{}-{}",
        std::process::id(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed).wrapping_add(1)
    ));
    let Ok(mut handle) = OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(&temp)
    else {
        return false;
    };
    let flushed = handle
        .write_all(data)
        .and_then(|_| handle.sync_all())
        .is_ok();
    let closed = unsafe { CloseHandle(handle.into_raw_handle()) } != 0;
    let from: Vec<u16> = temp.encode_wide().chain([0]).collect();
    let to: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
    let done = flushed
        && closed
        && unsafe {
            MoveFileExW(
                from.as_ptr(),
                to.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        } != 0;
    if !done {
        let _ = fs::remove_file(temp);
    }
    done
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_disk_read(
    root: *const u16,
    len: usize,
    kind: u32,
    bound: usize,
    out: Output,
) -> bool {
    path(root, len, kind as usize)
        .and_then(|(file, max)| read(file, max.min(bound)))
        .is_some_and(|v| out.send(&v))
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_disk_write(
    root: *const u16,
    len: usize,
    kind: u32,
    text: Bytes,
) -> bool {
    let Some((file, max)) = path(root, len, kind as usize) else {
        return false;
    };
    text.len <= max && text.bytes().is_some_and(|data| write(file, data))
}
type ReadFn = extern "C" fn(*mut c_void, u32, usize, Output) -> bool;
type WriteFn = extern "C" fn(*mut c_void, u32, Bytes) -> bool;

#[derive(Default)]
struct Cache {
    // In-process deduplication only. This is not an integrity check.
    previous: [Cell<Option<(usize, u64)>>; 3],
}
fn signature(data: &[u8]) -> (usize, u64) {
    (
        data.len(),
        data.iter().fold(14695981039346656037u64, |h, &b| {
            (h ^ u64::from(b)).wrapping_mul(1099511628211)
        }),
    )
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_cache_new() -> *mut Cache {
    Box::into_raw(Box::new(Cache::default()))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_weather_cache_free(c: *mut Cache) {
    unsafe {
        drop(Box::from_raw(c));
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_cache_read(
    c: &Cache,
    kind: u32,
    ctx: *mut c_void,
    reader: ReadFn,
    out: Output,
) -> bool {
    struct Pending<'a> {
        previous: &'a Cell<Option<(usize, u64)>>,
        limit: usize,
        output: Output,
    }
    extern "C" fn receive(ptr: *mut c_void, data: Bytes) -> bool {
        let pending = unsafe { &*ptr.cast::<Pending>() };
        if data.len > pending.limit {
            return false;
        }
        let Some(bytes) = data.bytes() else {
            return false;
        };
        pending.previous.set(Some(signature(bytes)));
        pending.output.send(bytes)
    }
    let Some(&(_, limit)) = FILES.get(kind as usize) else {
        return false;
    };
    let mut pending = Pending {
        previous: &c.previous[kind as usize],
        limit,
        output: out,
    };
    reader(
        ctx,
        kind,
        limit,
        Output {
            ctx: (&raw mut pending).cast(),
            put: receive,
        },
    )
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_cache_write(
    c: &Cache,
    kind: u32,
    ctx: *mut c_void,
    writer: WriteFn,
    data: Bytes,
) -> bool {
    let Some(&(_, limit)) = FILES.get(kind as usize) else {
        return false;
    };
    if data.len > limit {
        return false;
    }
    let Some(bytes) = data.bytes() else {
        return false;
    };
    let next = signature(bytes);
    let previous = &c.previous[kind as usize];
    if previous.get() == Some(next) {
        return true;
    }
    if !writer(ctx, kind, data) {
        return false;
    }
    previous.set(Some(next));
    true
}

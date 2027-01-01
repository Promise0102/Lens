//! Incremental, read-only source from BrimDeck's NeteaseLogReader.cs and
//! NeteaseLog.cs (Apache-2.0). One bounded reader per running generation.
//! A directory notification is only a wake signal for replacement. The
//! worker opens exactly the same player event source on each poll.
use super::{
    player::{Player, uptime},
    session::{Cache, Event, State},
};
use std::{
    ffi::OsString,
    fs::File,
    io::{Read, Seek, SeekFrom},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
};
use windows_sys::Win32::{
    Foundation::{HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT},
    Storage::FileSystem::*,
    System::{Com::CoTaskMemFree, Threading::*},
    UI::Shell::{FOLDERID_LocalAppData, SHGetKnownFolderPath},
};

const TAIL: u64 = 2 * 1024 * 1024;
const MAX_REPLAY: u64 = 32 * 1024 * 1024;
const LINE_UNITS: usize = 1_048_576;

fn source() -> Option<PathBuf> {
    let mut path = null_mut();
    if unsafe { SHGetKnownFolderPath(&FOLDERID_LocalAppData, 0, null_mut(), &mut path) } < 0
        || path.is_null()
    {
        return None;
    }
    // SHGetKnownFolderPath returns a NUL-terminated, CoTaskMem-owned value.
    let folder = unsafe {
        let wide_path = windows::core::PWSTR(path);
        let units = wide_path.as_wide();
        let value = OsString::from_wide(units);
        CoTaskMemFree(path.cast());
        PathBuf::from(value)
    };
    folder.is_absolute().then(|| {
        folder
            .join("NetEase")
            .join("CloudMusic")
            .join("cloudmusic.elog")
    })
}

struct Rotation(HANDLE);
impl Rotation {
    fn watch(file: &Path) -> Option<Self> {
        let folder: Vec<_> = file
            .parent()?
            .as_os_str()
            .encode_wide()
            .chain([0])
            .collect();
        let handle = unsafe {
            FindFirstChangeNotificationW(folder.as_ptr(), 0, FILE_NOTIFY_CHANGE_FILE_NAME)
        };
        (handle != INVALID_HANDLE_VALUE && !handle.is_null()).then(|| Self(handle))
    }
}
impl Drop for Rotation {
    fn drop(&mut self) {
        unsafe {
            FindCloseChangeNotification(self.0);
        }
    }
}

// Retain the upstream byte-format conversion verbatim. No resource payloads
// are kept; only the playback events accepted by session::Event are used.
fn decode(bytes: &mut [u8]) {
    for value in bytes {
        let high = *value >> 4;
        let low = *value & 15;
        *value = (((high ^ ((low + 8) & 15)) & 15) * 16) + (*value >> 6) * 4 + (!high & 3);
    }
}

#[derive(Default)]
struct Replay {
    offset: Option<u64>,
    identity: Option<[u32; 3]>,
    line: Vec<u8>,
    discard: bool,
    cache: Cache,
    seen_id: bool,
    state: State,
}
impl Replay {
    fn read(&mut self, file: &Path, player: Player, stop: &OwnedHandle) -> std::io::Result<()> {
        let mut source = File::open(file)?;
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        let identity = (unsafe { GetFileInformationByHandle(source.as_raw_handle(), &mut info) }
            != 0)
            .then_some([
                info.dwVolumeSerialNumber,
                info.nFileIndexHigh,
                info.nFileIndexLow,
            ]);
        let length = source.metadata()?.len();
        if self.identity == identity && self.offset == Some(length) {
            return Ok(());
        }
        let cancelled = || unsafe { WaitForSingleObject(stop.as_raw_handle(), 0) } != WAIT_TIMEOUT;
        if self.identity != identity || self.offset.is_none_or(|at| length < at) {
            self.identity = identity;
            let mut window = TAIL;
            loop {
                let start = length.saturating_sub(window);
                self.offset = Some(start);
                self.discard = start > 0;
                self.line.clear();
                self.seen_id = false;
                self.cache = Cache::default();
                self.state = State::default();
                self.consume(&mut source, length, player.pid, player.first, cancelled)?;
                if self.state.track.is_some()
                    || self.state.exited
                    || !self.seen_id
                    || start == 0
                    || window == MAX_REPLAY
                    || cancelled()
                {
                    break;
                }
                window = (window * 2).min(MAX_REPLAY);
            }
        } else {
            self.consume(&mut source, length, player.pid, player.first, cancelled)?;
        }
        Ok(())
    }

    fn consume(
        &mut self,
        file: &mut (impl Read + Seek),
        length: u64,
        pid: u32,
        first: i64,
        cancelled: impl Fn() -> bool,
    ) -> std::io::Result<()> {
        let mut offset = self.offset.unwrap_or_default();
        file.seek(SeekFrom::Start(offset))?;
        let mut bytes = [0u8; 16384];
        while offset < length && !cancelled() {
            let size = (length - offset).min(bytes.len() as u64) as usize;
            let count = file.read(&mut bytes[..size])?;
            if count == 0 {
                break;
            }
            offset += count as u64;
            self.offset = Some(offset);
            decode(&mut bytes[..count]);
            self.feed(&bytes[..count], pid, first, uptime);
        }
        Ok(())
    }

    fn feed(&mut self, bytes: &[u8], pid: u32, first: i64, now: impl Fn() -> i64) {
        for &byte in bytes {
            if byte == b'\n' {
                if !self.discard {
                    let tick = now();
                    let line = String::from_utf8_lossy(&self.line);
                    if let Some((event, current)) =
                        Event::parse(line.trim_end_matches('\r'), pid, first, tick)
                    {
                        self.cache.remember(&event);
                        if current {
                            self.seen_id |= !event.id.is_empty();
                            self.state.apply(event, tick, &self.cache);
                        }
                    }
                }
                self.line.clear();
                self.discard = false;
            } else if !self.discard {
                if self.line.len() >= 3 * LINE_UNITS {
                    self.line.clear();
                    self.discard = true;
                } else {
                    self.line.push(byte);
                }
            }
        }
    }
}

pub struct Reader {
    pub state: Arc<Mutex<State>>,
    stop: Arc<OwnedHandle>,
    worker: Option<JoinHandle<()>>,
}
impl Reader {
    pub fn start(player: Player) -> Option<Self> {
        let path = source()?;
        let raw = unsafe { CreateEventW(null(), 1, 0, null()) };
        if raw.is_null() {
            return None;
        }
        let stop = Arc::new(unsafe { OwnedHandle::from_raw_handle(raw) });
        let state = Arc::new(Mutex::new(State::default()));
        let wake = stop.clone();
        let published = state.clone();
        let worker = thread::Builder::new()
            .name("Lens playback".into())
            .spawn(move || {
                let mut replay = Replay::default();
                let mut check = 0;
                let mut rotation = None;
                while unsafe { WaitForSingleObject(wake.as_raw_handle(), 0) } == WAIT_TIMEOUT {
                    let now = uptime();
                    if now >= check {
                        if !player.alive() {
                            break;
                        }
                        check = now + 2000;
                    }
                    if rotation.is_none() {
                        rotation = Rotation::watch(&path);
                    }
                    let previous = (replay.state.last_tick, replay.identity);
                    let start = replay.offset;
                    if replay.read(&path, player, &wake).is_err() {
                        replay.state.invalidate();
                        replay.offset = None;
                    }
                    if previous != (replay.state.last_tick, replay.identity)
                        || start != replay.offset
                    {
                        if !player.alive() {
                            break;
                        }
                        let Ok(mut current) = published.lock() else {
                            break;
                        };
                        *current = replay.state.clone();
                    }
                    let delay = if replay.state.active() { 250 } else { 750 };
                    let mut handles = [wake.as_raw_handle(), null_mut()];
                    let count = if let Some(signal) = &rotation {
                        handles[1] = signal.0;
                        2
                    } else {
                        1
                    };
                    let result =
                        unsafe { WaitForMultipleObjects(count, handles.as_ptr(), 0, delay) };
                    match result {
                        WAIT_OBJECT_0 => break,
                        WAIT_TIMEOUT => {}
                        n if n == WAIT_OBJECT_0 + 1 => {
                            if unsafe { FindNextChangeNotification(handles[1]) } == 0 {
                                rotation = None;
                            }
                        }
                        _ => break,
                    }
                }
            })
            .ok()?;
        Some(Self {
            state,
            stop,
            worker: Some(worker),
        })
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        unsafe {
            SetEvent(self.stop.as_raw_handle());
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn split_utf8_rows_rotation_pause_and_invalidation_use_memory_only() {
        let mut replay = Replay {
            discard: true,
            ..Default::default()
        };
        let rows = concat!(
            "tail of previous row\n",
            "[10:2:0101/000000:100:]【playing】,\"nativePlay\",{\"track\":{\"id\":100,\"name\":\"甲\",\"duration\":5000}}\r\n",
            "[10:2:0101/000000:200:]【playing】,\"native播放资源load完成，开始播放\",{\"songId\":100}\n",
            "[11:2:0101/000000:400:]【playing】,\"pause\",\"100_A\"\n",
            "[10:2:0101/000000:800:]【playing】,\"pause\",\"100_A\"\n"
        );
        for chunk in rows.as_bytes().chunks(3) {
            replay.feed(chunk, 10, 0, || 900);
        }
        let snapshot = replay.state.snapshot(1500, 10, false);
        assert_eq!(snapshot["positionMs"], 600);
        assert_eq!(snapshot["title"], "甲");
        assert!(!replay.state.active());
        replay.state.invalidate();
        assert_eq!(replay.state.snapshot(1700, 10, false)["positionMs"], -1);
        assert!(replay.state.active());
    }
}

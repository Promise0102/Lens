//! Asynchronous, per-island application badges. Identifier strings are
//! never treated as executable paths. The Shell reader remains disposable.
use super::{Bytes, icons};
use std::{
    collections::VecDeque,
    ffi::c_void,
    ptr::{null, null_mut},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU8, Ordering},
    },
};
use windows_sys::Win32::{
    Foundation::{ERROR_SUCCESS, HWND},
    Storage::FileSystem::*,
    System::{Registry::*, SystemInformation::GetTickCount64, Threading::*},
    UI::WindowsAndMessaging::{GetWindowThreadProcessId, PostMessageW},
};

fn identity(app: &str) -> Option<String> {
    if app == "LumaDesk:caption" {
        return Some("cloudmusic.exe".into());
    }
    if app.is_empty()
        || app.len() > 768
        || app.contains(['\\', '/', ':'])
        || app.chars().any(|c| c < ' ')
    {
        return None;
    }
    let id = app.to_ascii_lowercase();
    let token = |name: &str| id.split(|c: char| !c.is_alphanumeric()).any(|s| s == name);
    let image = if token("cloudmusic") || token("neteasecloudmusic") || token("网易云音乐") {
        "cloudmusic.exe"
    } else if token("qqmusic") || token("qq音乐") {
        "qqmusic.exe"
    } else if token("spotify") || token("spotifyab") {
        "spotify.exe"
    } else if token("kugou") || token("kugoumusic") {
        "kugou.exe"
    } else if token("kuwo") || token("kwmusic") {
        "kwmusic.exe"
    } else if token("foobar2000") {
        "foobar2000.exe"
    } else if token("vlc") {
        "vlc.exe"
    } else if token("chrome") {
        "chrome.exe"
    } else if token("msedge") || token("microsoftedge") {
        "msedge.exe"
    } else if token("firefox") {
        "firefox.exe"
    } else if id.ends_with(".exe")
        && (5..=144).contains(&id.encode_utf16().count())
        && !id.contains(['*', '?', '"', '<', '>', '|', '!'])
    {
        return Some(id);
    } else {
        return None;
    };
    Some(image.into())
}
fn unquote(raw: &str) -> Option<&str> {
    if let Some(quoted) = raw.strip_prefix('"') {
        return quoted.split_once('"').map(|(path, _)| path);
    }
    if let Some((path, index)) = raw.rsplit_once(',')
        && index
            .chars()
            .all(|v| v == ' ' || v == '-' || v.is_ascii_digit())
    {
        return Some(path);
    }
    Some(raw)
}
fn valid(path: &[u16], name: &str) -> bool {
    if !(7..=32766).contains(&path.len())
        || path[0] > 127
        || !(path[0] as u8).is_ascii_alphabetic()
        || path[1..3] != [58, 92]
        || path[2..]
            .iter()
            .any(|&c| matches!(c, 0..=31 | 34 | 42 | 47 | 58 | 60 | 62 | 63 | 124))
    {
        return false;
    }
    path.rsplit(|&c| c == 92)
        .next()
        .and_then(|s| String::from_utf16(s).ok())
        .is_some_and(|leaf| leaf.eq_ignore_ascii_case(name))
}
fn local(mut path: Vec<u16>, name: &str) -> Option<Vec<u16>> {
    if !valid(&path, name) {
        return None;
    }
    let root = [path[0], 58, 92, 0];
    // Only removable, fixed or RAM drives are permitted.
    if !matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 6) {
        return None;
    }
    path.push(0);
    let attrs = unsafe { GetFileAttributesW(path.as_ptr()) };
    path.pop();
    (attrs != INVALID_FILE_ATTRIBUTES
        && attrs
            & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_OFFLINE)
            == 0)
        .then_some(path)
}
fn registered(name: &str) -> Option<Vec<u16>> {
    const BASE: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion";
    let candidates: &[&str] = match name {
        "cloudmusic.exe" => &["网易云音乐", "CloudMusic", "NetEase Cloud Music"],
        "qqmusic.exe" => &["QQMusic", "QQ音乐"],
        _ => &[],
    };
    let display: Vec<_> = "DisplayIcon\0".encode_utf16().collect();
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        for flags in [RRF_SUBKEY_WOW6464KEY, RRF_SUBKEY_WOW6432KEY] {
            let read = |key: String, field| {
                let mut buf = [0u16; 4096];
                let mut bytes = size_of_val(&buf) as u32;
                let path: Vec<_> = key.encode_utf16().chain([0]).collect();
                if unsafe {
                    RegGetValueW(
                        root,
                        path.as_ptr(),
                        field,
                        RRF_RT_REG_SZ | flags,
                        null_mut(),
                        buf.as_mut_ptr().cast(),
                        &mut bytes,
                    )
                } != ERROR_SUCCESS
                {
                    return None;
                }
                let value = String::from_utf16(buf.split(|&c| c == 0).next()?).ok()?;
                local(unquote(&value)?.encode_utf16().collect(), name)
            };
            if let Some(path) = read(format!(r"{BASE}\App Paths\{name}"), null()) {
                return Some(path);
            }
            for key in candidates {
                if let Some(path) = read(format!(r"{BASE}\Uninstall\{key}"), display.as_ptr()) {
                    return Some(path);
                }
            }
        }
    }
    None
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Port {
    open: extern "C" fn() -> usize,
    read: extern "C" fn(usize, *const u16, usize) -> bool,
    cancel: extern "C" fn(usize),
    release: extern "C" fn(usize),
    synthetic: bool,
}
#[derive(Clone, Copy)]
struct Target {
    hwnd: usize,
    message: u32,
}
struct Job {
    port: Port,
    ticket: usize,
    name: String,
    target: Mutex<Option<Target>>,
    status: AtomicU8,
}
impl Drop for Job {
    fn drop(&mut self) {
        (self.port.release)(self.ticket);
    }
}
impl Job {
    fn cancelled(&self) -> bool {
        self.target
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_none()
    }
    fn cancel(&self) {
        let mut guard = self.target.lock().unwrap_or_else(|e| e.into_inner());
        if guard.take().is_some() {
            (self.port.cancel)(self.ticket);
        }
    }
    fn path(&self) -> Option<Vec<u16>> {
        if self.cancelled() {
            return None;
        }
        if self.port.synthetic {
            return Some(self.name.encode_utf16().collect());
        }
        if let Some(path) = registered(&self.name) {
            return Some(path);
        }
        if self.cancelled() {
            return None;
        }
        icons::find_process(
            || self.cancelled(),
            |s| String::from_utf16(s).is_ok_and(|leaf| leaf.eq_ignore_ascii_case(&self.name)),
            |_, path| Some(local(path, &self.name)),
        )
        .flatten()
    }
    fn run(&self) {
        let ready = self.path().is_some_and(|path| {
            !self.cancelled() && (self.port.read)(self.ticket, path.as_ptr(), path.len())
        });
        // Cancellation and the single wakeup are serialized. A worker never
        // dereferences a window owner or any C++ cache object.
        let guard = self.target.lock().unwrap_or_else(|e| e.into_inner());
        let Some(target) = *guard else {
            return;
        };
        self.status
            .store(if ready { 2 } else { 1 }, Ordering::Release);
        if !self.port.synthetic {
            let mut pid = 0;
            unsafe {
                let hwnd = target.hwnd as HWND;
                if GetWindowThreadProcessId(hwnd, &mut pid) != 0 && pid == GetCurrentProcessId() {
                    PostMessageW(hwnd, target.message, 0, 0);
                }
            }
        }
    }
}
unsafe extern "system" fn worker(_: PTP_CALLBACK_INSTANCE, context: *mut c_void) {
    let job = unsafe { Arc::from_raw(context.cast::<Job>()) };
    job.run();
}
fn submit(job: Arc<Job>) -> bool {
    let ptr = Arc::into_raw(job);
    if unsafe { TrySubmitThreadpoolCallback(Some(worker), ptr.cast_mut().cast(), null()) } != 0 {
        return true;
    }
    drop(unsafe { Arc::from_raw(ptr) });
    false
}

struct Cache {
    port: Port,
    work: Option<Arc<Job>>,
    previous: VecDeque<(Arc<Job>, u64)>,
    app: String,
    netease: bool,
}
impl Drop for Cache {
    fn drop(&mut self) {
        self.cancel();
    }
}
impl Cache {
    fn new(port: Port) -> Self {
        Self {
            port,
            work: None,
            previous: VecDeque::new(),
            app: String::new(),
            netease: false,
        }
    }
    fn cancel(&mut self) {
        if let Some(work) = self.work.take() {
            work.cancel();
        }
    }
    // The ticket remains owned by previous until the UI thread has copied its bitmap.
    fn select(
        &mut self,
        app: &str,
        target: Target,
        now: u64,
        enqueue: impl FnOnce(Arc<Job>) -> bool,
    ) -> Option<usize> {
        if target.hwnd == 0 || self.app == app {
            return None;
        }
        self.cancel();
        app.clone_into(&mut self.app);
        self.netease = false;
        let Some(name) = identity(app) else {
            return Some(0);
        };
        self.netease = name == "cloudmusic.exe";
        if let Some(i) = self.previous.iter().position(|(j, _)| j.name == name) {
            let (prior, at) = &self.previous[i];
            if prior.status.load(Ordering::Acquire) == 2 || now.wrapping_sub(*at) < 30_000 {
                return Some(prior.ticket);
            }
            self.previous.remove(i);
        }
        let ticket = (self.port.open)();
        if ticket != 0 {
            let job = Arc::new(Job {
                port: self.port,
                ticket,
                name,
                target: Mutex::new(Some(target)),
                status: AtomicU8::new(0),
            });
            if enqueue(job.clone()) {
                self.work = Some(job);
            }
        }
        Some(0)
    }
    fn complete(&mut self, now: u64) -> Option<usize> {
        if self.work.as_ref()?.status.load(Ordering::Acquire) == 0 {
            return None;
        }
        let job = self.work.take()?;
        // A queued wake from an older lookup can drive Complete before this
        // worker posts. Retire the target before publishing the cached image.
        job.target.lock().unwrap_or_else(|e| e.into_inner()).take();
        let ticket = job.ticket;
        self.previous.push_front((job, now));
        self.previous.truncate(6);
        Some(ticket)
    }
}
fn application(app: &Bytes) -> &str {
    let bytes = unsafe { app.read(768) }.unwrap_or_default();
    std::str::from_utf8(bytes).unwrap_or_default()
}
#[unsafe(no_mangle)]
extern "C" fn lens_badge_identity(
    app: Bytes,
    out: usize,
    emit: extern "C" fn(usize, *const u16, usize),
) {
    if let Some(name) = identity(application(&app)) {
        let wide: Vec<_> = name.encode_utf16().collect();
        emit(out, wide.as_ptr(), wide.len());
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_badge_new(port: Port) -> *mut Cache {
    Box::into_raw(Box::new(Cache::new(port)))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_badge_drop(c: *mut Cache) {
    drop(unsafe { Box::from_raw(c) });
}
#[unsafe(no_mangle)]
extern "C" fn lens_badge_clear(c: &mut Cache) {
    *c = Cache::new(c.port);
}
#[unsafe(no_mangle)]
extern "C" fn lens_badge_select(
    c: &mut Cache,
    hwnd: usize,
    message: u32,
    app: Bytes,
    net: &mut bool,
    result: &mut usize,
) -> bool {
    let ticket = c.select(
        application(&app),
        Target { hwnd, message },
        unsafe { GetTickCount64() },
        submit,
    );
    *net = c.netease;
    if let Some(ticket) = ticket {
        *result = ticket;
        true
    } else {
        false
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_badge_complete(c: &mut Cache) -> usize {
    c.complete(unsafe { GetTickCount64() }).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_safe_application_ids_can_reach_the_registry() {
        for (app, name) in [
            ("LumaDesk:caption", "cloudmusic.exe"),
            ("网易云音乐", "cloudmusic.exe"),
            ("QQ音乐", "qqmusic.exe"),
            ("SpotifyAB.SpotifyMusic_x!Spotify", "spotify.exe"),
            ("video.MicrosoftEdge", "msedge.exe"),
            ("MyMusic.EXE", "mymusic.exe"),
        ] {
            assert_eq!(identity(app).as_deref(), Some(name));
        }
        for app in [
            r"\\host\player.exe",
            "https://cloudmusic",
            "LumaDesk:preview",
            "other:foo.exe",
            "x\0y.exe",
            "fakecloudmusic",
            "*.exe",
        ] {
            assert_eq!(identity(app), None);
        }
        assert_eq!(
            unquote(r#""D:\音乐\cloudmusic.exe",1"#),
            Some(r"D:\音乐\cloudmusic.exe")
        );
        assert_eq!(unquote("bad.exe,-3"), Some("bad.exe"));
        assert_eq!(unquote("\"broken"), None);
        for (path, ok) in [
            (r"D:\音乐\QQmusic.exe", true),
            (r"Z:\other.exe", false),
            (r"\\host\qqmusic.exe", false),
            (r"D:\qqmusic.exe:foo", false),
        ] {
            assert_eq!(
                valid(&path.encode_utf16().collect::<Vec<_>>(), "qqmusic.exe"),
                ok
            );
        }
    }
    #[test]
    fn worker_completion_is_scoped_to_selection_and_cache_is_bounded() {
        extern "C" fn open() -> usize {
            1
        }
        extern "C" fn read(_: usize, _: *const u16, _: usize) -> bool {
            false
        }
        extern "C" fn noop(_: usize) {}
        let mut cache = Cache::new(Port {
            open,
            read,
            cancel: noop,
            release: noop,
            synthetic: true,
        });
        let target = Target {
            hwnd: 1,
            message: 0,
        };
        let mut old = None;
        assert_eq!(
            cache.select("LumaDesk:caption", target, 0, |j| {
                old = Some(j);
                true
            }),
            Some(0)
        );
        assert!(cache.netease);
        assert_eq!(
            cache.select("qqmusic.exe", target, 1, |j| {
                j.run();
                true
            }),
            Some(0)
        );
        assert!(!cache.netease);
        let previous = old.unwrap();
        previous.run();
        assert_eq!(previous.status.load(Ordering::Acquire), 0);
        assert_eq!(cache.complete(20), Some(1));
        assert_eq!(cache.complete(21), None);
        assert_eq!(cache.select("QQ音乐", target, 30019, |_| panic!()), Some(1));
        assert_eq!(
            cache.select("QQMusic.exe", target, 30020, |_| false),
            Some(0)
        );
        for i in 0..9 {
            cache.select(&format!("item{i}.exe"), target, 31000 + i, |j| {
                j.run();
                true
            });
            assert_eq!(cache.complete(31000 + i), Some(1));
        }
        assert_eq!(cache.previous.len(), 6);
        cache.select("last.exe", target, 32000, |_| true);
        let delayed = cache.work.clone().unwrap();
        lens_badge_clear(&mut cache);
        delayed.run();
        assert!(
            cache.previous.is_empty() && cache.complete(33000).is_none() && delayed.cancelled()
        );
    }
}

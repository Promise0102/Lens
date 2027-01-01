//! Read-only QQ Music fallback for tracks with no SMTC timeline. This MTA
//! reads the two adjacent clock labels only for the verified player window.
//! A stalled UI Automation provider must never delay transport or the shell.
use super::{
    Apartment, Worker, millis, now,
    state::{Record, Target, Timeline},
};
use std::sync::{Arc, Condvar, Mutex};
use windows::Win32::{
    Foundation::HWND as Window,
    System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
    UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationElement, TreeScope_Descendants,
        UIA_ControlTypePropertyId, UIA_TextControlTypeId,
    },
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HWND},
    System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    },
    UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetWindowTextW, GetWindowThreadProcessId,
    },
};

fn clock(text: &[u16]) -> Option<u32> {
    let (mut total, mut part, mut digits, mut parts) = (0, 0, 0, 0);
    for &c in text {
        match c {
            32 | 160 if digits == 0 && parts == 0 => {}
            48..=57 if digits < 3 => {
                part = part * 10 + u32::from(c - 48);
                digits += 1;
            }
            58 if digits > 0 && parts < 2 => {
                total = total * 60 + part;
                part = 0;
                digits = 0;
                parts += 1;
            }
            _ => return None,
        }
    }
    (parts > 0 && digits == 2).then_some(total * 60 + part)
}
fn filename(path: &[u16]) -> bool {
    let Some(at) = path.iter().rposition(|&u| u == 92) else {
        return false;
    };
    let leaf = &path[at + 1..];
    leaf.len() == 11
        && leaf
            .iter()
            .zip(b"QQMusic.exe")
            .all(|(&x, &y)| x < 128 && (x as u8).eq_ignore_ascii_case(&y))
}
fn verified_pid(pid: u32) -> bool {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return false;
        }
        let mut path = [0; 260];
        let mut size = path.len() as u32;
        let read = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut size) != 0;
        CloseHandle(process);
        read && path.get(..size as usize).is_some_and(filename)
    }
}
fn candidate(hwnd: HWND, title: &[u16]) -> Option<u32> {
    if title.is_empty() || title.len() >= 512 {
        return None;
    }
    unsafe {
        let mut class = [0; 64];
        let count = GetClassNameW(hwnd, class.as_mut_ptr(), 64);
        if count <= 0
            || !class[..count as usize]
                .iter()
                .copied()
                .eq("TXGuiFoundation".encode_utf16())
        {
            return None;
        }
        let mut caption = [0; 512];
        let count = GetWindowTextW(hwnd, caption.as_mut_ptr(), 512);
        if count <= 0 || !caption[..count as usize].starts_with(title) {
            return None;
        }
        let mut pid = 0;
        if GetWindowThreadProcessId(hwnd, &mut pid) == 0 || pid == 0 {
            return None;
        }
        Some(pid)
    }
}
fn find(title: &[u16]) -> Option<(HWND, u32)> {
    struct Search<'a> {
        title: &'a [u16],
        found: Option<(HWND, u32)>,
    }
    unsafe extern "system" fn window(hwnd: HWND, ctx: isize) -> i32 {
        let search = unsafe { &mut *(ctx as *mut Search<'_>) };
        if let Some(pid) = candidate(hwnd, search.title).filter(|&pid| verified_pid(pid)) {
            search.found = Some((hwnd, pid));
            return 0;
        }
        1
    }
    let mut search = Search { title, found: None };
    unsafe { EnumWindows(Some(window), (&raw mut search) as isize) };
    search.found
}

fn value(element: &IUIAutomationElement) -> Option<u32> {
    clock(&unsafe { element.CurrentName() }.ok()?)
}
struct Clocks {
    hwnd: HWND,
    pid: u32,
    elapsed: IUIAutomationElement,
    length: IUIAutomationElement,
}
impl Clocks {
    fn locate(uia: &IUIAutomation, title: &[u16]) -> Option<Self> {
        let (hwnd, pid) = find(title)?;
        unsafe {
            let root = uia.ElementFromHandle(Window(hwnd)).ok()?;
            let text = uia
                .CreatePropertyCondition(UIA_ControlTypePropertyId, &UIA_TextControlTypeId.0.into())
                .ok()?;
            let elements = root.FindAll(TreeScope_Descendants, &text).ok()?;
            let mut previous = None;
            for index in 0..elements.Length().ok()?.min(400) {
                let Ok(item) = elements.GetElement(index) else {
                    continue;
                };
                let Some(seconds) = value(&item) else {
                    previous = None;
                    continue;
                };
                if let Some((start, elapsed)) = previous.take() {
                    if seconds >= start {
                        return Some(Self {
                            hwnd,
                            pid,
                            elapsed,
                            length: item,
                        });
                    }
                }
                previous = Some((seconds, item));
            }
        }
        None
    }
    fn sample(&self, title: &[u16]) -> Option<(u32, u32)> {
        if candidate(self.hwnd, title) != Some(self.pid) {
            return None;
        }
        let elapsed = value(&self.elapsed)?;
        let total = value(&self.length).unwrap_or(0);
        Some((elapsed, total))
    }
}

#[derive(Default)]
struct Meter {
    sampled: u64,
    changed: u64,
    seconds: u32,
    total: u32,
    valid: bool,
}
impl Meter {
    fn set(&mut self, seconds: u32, total: u32, tick: u64) {
        if !self.valid || self.seconds != seconds {
            // A one-second step was observed just now. On a first sample
            // or seek the phase within the second is unknown.
            self.changed = if self.valid && seconds == self.seconds + 1 {
                tick
            } else {
                tick.saturating_sub(500)
            };
        }
        self.seconds = seconds;
        self.total = total;
        self.sampled = tick;
        self.valid = true;
    }
    fn read(&self, tick: u64, playing: bool) -> Option<Timeline> {
        if !self.valid || tick.saturating_sub(self.sampled) > 1500 {
            return None;
        }
        let phase = if playing {
            (tick.saturating_sub(self.changed) as f64 / 1000.).min(0.999)
        } else {
            0.
        };
        let position = f64::from(self.seconds) + phase;
        let duration = f64::from(self.total);
        Some(Timeline {
            position: if self.total > 0 {
                position.min(duration)
            } else {
                position
            },
            duration,
            known: true,
        })
    }
}
#[derive(Default)]
struct Input {
    stop: bool,
    requested: u64,
    epoch: u64,
    target: Target,
    title: Arc<[u16]>,
    meter: Meter,
}
impl Input {
    fn request(&mut self, row: &Record, tick: u64) -> bool {
        let changed = self.target != row.target
            || self.title != row.title
            || tick.saturating_sub(self.requested) >= 3000;
        self.requested = tick;
        if changed {
            self.epoch = self.epoch.wrapping_add(1);
            self.target = row.target.clone();
            self.title = row.title.clone();
            self.meter.valid = false;
        }
        changed
    }
    fn finish(&mut self, epoch: u64, reading: Option<(u32, u32)>, tick: u64) {
        if self.stop || self.epoch != epoch || tick.saturating_sub(self.requested) >= 3000 {
            return;
        }
        if let Some((elapsed, total)) = reading {
            self.meter.set(elapsed, total, tick);
        } else {
            self.meter.valid = false;
        }
    }
}
#[derive(Default)]
struct Shared {
    input: Mutex<Input>,
    wake: Condvar,
}
impl Shared {
    fn run(&self) {
        let Ok(_apartment) = Apartment::enter() else {
            return;
        };
        let mut uia: Option<IUIAutomation> = None;
        let mut clocks: Option<Clocks> = None;
        let (mut epoch, mut after, mut failures) = (0, 0, 0u32);
        loop {
            let (mut s, _) = self
                .wake
                .wait_timeout_while(self.input.lock().unwrap(), millis(250), |s| {
                    !s.stop && epoch == s.epoch
                })
                .unwrap();
            if s.stop {
                break;
            }
            if now().saturating_sub(s.requested) >= 3000 {
                s.meter.valid = false;
                let last = s.requested;
                drop(s);
                clocks = None;
                uia = None;
                s = self
                    .wake
                    .wait_while(self.input.lock().unwrap(), |s| {
                        !s.stop && s.requested == last
                    })
                    .unwrap();
                if s.stop {
                    break;
                }
            }
            let title = s.title.clone();
            let next = s.epoch;
            drop(s);
            if epoch != next {
                epoch = next;
                after = 0;
                failures = 0;
                clocks = None;
            }
            if now() < after {
                continue;
            }
            if uia.is_none() {
                uia = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.ok();
            }
            if clocks.is_none() {
                clocks = uia.as_ref().and_then(|api| Clocks::locate(api, &title));
            }
            let reading = clocks.as_ref().and_then(|c| c.sample(&title));
            let tick = now();
            if reading.is_none() {
                clocks = None;
                failures = (failures + 1).min(6);
                after = tick.saturating_add((250u64 << failures).min(30_000));
            } else {
                failures = 0;
            }
            self.input.lock().unwrap().finish(epoch, reading, tick);
        }
    }
}
#[derive(Default)]
pub(super) struct Reader {
    worker: Mutex<Option<Worker>>,
    shared: Arc<Shared>,
}
impl Reader {
    pub fn fill(&self, row: &mut Record) {
        if row.timeline.known
            || !row.app.eq_ignore_ascii_case("QQMusic.exe")
            || row.title.is_empty()
        {
            return;
        }
        let shared = self.shared.clone();
        if Worker::ensure(&self.worker, "Lens QQ timeline", move || shared.run()).is_none() {
            return;
        }
        let mut s = self.shared.input.lock().unwrap();
        let tick = now();
        if s.request(row, tick) {
            self.shared.wake.notify_one();
        }
        if let Some(reading) = s.meter.read(tick, row.playing) {
            row.timeline = reading;
        }
    }
    pub fn stop(&self) {
        self.shared.input.lock().unwrap().stop = true;
        self.shared.wake.notify_all();
    }
}
impl Drop for Reader {
    fn drop(&mut self) {
        self.stop();
        self.worker.get_mut().unwrap().take();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_read_verified_player_and_strict_clock_pairs() {
        let parse = |s: &str| clock(&s.encode_utf16().collect::<Vec<_>>());
        assert_eq!(parse(" 01:23"), Some(83));
        assert_eq!(parse("\u{a0}2:01:23"), Some(7283));
        for invalid in [
            "34",
            "12:3",
            "1:2:3:45",
            "0000:00",
            "12: 34",
            "12:34suffix",
            "xx:xx",
            "-01:10",
        ] {
            assert_eq!(parse(invalid), None);
        }
        let qq = |s: &str| filename(&s.encode_utf16().collect::<Vec<_>>());
        assert!(qq(r"D:\音乐\qqMusic.EXE"));
        assert!(!qq(r"D:\音乐\NotQQMusic.exe"));
        assert!(!qq(r"D:\QQMusic.exe\unknown.exe"));
        let reader = Reader::default();
        let mut row = Record {
            app: "Chrome".into(),
            title: Arc::from([42]),
            ..Default::default()
        };
        reader.fill(&mut row);
        row.app = "QQMusic.exe".into();
        row.timeline.known = true;
        reader.fill(&mut row);
        assert!(reader.worker.lock().unwrap().is_none());
    }
    #[test]
    fn pause_seek_expiry_and_track_change_in_flight() {
        let mut s = Input::default();
        let mut row = Record {
            target: Target {
                session: 1,
                id: "a".into(),
            },
            title: Arc::from([42]),
            ..Default::default()
        };
        assert!(s.request(&row, 10_000));
        let old = s.epoch;
        s.finish(old, Some((35, 180)), 10_010);
        assert_eq!(s.meter.read(10_010, true).unwrap().position, 35.5);
        assert_eq!(s.meter.read(10_010, false).unwrap().position, 35.);
        s.finish(old, Some((36, 180)), 10_500);
        assert_eq!(s.meter.read(10_750, true).unwrap().position, 36.25);
        s.finish(old, Some((180, 180)), 11_000);
        assert_eq!(s.meter.read(11_100, true).unwrap().position, 180.);
        assert!(s.meter.read(12_501, true).is_none());
        row.target.id = "b".into();
        assert!(s.request(&row, 12_600));
        s.finish(old, Some((45, 180)), 12_700);
        assert!(!s.meter.valid);
        s.finish(s.epoch, Some((11, 0)), 12_750);
        assert_eq!(s.meter.read(12_750, true).unwrap().position, 11.5);
        s.stop = true;
        s.finish(s.epoch, Some((12, 180)), 13_000);
        assert_eq!(s.meter.seconds, 11);
    }
}

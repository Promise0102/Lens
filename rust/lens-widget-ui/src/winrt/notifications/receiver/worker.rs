//! The worker owns every apartment-bound object. Reentrant shell messages
//! see only a weak, thread-local endpoint and cannot retain a session pointer.
use super::{
    Arc, Notice, Options, Origin, Shared, Thread, brim, content, desktop, events, now, pump,
    visible,
};
use serde_json::json;
use std::{cell::RefCell, ptr::null_mut, sync::Weak};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
        UI::WindowsAndMessaging::*,
    },
    core::w,
};

struct Hook(HWND);
thread_local! {
    static RECEIVER:RefCell<Option<(HWND,u32,Weak<Shared>)>>=const{RefCell::new(None)};
}
const FLASH: usize = 0x8006;
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: usize, l: isize) -> isize {
    if w == FLASH {
        let owner = RECEIVER.with_borrow(|slot| {
            slot.as_ref()
                .filter(|(window, m, _)| *window == hwnd && *m == msg)
                .and_then(|(_, _, p)| p.upgrade())
        });
        if let Some(owner) = owner {
            owner.attention(l as HWND)
        }
    }
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}
impl Hook {
    fn new(host: &Arc<Shared>) -> Option<Self> {
        unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            let class = WNDCLASSW {
                hInstance: instance,
                lpfnWndProc: Some(proc),
                lpszClassName: w!("LumeIslandNotificationReceiver"),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return None;
            }
            let msg = RegisterWindowMessageW(w!("SHELLHOOK"));
            if msg == 0 {
                return None;
            }
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.lpszClassName,
                w!(""),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                instance,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                return None;
            }
            if RegisterShellHookWindow(hwnd) == 0 {
                DestroyWindow(hwnd);
                return None;
            }
            RECEIVER.set(Some((hwnd, msg, Arc::downgrade(host))));
            Some(Self(hwnd))
        }
    }
}
impl Drop for Hook {
    fn drop(&mut self) {
        RECEIVER.set(None);
        unsafe {
            DeregisterShellHookWindow(self.0);
            DestroyWindow(self.0);
        }
    }
}
impl Shared {
    fn attention(&self, window: HWND) {
        let (o, generation, allow_qq) = {
            let s = self.lock();
            (s.options, s.generation, s.qq_attention)
        };
        if !o.enabled {
            return;
        }
        let qq = o.qq && allow_qq && desktop::application(window, "qq");
        if !qq && (!o.wechat || !desktop::application(window, "wechat")) {
            return;
        }
        let pid = if qq {
            0
        } else {
            let Some(pid) = desktop::owner(window) else {
                return;
            };
            pid
        };
        let at = now();
        let mut s = self.lock();
        if !s.current(generation) || qq && !s.qq_attention {
            return;
        }
        if !qq {
            s.last_flash = at;
            s.flash_pending = true;
            s.flash_pid = pid;
        }
        let (allowed, denied) = (s.allowed, s.denied);
        let slot = &mut s.inbox.attention[usize::from(!qq)];
        if events::flash(&mut slot.timer, &mut slot.last, at, &o, qq, allowed, denied) {
            let source = if qq { "qq" } else { "wechat" };
            let mut item = Notice::new(source, format!("{source}:attention:{at}"));
            item.pid = pid;
            s.push(item, Origin::Attention);
        }
    }
    fn flush_attention(&self, generation: u64) {
        let at = now();
        {
            let s = self.lock();
            if !s.current(generation)
                || !s
                    .inbox
                    .attention
                    .iter()
                    .any(|slot| slot.timer.due != 0 && slot.timer.due <= at)
            {
                return;
            }
        }
        let unlocked = desktop::unlocked();
        let mut s = self.lock();
        if !s.current(generation) {
            return;
        }
        for (i, app) in ["qq", "wechat"].into_iter().enumerate() {
            let due = &mut s.inbox.attention[i].timer.due;
            if *due == 0 || *due > at {
                continue;
            }
            *due = 0;
            if s.options.selected(app) && unlocked {
                let mut item = Notice::new(app, format!("{app}:attention:{at}"));
                if app == "wechat" {
                    item.pid = s.flash_pid;
                }
                s.push(item, Origin::Attention)
            }
        }
    }
}
#[derive(Default)]
struct Summaries {
    windows: desktop::SignedWindows,
    next: u64,
    active: bool,
    epoch: u64,
}
impl Summaries {
    fn clear(&mut self, host: &Shared) {
        if self.active {
            brim::invoke(json!({"op":"clearChat"}));
        }
        *self = Self::default();
        let mut state = host.lock();
        state.summary = false;
        state.clear_flash();
    }
    fn tick(&mut self, host: &Shared, o: Options, generation: u64, at: u64) {
        if !o.summary() {
            if self.active {
                self.clear(host)
            }
            return;
        }
        if !desktop::unlocked() {
            self.clear(host);
            return;
        }
        let epoch = host.lock().epoch;
        if self.active && self.epoch != epoch {
            self.clear(host);
        }
        self.epoch = epoch;
        {
            let s = host.lock();
            if !s.current(generation) || !s.options.summary() || at < self.next && !s.flash_pending
            {
                return;
            }
        }
        let allowed = self.windows.refresh();
        if !desktop::unlocked() {
            self.clear(host);
            return;
        }
        let (flash, pid) = {
            let mut s = host.lock();
            if !s.current(generation) || !s.options.summary() || s.epoch != epoch {
                return;
            }
            let flashed = std::mem::take(&mut s.flash_pending);
            self.next = events::next_summary(at, s.last_flash, flashed);
            (flashed, s.flash_pid)
        };
        self.active = true;
        let result =
            brim::invoke(json!({"op":"wechat","allowedPids":allowed,"flash":flash,"pid":pid}));
        if !desktop::unlocked() {
            self.clear(host);
            return;
        }
        let reading = result["reading"] == true;
        let changed = {
            let mut s = host.lock();
            if !s.current(generation) || !s.options.summary() || s.epoch != epoch {
                return;
            }
            let changed = s.summary != reading;
            s.summary = reading;
            for item in content::summaries(&result, &allowed, &mut s.inbox.serial) {
                s.push(item, Origin::Summary)
            }
            changed
        };
        if changed {
            host.note(if reading {
                "wechat-list=ready"
            } else {
                "wechat-list=waiting"
            })
        }
    }
}
pub(super) fn run(host: Arc<Shared>) {
    unsafe {
        let mut msg = MSG::default();
        PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
        host.lock().thread_id = GetCurrentThreadId();
    }
    let mut listener = Thread::new(host.clone());
    let mut hook = None;
    let mut scan = visible::Scan::default();
    let mut summaries = Summaries::default();
    let mut retry = 0;
    let mut observed = None;
    loop {
        if !host.lock().options.listening() {
            hook = None;
            scan = visible::Scan::default();
            summaries.clear(&host);
            listener.reset();
            let s = host
                .changed
                .wait_while(host.lock(), |s| !s.stopped && !s.options.listening())
                .unwrap();
            if s.stopped {
                break;
            }
        }
        let (options, generation, since, dirty) = {
            let mut s = host.lock();
            if s.stopped {
                break;
            }
            if !s.options.listening() {
                continue;
            }
            (
                s.options,
                s.generation,
                s.since,
                std::mem::take(&mut s.dirty),
            )
        };
        if observed != Some(generation) {
            observed = Some(generation);
            retry = 0;
            scan = visible::Scan::default();
            summaries.clear(&host);
            let mut s = host.lock();
            s.retry_log = 0;
            s.failures.clear();
        }
        let poll = listener.poll(generation, since, dirty, options.preview, host.packaged);
        if !host.lock().current(generation) {
            continue;
        }
        if options.wechat || options.qq && poll.channel == 2 {
            if hook.is_none() && now() >= retry {
                retry = now().saturating_add(30000);
                hook = Hook::new(&host);
            }
        } else {
            hook = None
        }
        let system = {
            let mut s = host.lock();
            if !s.current(generation) {
                continue;
            }
            s.connection(poll, hook.is_some())
        };
        if scan.tick(&host, options, generation, system, now()) {
            summaries.tick(&host, options, generation, now());
            host.flush_attention(generation);
        } else {
            summaries.clear(&host);
        }
        pump(if poll.apartment {
            poll.next.saturating_sub(now()).min(500) as u32
        } else {
            500
        });
    }
    drop(hook);
    drop(scan);
    summaries.clear(&host);
    drop(listener);
    {
        let mut s = host.lock();
        s.inbox.clear();
        s.realtime = false;
        s.thread_id = 0;
        s.done = true;
    }
    host.changed.notify_all();
}

//! Never put a low-level mouse hook on the rendering thread. A slow
//! composition pass must not hold up system pointer delivery. The existing
//! desktop-icon worker forwards button edges only; if disabled, the expanded
//! island checks button state on its own timer. Neither path handles movement.
use super::{OUTSIDE, Window, outside};
use std::{cell::Cell, sync::Mutex};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    System::{
        StationsAndDesktops::*, SystemInformation::GetTickCount, Threading::GetCurrentThreadId,
    },
    UI::{
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, GetCapture, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON,
        },
        WindowsAndMessaging::*,
    },
};

pub(super) const TIMER_TAG: usize = 0xb2;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Subscription {
    hwnd: usize,
    ticket: usize,
    since: u32,
}
impl Subscription {
    fn current(self, timestamp: u32) -> bool {
        // GetMessageTime and GetTickCount both use wrapping millisecond ticks.
        timestamp.wrapping_sub(self.since) < 0x8000_0000
    }
}

#[derive(Default)]
struct Routes {
    source: usize,
    subscribers: Vec<Subscription>,
}
impl Routes {
    fn set(&mut self, hwnd: usize, ticket: usize, since: u32) -> bool {
        self.subscribers.retain(|item| item.hwnd != hwnd);
        if ticket != 0 {
            self.subscribers.push(Subscription {
                hwnd,
                ticket,
                since,
            });
        }
        self.source != 0
    }
    fn connect(&mut self, source: usize, on: bool) -> bool {
        if source == 0 || (!on && source != self.source) {
            return false;
        }
        let next = if on { source } else { 0 };
        if self.source == next {
            return false;
        }
        self.source = next;
        true
    }
}

static ROUTES: Mutex<Routes> = Mutex::new(Routes {
    source: 0,
    subscribers: Vec::new(),
});
fn routes() -> std::sync::MutexGuard<'static, Routes> {
    ROUTES.lock().unwrap_or_else(|e| e.into_inner())
}

// No borrowed owner state crosses threads. A window may close or be reused
// between queuing and delivery; the HWND owner checks its current ticket.
#[unsafe(no_mangle)]
extern "C" fn lens_island_raw_source(source: HWND, on: bool) {
    let listeners = {
        let mut state = routes();
        if !state.connect(source as usize, on) {
            return;
        }
        state.subscribers.clone()
    };
    for item in listeners {
        // Ticket zero never dismisses an island, only re-evaluates fallback.
        unsafe {
            PostMessageW(item.hwnd as HWND, OUTSIDE, 0, 0);
        }
    }
}

fn offer(hwnd: HWND, ticket: usize, point: POINT) {
    let mut rect = RECT::default();
    unsafe {
        if GetWindowRect(hwnd, &mut rect) != 0 && outside(rect, point) {
            PostMessageW(hwnd, OUTSIDE, ticket, 0);
        }
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_island_raw_press(source: HWND, time: u32) {
    let listeners = {
        let state = routes();
        if state.subscribers.is_empty() || state.source == 0 || state.source != source as usize {
            return;
        }
        state.subscribers.clone()
    };
    // Use the queued event position: the pointer may already have moved
    // across a window boundary while the icon worker was servicing a request.
    let pos = unsafe { GetMessagePos() };
    let pt = POINT {
        x: pos as i16 as i32,
        y: (pos >> 16) as i16 as i32,
    };
    for item in listeners {
        if item.current(time) {
            offer(item.hwnd as HWND, item.ticket, pt);
        }
    }
}

#[derive(Default, Clone, Copy)]
struct Buttons {
    held: u8,
}
impl Buttons {
    fn update(&mut self, state: [i16; 3]) -> bool {
        let mut down = 0;
        let mut pressed = 0;
        for (n, key) in state.into_iter().enumerate() {
            if key < 0 {
                down |= 1 << n;
            }
            // A short down/up may have ended before the UI thread woke.
            // The low bit is supplementary; held edges do not depend on it.
            if key & 1 != 0 {
                pressed |= 1 << n;
            }
        }
        let edge = (pressed | down) & !self.held != 0;
        self.held = down;
        edge
    }
}

fn buttons() -> [i16; 3] {
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].map(|key| unsafe { GetAsyncKeyState(key as i32) })
}

fn input_desktop() -> bool {
    let mut active = 0i32;
    let mut bytes = 0;
    unsafe {
        GetUserObjectInformationW(
            GetThreadDesktop(GetCurrentThreadId()),
            UOI_IO,
            (&mut active as *mut i32).cast(),
            size_of_val(&active) as u32,
            &mut bytes,
        ) != 0
            && active != 0
    }
}

#[derive(Default)]
pub(super) struct Watch {
    timer: Cell<usize>,
    buttons: Cell<Buttons>,
}

impl Window {
    pub(super) fn sync_watch(&self) {
        let ticket = self.watching.get();
        // Never receive real outside clicks on preview/private desktops.
        let armed = self.accepts(OUTSIDE, ticket) && input_desktop();
        let raw = routes().set(self.hwnd as usize, if armed { ticket } else { 0 }, unsafe {
            GetTickCount()
        });
        let timer = self.pointer.timer.replace(0);
        if timer != 0 {
            unsafe {
                KillTimer(self.hwnd, timer);
            }
        }
        if !armed || raw {
            return;
        }
        // New ID every time we re-arm. KillTimer does not remove an already
        // queued WM_TIMER, even across pause, context menus or rapid reopen.
        let id = (super::ticket() << 8) | TIMER_TAG;
        let mut initial = Buttons::default();
        initial.update(buttons());
        self.pointer.buttons.set(initial);
        if unsafe { SetTimer(self.hwnd, id, 16, None) } != 0 {
            self.pointer.timer.set(id);
        }
    }
    fn polls(&self, id: usize) -> bool {
        id != 0 && self.pointer.timer.get() == id && self.accepts(OUTSIDE, self.watching.get())
    }
    pub(super) fn button_tick(&self, id: usize) {
        if !self.polls(id) {
            return;
        }
        let ticket = self.watching.get();
        let mut last = self.pointer.buttons.get();
        let pressed = last.update(buttons());
        self.pointer.buttons.set(last);
        if !pressed || unsafe { GetCapture() } == self.hwnd {
            return;
        }
        let mut point = POINT::default();
        if unsafe { GetCursorPos(&mut point) } != 0 {
            offer(self.hwnd, ticket, point);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fallback_rejects_stale_ticks_while_parked_in_menu_or_reopened() {
        use crate::island_host::tests::{detach, mock};
        let window = mock(250);
        let old = (12 << 8) | TIMER_TAG;
        let new = (13 << 8) | TIMER_TAG;
        window.watch(true);
        window.pointer.timer.set(old);
        assert!(window.polls(old));
        window.set_menu(true);
        assert!(!window.polls(old));
        window.set_menu(false);
        window.watch(false);
        assert!(!window.polls(old));
        window.watch(true);
        window.pointer.timer.set(new);
        assert!(!window.polls(old));
        assert!(window.polls(new));
        window.pointer.timer.set(0);
        assert!(!window.polls(new));
        assert!(!window.polls(0));
        detach(&window);
        assert!(!window.polls(new));
    }
    #[test]
    fn fallback_handles_fast_and_held_presses_without_repeating() {
        let mut sample = Buttons::default();
        assert!(!sample.update([0; 3]));
        assert!(sample.update([i16::MIN, 0, 0]));
        assert!(!sample.update([i16::MIN, 0, 0]));
        assert!(sample.update([i16::MIN, 1, 0]));
        assert!(!sample.update([0, 0, 0]));
        assert!(sample.update([1, 0, 0]));
        assert!(sample.update([0, 0, i16::MIN]));
        assert!(!sample.update([0, 0, 0]));
    }
    #[test]
    fn no_routes_survive_retirement_and_stale_workers_cannot_disable_replacements() {
        let mut state = Routes::default();
        assert!(!state.set(4, 100, 30));
        assert!(state.connect(1, true));
        assert!(state.set(5, 101, 35));
        assert_eq!(state.subscribers.len(), 2);
        let earlier = state.subscribers[0];
        assert!(!earlier.current(23));
        assert!(earlier.current(31));
        assert!(state.set(4, 105, u32::MAX - 10));
        assert!(state.subscribers[1].current(4));
        assert_ne!(state.subscribers[1].ticket, earlier.ticket);
        assert!(state.connect(2, true));
        assert!(!state.connect(1, false));
        assert_eq!(state.source, 2);
        assert!(state.connect(2, false));
        assert!(!state.set(4, 0, 0));
        assert!(!state.set(5, 0, 0));
        assert!(state.subscribers.is_empty());
    }
}

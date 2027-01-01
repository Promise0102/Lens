//! XAML redraw eligibility, backing layout and retry deadlines. No handles
//! are dereferenced here. The Windows bridge retains all HWND and GDI access.
use super::{CLASSIC, FULLY_HIDDEN, MAX, NONE, Status};

const WIN11_X64: i32 = 2;
const WIN11_ARM64: i32 = 3;
const LAYOUT: i32 = 2;
const ENVIRONMENT: i32 = 3;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Report {
    xaml: bool,
    applied: bool,
    hresult: i32,
    registered: u32,
    backgrounds: u32,
    changed: u32,
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_backing_confirmed(r: Report) -> bool {
    r.xaml
        && r.applied
        && r.hresult >= 0
        && r.registered > 0
        && r.registered == r.backgrounds
        && r.registered == r.changed
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_backing_track(s: &Status) -> bool {
    s.running
        && s.preferences.enabled
        && s.preferences.transparent
        && !s.fully_hidden
        && matches!(s.mode, WIN11_X64 | WIN11_ARM64)
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_backing_eligible(s: &Status, r: Report) -> bool {
    s.active && !s.recovery && s.error == NONE && lens_backing_track(s) && lens_backing_confirmed(r)
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Bounds {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl Bounds {
    fn width(self) -> i64 {
        i64::from(self.right) - i64::from(self.left)
    }
    fn height(self) -> i64 {
        i64::from(self.bottom) - i64::from(self.top)
    }
    fn intersect(self, other: Self) -> Self {
        Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        }
    }
    fn local(self, tray: Self) -> Self {
        Self {
            left: self.left.saturating_sub(tray.left),
            top: self.top.saturating_sub(tray.top),
            right: self.right.saturating_sub(tray.left),
            bottom: self.bottom.saturating_sub(tray.top),
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_backing_exposed(tray: Bounds, display: Bounds) -> bool {
    let overlap = tray.intersect(display);
    overlap.width() > 3 && overlap.height() > 3
}

#[repr(C)]
#[derive(Default)]
pub struct Layout {
    tray: Bounds,
    band: Bounds,
    bridge: usize,
    area: i64,
    bridges: u32,
    hidden_bridges: u32,
    legacy_hosts: u32,
    native: [Bounds; MAX],
    count: usize,
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_backing_child(
    layout: &mut Layout,
    window: usize,
    bounds: Bounds,
    bridge: bool,
    same_owner: bool,
    visible: bool,
    empty_legacy: bool,
) -> bool {
    let tray = layout.tray;
    let overlap = tray.intersect(bounds);
    if bridge && same_owner {
        // A composited bridge can be active even with WS_VISIBLE cleared.
        if tray.width() > 0
            && tray.height() > 0
            && overlap.width() >= (tray.width() + 1) / 2
            && overlap.height() >= (tray.height() + 1) / 2
        {
            layout.bridges += 1;
            if !visible {
                layout.hidden_bridges += 1;
            }
            let area = overlap.width().saturating_mul(overlap.height());
            if area > layout.area {
                layout.bridge = window;
                layout.area = area;
            }
        }
        return true;
    }
    if !visible || overlap.width() <= 0 || overlap.height() <= 0 {
        return true;
    }
    // An empty compatibility band does not protect any native icon pixels.
    let local = overlap.local(tray);
    if same_owner && empty_legacy {
        layout.band = local;
        layout.legacy_hosts += 1;
        return true;
    }
    let Some(slot) = layout.native.get_mut(layout.count) else {
        return false;
    };
    *slot = local;
    layout.count += 1;
    true
}

#[repr(C)]
#[derive(Default)]
pub struct Schedule {
    attached: u32,
    remaining: u32,
    earliest: u64,
    heartbeat: u64,
    event: bool,
}
impl Schedule {
    fn next(&self) -> u64 {
        if self.remaining > 0 { self.earliest } else { 0 }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_backing_changed(s: &mut Schedule) {
    s.remaining = 2;
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_backing_next(s: &Schedule) -> u64 {
    s.next()
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_backing_take(
    s: &mut Schedule,
    state: &Status,
    report: Report,
    now: u64,
) -> bool {
    if !lens_backing_eligible(state, report) {
        *s = Schedule::default();
        return false;
    }
    if s.attached != report.registered {
        s.attached = report.registered;
        lens_backing_changed(s);
    }
    if now < s.earliest || (s.remaining == 0 && now < s.heartbeat) {
        return false;
    }
    s.event = s.remaining > 0;
    s.remaining = s.remaining.saturating_sub(1);
    s.earliest = now.wrapping_add(65);
    s.heartbeat = now.wrapping_add(950);
    true
}

#[repr(C)]
#[derive(Default)]
pub struct Clock {
    failures: u32,
    settled: bool,
    due: u64,
}
impl Clock {
    fn prefer(&mut self, deadline: u64) {
        if self.due == 0 || self.due > deadline {
            self.due = deadline;
        }
    }
}

/// After a terminal core failure, only maintain independent hiding. Other
/// failures permit six bounded retries, then need a request or shell event.
#[unsafe(no_mangle)]
pub extern "C" fn lens_backing_arm(
    clock: &mut Clock,
    state: &Status,
    ok: bool,
    reveal: bool,
    explicit_retry: bool,
    schedule: &Schedule,
    now: u64,
) {
    if explicit_retry {
        clock.due = if state.active || state.recovery {
            now.wrapping_add(1000)
        } else {
            0
        };
        clock.settled = false;
    } else if !ok {
        clock.failures = clock.failures.saturating_add(1);
        clock.due = if clock.failures <= 6 {
            now.wrapping_add((1000u64 << (clock.failures - 1)).min(30000))
        } else {
            0
        };
        clock.settled = false;
    } else {
        clock.failures = 0;
        clock.due = if clock.settled {
            0
        } else {
            now.wrapping_add(120)
        };
        clock.settled = true;
        let p = state.preferences;
        if state.running
            && p.enabled
            && ((p.transparent && state.mode == CLASSIC)
                || (p.auto_hide && p.hide_behavior == FULLY_HIDDEN))
        {
            clock.due = now.wrapping_add(100);
        }
        if schedule.next() != 0 {
            clock.prefer(schedule.next());
        }
        if state.running || state.hide_applied {
            clock.prefer(now.wrapping_add(1000));
        }
    }
    if reveal {
        clock.prefer(now.wrapping_add(100));
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_backing_event(
    clock: &mut Clock,
    state: &Status,
    change: i32,
    explicit_retry: bool,
    schedule: &mut Schedule,
    now: u64,
) {
    if change == 0 || explicit_retry || (clock.failures != 0 && change != ENVIRONMENT) {
        return;
    }
    if change == ENVIRONMENT {
        clock.failures = 0;
    }
    if change == LAYOUT || change == ENVIRONMENT {
        lens_backing_changed(schedule);
    }
    clock.settled = false;
    let delay = if change == LAYOUT
        && state.running
        && state.preferences.enabled
        && state.preferences.transparent
        && state.mode != CLASSIC
    {
        12
    } else {
        50
    };
    clock.prefer(now.wrapping_add(delay));
}

const _: () = {
    assert!(size_of::<Report>() == 20 && size_of::<Bounds>() == 16);
    #[cfg(target_pointer_width = "64")]
    assert!(size_of::<Layout>() == 584 && size_of::<Schedule>() == 32 && size_of::<Clock>() == 16);
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::taskbar::{Preferences, State, lens_taskbar_status};

    fn active() -> Status {
        let p = Preferences {
            enabled: true,
            transparent: true,
            ..Preferences::default()
        };
        let s = State {
            running: true,
            mode: WIN11_X64,
            ..State::default()
        };
        lens_taskbar_status(&s, p, false, 0)
    }

    #[test]
    fn repeated_failures_stop_and_events_cannot_override_an_explicit_retry() {
        let mut c = Clock::default();
        let mut s = Schedule::default();
        let state = active();
        for timeout in [1000, 2000, 4000, 8000, 16000, 30000, 0] {
            lens_backing_arm(&mut c, &state, false, false, false, &s, 0);
            assert_eq!(c.due, timeout);
        }
        lens_backing_event(&mut c, &state, LAYOUT, false, &mut s, 30);
        lens_backing_event(&mut c, &state, ENVIRONMENT, true, &mut s, 30);
        assert_eq!(c.due, 0);
        lens_backing_event(&mut c, &state, ENVIRONMENT, false, &mut s, 30);
        assert_eq!(c.due, 80);
        assert_eq!(c.failures, 0);
    }

    #[test]
    fn two_event_passes_then_quiet_heartbeat_require_all_screens() {
        let state = active();
        let mut s = Schedule::default();
        let mut r = Report {
            xaml: true,
            applied: true,
            hresult: 0,
            registered: 2,
            backgrounds: 2,
            changed: 2,
        };
        assert!(lens_backing_take(&mut s, &state, r, 0));
        assert_eq!(s.next(), 65);
        assert!(!lens_backing_take(&mut s, &state, r, 64));
        assert!(lens_backing_take(&mut s, &state, r, 65) && s.event);
        assert!(lens_backing_take(&mut s, &state, r, 1015) && !s.event);
        r.changed = 1;
        assert!(!lens_backing_take(&mut s, &state, r, 3000));
        assert_eq!(s.next(), 0);
    }
}

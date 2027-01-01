//! Foreground recovery is a bounded observation window. Only a visible,
// confirmed Explorer tray underneath the desktop can be a candidate.
use super::{Preferences, Status};

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Candidate {
    explorer: bool,
    visible: bool,
    opaque: bool,
    iconic: bool,
    cloaked: bool,
    topmost: bool,
    below: bool,
    exposed: bool,
    fullscreen: bool,
}
impl Candidate {
    fn eligible(&self) -> bool {
        self.explorer
            && self.visible
            && self.opaque
            && !self.iconic
            && !self.cloaked
            && self.exposed
            && !self.fullscreen
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_tray_can_repair(c: &Candidate, auto_hide: bool, suppressed: bool) -> bool {
    !auto_hide && !suppressed && c.eligible() && !c.topmost && c.below
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_tray_verified(c: &Candidate, above: bool) -> bool {
    c.eligible() && c.topmost && above && !c.below
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_tray_monitor_edge(bar: &[i32; 4], monitor: &[i32; 4]) -> bool {
    // Negative secondary-monitor coordinates are valid. Widen before subtraction.
    let [l, t, r, b] = bar.map(i64::from);
    let [x, y, max_x, max_y] = monitor.map(i64::from);
    if r <= l || b <= t || l < x || t < y || r > max_x || b > max_y {
        return false;
    }
    let (w, h) = (r - l, b - t);
    let (half_w, half_h) = ((max_x - x) / 2, (max_y - y) / 2);
    (w >= half_w && h < half_h && (t == y || b == max_y))
        || (h >= half_h && w < half_w && (l == x || r == max_x))
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_tray_suppressed(
    s: &Status,
    p: Preferences,
    applying: bool,
    stopped: bool,
) -> bool {
    // A newly accepted edit and temporary Dock demand both precede worker
    // confirmation. Neither is permission to undo a user's hide request.
    stopped
        || applying
        || s.fully_hidden
        || s.effective_hide
        || s.demand
        || (p.enabled && p.auto_hide)
}

#[repr(C)]
#[derive(Default)]
pub struct Schedule {
    checks: u32,
    armed: bool,
    posted: bool,
}
#[repr(i32)]
#[derive(Debug, PartialEq)]
pub enum Check {
    Idle,
    Post,
    Immediate,
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_tray_arm(s: &mut Schedule, changed: bool, from_event: bool) -> Check {
    if changed || !s.armed {
        s.checks = 0;
        s.armed = true;
    }
    if s.posted {
        return Check::Idle;
    }
    if from_event {
        Check::Immediate
    } else {
        s.posted = true;
        Check::Post
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_tray_followup(s: &mut Schedule, timed: bool) -> i32 {
    if !s.armed {
        return 0;
    }
    // Additional tray events can request immediate checks without extending
    // the episode. -1 leaves the existing timer untouched.
    if !timed && s.checks != 0 {
        return -1;
    }
    s.checks += 1;
    match s.checks {
        1 => 300,
        2..=4 => 500,
        _ => {
            s.armed = false;
            0
        }
    }
}
const _: () = assert!(size_of::<Schedule>() == 8 && size_of::<Candidate>() == 9);

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_obscured_visible_tray_on_an_exposed_edge_is_eligible() {
        let mut c = Candidate {
            explorer: true,
            visible: true,
            opaque: true,
            below: true,
            exposed: true,
            ..Candidate::default()
        };
        assert!(lens_tray_can_repair(&c, false, false));
        assert!(!lens_tray_can_repair(&c, true, false));
        assert!(!lens_tray_can_repair(&c, false, true));
        assert!(!lens_tray_verified(&c, true));
        c.fullscreen = true;
        assert!(!lens_tray_can_repair(&c, false, false));
        c.topmost = true;
        c.below = false;
        assert!(!lens_tray_verified(&c, true));
        c.fullscreen = false;
        assert!(lens_tray_verified(&c, true));
        assert!(lens_tray_monitor_edge(
            &[-2560, 1390, 0, 1440],
            &[-2560, 0, 0, 1440]
        ));
        assert!(lens_tray_monitor_edge(
            &[2560, -1440, 2620, 0],
            &[2560, -1440, 5120, 0]
        ));
        assert!(!lens_tray_monitor_edge(
            &[2560, 1438, 5120, 1480],
            &[2560, 0, 5120, 1440]
        ));
        assert!(!lens_tray_monitor_edge(
            &[2800, 100, 4700, 160],
            &[2560, 0, 5120, 1440]
        ));
    }
    #[test]
    fn bounded_event_storm_and_pending_edits() {
        let mut schedule = Schedule::default();
        assert_eq!(lens_tray_arm(&mut schedule, false, false), Check::Post);
        assert_eq!(lens_tray_arm(&mut schedule, false, true), Check::Idle);
        schedule.posted = false;
        assert_eq!(lens_tray_followup(&mut schedule, false), 300);
        for _ in 0..100 {
            assert_eq!(lens_tray_arm(&mut schedule, false, true), Check::Immediate);
            assert_eq!(lens_tray_followup(&mut schedule, false), -1);
        }
        for delay in [500, 500, 500, 0] {
            assert_eq!(lens_tray_followup(&mut schedule, true), delay);
        }
        assert!(!schedule.armed);
        let status = crate::taskbar::lens_taskbar_status(
            &Default::default(),
            Preferences::default(),
            false,
            0,
        );
        let mut p = Preferences::default();
        assert!(!lens_tray_suppressed(&status, p, false, false));
        assert!(lens_tray_suppressed(&status, p, true, false));
        p.enabled = true;
        p.auto_hide = true;
        assert!(lens_tray_suppressed(&status, p, false, false));
    }
}

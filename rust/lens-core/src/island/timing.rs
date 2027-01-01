//! Time in this module comes exclusively from the window's monotonic clocks.
//! Keep the desktop timer asleep unless a visible surface needs it.
use super::clock::Time;

#[repr(C)]
#[derive(Default)]
pub struct Flip {
    previous: Time,
    current: Time,
    minute: u64,
    observed_at: u64,
    started_at: u64,
    initialized: bool,
    running: bool,
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_island_observe_flip(
    s: &mut Flip,
    time: Time,
    minute: u64,
    now: u64,
    animate: bool,
) -> bool {
    let changed = !s.initialized || s.minute != minute;
    // Do not replay stale tiles after resume, time-zone changes or a long frame.
    let start = changed
        && s.initialized
        && animate
        && s.minute != 0
        && s.minute.checked_add(1) == Some(minute)
        && now
            .checked_sub(s.observed_at)
            .is_some_and(|delay| delay <= 2500);
    if changed {
        s.previous = s.current;
        s.minute = minute;
        s.running = start;
        s.started_at = now;
    }
    s.current = time;
    if !animate {
        s.running = false;
        s.previous = time;
    }
    s.initialized = true;
    s.observed_at = now;
    start
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_flip(s: &Flip, now: u64) -> f32 {
    match now.checked_sub(s.started_at) {
        Some(elapsed) if s.running && elapsed < 480 => elapsed as f32 / 480.,
        _ => 1.,
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Pulse {
    remaining: f64,
    shown: bool,
    expanded: bool,
    overlay: bool,
    notice: bool,
    voice: bool,
    captioned: bool,
    clock: bool,
    face: bool,
    widgets: bool,
    motion: bool,
    idle: bool,
    playing: bool,
    available: bool,
    captions: bool,
    music_page: bool,
    compact_caption: bool,
    rolling: bool,
    ink: bool,
}
impl Pulse {
    fn blinking(self) -> bool {
        self.shown
            && !self.expanded
            && !self.overlay
            && !self.notice
            && self.clock
            && self.face
            && !self.widgets
            && self.motion
            && !self.idle
    }
    fn bars(self, blink: bool) -> bool {
        if !self.shown || self.overlay {
            return false;
        }
        if self.notice {
            return self.voice;
        }
        if !self.expanded && !self.widgets {
            let playing = self.playing && self.available;
            if !self.clock {
                return playing && (self.captions || self.motion);
            }
            if !self.captions {
                return self.blinking() && (blink || playing);
            }
        }
        self.playing
            && if self.expanded {
                self.music_page
            } else {
                self.captions
            }
    }
}
#[repr(C)]
pub struct Blink {
    start: u64,
    last: u64,
}
#[repr(C)]
pub struct Schedule {
    interval: u32,
    finished: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_pulse(state: &mut Blink, p: Pulse, now: u64, tick: bool) -> Schedule {
    let mut finished = false;
    if !p.blinking() {
        state.start = 0;
    } else if tick && now.saturating_sub(state.last) >= 4600 {
        state.last = now;
        state.start = now;
    } else if state.start > 0 && now.saturating_sub(state.start) >= 240 {
        state.start = 0;
        finished = true;
    }
    let blink = state.start != 0;
    let near_cue = p.compact_caption && p.remaining > 0. && p.remaining < 0.16;
    let interval = if !p.bars(blink) {
        0
    } else if p.notice && p.captioned {
        30
    } else if p.idle {
        80
    } else if p.rolling || near_cue {
        16
    } else if blink || p.ink {
        32
    } else {
        80
    };
    Schedule { interval, finished }
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Hover {
    current: i32,
    previous: i32,
    from: f32,
    leaving: f32,
    progress: f32,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_highlight(h: &Hover, id: i32) -> f32 {
    if id < 0 {
        0.
    } else if id == h.current {
        h.from + (1. - h.from) * h.progress
    } else if id == h.previous {
        h.leaving * (1. - h.progress)
    } else {
        0.
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_move_highlight(h: &mut Hover, id: i32) {
    *h = Hover {
        current: id,
        previous: h.current,
        from: lens_island_highlight(h, id),
        leaving: lens_island_highlight(h, h.current),
        progress: 0.,
    };
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_duration(speed: u32, seconds: f64) -> f64 {
    seconds
        * match speed {
            0 => 1.25,
            2 => 0.75,
            _ => 1.,
        }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_feedback(
    speed: u32,
    now: f64,
    start: f64,
    seconds: f64,
    curve: u32,
) -> f32 {
    if start < 0. || seconds <= 0. {
        return 1.;
    }
    let t = ((now - start) / lens_island_duration(speed, seconds)).clamp(0., 1.) as f32;
    match curve {
        1 => t * t * (3. - 2. * t),
        2 => 1. - (1. - t) * (1. - t) * (1. - t),
        _ => t,
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_next_refresh(now: i64, period: i64, vblank: i64) -> i64 {
    if period <= 0 {
        return now;
    }
    let age = now.saturating_sub(vblank);
    if vblank == 0 || age > period.saturating_mul(4) {
        return now.saturating_add(period);
    }
    let frames = (age.saturating_add(period - 1) / period).max(1);
    vblank.saturating_add(frames.saturating_mul(period))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn flip_only_crosses_one_minute() {
        assert_eq!(std::mem::size_of::<Flip>(), 64);
        let mut s = Flip::default();
        let t = Time::default();
        assert!(!lens_island_observe_flip(&mut s, t, 910, 1000, true));
        assert!(lens_island_observe_flip(&mut s, t, 911, 2000, true));
        assert_eq!(lens_island_flip(&s, 2240), 0.5);
        assert_eq!(lens_island_flip(&s, 2480), 1.);
        assert!(!lens_island_observe_flip(&mut s, t, 912, 5000, true));
        assert!(!lens_island_observe_flip(&mut s, t, 914, 6000, true));
        assert!(!lens_island_observe_flip(&mut s, t, 915, 7000, false));
    }
    #[test]
    fn blink_sleeps_and_caption_timer_obeys_idle() {
        assert_eq!(std::mem::size_of::<Pulse>(), 32);
        let mut s = Blink { start: 0, last: 10 };
        let mut p = Pulse {
            shown: true,
            clock: true,
            face: true,
            motion: true,
            ..Default::default()
        };
        assert_eq!(lens_island_pulse(&mut s, p, 4609, true).interval, 0);
        assert_eq!(lens_island_pulse(&mut s, p, 4610, true).interval, 32);
        assert_eq!(s.start, 4610);
        let end = lens_island_pulse(&mut s, p, 4850, false);
        assert!(end.finished);
        assert_eq!(end.interval, 0);
        p.available = true;
        p.playing = true;
        p.captions = true;
        p.compact_caption = true;
        p.remaining = 0.12;
        assert_eq!(lens_island_pulse(&mut s, p, 4900, false).interval, 16);
        p.idle = true;
        assert_eq!(lens_island_pulse(&mut s, p, 5100, false).interval, 80);
        p.notice = true;
        p.voice = true;
        p.captioned = true;
        assert_eq!(lens_island_pulse(&mut s, p, 5200, false).interval, 30);
        p.shown = false;
        assert_eq!(lens_island_pulse(&mut s, p, 5300, false).interval, 0);
    }
    #[test]
    fn hover_reverses_from_the_rendered_value() {
        let mut h = Hover {
            current: 5,
            previous: 4,
            from: 0.,
            leaving: 1.,
            progress: 0.25,
        };
        lens_island_move_highlight(&mut h, 4);
        assert_eq!(lens_island_highlight(&h, 4), 0.75);
        assert_eq!(lens_island_highlight(&h, 5), 0.25);
        assert_eq!(lens_island_feedback(1, 1.5, 1., 1., 2), 0.875);
        assert_eq!(lens_island_feedback(2, 1.75, 1., 1., 1), 1.);
        assert_eq!(lens_island_next_refresh(700, 20, 641), 701);
        assert_eq!(lens_island_next_refresh(700, 20, 610), 720);
    }
}

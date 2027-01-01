//! Monotonic timer. Sleeping through a phase finishes only that phase.
const FOCUS: i32 = 0;
const SHORT: i32 = 1;
const LONG: i32 = 2;
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Settings {
    pub(crate) focus: i32,
    pub(crate) short: i32,
    pub(crate) long: i32,
    pub(crate) rounds: i32,
    pub(crate) auto_start: bool,
    pub(crate) sound: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_timer_valid(s: &Settings) -> bool {
    (1..=120).contains(&s.focus)
        && (1..=60).contains(&s.short)
        && (1..=60).contains(&s.long)
        && (2..=8).contains(&s.rounds)
}
#[unsafe(no_mangle)]
extern "C" fn lens_timer_length(s: &Settings, phase: i32) -> i64 {
    let minutes = match phase {
        FOCUS => s.focus,
        SHORT => s.short,
        _ => s.long,
    };
    i64::from(minutes) * 60000
}
#[repr(C)]
pub(crate) struct Snapshot {
    pub(crate) phase: i32,
    pub(crate) running: bool,
    pub(crate) round: i32,
    pub(crate) rounds: i32,
    pub(crate) completed: i32,
    pub(crate) remaining: i64,
    pub(crate) length: i64,
}
#[repr(C)]
pub(crate) struct Timer {
    settings: Settings,
    pub(crate) state: Snapshot,
    ends_at: i64,
}
impl Timer {
    fn reset_length(&mut self) {
        let s = &mut self.state;
        s.length = lens_timer_length(&self.settings, s.phase);
        s.remaining = s.length;
        s.rounds = self.settings.rounds;
    }
    fn finish(&mut self, now: i64, counted: bool) {
        let s = &mut self.state;
        if s.phase == FOCUS {
            if counted {
                s.completed = s.completed.saturating_add(1);
            }
            s.phase = if s.round >= s.rounds { LONG } else { SHORT };
        } else {
            s.round = if s.phase == LONG {
                1
            } else {
                (s.round + 1).min(s.rounds)
            };
            s.phase = FOCUS;
        }
        s.running = self.settings.auto_start;
        self.reset_length();
        self.ends_at = now.saturating_add(self.state.remaining);
    }
    fn advance(&mut self, now: i64) -> bool {
        let ended = self.state.running && now >= self.ends_at;
        if ended {
            self.finish(now, true);
        }
        if self.state.running {
            self.state.remaining = self.ends_at.saturating_sub(now).max(0);
        }
        ended
    }
}
#[unsafe(no_mangle)]
pub(crate) extern "C" fn lens_timer(
    timer: &mut Timer,
    action: i32,
    now: i64,
    settings: Option<&Settings>,
) -> bool {
    match action {
        0 => {
            // the host default-initializes settings and the snapshot
            if let Some(valid) = settings.filter(|s| lens_timer_valid(s)) {
                timer.settings = *valid;
            }
            timer.reset_length();
        }
        1 => {
            let Some(next) = settings.filter(|s| lens_timer_valid(s)) else {
                return false;
            };
            timer.advance(now);
            let spent = timer.state.length - timer.state.remaining;
            timer.settings = *next;
            timer.reset_length();
            let s = &mut timer.state;
            s.round = s.round.min(s.rounds);
            s.remaining = s.length.saturating_sub(spent).max(1000);
            if s.running {
                timer.ends_at = now.saturating_add(s.remaining);
            }
        }
        2..=4 => {
            if action == 3 || (action == 4 && timer.state.running) {
                timer.advance(now);
                timer.state.running = false;
            } else if !timer.state.running {
                timer.state.running = true;
                timer.ends_at = now.saturating_add(timer.state.remaining);
            }
        }
        5 => {
            timer.state.running = false;
            if now != 0 {
                timer.state.phase = FOCUS;
                timer.state.round = 1;
                timer.state.completed = 0;
            }
            timer.reset_length();
        }
        6 => {
            timer.advance(now);
            timer.finish(now, false);
        }
        7 => timer.state.completed = now.clamp(0, i64::from(i32::MAX)) as i32,
        8 => return timer.advance(now),
        _ => return false,
    }
    true
}

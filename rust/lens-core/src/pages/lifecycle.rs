/// State carried by the native manager between WebView callbacks. A pending
/// suspend belongs to its own generation, even across hide/show transitions.
#[derive(Debug, Default, Clone, Copy)]
#[repr(C)]
pub struct WebViewState {
    phase: u32,
    generation: u32,
    attempts: u32,
    in_flight: u32,
    pending: bool,
    acknowledged: bool,
}

const COLD: u32 = 0;
const ACTIVE: u32 = 1;
const CLEANING: u32 = 2;
const HIDDEN: u32 = 3;
const CLOSED: u32 = 4;

#[derive(Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Effect {
    None,
    Hide,
    ResumeAndSync,
    Suspend,
    Resume,
    Trim,
}

impl WebViewState {
    fn request_suspend(&mut self) -> Effect {
        self.acknowledged = true;
        if self.pending {
            return Effect::None;
        }
        self.pending = true;
        self.in_flight = self.generation;
        self.attempts += 1;
        Effect::Suspend
    }

    fn complete(&mut self, generation: u32, success: bool) -> Effect {
        if !self.pending || self.in_flight != generation {
            return Effect::None;
        }
        self.pending = false;
        match self.phase {
            ACTIVE if success => Effect::Resume,
            CLEANING if generation != self.generation => {
                if self.acknowledged {
                    self.request_suspend()
                } else {
                    Effect::None
                }
            }
            CLEANING if !success && self.attempts < 2 => self.request_suspend(),
            CLEANING => {
                self.phase = HIDDEN;
                self.acknowledged = false;
                if success { Effect::Trim } else { Effect::None }
            }
            _ => Effect::None,
        }
    }

    pub fn step(&mut self, event: u32, generation: u32) -> Effect {
        match event {
            0 if self.phase == COLD => self.phase = ACTIVE,
            1 if self.phase == ACTIVE => {
                self.phase = CLEANING;
                self.generation = self.generation.wrapping_add(1);
                self.attempts = 0;
                self.acknowledged = false;
                return Effect::Hide;
            }
            2 if matches!(self.phase, CLEANING | HIDDEN) => {
                self.phase = ACTIVE;
                self.generation = self.generation.wrapping_add(1);
                self.acknowledged = false;
                return Effect::ResumeAndSync;
            }
            3 if self.phase == CLEANING && generation == self.generation => {
                return self.request_suspend();
            }
            4 if self.phase == CLEANING => return self.request_suspend(),
            5 | 6 => return self.complete(generation, event == 6),
            7 => {
                self.phase = CLOSED;
                self.pending = false;
                self.acknowledged = false;
                self.generation = self.generation.wrapping_add(1);
            }
            _ => {}
        }
        Effect::None
    }
}

/// # Safety
/// The host holds an initialized, exclusive state for this synchronous call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_webview_step(
    state: *mut WebViewState,
    event: u32,
    generation: u32,
) -> Effect {
    unsafe { state.as_mut() }.map_or(Effect::None, |s| s.step(event, generation))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn obsolete_completion_wakes_only_latest_acknowledged_hide() {
        let mut state = WebViewState::default();
        for (event, generation, effect) in [
            (1, 0, Effect::None),
            (0, 0, Effect::None),
            (1, 0, Effect::Hide),
            (3, 1, Effect::Suspend),
            (2, 0, Effect::ResumeAndSync),
            (1, 0, Effect::Hide),
            (3, 3, Effect::None),
            (4, 0, Effect::None),
            (6, 1, Effect::Suspend),
            (5, 3, Effect::Suspend),
            (5, 3, Effect::None),
            (2, 0, Effect::ResumeAndSync),
            (7, 0, Effect::None),
            (1, 0, Effect::None),
            (6, 3, Effect::None),
        ] {
            assert_eq!(state.step(event, generation), effect);
        }
    }
}

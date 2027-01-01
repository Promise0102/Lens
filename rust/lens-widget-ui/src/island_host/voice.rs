//! One reminder shared by all visible mirrors. Only the first presentation
//! starts output. A hidden last mirror permanently retires that presentation.
mod device;
mod pcm;
use lens_core::island::notifications::{Lease, Visibility, voice_position};
use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;

const DURATION: u32 = 6000;
#[repr(C)]
#[derive(Default)]
pub struct Hooks {
    target: *mut c_void,
    playback: Option<extern "C" fn(*mut c_void, bool)>,
    level: Option<extern "C" fn(*mut c_void) -> f32>,
    position: Option<extern "C" fn(*mut c_void, *mut u32) -> bool>,
}

#[derive(Default)]
pub struct Voice {
    hooks: Hooks,
    lease: Cell<Lease>,
    started: Cell<u64>,
    active: Cell<bool>,
    retired: Cell<bool>,
    last: Cell<u32>,
    output: RefCell<Option<device::Output>>,
}

impl Voice {
    fn new(hooks: Hooks) -> Self {
        Self {
            hooks,
            lease: Cell::default(),
            started: Cell::new(0),
            active: Cell::new(false),
            retired: Cell::new(false),
            last: Cell::new(0),
            output: RefCell::new(None),
        }
    }
    fn stop(&self) {
        self.retired.set(true);
        if self.active.replace(false) {
            if let Some(play) = self.hooks.playback {
                play(self.hooks.target, false);
            }
            let output = self.output.take();
            drop(output);
        }
    }
    fn present(
        &self,
        visible: bool,
        now: u64,
        open: impl FnOnce() -> Option<device::Output>,
    ) -> u32 {
        let mut lease = self.lease.get();
        let transition = lease.present(visible);
        self.lease.set(lease);
        match transition {
            Visibility::Start => {
                self.started.set(now);
                if let Some(play) = self.hooks.playback {
                    self.active.set(true);
                    play(self.hooks.target, true);
                } else {
                    let output = open();
                    if self.retired.get() {
                        return 0;
                    }
                    self.active.set(output.is_some());
                    self.output.replace(output);
                }
                if self.retired.get() {
                    0
                } else if self.active.get() {
                    1
                } else {
                    2
                }
            }
            Visibility::Stop => {
                self.stop();
                0
            }
            Visibility::None => 0,
        }
    }
    fn playing(&self, now: u64) -> bool {
        if self.retired.get() || !self.lease.get().visible() {
            return false;
        }
        if self.active.get() {
            self.hooks.playback.is_some()
                || self
                    .output
                    .borrow()
                    .as_ref()
                    .is_some_and(device::Output::playing)
        } else {
            now.saturating_sub(self.started.get()) < DURATION as u64
        }
    }
    fn level(&self) -> f32 {
        if !self.active.get() || !self.lease.get().visible() {
            return 0.;
        }
        if let Some(level) = self.hooks.level {
            return level(self.hooks.target);
        }
        self.output
            .borrow()
            .as_ref()
            .map_or(0., device::Output::level)
    }
    fn position(&self, now: u64) -> Option<u32> {
        if !self.lease.get().played() {
            return None;
        }
        let elapsed = (!self.active.get() && !self.retired.get())
            .then(|| now.saturating_sub(self.started.get()));
        let finished = !self.playing(now);
        let actual = if finished || elapsed.is_some() {
            None
        } else if let Some(position) = self.hooks.position {
            let mut value = 0;
            position(self.hooks.target, &mut value).then_some(value)
        } else {
            self.output
                .borrow()
                .as_ref()
                .and_then(device::Output::milliseconds)
        };
        let value = voice_position(
            self.last.get(),
            DURATION,
            elapsed,
            finished || self.retired.get(),
            actual,
        );
        self.last.set(value);
        Some(value)
    }
}
impl Drop for Voice {
    fn drop(&mut self) {
        self.stop();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_voice_new(hooks: Hooks) -> *mut Voice {
    Box::into_raw(Box::new(Voice::new(hooks)))
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_voice_free(handle: *mut Voice) {
    if !handle.is_null() {
        drop(unsafe { Box::from_raw(handle) });
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_voice_present(voice: &Voice, visible: bool) -> u32 {
    voice.present(visible, unsafe { GetTickCount64() }, device::Output::play)
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_voice_playing(voice: &Voice) -> bool {
    voice.playing(unsafe { GetTickCount64() })
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_voice_level(voice: &Voice) -> f32 {
    voice.level()
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_voice_position(voice: &Voice) -> u32 {
    voice
        .position(unsafe { GetTickCount64() })
        .unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct Record {
        calls: RefCell<Vec<bool>>,
        at: Cell<Option<u32>>,
        during: Cell<*const Voice>,
    }
    extern "C" fn playback(target: *mut c_void, on: bool) {
        let r = unsafe { &*target.cast::<Record>() };
        r.calls.borrow_mut().push(on);
        if on && !r.during.get().is_null() {
            unsafe { &*r.during.get() }.present(false, 0, || panic!("unexpected restart"));
        }
    }
    extern "C" fn level(_: *mut c_void) -> f32 {
        0.75
    }
    extern "C" fn position(target: *mut c_void, out: *mut u32) -> bool {
        if let Some(at) = unsafe { &*target.cast::<Record>() }.at.get() {
            unsafe {
                *out = at;
            }
            true
        } else {
            false
        }
    }
    fn mock(r: &Record) -> Voice {
        Voice::new(Hooks {
            target: std::ptr::from_ref(r).cast_mut().cast(),
            playback: Some(playback),
            level: Some(level),
            position: Some(position),
        })
    }

    #[test]
    fn mirrors_share_one_output_and_never_replay_after_last_viewer() {
        let r = Record::default();
        let voice = mock(&r);
        assert_eq!(voice.position(0), None);
        assert!(!voice.playing(0));
        for (show, want) in [(true, 1), (true, 0), (false, 0)] {
            assert_eq!(voice.present(show, 0, || panic!()), want);
            assert!(voice.playing(9000));
            assert_eq!(voice.level(), 0.75);
        }
        assert_eq!(&*r.calls.borrow(), &[true]);
        for (at, want) in [
            (Some(0), 0),
            (Some(3540), 3540),
            (None, 3540),
            (Some(1000), 3540),
            (Some(8000), 6000),
        ] {
            r.at.set(at);
            assert_eq!(voice.position(5000), Some(want));
        }
        for show in [false, false, true, false] {
            assert_eq!(voice.present(show, 5020, || panic!()), 0);
            assert!(!voice.playing(5021));
            assert_eq!(voice.level(), 0.);
            assert_eq!(voice.position(5021), Some(DURATION));
        }
        drop(voice);
        assert_eq!(&*r.calls.borrow(), &[true, false]);
    }

    #[test]
    fn unavailable_device_uses_six_second_fallback_without_fake_level() {
        let voice = Voice::default();
        assert_eq!(voice.present(true, 900, || None), 2);
        assert_eq!(voice.level(), 0.);
        assert_eq!(voice.position(900), Some(0));
        assert_eq!(voice.position(2090), Some(1190));
        assert!(voice.playing(6899));
        assert!(!voice.playing(6900));
        assert_eq!(voice.position(9000), Some(DURATION));
    }

    #[test]
    fn teardown_during_start_or_destruction_balances_stop() {
        for nested in [true, false] {
            let r = Record::default();
            let voice = mock(&r);
            if nested {
                r.during.set(&voice);
            }
            assert_eq!(
                voice.present(true, 5, || panic!()),
                if nested { 0 } else { 1 }
            );
            assert_eq!(voice.playing(5), !nested);
            drop(voice);
            assert_eq!(&*r.calls.borrow(), &[true, false]);
        }
    }
}

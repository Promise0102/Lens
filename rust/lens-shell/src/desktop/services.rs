//! The composition root lives here. Service ids are shared with desktop_ffi.h.
//! The native adapter exposes individual operations, never a second ordering.
use super::{Config, Session};
use std::cell::Cell;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum Service {
    Clock,
    Calendar,
    Performance,
    Mifi,
    SystemGlass,
    HomeBackdrop,
    Link,
    IslandLyrics,
    Spectrum,
    Pomodoro,
    Countdown,
    Moments,
    Almanac,
    TodayTodo,
    Weather,
    Organizer,
    Icons,
    Taskbar,
    Minimize,
    Radial,
    Dock,
    BongoCat,
    Island,
    MusicDesktop,
    Notes,
    Settings,
    Material,
    MusicBackground,
    MusicLibrary,
    MusicFonts,
    SaveQueue,
    Music,
    MusicOnline,
    MusicAccounts,
    Flush,
    Join,
    Reminders,
    ControlCenter,
    DockMiddle,
    Notifications,
    Glass,
    MusicPreferences,
}
use Service::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum Op {
    Restore,
    Active,
    Stop,
    Publish,
}

const RESTORE: &[Service] = &[
    Clock,
    Calendar,
    Performance,
    Mifi,
    SystemGlass,
    HomeBackdrop,
    Link,
    IslandLyrics,
    Spectrum,
    Pomodoro,
    Countdown,
    Moments,
    Almanac,
    TodayTodo,
    Weather,
    Organizer,
    Icons,
    Taskbar,
    Minimize,
    Radial,
    Dock,
    BongoCat,
    Island,
    MusicDesktop,
    Notes,
    Settings,
    MusicBackground,
    MusicLibrary,
];

// Includes unstarted producers that may be activated from the management page.
const ACTIVE: &[Service] = &[
    Clock,
    Calendar,
    Performance,
    Mifi,
    SystemGlass,
    Link,
    IslandLyrics,
    Spectrum,
    Pomodoro,
    Countdown,
    Moments,
    Almanac,
    TodayTodo,
    Weather,
    Organizer,
    Icons,
    Taskbar,
    Minimize,
    Radial,
    Dock,
    BongoCat,
    Island,
    MusicDesktop,
    Notes,
    Settings,
    MusicBackground,
    MusicLibrary,
    Music,
    MusicOnline,
    MusicAccounts,
    Reminders,
];

// Producers before consumers. The queue must be captured while playback still
// exists, and settings flushed between the stop request and joining workers.
const STOP: &[Service] = &[
    Material,
    Radial,
    Dock,
    BongoCat,
    Link,
    IslandLyrics,
    Island,
    Notes,
    MusicDesktop,
    MusicFonts,
    SaveQueue,
    Music,
    MusicLibrary,
    MusicOnline,
    MusicAccounts,
    Settings,
    Flush,
    Join,
    MusicBackground,
    Reminders,
    Icons,
    Organizer,
    Weather,
    TodayTodo,
    Almanac,
    Performance,
    Mifi,
    Spectrum,
    Pomodoro,
    Countdown,
    Moments,
    Calendar,
    Clock,
    Minimize,
    Taskbar,
    SystemGlass,
];

const SNAPSHOTS: &[Service] = &[
    Clock,
    Calendar,
    Mifi,
    IslandLyrics,
    SystemGlass,
    HomeBackdrop,
    Link,
    ControlCenter,
    DockMiddle,
    BongoCat,
    Performance,
    Spectrum,
    Pomodoro,
    Countdown,
    Moments,
    Almanac,
    TodayTodo,
    Weather,
    Organizer,
    Radial,
    Dock,
    Island,
    Notifications,
    Glass,
    Icons,
    Taskbar,
    Minimize,
    Settings,
    MusicDesktop,
    Notes,
    MusicBackground,
    Music,
    MusicAccounts,
    MusicLibrary,
    MusicPreferences,
    Reminders,
];

impl Config {
    pub(super) fn player(self) -> bool {
        self.verification && self.built_in_music
    }

    fn includes(self, service: Service, op: Op) -> bool {
        let visible = matches!(op, Op::Restore | Op::Publish);
        match service {
            IslandLyrics if op != Op::Publish => !self.verification,
            Link if op == Op::Restore => !self.verification,
            Radial if visible => self.radial,
            Minimize if visible => self.minimize,
            Notes if visible => self.notes,
            MusicDesktop if op == Op::Restore => self.music_widget,
            MusicLibrary if visible => self.player() && self.library,
            MusicPreferences => self.player() && self.music_preferences,
            MusicBackground | MusicLibrary | MusicFonts | SaveQueue | Music | MusicOnline
            | MusicAccounts => self.player(),
            _ => true,
        }
    }
}

#[derive(Default)]
pub(super) struct Services {
    restored: Cell<bool>,
    stopping: Cell<bool>,
    pub(super) closed: Cell<bool>,
    stopped: Cell<u64>,
}

impl Session {
    fn service(&self, service: Service, op: Op) -> bool {
        let ok = (self.host.service)(self.host.context, service, op);
        if ok < 0 && op != Op::Stop {
            self.failed.set(true);
        }
        ok > 0
    }

    pub(super) fn restore(&self) {
        if self.services.closed.get() || self.services.restored.replace(true) {
            return;
        }
        for &service in RESTORE {
            if self.failed.get() || self.services.closed.get() {
                break;
            }
            if self.config.includes(service, Op::Restore) {
                self.service(service, Op::Restore);
            }
        }
    }

    pub(super) fn has_work(&self) -> bool {
        !self.services.closed.get()
            && ACTIVE.iter().any(|&service| {
                !self.failed.get()
                    && !self.services.closed.get()
                    && self.config.includes(service, Op::Active)
                    && self.service(service, Op::Active)
                    && !self.services.closed.get()
            })
    }

    pub(super) fn publish(&self) {
        if !self.ready.get() || self.exiting.get() {
            return;
        }
        for &service in SNAPSHOTS {
            if self.failed.get() || self.exiting.get() {
                break;
            }
            if self.config.includes(service, Op::Publish) {
                self.service(service, Op::Publish);
            }
        }
    }

    pub(super) fn shutdown_services(&self) -> bool {
        let state = &self.services;
        if state.stopping.replace(true) {
            return false;
        }
        state.closed.set(true);
        let mut complete = true;
        for &service in STOP {
            let bit = 1u64 << service as u8;
            if state.stopped.get() & bit != 0 || !self.config.includes(service, Op::Stop) {
                continue;
            }
            if self.service(service, Op::Stop) {
                state.stopped.set(state.stopped.get() | bit);
            } else {
                complete = false;
            }
        }
        state.stopping.set(false);
        complete
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_duplicate_ownership_or_missing_teardown() {
        for order in [RESTORE, ACTIVE, STOP, SNAPSHOTS] {
            let mut seen = 0u64;
            for &service in order {
                let mask = 1u64 << service as u8;
                assert_eq!(seen & mask, 0, "{service:?}");
                seen |= mask;
            }
        }
        for &service in RESTORE.iter().chain(ACTIVE) {
            assert!(
                service == HomeBackdrop || STOP.contains(&service),
                "{service:?}"
            );
        }
    }
}

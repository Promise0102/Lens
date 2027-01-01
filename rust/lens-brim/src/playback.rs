//! Playback transition rules adapted from BrimDeck.Core/NeteaseLog.cs (Apache-2.0).
//! Keep player lifetime separate from the immutable metadata snapshots.
#[cfg(windows)]
mod player;
#[cfg(windows)]
mod reader;
#[cfg(windows)]
pub mod service;
mod session;

pub fn fixture() -> bool {
    #[cfg(windows)]
    if !player::fixture() {
        return false;
    }
    session::fixture()
        && lens_brim_earliest_tick(30000, -10000) == 0
        && lens_brim_earliest_tick(30000, 5000) == 24000
        && lens_brim_earliest_tick(30000, 40000) == 0
}

mod kind {
    pub const TRACK: u32 = 0;
    pub const LOADED: u32 = 1;
    pub const PLAY: u32 = 2;
    pub const PAUSE: u32 = 3;
    pub const POSITION: u32 = 4;
    pub const RESTORE: u32 = 5;
    pub const BUFFERING: u32 = 6;
    pub const BUFFERED: u32 = 7;
    pub const END: u32 = 8;
    pub const EXIT: u32 = 9;
}
use kind::*;

const STOPPED: u32 = 0;
const PAUSED: u32 = 1;
const PLAYING: u32 = 2;
const UNKNOWN: u32 = 3;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
enum Action {
    #[default]
    Ignore,
    Observe,
    Close,
    Replace,
    RestoreCached,
    Clear,
    Update,
}

#[derive(Clone, Copy, Default)]
struct Step {
    tick: i64,
    last_tick: i64,
    now_tick: i64,
    seconds: f64,
    duration: f64,
    restored: f64,
    rate: f64,
    kind: u32,
    state: u32,
    action: Action,
    exited: bool,
    has_track: bool,
    has_id: bool,
    same_song: bool,
    has_play: bool,
    retired_play: bool,
    other_play: bool,
    has_cache: bool,
    restoring: bool,
    restored_paused: bool,
    paused: bool,
    buffering: bool,
    known: bool,
    pending: bool,
    save_restore: bool,
    anchor: bool,
    bind_play: bool,
    clear_play: bool,
}

impl Step {
    fn replace(&mut self, action: Action, seconds: f64, paused: bool) {
        self.action = action;
        self.rate = 1.0;
        self.known = seconds >= 0.0;
        self.pending = !self.known;
        self.buffering = false;
        self.state = if self.pending {
            UNKNOWN
        } else if paused {
            PAUSED
        } else {
            PLAYING
        };
        self.seconds = if self.known { seconds } else { 0.0 };
        if self.duration > 0.0 {
            self.seconds = self.seconds.min(self.duration);
        }
    }

    fn advance(&mut self) {
        self.action = Action::Ignore;
        if self.tick < self.last_tick || self.tick > self.now_tick || self.exited {
            return;
        }
        self.action = Action::Observe;
        if self.kind == EXIT {
            self.action = Action::Close;
            return;
        }
        if self.kind == TRACK {
            let position = if self.restoring {
                self.restored
            } else {
                f64::NAN
            };
            self.replace(Action::Replace, position, self.restored_paused);
            return;
        }
        let valid = (0.0..=604800.0).contains(&self.seconds);
        if self.kind == RESTORE {
            self.save_restore = true;
            if !self.same_song {
                if self.has_cache && valid {
                    self.replace(Action::RestoreCached, self.seconds, self.paused);
                } else {
                    self.action = Action::Clear;
                }
                return;
            }
        }
        if !self.has_track
            || (self.has_id && !self.same_song)
            || (self.has_play && (self.retired_play || self.other_play))
        {
            return;
        }
        self.anchor = true;
        match self.kind {
            LOADED => {
                self.anchor = false;
                self.seconds = 0.0;
                self.buffering = false;
                self.known = true;
                self.pending = false;
                self.state = PLAYING;
                self.rate = 1.0;
            }
            PLAY | PAUSE => {
                self.bind_play = self.has_play;
                self.state = if self.kind == PLAY { PLAYING } else { PAUSED };
            }
            POSITION | RESTORE if valid => {
                self.anchor = false;
                self.seconds = self.seconds.min(self.duration);
                self.known = true;
                self.pending = false;
                if self.kind == RESTORE {
                    self.state = if self.paused { PAUSED } else { PLAYING };
                }
            }
            BUFFERING | BUFFERED => {
                self.buffering = self.kind == BUFFERING;
                self.rate = if self.buffering { 0.0 } else { 1.0 };
            }
            END if !self.pending => {
                self.clear_play = true;
                self.buffering = false;
                self.state = STOPPED;
                self.rate = 1.0;
            }
            _ => return,
        }
        self.action = Action::Update;
    }
}

fn lens_brim_earliest_tick(uptime: i64, age: i64) -> i64 {
    if age < 0 {
        0
    } else {
        uptime.saturating_sub(age).saturating_sub(1000).max(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_tracks_and_wrong_play_ids_do_not_advance() {
        let mut step = Step {
            kind: PLAY,
            has_track: true,
            tick: 100,
            now_tick: 120,
            last_tick: 101,
            ..Step::default()
        };
        step.advance();
        assert_eq!(step.action, Action::Ignore);
        step.tick = 110;
        step.has_play = true;
        step.retired_play = true;
        step.advance();
        assert_eq!(step.action, Action::Observe);
        step.retired_play = false;
        step.advance();
        assert_eq!(step.action, Action::Update);
        assert_eq!(step.state, PLAYING);
    }
    #[test]
    fn cache_restore_clamps_to_duration_and_preserves_pause() {
        let mut step = Step {
            kind: RESTORE,
            has_cache: true,
            duration: 4.0,
            seconds: 5.0,
            paused: true,
            ..Step::default()
        };
        step.advance();
        assert_eq!(step.action, Action::RestoreCached);
        assert_eq!(step.state, PAUSED);
        assert_eq!(step.seconds, 4.0);
        step.has_cache = false;
        step.advance();
        assert_eq!(step.action, Action::Clear);
    }
    #[test]
    fn buffering_freezes_and_pending_end_is_ignored() {
        let mut step = Step {
            kind: BUFFERING,
            has_track: true,
            rate: 1.0,
            state: PLAYING,
            ..Step::default()
        };
        step.advance();
        assert!(step.anchor && step.buffering && step.rate == 0.0);
        step.kind = BUFFERED;
        step.advance();
        assert!(!step.buffering && step.rate == 1.0);
        step.kind = END;
        step.pending = true;
        step.advance();
        assert_eq!(step.action, Action::Observe);
        step.pending = false;
        step.advance();
        assert_eq!(step.state, STOPPED);
    }
    #[test]
    fn earliest_tick_is_bounded_by_uptime() {
        assert_eq!(lens_brim_earliest_tick(30000, -10000), 0);
        assert_eq!(lens_brim_earliest_tick(30000, 5000), 24000);
        assert_eq!(lens_brim_earliest_tick(30000, 40000), 0);
    }
}

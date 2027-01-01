//! Playback inference for the NetEase window and BrimDeck's independent
//! record stream. The host owns UI Automation objects and immutable strings.
//! A render peak alone cannot supply a lyric clock or restart paused media.
mod labels;
use super::{Bytes, Text, Track};
use labels::Timeline;
const EXPIRY: u64 = 2100;
const TITLE_GRACE: u64 = 1450;

#[derive(Default)]
#[repr(C)]
struct Tracker {
    changed: u64,
    seen: u64,
    last_clock: u64,
    last_audio: u64,
    frozen: f64,
    missing: bool,
    advanced: bool,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Sample {
    title: Text,
    artist: Text,
    session: u64,
    time: Timeline,
    audio: u32,
    capture: u32,
    can_pause: bool,
    can_play: bool,
    has_window: bool,
    same_window: bool,
}
#[repr(C)]
#[derive(Debug, Default, PartialEq, Clone, Copy)]
struct Reading {
    position: f64,
    duration: f64,
    available: bool,
    playing: bool,
    known: bool,
    missing: bool,
}
impl Reading {
    fn from_track(media: &Track) -> Self {
        Self {
            position: media.position,
            duration: media.duration,
            available: media.available,
            playing: media.playing,
            known: media.known,
            missing: false,
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_player_read(state: &Tracker, previous: &Track, now: u64) -> Reading {
    let age = now.wrapping_sub(state.seen);
    if !previous.available || age > EXPIRY || state.missing && age >= TITLE_GRACE {
        return Reading::default();
    }
    let mut view = Reading::from_track(previous);
    if state.missing {
        view.missing = true;
        view.known = false;
        view.position = 0.;
    } else if view.playing && view.known {
        if now.wrapping_sub(state.last_clock) > 1200 {
            view.known = false;
            view.position = 0.;
        } else {
            view.position = (view.position
                + 0.95f64.min(now.wrapping_sub(state.changed) as f64 / 1000.))
            .min(view.duration);
        }
    }
    view
}

#[unsafe(no_mangle)]
extern "C" fn lens_player_update(
    state: &mut Tracker,
    previous: &Track,
    s: &Sample,
    now: u64,
) -> Reading {
    let age = now.wrapping_sub(state.seen);
    let same_player = previous.available && s.same_window && previous.session == s.session;
    let same_credit =
        s.title.view() == previous.title.view() && s.artist.view() == previous.artist.view();
    if s.capture == 2 {
        if same_player && s.has_window && age < TITLE_GRACE && (s.title.size == 0 || same_credit) {
            state.missing = true;
            // A failed read is not a new sample and must not renew its lease.
            return lens_player_read(state, previous, now);
        }
        *state = Tracker::default();
        return Reading::default();
    }
    if s.session == 0 || s.title.size == 0 || s.artist.size == 0 {
        *state = Tracker::default();
        return Reading::default();
    }
    let same_track = same_player && same_credit && age < EXPIRY;
    if !same_track {
        *state = Tracker {
            changed: now,
            frozen: -1.,
            ..Default::default()
        };
    }
    state.missing = false;
    let paused = s.can_play && !s.can_pause;
    let running = s.can_pause && !s.can_play;
    if paused {
        state.last_audio = 0;
    } else if s.audio == 2 {
        state.last_audio = now;
    }
    let audible = s.audio == 2
        || state.last_audio != 0 && now.wrapping_sub(state.last_audio) < 1100 && s.audio == 1;
    let mut result = Reading {
        available: true,
        ..Default::default()
    };
    if let Some((position, duration)) = s.time.measured() {
        result.known = true;
        result.position = position;
        result.duration = duration;
        let same = same_track && previous.known && previous.duration == duration;
        if !same {
            state.changed = now;
            state.advanced = false;
        } else if position != previous.position {
            let step = position - previous.position;
            state.advanced = step > 0. && step <= 2. + age as f64 / 1000.;
            state.changed = now;
        }
        state.last_clock = now;
        let frozen = same && now.wrapping_sub(state.changed) > 1750;
        result.playing =
            !paused && position < duration && (running || audible || !frozen && state.advanced);
        if frozen && result.playing {
            state.frozen = position;
        }
        if state.frozen == position && result.playing {
            result.known = false;
            result.position = 0.;
            state.last_clock = 0;
        } else {
            state.frozen = -1.;
        }
    } else {
        result.playing = !paused && (running || audible);
        if same_track {
            result.duration = previous.duration;
        }
        if s.capture == 0
            && result.playing
            && same_track
            && previous.playing
            && previous.known
            && state.last_clock != 0
            && now.wrapping_sub(state.last_clock) < 850
            && now.wrapping_sub(state.changed) < 950
        {
            result.known = true;
            result.position = previous.position;
        } else {
            state.last_clock = 0;
            state.advanced = false;
        }
    }
    if !result.playing {
        state.advanced = false;
        state.last_audio = 0;
    }
    state.seen = now;
    result
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Notes {
    title: Text,
    artist: Text,
}
impl Notes {
    fn same(self, other: Self) -> bool {
        self.title.view() == other.title.view() && self.artist.view() == other.artist.view()
    }
}
#[repr(C)]
struct Captured {
    capture: u32,
    from_bar: bool,
    discard_window: bool,
}
// The caption and controls can be sampled on opposite sides of a track change.
#[unsafe(no_mangle)]
extern "C" fn lens_player_identity(
    before: Notes,
    after: Notes,
    primary: bool,
    bar: Option<&Notes>,
    conflict: bool,
) -> Captured {
    let changed = !before.same(after);
    let mut out = Captured {
        capture: 0,
        from_bar: false,
        discard_window: false,
    };
    if !changed {
        if let Some(named) = bar {
            if !conflict {
                out.from_bar = before.title.size == 0;
                let label = if out.from_bar { *named } else { before };
                if label.title.size != 0 && (named.title.size == 0 || named.same(label)) {
                    return out;
                }
            }
        } else if primary && after.title.size != 0 {
            return out;
        }
    }
    if primary && after.title.size != 0 {
        out.capture = 1;
    } else {
        out.capture = 2;
        out.discard_window = !primary
            || bar.is_some_and(|named| conflict || named.title.size != 0 && !named.same(before));
    }
    out
}

#[repr(C)]
struct Record {
    position: f64,
    duration: f64,
    available: bool,
    control: bool,
    known: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_player_record(input: &Track, can_control: bool) -> Record {
    let duration = input.duration / 1000.;
    let position = input.position / 1000.;
    let known = duration > 0. && duration <= 86400. && (0.0..=duration).contains(&position);
    Record {
        position: if known { position } else { 0. },
        duration,
        available: input.session != 0
            && (1..=512).contains(&input.title.size)
            && input.artist.size <= 512,
        control: input.exact && can_control,
        known,
    }
}
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct Merge {
    position: f64,
    playing: bool,
    replace: bool,
    combine: bool,
    control: bool,
    copy_artist: bool,
    copy_time: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_player_combine(
    current: &Track,
    log: &Track,
    control: bool,
    elapsed: u64,
) -> Merge {
    if !log.available || elapsed > EXPIRY {
        return Merge::default();
    }
    let position = if log.playing && log.known {
        log.duration.min(log.position + elapsed as f64 / 1000.)
    } else {
        log.position
    };
    if !current.available || current.session != log.session || !current.same_song(log) {
        return Merge {
            position,
            replace: !current.available || log.playing || !current.playing,
            ..Default::default()
        };
    }
    Merge {
        position,
        combine: true,
        control,
        copy_artist: current.artist.size == 0,
        copy_time: log.known && (!current.known || log.playing && !current.playing),
        playing: log.playing || !log.known && current.playing,
        ..Default::default()
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_player_supports(
    track: &Track,
    control: bool,
    liked: i32,
    action: u32,
    session: u64,
    id: Bytes,
) -> bool {
    track.available
        && track.caption()
        && session != 0
        && session == track.session
        && !id.bytes().is_empty()
        && id.bytes() == track.id.bytes()
        && match action {
            3 => matches!(liked, 0 | 1),
            0..=2 => control,
            _ => false,
        }
}
#[repr(C)]
struct Intent {
    requested: Notes,
    measured: Notes,
    elapsed: u64,
    action: u32,
    liked: i32,
    actual: i32,
    identity: bool,
    stable: bool,
    control: bool,
    playing: bool,
    can_pause: bool,
    can_play: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_player_current(i: &Intent) -> bool {
    i.identity
        && i.stable
        && i.elapsed <= 800
        && i.requested.title.size != 0
        && i.requested.artist.size != 0
        && i.requested.same(i.measured)
        && match i.action {
            3 => i.liked >= 0 && i.actual == i.liked,
            0 => i.control && i.can_pause != i.can_play && i.playing == i.can_pause,
            1 | 2 => i.control,
            _ => false,
        }
}
const _: () = assert!(
    size_of::<Tracker>() == 48
        && size_of::<Sample>() == 72
        && size_of::<Reading>() == 24
        && size_of::<Captured>() == 8
        && size_of::<Record>() == 24
        && size_of::<Merge>() == 16
        && size_of::<Intent>() == 96
);

#[cfg(test)]
mod tests {
    use super::super::tests::sample;
    use super::*;
    fn letter(s: &'static [u16]) -> Text {
        Text {
            ptr: s.as_ptr(),
            size: s.len(),
        }
    }
    #[test]
    fn minimize_and_freeze_never_invent_a_clock() {
        let mut state = Tracker::default();
        let title = letter(&[65]);
        let artist = letter(&[66]);
        let previous = Track {
            title,
            artist,
            playing: true,
            known: true,
            position: 5.,
            duration: 66.,
            ..sample()
        };
        let mut s = Sample {
            title,
            artist,
            session: previous.session,
            same_window: true,
            has_window: true,
            can_pause: true,
            ..Default::default()
        };
        s.time = labels::test_clock(5, 66);
        assert!(lens_player_update(&mut state, &previous, &s, 5000).known);
        assert_eq!(lens_player_read(&state, &previous, 5500).position, 5.5);
        assert!(!lens_player_update(&mut state, &previous, &s, 6800).known);
        s.time = labels::test_clock(6, 66);
        assert!(lens_player_update(&mut state, &previous, &s, 6900).known);
        s.capture = 2;
        let missing = lens_player_update(&mut state, &previous, &s, 7100);
        assert!(missing.missing && !missing.known && missing.position == 0.);
        assert!(!lens_player_update(&mut state, &previous, &s, 8350).available);
    }
    #[test]
    fn exact_record_overrides_stale_title_clock_and_expires() {
        let base = Track {
            title: letter(&[65]),
            playing: false,
            known: true,
            position: 1.,
            duration: 90.,
            ..sample()
        };
        let log = Track {
            playing: true,
            position: 6.,
            ..base
        };
        let resumed = lens_player_combine(&base, &log, true, 550);
        assert!(resumed.combine && resumed.playing && resumed.copy_time && resumed.control);
        assert_eq!(resumed.position, 6.55);
        assert!(!lens_player_combine(&base, &log, true, EXPIRY + 1).combine);
        let paused = lens_player_combine(&log, &base, false, 600);
        assert!(paused.combine && !paused.playing && !paused.copy_time);
        let other = Track {
            title: letter(&[66]),
            ..base
        };
        let switched = lens_player_combine(&log, &other, false, 20);
        assert!(!switched.replace && !switched.combine);
    }
    #[test]
    fn a_toggle_must_still_match_its_direction_and_recording() {
        let notes = Notes {
            title: letter(&[65]),
            artist: letter(&[66]),
        };
        let mut i = Intent {
            requested: notes,
            measured: notes,
            elapsed: 800,
            action: 0,
            liked: -1,
            actual: -1,
            identity: true,
            stable: true,
            control: true,
            playing: true,
            can_pause: true,
            can_play: false,
        };
        assert!(lens_player_current(&i));
        i.playing = false;
        assert!(!lens_player_current(&i));
        i.playing = true;
        i.measured.artist = letter(&[67]);
        assert!(!lens_player_current(&i));
        i.measured = notes;
        i.elapsed += 1;
        assert!(!lens_player_current(&i));
    }
}

//! Timed desktop captions use UTF-16 indices, the same coordinate system as DirectWrite.
//! All foreign slices and cue callbacks are borrowed for one update only.
mod calendar;
mod cards;
mod clipboard;
mod clock;
mod columns;
mod compact;
mod destinations;
mod dispatch;
mod display;
mod forecast;
mod interaction;
mod lyrics;
mod media;
mod palette;
mod motion;
mod navigation;
mod notice;
pub mod notifications;
mod overlay;
mod paint;
mod picker;
pub use picker::picker_colors;
mod playback;
mod popup;
mod preferences;
mod radar;
mod reminders;
mod runtime;
mod session;
mod shape;
pub use shape::Mask as IslandMask;
mod surface;
mod timing;
pub use timing::lens_island_next_refresh;
mod todos;
mod tray;
mod window;

use std::ffi::c_void;
use std::slice;

const MAX_SECONDS: f64 = 604800.0;
const GRACE_MS: u64 = 1600;
const MAX_WORDS: usize = 192;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Text {
    ptr: *const u16,
    size: usize,
}

impl Text {
    // Safety: foreign callers guarantee readable memory until the update returns.
    unsafe fn units(&self) -> &[u16] {
        if self.size == 0 {
            return &[];
        }
        unsafe { slice::from_raw_parts(self.ptr, self.size) }
    }
}

#[repr(C)]
pub struct Timed {
    start: f64,
    end: f64,
    text: Text,
}

#[repr(C)]
pub struct Source {
    data: *const c_void,
    count: usize,
    read: Option<unsafe extern "C" fn(*const c_void, usize) -> Timed>,
}

impl Source {
    fn len(&self) -> usize {
        if self.read.is_some() { self.count } else { 0 }
    }

    // The source is an immutable vector of C++ strings and timing information.
    // A row is fetched only when the search actually needs it.
    fn at(&self, index: usize) -> Timed {
        debug_assert!(index < self.len());
        unsafe { self.read.unwrap()(self.data, index) }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WordRange {
    pub begin: usize,
    pub end: usize,
}

fn space(c: u16) -> bool {
    matches!(c, 0x20 | 9 | 0x3000 | 0xa0)
}

fn timed_words(line: &Timed, words: &Source, output: &mut [WordRange]) -> bool {
    if words.len() == 0
        || words.len() > MAX_WORDS
        || words.len() > output.len()
        || line.text.size == 0
        || line.text.size > 768
        || !line.start.is_finite()
        || !line.end.is_finite()
        || line.end <= line.start
    {
        return false;
    }
    let text = unsafe { line.text.units() };
    let mut cursor = 0;
    let mut last = line.start;
    for (index, range) in output.iter_mut().enumerate().take(words.len()) {
        let word = words.at(index);
        if !word.start.is_finite()
            || !word.end.is_finite()
            || word.start + 0.001 < last
            || word.end <= word.start
            || word.end > line.end + 0.050
            || word.text.size == 0
            || word.text.size > text.len()
        {
            return false;
        }
        let part = unsafe { word.text.units() };
        if !space(part[0]) {
            while cursor < text.len() && space(text[cursor]) {
                cursor += 1;
            }
        }
        let end = cursor + part.len();
        if text.get(cursor..end) != Some(part) || matches!(text.get(end), Some(0xdc00..=0xdfff)) {
            return false;
        }
        *range = WordRange { begin: cursor, end };
        cursor = end;
        last = word.end;
    }
    text[cursor..].iter().all(|&ch| space(ch))
}

/// # Safety
/// The line and each row must borrow valid UTF-16 storage. The callback must
/// be valid for all indices below count. The output has capacity elements.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_word_ranges(
    line: Timed,
    words: Source,
    output: *mut WordRange,
    capacity: usize,
) -> bool {
    if output.is_null() || capacity > MAX_WORDS {
        return false;
    }
    timed_words(&line, &words, unsafe {
        slice::from_raw_parts_mut(output, capacity)
    })
}

#[repr(C)]
#[derive(Debug, Default)]
pub struct Selection {
    pub index: usize,
    pub end: f64,
    pub live: bool,
    pub found: bool,
}

fn offset_time(playhead: f64, offset: i32) -> f64 {
    playhead + f64::from(offset.clamp(-3000, 3000)) / 1000.0
}

/// # Safety
/// The row callback must accept all indices below count and keep its results
/// valid until this function returns. No pointer is retained.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_current_lyric(
    rows: Source,
    playhead: f64,
    previous: f64,
    offset: i32,
    available: bool,
    live: bool,
    measured: bool,
    playing: bool,
) -> Selection {
    if !available {
        return Selection::default();
    }
    if live {
        return Selection {
            live: true,
            found: true,
            ..Selection::default()
        };
    }
    if !measured || !playhead.is_finite() {
        return Selection::default();
    }
    let position = offset_time(playhead, offset);
    // Adapted from BrimDeck.Core/Lyrics.cs LyricHold (Apache-2.0).
    let hold = playing
        && playhead > 0.0
        && previous >= 0.0
        && position < previous
        && position > previous - 1.5;
    let at = if hold { previous } else { position };
    let (mut lo, mut hi) = (0, rows.len());
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if at < rows.at(mid).start {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    if lo == 0 {
        return Selection::default();
    }
    let row = rows.at(lo - 1);
    if row.text.size == 0 || !row.start.is_finite() || !row.end.is_finite() {
        return Selection::default();
    }
    let end = if row.end > row.start {
        row.end
    } else if lo < rows.len() {
        rows.at(lo).start
    } else {
        row.start + 8.0
    };
    if position > end + 3.0 {
        return Selection::default();
    }
    Selection {
        index: lo - 1,
        end,
        live: false,
        found: true,
    }
}

#[repr(C)]
pub struct Playback {
    pub duration: f64,
    pub position: f64,
    pub energy: f32,
    pub spectrum: [f32; 16],
    pub offset: i32,
    pub font: i32,
    pub measured: bool,
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_valid_media(available: bool, session: u64, id_length: usize) -> bool {
    available && session != 0 && (1..=1024).contains(&id_length)
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_normalize_playback(mut input: Playback, local: bool) -> Playback {
    if !input.duration.is_finite() || input.duration < 0.0 {
        input.duration = 0.0;
    }
    input.duration = input.duration.min(MAX_SECONDS);
    if !input.position.is_finite() {
        input.position = 0.0;
    }
    input.measured |= local && input.duration > 0.0;
    let end = if !input.measured {
        0.0
    } else if input.duration > 0.0 {
        input.duration
    } else {
        MAX_SECONDS
    };
    input.position = input.position.clamp(0.0, end);
    input.offset = input.offset.clamp(-3000, 3000);
    input.font = input.font.clamp(11, 17);
    let level = |n: f32| {
        if n.is_finite() {
            n.clamp(0.0, 1.0)
        } else {
            0.0
        }
    };
    input.energy = level(input.energy);
    input.spectrum = input.spectrum.map(level);
    input
}

fn limited(text: &[u16]) -> usize {
    if text.len() <= 512 {
        return text.len();
    }
    if matches!(text[511], 0xd800..=0xdbff) {
        511
    } else {
        512
    }
}

/// # Safety
/// A nonempty line must be exclusively writable for length UTF-16 units.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_clean_line(text: *mut u16, length: usize) -> usize {
    if length == 0 {
        return 0;
    }
    let text = unsafe { slice::from_raw_parts_mut(text, length) };
    let limit = limited(text);
    let mut blank = true;
    for ch in &mut text[..limit] {
        if *ch < 0x20 || matches!(*ch, 0x2028 | 0x2029) {
            *ch = 0x20;
        }
        blank &= matches!(*ch, 0x20 | 0x3000);
    }
    if blank { 0 } else { limit }
}

#[repr(C)]
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct FocusState {
    pub deadline: u64,
    pub remaining: u32,
    pub finished: bool,
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_focus(mut state: FocusState, now: u64, action: u32) -> FocusState {
    match action {
        1 => FocusState {
            deadline: now.wrapping_add(1_500_000),
            remaining: 1500,
            finished: false,
        },
        2 => FocusState::default(),
        _ if state.deadline == 0 => state,
        _ if now >= state.deadline => FocusState {
            finished: true,
            ..FocusState::default()
        },
        _ => {
            state.remaining = ((state.deadline - now).wrapping_add(999) / 1000) as u32;
            state
        }
    }
}

#[repr(C)]
#[derive(Default)]
pub struct CaptionState {
    tick: u64,
    budget: u64,
    position: f64,
    boundary: f64,
    start: f64,
    end: f64,
    anchored: bool,
    running: bool,
    from_text: bool,
    matched: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Frame {
    now: u64,
    duration: f64,
    position: f64,
    known: bool,
    estimated: bool,
    playing: bool,
    reset: bool,
    rows_changed: bool,
}

#[repr(C)]
pub struct Caption {
    pub position: f64,
    pub length: usize,
    pub known: bool,
    pub estimated: bool,
}

fn trim(mut units: &[u16]) -> &[u16] {
    let blank = |&ch: &u16| space(ch) || matches!(ch, 10 | 13);
    while units.first().is_some_and(blank) {
        units = &units[1..];
    }
    while units.last().is_some_and(blank) {
        units = &units[..units.len() - 1];
    }
    units
}

fn valid(seconds: f64) -> bool {
    (0.0..=MAX_SECONDS).contains(&seconds)
}

fn find_unique(rows: &Source, visible: &[u16]) -> Option<(f64, f64)> {
    let text = trim(visible);
    if text.is_empty() || text.len() > 512 {
        return None;
    }
    let mut found = None;
    for i in 0..rows.len() {
        let row = rows.at(i);
        if trim(unsafe { row.text.units() }) != text {
            continue;
        }
        // Repeated captions do not establish a unique playback timestamp.
        if found.is_some() || !valid(row.start) {
            return None;
        }
        let next = if i + 1 < rows.len() {
            rows.at(i + 1).start
        } else if row.end > row.start {
            row.end
        } else {
            row.start + GRACE_MS as f64 / 1000.0
        };
        let end = if row.end > row.start {
            row.end.min(next)
        } else {
            next
        };
        if !valid(end) || end <= row.start {
            return None;
        }
        found = Some((row.start, end));
    }
    found
}

impl CaptionState {
    fn step(&mut self, frame: Frame, rows: &Source, previous: &[u16], visible: &[u16]) -> Caption {
        let real = frame.known
            && !frame.estimated
            && valid(frame.position)
            && (!(frame.duration > 0.0) || frame.position <= frame.duration + 0.05);
        let reset = frame.reset || frame.now < self.tick;
        if reset {
            *self = Self {
                tick: frame.now,
                ..Self::default()
            };
        }
        let delta = frame.now - self.tick;
        self.tick = frame.now;
        let visible = if trim(visible).is_empty() {
            &[][..]
        } else {
            &visible[..limited(visible)]
        };
        let new_rows = if reset {
            rows.len() != 0
        } else {
            frame.rows_changed
        };
        if new_rows && self.from_text {
            self.anchored = false;
        }
        if self.anchored && self.running && frame.playing {
            if delta > self.budget {
                self.anchored = false;
            } else {
                self.budget -= delta;
                self.position += delta as f64 / 1000.0;
                if self.position >= self.boundary || !valid(self.position) {
                    self.anchored = false;
                }
            }
        }
        let changed = new_rows
            || if reset {
                !visible.is_empty()
            } else {
                visible != previous
            };
        if changed {
            let matched = find_unique(rows, visible);
            self.matched = matched.is_some();
            (self.start, self.end) = matched.unwrap_or_default();
        }
        if real {
            self.position = frame.position;
            self.anchored = true;
            self.from_text = false;
            self.budget = GRACE_MS;
            self.boundary = MAX_SECONDS;
        } else if !visible.is_empty() {
            if !self.matched || (frame.duration > 0.0 && self.start >= frame.duration) {
                self.anchored = false;
            } else if changed || self.anchored {
                if !self.anchored || self.position < self.start || self.position >= self.end {
                    self.anchored = changed;
                    if changed {
                        self.position = self.start;
                    }
                }
                if self.anchored {
                    self.boundary = self.end;
                    self.from_text = true;
                    self.budget = GRACE_MS;
                }
            }
        }
        self.running = frame.playing;
        if self.anchored && frame.duration > 0.0 && self.position > frame.duration + 0.05 {
            self.anchored = false;
        }
        Caption {
            position: if self.anchored { self.position } else { 0.0 },
            length: visible.len(),
            known: self.anchored,
            estimated: self.anchored && !real,
        }
    }
}

/// # Safety
/// State is initialized and uniquely borrowed. Text, row context and all
/// callback-provided text views remain readable for the duration of this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_caption_step(
    state: *mut CaptionState,
    frame: Frame,
    rows: Source,
    previous: Text,
    visible: Text,
) -> Caption {
    unsafe { (&mut *state).step(frame, &rows, previous.units(), visible.units()) }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Span {
    pub start: f64,
    pub end: f64,
    pub left: f32,
    pub right: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct ScrollInput {
    pub start: f64,
    pub end: f64,
    pub now: f64,
    pub elapsed: u64,
    pub width: f32,
    pub text_width: f32,
    pub progress: f32,
    pub playing: bool,
    pub compact: bool,
    pub live: bool,
    pub motion: bool,
}

#[repr(C)]
#[derive(Debug, Default)]
pub struct Scroll {
    pub travel: f32,
    pub edge: f32,
    pub progress: f32,
    pub moving: bool,
    pub sweep: bool,
}

fn smooth(value: f32) -> f32 {
    let t = value.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_line_progress(now: f64, start: f64, end: f64) -> f32 {
    let length = (end - start).max(0.2);
    let hold = (length * 0.12).min(0.38);
    smooth(((now - start - hold) / (length - 2.0 * hold)) as f32)
}

pub fn scroll(input: ScrollInput, words: &[Span]) -> Scroll {
    let timed = !words.is_empty();
    let sweep = input.compact && !timed && !input.live && input.motion && input.end > input.start;
    let edge = if timed {
        let index = words.partition_point(|word| word.start <= input.now);
        if index == 0 {
            0.0
        } else {
            let word = words[index - 1];
            let part = if input.motion {
                ((input.now - word.start) / (word.end - word.start)).clamp(0.0, 1.0) as f32
            } else {
                1.0
            };
            word.left + (word.right - word.left) * part
        }
    } else if sweep {
        input.text_width
            * ((input.now - input.start) / (input.end - input.start)).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let travel = (input.text_width - input.width + 1.0).max(0.0);
    let mut progress = input.progress;
    if travel > 0.0 && input.width >= 1.0 {
        if input.live {
            let (seconds, hold) = if input.compact {
                ((travel / 90.0).clamp(1.1, 3.7), 0.24)
            } else {
                ((travel / 41.0).clamp(1.35, 10.0), 0.55)
            };
            progress = smooth((input.elapsed as f32 * 0.001 - hold) / seconds);
        } else if timed || sweep {
            progress = ((edge - input.width * 0.52) / travel).clamp(0.0, 1.0);
        }
        if !input.motion {
            let stride = input.width * 0.87;
            let at = if timed {
                edge
            } else {
                progress * input.text_width
            };
            progress = ((at / stride).floor() * stride / travel).min(1.0);
        }
    }
    let moving = input.motion
        && input.playing
        && ((timed && input.now >= words[0].start && input.now < words[words.len() - 1].end)
            || (sweep && input.now < input.end)
            || (travel > 0.0 && progress > 0.0 && progress < 1.0));
    Scroll {
        travel,
        edge,
        progress,
        moving,
        sweep,
    }
}

/// # Safety
/// A nonempty span list must be readable and immutable until this call returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_caption_scroll(
    input: ScrollInput,
    words: *const Span,
    count: usize,
) -> Scroll {
    let words = if count == 0 {
        &[]
    } else {
        unsafe { slice::from_raw_parts(words, count) }
    };
    scroll(input, words)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(raw: &[u16]) -> Text {
        Text {
            ptr: raw.as_ptr(),
            size: raw.len(),
        }
    }

    #[derive(Clone, Copy)]
    struct Cue(f64, f64, &'static [u16]);

    fn rows(items: &[Cue]) -> Source {
        unsafe extern "C" fn read(data: *const c_void, index: usize) -> Timed {
            let cue = unsafe { &*data.cast::<Cue>().add(index) };
            Timed {
                start: cue.0,
                end: cue.1,
                text: text(cue.2),
            }
        }
        Source {
            data: items.as_ptr().cast(),
            count: items.len(),
            read: Some(read),
        }
    }

    const SAMPLE: [Cue; 4] = [
        Cue(0.0, 1.0, &[65]),
        Cue(1.0, 4.0, &[66]),
        Cue(4.0, 6.0, &[65]),
        Cue(6.0, 9.0, &[67]),
    ];

    #[test]
    fn word_ranges_respect_utf16_and_require_complete_timing() {
        let raw = [0xd83d, 0xdc31, 0x3000, 0x7532];
        let line = Timed {
            start: 1.0,
            end: 3.0,
            text: text(&raw),
        };
        let mut words = [Cue(1.0, 2.0, &[0xd83d, 0xdc31]), Cue(2.0, 3.0, &[0x7532])];
        let mut ranges = [WordRange::default(); 2];
        assert!(timed_words(&line, &rows(&words), &mut ranges));
        assert_eq!(
            ranges,
            [
                WordRange { begin: 0, end: 2 },
                WordRange { begin: 3, end: 4 }
            ]
        );
        words[1].0 = 1.8;
        assert!(!timed_words(&line, &rows(&words), &mut ranges));
        words[0].2 = &[0xd83d];
        assert!(!timed_words(&line, &rows(&words), &mut ranges));
    }

    #[test]
    fn playback_holds_small_backsteps_but_pause_and_seek_do_not() {
        let line = |time, playing, offset| unsafe {
            lens_current_lyric(rows(&SAMPLE), time, 4.0, offset, true, false, true, playing)
        };
        assert_eq!(line(3.5, true, 0).index, 2);
        assert_eq!(line(3.5, false, 0).index, 1);
        assert_eq!(line(2.5, true, 0).index, 1);
        assert_eq!(line(0.0, true, 0).index, 0);
        assert_eq!(line(3.5, false, 600).index, 2);
        assert!(!line(f64::NAN, true, 0).found);
    }

    #[test]
    fn unique_captions_expire_and_measured_positions_override_estimates() {
        let mut state = CaptionState::default();
        let mut frame = Frame {
            now: 100,
            duration: 10.0,
            playing: true,
            ..Frame::default()
        };
        let source = rows(&SAMPLE);
        assert!(!state.step(frame, &source, &[], &[65]).known);
        let first = state.step(frame, &source, &[65], &[66]);
        assert!(first.estimated && first.position == 1.0);
        frame.now += 500;
        assert_eq!(state.step(frame, &source, &[66], &[66]).position, 1.5);
        frame.playing = false;
        frame.now += 7000;
        assert_eq!(state.step(frame, &source, &[66], &[66]).position, 1.5);
        frame.playing = true;
        state.step(frame, &source, &[66], &[]);
        frame.now += 1601;
        assert!(!state.step(frame, &source, &[], &[]).known);
        frame.known = true;
        frame.position = 5.0;
        let real = state.step(frame, &source, &[], &[66]);
        assert!(!real.estimated && real.position == 5.0);
        frame.known = false;
        frame.reset = true;
        assert!(!state.step(frame, &source, &[66], &[]).known);
    }

    #[test]
    fn scroll_tracks_the_sung_edge_and_stops_motion_on_pause() {
        let span = [Span {
            start: 0.0,
            end: 4.0,
            left: 0.0,
            right: 400.0,
        }];
        let mut input = ScrollInput {
            start: 0.0,
            end: 4.0,
            now: 2.0,
            width: 120.0,
            text_width: 400.0,
            playing: true,
            compact: true,
            motion: true,
            ..ScrollInput::default()
        };
        let current = scroll(input, &span);
        assert_eq!(current.edge, 200.0);
        assert!(current.progress > 0.0 && current.progress < 1.0 && current.moving);
        input.playing = false;
        assert!(!scroll(input, &span).moving);
        assert!(scroll(input, &[]).sweep);
        input.live = true;
        input.elapsed = 5000;
        let live = scroll(input, &[]);
        assert!(!live.sweep && live.progress == 1.0);
        input.motion = false;
        assert_eq!(scroll(input, &span).edge, 400.0);
    }

    #[test]
    fn focus_counts_full_seconds_and_finishes_once() {
        let started = lens_focus(FocusState::default(), 123, 1);
        assert_eq!(started.remaining, 1500);
        assert_eq!(lens_focus(started, 1122, 0).remaining, 1500);
        let finished = lens_focus(started, started.deadline, 0);
        assert!(finished.finished && finished.remaining == 0);
        assert_eq!(lens_focus(finished, 0, 2), FocusState::default());
    }
}

//! Only ordinary data crosses the worker lock. WinRT interfaces, artwork I/O
//! and OS callbacks stay outside it, including release on idle and shutdown.
use std::{collections::VecDeque, sync::Arc};

const LEASE: u64 = 3000;
const WEEK: f64 = 604800.;
pub(super) const FAST: u64 = 1500;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Action {
    Playing(bool),
    Previous,
    Next,
    Seek(f64),
    Repeat(i32),
}
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub(crate) struct Caps {
    pub seek: bool,
    pub repeat: bool,
    pub repeat_mode: i32,
    pub previous: bool,
    pub next: bool,
    pub play: bool,
    pub pause: bool,
    pub toggle: bool,
}
impl Default for Caps {
    fn default() -> Self {
        Self {
            seek: false,
            repeat: false,
            repeat_mode: -1,
            previous: false,
            next: false,
            play: false,
            pause: false,
            toggle: false,
        }
    }
}
impl Caps {
    pub(super) fn supports(self, action: Action) -> bool {
        match action {
            Action::Playing(true) => self.play || self.toggle,
            Action::Playing(false) => self.pause || self.toggle,
            Action::Previous => self.previous,
            Action::Next => self.next,
            Action::Seek(_) => self.seek,
            Action::Repeat(_) => self.repeat,
        }
    }
}
#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub(super) struct Target {
    pub session: u64,
    pub id: Arc<str>,
}
impl Target {
    pub fn valid(&self) -> bool {
        self.session != 0 && !self.id.is_empty() && self.id.len() <= 1024
    }
}

#[derive(Default, Clone, Copy, Debug)]
pub(super) struct Timeline {
    pub duration: f64,
    pub position: f64,
    pub known: bool,
}
impl Timeline {
    pub fn read(duration: f64, position: f64, age: f64, present: bool, playing: bool) -> Self {
        let mut t = Self::default();
        if duration > 0. && duration <= WEEK {
            t.duration = duration;
        }
        if !present || !age.is_finite() || age < -1. || !(0.0..=WEEK).contains(&position) {
            return t;
        }
        let pos = position + if playing { age.max(0.) } else { 0. };
        if pos <= WEEK {
            t.position = if t.duration > 0. {
                pos.min(t.duration)
            } else {
                pos
            };
            t.known = true;
        }
        t
    }
    pub fn seek(seconds: f64, start: i64, end: i64, min: i64, max: i64) -> Option<i64> {
        if !(0.0..=WEEK).contains(&seconds) || end <= start {
            return None;
        }
        let ticks = start.checked_add((seconds * 10_000_000.).round() as i64)?;
        (ticks <= end && (max <= min || (min..=max).contains(&ticks))).then_some(ticks)
    }
}
#[derive(Clone, Debug, Default)]
pub(super) struct Record {
    pub target: Target,
    pub title: Arc<[u16]>,
    pub artist: Arc<[u16]>,
    pub app: Arc<str>,
    pub artwork: Arc<str>,
    pub timeline: Timeline,
    pub playing: bool,
    pub caps: Caps,
    pub rate: f64,
    pub at: u64,
}
#[derive(Clone, Debug)]
pub(super) struct Request {
    pub action: Action,
    pub target: Target,
    pub at: u64,
    pub revision: u64,
}
impl Request {
    pub fn matches(&self, row: &Record, now: u64) -> bool {
        self.target.valid()
            && self.target == row.target
            && row.caps.supports(self.action)
            && now.saturating_sub(self.at) <= LEASE
    }
}
#[derive(Default)]
pub(super) struct State {
    pub stop: bool,
    pub changed: bool,
    pub latest: Option<Record>,
    pub latest_at: u64,
    pub requested: u64,
    pub netease: Option<Record>,
    pub lyric_at: u64,
    pub lyrics: bool,
    pub fast_until: u64,
    pub queue: VecDeque<Request>,
    revision: u64,
    intent: Option<Request>,
}
impl State {
    pub fn urgent(&self) -> bool {
        self.stop || !self.queue.is_empty() || self.lyrics
    }
    pub fn active(&self, now: u64) -> bool {
        self.requested != 0 && now.saturating_sub(self.requested) <= LEASE
    }
    pub fn fresh(&self, target: &Target, now: u64) -> Option<&Record> {
        self.latest.as_ref().filter(|m| {
            !self.stop
                && target.valid()
                && m.target == *target
                && now.saturating_sub(self.latest_at) <= LEASE
        })
    }
    pub fn accept(&mut self, action: Action, target: Target, now: u64) -> Option<Request> {
        let row = self.fresh(&target, now)?;
        if !row.caps.supports(action) {
            return None;
        }
        match action {
            Action::Seek(seconds)
                if !seconds.is_finite()
                    || seconds < 0.
                    || !row.timeline.known
                    || row.timeline.duration <= 0.
                    || seconds > row.timeline.duration =>
            {
                return None;
            }
            Action::Repeat(mode) if !(0..=2).contains(&mode) => return None,
            Action::Playing(_) => self
                .queue
                .retain(|r| !matches!(r.action, Action::Playing(_))),
            Action::Seek(_) | Action::Repeat(_) => self.queue.retain(|r| {
                r.target != target
                    || std::mem::discriminant(&r.action) != std::mem::discriminant(&action)
            }),
            _ => {}
        }
        if self.queue.len() >= 32 {
            return None;
        }
        self.revision = self.revision.wrapping_add(1);
        let request = Request {
            action,
            target,
            at: now,
            revision: self.revision,
        };
        if matches!(action, Action::Playing(_)) {
            self.fast_until = now.saturating_add(FAST);
            self.intent = Some(request.clone());
        }
        self.requested = now;
        self.queue.push_back(request.clone());
        Some(request)
    }
    pub fn current(&self, request: &Request, now: u64) -> bool {
        !self.stop
            && (!matches!(request.action, Action::Playing(_))
                || self.intent.as_ref().is_some_and(|i| {
                    i.revision == request.revision
                        && i.target == request.target
                        && i.action == request.action
                        && now.saturating_sub(i.at) < 2500
                }))
    }
    pub fn publish(&mut self, next: Option<Record>, now: u64, issued: u64) -> bool {
        // A read started before a rapid reversal cannot acknowledge the
        // newer request, even when the old observation happens to match.
        if let Some(i) = self.intent.as_ref() {
            if now.saturating_sub(i.at) >= 2500
                || next.as_ref().is_none_or(|m| {
                    m.target != i.target
                        || (issued == i.revision && i.action == Action::Playing(m.playing))
                })
            {
                self.intent = None;
            }
        }
        let changed = matches!((&self.latest,&next),(Some(a),Some(b)) if a.playing!=b.playing);
        self.latest = next;
        self.latest_at = now;
        changed
    }
    pub fn snapshot(&self, now: u64, advance: bool) -> Option<Record> {
        if self.stop || now.saturating_sub(self.latest_at) > LEASE {
            return None;
        }
        let mut row = self.latest.clone()?;
        if let Some(i) = self.intent.as_ref() {
            if self.current(i, now) && row.target == i.target {
                if let Action::Playing(play) = i.action {
                    row.playing = play;
                }
            }
        }
        let t = &mut row.timeline;
        if advance && row.playing && t.known {
            t.position = (t.position
                + now.saturating_sub(self.latest_at) as f64 * row.rate / 1000.)
                .min(if t.duration > 0. { t.duration } else { WEEK });
        }
        Some(row)
    }
    pub fn passive(&self, now: u64) -> Option<Record> {
        let mut row = self.netease.clone()?;
        if self.stop || now.saturating_sub(row.at) > 2000 {
            return None;
        }
        let t = &mut row.timeline;
        if row.playing {
            t.position += now.saturating_sub(row.at) as f64 * row.rate / 1000.;
            if t.position > t.duration + 0.25 {
                return None;
            }
            t.position = t.position.min(t.duration);
        }
        Some(row)
    }
}

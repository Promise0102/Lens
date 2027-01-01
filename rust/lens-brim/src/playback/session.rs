//! Event parsing and snapshot assembly adapted from BrimDeck.Core/NeteaseLog.cs
//! (Apache-2.0). Keep only the recognized playback properties. Neither input
//! lines nor resource addresses are retained in the session.
use super::*;
use regex::Regex;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, LazyLock},
};

static HEADER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\[([0-9]+):[0-9]+:[0-9]{4}/[0-9]{6}:([0-9]+):").unwrap());

// The original TimeSpan snapshots truncate fractions smaller than 100 ns
// each time a reported position or elapsed position becomes an anchor.
fn timespan(seconds: f64) -> f64 {
    (seconds * 10_000_000.).trunc() / 10_000_000.
}

#[derive(Default, Clone)]
pub(super) struct Event {
    pub kind: u32,
    pub tick: i64,
    pub id: String,
    pub play: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub artwork: String,
    pub seconds: Option<f64>,
    pub duration: f64,
    pub paused: bool,
}

fn text(value: &Value) -> String {
    let text = value.as_str().unwrap_or("");
    if text.len() <= 4096 {
        return text.to_owned();
    }
    let mut units = 0;
    text.chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= 4096
        })
        .collect()
}

fn id(value: &Value) -> String {
    let value = match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => return String::new(),
    };
    if value.encode_utf16().count() > 128 {
        String::new()
    } else {
        value
    }
}

fn depth_ok(value: &Value, left: usize) -> bool {
    match value {
        Value::Array(items) => left > 0 && items.iter().all(|item| depth_ok(item, left - 1)),
        Value::Object(map) => left > 0 && map.values().all(|item| depth_ok(item, left - 1)),
        _ => true,
    }
}

impl Event {
    /// A previous process generation can supply track metadata for restoration,
    /// but never a position, pause, control event or current playback state.
    pub fn parse(line: &str, pid: u32, first: i64, now: i64) -> Option<(Self, bool)> {
        if (!line.contains("【playing】") && !line.contains("exitApp"))
            || line.encode_utf16().count() > 1_048_576
        {
            return None;
        }
        let header = HEADER.captures(line)?;
        let tick = header[2].parse::<i64>().ok()?;
        let current = header[1].parse::<u32>().ok() == Some(pid) && tick >= first && tick <= now;
        let mut event = Self {
            tick,
            ..Self::default()
        };
        let Some((_, payload)) = line.split_once("【playing】,") else {
            if !current {
                return None;
            }
            let app: Value = serde_json::from_str(line.split_once("【app】,")?.1).ok()?;
            event.kind = EXIT;
            return (app["actionId"] == "exitApp").then_some((event, true));
        };
        let name = payload.strip_prefix('"')?.split_once('"')?.0;
        event.kind = match name {
            "playOneTrackInPlayingList" | "nativePlay" | "setPlaying" => TRACK,
            _ if !current => return None,
            "native播放资源load完成，开始播放" => LOADED,
            "native播放state" | "resume" => PLAY,
            "pause" => PAUSE,
            "setPlayingPosition" | "loadingSeek" => POSITION,
            "appRestore，播放信息恢复" => RESTORE,
            "PlayerBuffering" => BUFFERING,
            "PlayerBufferingEnd" => BUFFERED,
            "stop playId=" | "onPlayEnd handle reason" => END,
            _ => return None,
        };
        let values: Value = serde_json::from_str(&format!("[{payload}]")).ok()?;
        if !depth_ok(&values, 32) {
            return None;
        }
        let arg = &values[1];
        match event.kind {
            TRACK => {
                let track = &arg["track"];
                event.id = id(&track["id"]);
                event.title = text(&track["name"]);
                if event.id.is_empty() || event.title.is_empty() {
                    return None;
                }
                event.artist = track["artists"]
                    .as_array()
                    .map(|items| {
                        items
                            .iter()
                            .take(30)
                            .map(|row| text(&row["name"]))
                            .collect::<Vec<_>>()
                            .join(" / ")
                    })
                    .unwrap_or_default();
                let album = &track["album"];
                event.album = text(&album["name"]);
                event.artwork =
                    crate::provider::artwork(&text(&album["picUrl"])).unwrap_or_default();
                event.duration = track["duration"]
                    .as_f64()
                    .filter(|v| *v > 0. && *v <= 604_800_000.)
                    .unwrap_or_default()
                    / 1000.;
            }
            LOADED => event.id = id(&arg["songId"]),
            POSITION => {
                event.seconds = Some(arg.as_f64().filter(|v| (0.0..=604800.0).contains(v))?)
            }
            RESTORE => {
                event.id = id(&arg["id"]);
                event.seconds = arg["current"].as_f64();
                event.paused = arg["pause"] == true;
            }
            END if name == "onPlayEnd handle reason" => {
                if arg["reason"] == "call" {
                    return None;
                }
                event.play = text(&arg["playId"]);
                event.id = id(&arg["songId"]);
            }
            _ => {
                let play = if name == "native播放state" {
                    event.kind = match arg.as_f64()? {
                        1.0 => PLAY,
                        2.0 => PAUSE,
                        _ => return None,
                    };
                    &values[2]
                } else {
                    arg
                };
                event.play = play.as_str().unwrap_or("").to_owned();
                event.id = event.play.split('_').next().unwrap_or("").to_owned();
            }
        }
        Some((event, current))
    }
}

#[derive(Default)]
pub(super) struct Cache {
    entries: HashMap<String, Arc<Event>>,
    order: VecDeque<String>,
}
impl Cache {
    pub fn remember(&mut self, event: &Event) {
        if event.kind != TRACK || event.id.is_empty() {
            return;
        }
        if !self.entries.contains_key(&event.id) {
            self.order.push_back(event.id.clone());
        }
        self.entries
            .insert(event.id.clone(), Arc::new(event.clone()));
        if self.order.len() > 200
            && let Some(key) = self.order.pop_front()
        {
            self.entries.remove(&key);
        }
    }
}

#[derive(Clone)]
pub(super) struct Track {
    pub item: Arc<Event>,
    pub reported: f64,
    pub position_at: i64,
    pub state: u32,
    pub rate: f64,
    pub known: bool,
    pub pending: bool,
}
impl Track {
    pub fn position(&self, now: i64) -> f64 {
        if !self.known {
            return 0.;
        }
        timespan(crate::lens_brim_position(
            self.item.duration,
            self.reported,
            now.saturating_sub(self.position_at) as f64 / 1000.,
            self.rate,
            self.state == PLAYING,
        ))
    }
}

#[derive(Clone)]
pub(super) struct State {
    pub track: Option<Track>,
    pub play: String,
    pub retired: String,
    pub exited: bool,
    pub buffering: bool,
    pub last_tick: i64,
    pub restored_id: String,
    pub restored: Option<f64>,
    pub restored_paused: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            track: None,
            play: String::new(),
            retired: String::new(),
            exited: false,
            buffering: false,
            last_tick: -1,
            restored_id: String::new(),
            restored: None,
            restored_paused: false,
        }
    }
}

impl State {
    pub fn apply(&mut self, event: Event, now: i64, cache: &Cache) {
        let track = self.track.as_ref();
        let same = track.is_some_and(|value| value.item.id == event.id);
        let cached = if event.kind == RESTORE {
            cache.entries.get(&event.id)
        } else {
            None
        };
        let duration = match (event.kind, same, cached) {
            (TRACK, _, _) => event.duration,
            (_, false, Some(found)) => found.duration,
            _ => track.map_or(0., |value| value.item.duration),
        };
        let mut step = Step {
            tick: event.tick,
            last_tick: self.last_tick,
            now_tick: now,
            kind: event.kind,
            duration,
            seconds: event.seconds.unwrap_or(f64::NAN),
            restored: self.restored.unwrap_or(f64::NAN),
            rate: track.map_or(1., |item| item.rate),
            state: track.map_or(UNKNOWN, |item| item.state),
            exited: self.exited,
            has_track: track.is_some(),
            has_id: !event.id.is_empty(),
            same_song: same,
            has_play: !event.play.is_empty(),
            retired_play: event.play == self.retired,
            other_play: !self.play.is_empty() && event.play != self.play,
            has_cache: cached.is_some(),
            restoring: self.restored_id == event.id,
            restored_paused: self.restored_paused,
            paused: event.paused,
            buffering: self.buffering,
            known: track.is_some_and(|item| item.known),
            pending: track.is_some_and(|item| item.pending),
            ..Step::default()
        };
        step.advance();
        if step.action == Action::Ignore {
            return;
        }
        self.last_tick = event.tick;
        self.buffering = step.buffering;
        if step.save_restore {
            self.restored_id = event.id.clone();
            self.restored = event.seconds;
            self.restored_paused = event.paused;
        }
        match step.action {
            Action::Ignore | Action::Observe => return,
            Action::Close | Action::Clear => {
                self.track = None;
                self.play.clear();
                self.exited = step.action == Action::Close;
                return;
            }
            Action::Replace | Action::RestoreCached => {
                let item = if step.action == Action::Replace {
                    if !self.play.is_empty() {
                        self.retired = std::mem::take(&mut self.play);
                    }
                    cache
                        .entries
                        .get(&event.id)
                        .cloned()
                        .unwrap_or_else(|| Arc::new(event.clone()))
                } else {
                    let Some(found) = cached else { return };
                    found.clone()
                };
                self.play.clear();
                self.restored_id.clear();
                self.restored = None;
                self.track = Some(Track {
                    item,
                    reported: 0.,
                    position_at: event.tick,
                    state: UNKNOWN,
                    rate: 1.,
                    known: false,
                    pending: true,
                });
            }
            Action::Update => {}
        }
        if step.clear_play {
            self.play.clear();
        } else if step.bind_play {
            self.play = event.play;
        }
        if let Some(track) = self.track.as_mut() {
            track.reported = if step.anchor {
                track.position(event.tick)
            } else {
                timespan(step.seconds)
            };
            track.position_at = event.tick;
            track.rate = step.rate;
            track.state = step.state;
            track.known = step.known;
            track.pending = step.pending;
        }
    }

    pub fn invalidate(&mut self) {
        if let Some(track) = self.track.as_mut()
            && track.known
        {
            track.known = false;
            track.pending = true;
            track.state = UNKNOWN;
        }
    }

    pub fn active(&self) -> bool {
        self.buffering
            || self
                .track
                .as_ref()
                .is_some_and(|track| matches!(track.state, PLAYING | UNKNOWN))
    }

    pub fn snapshot(&self, now: i64, pid: u32, controls: bool) -> Value {
        let Some(track) = &self.track else {
            return json!({});
        };
        let item = &track.item;
        if item.title.is_empty() || track.state == STOPPED {
            return json!({});
        }
        let ms = |value: f64| (value * 1000.).round_ties_even() as i64;
        let position = if track.known && item.duration > 0. {
            ms(track.position(now))
        } else {
            -1
        };
        json!({"pid":pid,"controls":controls,"artwork":item.artwork,
            "title":item.title,"artist":item.artist,"album":item.album,
            "songId":format!("netease:{}",item.id),"durationMs":ms(item.duration),"positionMs":position,
            "playing":track.state==PLAYING && track.rate!=0.,"buffering":self.buffering})
    }
}

pub fn fixture() -> bool {
    let mut cache = Cache::default();
    let mut session = State::default();
    for text in [
        r#"[10:2:0101/000000:100:]【playing】,"nativePlay",{"track":{"id":100,"name":"Test","artists":[{"name":"Row"}],"duration":5000}}"#,
        r#"[10:2:0101/000000:200:]【playing】,"native播放资源load完成，开始播放",{"songId":100}"#,
        r#"[10:2:0101/000000:400:]【playing】,"setPlayingPosition",1.5"#,
        r#"[10:2:0101/000000:800:]【playing】,"pause","100_A""#,
    ] {
        let Some((event, true)) = Event::parse(text, 10, 0, 900) else {
            return false;
        };
        cache.remember(&event);
        session.apply(event, 900, &cache);
    }
    let snap = session.snapshot(900, 0, false);
    if snap["positionMs"] != 1900 || snap["playing"] != false || snap["songId"] != "netease:100" {
        return false;
    }
    cache.remember(&Event {
        kind: TRACK,
        id: "100".into(),
        title: "Test".into(),
        duration: 5.,
        artwork: "https://p1.music.126.net/test.jpg".into(),
        ..Event::default()
    });
    let mut session = State::default();
    session.apply(
        Event {
            kind: RESTORE,
            tick: 1100,
            id: "100".into(),
            seconds: Some(2.),
            ..Event::default()
        },
        1600,
        &cache,
    );
    if session.snapshot(1600, 0, false)["positionMs"] != 2500 {
        return false;
    }
    session.apply(
        Event {
            kind: BUFFERING,
            tick: 1600,
            ..Event::default()
        },
        1600,
        &cache,
    );
    let frozen = session.snapshot(6600, 11, false);
    if frozen["buffering"] != true
        || frozen["pid"] != 11
        || frozen["artwork"] != "https://p1.music.126.net/test.jpg"
        || frozen["positionMs"] != 2500
    {
        return false;
    }
    session.apply(
        Event {
            kind: BUFFERED,
            tick: 1800,
            ..Event::default()
        },
        1800,
        &cache,
    );
    session.snapshot(2300, 0, false)["positionMs"] == 3000
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restores_metadata_and_freezes_buffering() {
        assert!(fixture());
    }
    #[test]
    fn reject_stale_or_unrecognized_events_but_keep_prior_track_metadata() {
        let position = r#"[10:2:0101/000000:100:]【playing】,"setPlayingPosition",2.0"#;
        assert!(Event::parse(position, 11, 0, 200).is_none());
        assert!(Event::parse(position, 10, 101, 200).is_none());
        assert!(Event::parse(position, 10, 0, 99).is_none());
        let track =
            r#"[10:2:0101/000000:100:]【playing】,"setPlaying",{"track":{"id":1,"name":"Test"}}"#;
        assert!(!Event::parse(track, 11, 0, 200).unwrap().1);
        let exit = r#"[10:2:0101/000000:100:]【app】,{"actionId":"exitApp"}"#;
        assert!(Event::parse(exit, 10, 0, 200).is_some());
        assert!(Event::parse(exit, 11, 0, 200).is_none());
    }
}

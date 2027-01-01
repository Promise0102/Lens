//! Adapted from BrimDeck.Core/Lyrics.cs (MoFeng2223/BrimDeck, Apache-2.0).
//! Keep UTF-16 lengths on the managed boundary and UTF-8 in rendered fragments.
use regex::{Captures, Regex};
use serde_json::{Value, json};
use std::{collections::HashSet, sync::LazyLock};

static OFFSET: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\[offset:([+-]?[0-9]+)\]").unwrap());
static STAMP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[([0-9]{1,3}):([0-9]{2})(?:[.:]([0-9]{1,3}))?\]").unwrap());
static WORD_TAG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<([0-9]{1,3}):([0-9]{2})(?:[.:]([0-9]{1,3}))?>").unwrap());
static YRC: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\([0-9]{1,10},[0-9]{1,10},-?[0-9]{1,10}\)").unwrap());
static CREDIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\A[^:：]{1,16}[:：]").unwrap());

const MAX_UNITS: usize = 262144;
const MAX_WORDS: usize = 16000;
const MAX_ROWS: usize = 2000;

#[derive(Clone, Debug)]
struct Word {
    time: f64,
    count: usize,
    duration: f64,
}

#[derive(Clone, Debug, Default)]
struct Line {
    seconds: f64,
    text: String,
    words: Option<Vec<Word>>,
    translation: String,
}

#[derive(Default, Debug)]
pub struct Lyrics {
    lines: Vec<Line>,
    instrumental: bool,
}

fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

fn stamp(parts: &Captures<'_>) -> f64 {
    let minutes = parts[1].parse::<u32>().unwrap_or_default();
    let seconds = parts[2].parse::<u32>().unwrap_or_default();
    let frac = parts.get(3).map_or(0.0, |part| {
        let value = part.as_str();
        value.parse::<f64>().unwrap_or_default() / 10u32.pow(value.len() as u32) as f64
    });
    f64::from(minutes * 60 + seconds) + frac
}

fn milliseconds(value: &str) -> Option<f64> {
    if !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(value.parse::<i64>().ok()? as f64 / 1000.0)
}

fn credit(row: &str, offset: f64) -> Option<Line> {
    if !row.trim_start().starts_with('{') {
        return None;
    }
    let object = serde_json::from_str::<Value>(row).ok()?;
    let when = object.get("t")?.as_f64()?;
    let text = object
        .get("c")?
        .as_array()?
        .iter()
        .filter_map(|part| part.get("tx")?.as_str())
        .collect::<String>();
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    Some(Line {
        seconds: (when / 1000.0 + offset).max(0.0),
        text: text.to_owned(),
        ..Line::default()
    })
}

fn instrumental_notice(lines: &[Line]) -> bool {
    let mut seen = false;
    for text in lines
        .iter()
        .map(|line| line.text.trim())
        .filter(|s| !s.is_empty())
    {
        if text.contains("纯音乐") && text.contains("欣赏") {
            seen = true;
        } else if !CREDIT.is_match(text) {
            return false;
        }
    }
    seen
}

fn word_tags(seed: &str, offset: f64) -> Option<(String, Option<Vec<Word>>)> {
    let mut tags = WORD_TAG.captures_iter(seed).peekable();
    let Some(first) = tags.peek() else {
        return Some((seed.trim().to_owned(), None));
    };
    let mut text = seed[..first.get(0)?.start()].to_owned();
    let mut lead = units(&text);
    let mut words: Vec<Word> = Vec::new();
    while let Some(tag) = tags.next() {
        let end = tags
            .peek()
            .and_then(|item| item.get(0))
            .map_or(seed.len(), |item| item.start());
        let fragment = &seed[tag.get(0)?.end()..end];
        let time = (stamp(&tag) + offset).max(0.0);
        if fragment.is_empty() {
            if let Some(last) = words.last_mut() {
                if last.duration <= 0.0 && time > last.time {
                    last.duration = time - last.time;
                }
            }
        } else {
            if words.len() == MAX_WORDS {
                return None;
            }
            words.push(Word {
                time,
                count: units(fragment) + lead,
                duration: 0.0,
            });
            text.push_str(fragment);
            lead = 0;
        }
    }
    let trimmed = text.trim_start();
    let lead = units(&text[..text.len() - trimmed.len()]);
    let display = trimmed.trim_end();
    let trail = units(&trimmed[display.len()..]);
    if let Some(first) = words.first_mut() {
        first.count = first.count.saturating_sub(lead);
    }
    if let Some(last) = words.last_mut() {
        last.count = last.count.saturating_sub(trail);
    }
    Some((display.to_owned(), (!words.is_empty()).then_some(words)))
}

fn yrc_row(row: &str, offset: f64) -> Option<Line> {
    let row = row.trim();
    let (header, mut tail) = row.strip_prefix('[')?.split_once(']')?;
    let Some((start, _)) = header.split_once(',') else {
        let seconds = (stamp(&STAMP.captures(row)?) + offset).max(0.0);
        return Some(Line {
            seconds,
            text: tail.trim().to_owned(),
            ..Line::default()
        });
    };
    let seconds = (milliseconds(start)? + offset).max(0.0);
    let mut words = Vec::new();
    let mut text = String::new();
    while let Some((fields, rest)) = tail.strip_prefix('(').and_then(|row| row.split_once(')')) {
        let mut fields = fields.split(',');
        let Some(at) = fields.next().and_then(milliseconds) else {
            break;
        };
        let Some(duration) = fields.next() else { break };
        let next = YRC.find(rest).map_or(rest.len(), |next| next.start());
        let fragment = &rest[..next];
        tail = &rest[next..];
        if fragment.is_empty() {
            continue;
        }
        if words.len() == MAX_WORDS {
            return None;
        }
        words.push(Word {
            time: (at + offset).max(0.0),
            count: units(fragment),
            duration: milliseconds(duration).unwrap_or(0.0),
        });
        text.push_str(fragment);
    }
    let trimmed = text.trim_end_matches([' ', '\t']);
    if trimmed.is_empty() {
        return None;
    }
    let last = words.last_mut()?;
    last.count = last.count.saturating_sub(text.len() - trimmed.len());
    text.truncate(trimmed.len());
    Some(Line {
        seconds,
        text,
        words: Some(words),
        translation: String::new(),
    })
}

impl Lyrics {
    fn parse(text: &str, yrc: bool) -> Self {
        let mut result = Self::default();
        if units(text) > 2 * 1024 * 1024 {
            return Self::default();
        }
        let offset = OFFSET
            .captures(text)
            .and_then(|c| c[1].parse::<f64>().ok())
            .filter(|n| n.is_finite())
            .unwrap_or_default()
            / 1000.0;
        let mut total_chars = 0;
        let mut total_words = 0;
        for row in text.split('\n') {
            if let Some(line) = credit(row, offset) {
                result.lines.push(line);
            } else if yrc {
                if let Some(line) = yrc_row(row, offset) {
                    result.lines.push(line);
                }
            } else {
                let tags = STAMP
                    .captures_iter(row)
                    .take(MAX_ROWS + 1)
                    .collect::<Vec<_>>();
                let Some(last) = tags.last() else {
                    continue;
                };
                if tags.len() > MAX_ROWS {
                    return Self::default();
                }
                let Some((label, words)) = word_tags(&row[last.get(0).unwrap().end()..], offset)
                else {
                    return Self::default();
                };
                // Count repeated timestamps before cloning their shared text.
                total_chars += units(&label) * tags.len();
                total_words += words.as_ref().map_or(0, Vec::len) * tags.len();
                if total_chars > MAX_UNITS || total_words > MAX_WORDS {
                    return Self::default();
                }
                for tag in tags {
                    result.lines.push(Line {
                        seconds: (stamp(&tag) + offset).max(0.0),
                        text: label.clone(),
                        words: words.clone(),
                        translation: String::new(),
                    });
                }
            }
            if result.lines.len() > MAX_ROWS {
                return Self::default();
            }
        }
        for line in &mut result.lines {
            if matches!(
                line.text.trim(),
                "暂无歌词" | "无歌词" | "没有歌词" | "暂无滚动歌词" | "歌词加载中" | "正在加载歌词"
            ) {
                line.text.clear();
                line.words = None;
            }
        }
        if result.lines.iter().all(|row| row.text.trim().is_empty()) {
            result.lines.clear();
            return result;
        }
        if instrumental_notice(&result.lines) {
            result.lines.clear();
            result.instrumental = true;
            return result;
        }
        result.lines.sort_by(|a, b| a.seconds.total_cmp(&b.seconds));
        let mut seen = HashSet::new();
        result.lines.retain(|line| {
            seen.insert((
                line.seconds.to_bits(),
                line.text.clone(),
                line.words.as_ref().map(|items| {
                    items
                        .iter()
                        .map(|w| (w.time.to_bits(), w.count, w.duration.to_bits()))
                        .collect::<Vec<_>>()
                }),
            ))
        });
        result.lines.reverse();
        let mut next = None;
        result.lines.retain(|line| {
            if line.text.trim().is_empty() {
                next.is_none_or(|start: f64| start - line.seconds >= 5.0)
            } else {
                next = Some(line.seconds);
                true
            }
        });
        result.lines.reverse();
        result
    }

    fn translated(mut self, translation: &str) -> Self {
        if translation.trim().is_empty() || self.lines.is_empty() {
            return self;
        }
        let rows = Self::parse(translation, false).lines;
        let mut index = 0;
        let mut best = f64::INFINITY;
        for row in rows {
            if row.text.is_empty() || row.text == "//" {
                continue;
            }
            while index + 1 < self.lines.len()
                && (self.lines[index + 1].seconds - row.seconds).abs()
                    <= (self.lines[index].seconds - row.seconds).abs()
            {
                index += 1;
                best = f64::INFINITY;
            }
            let target = &mut self.lines[index];
            let distance = (target.seconds - row.seconds).abs();
            if distance <= 0.6
                && distance < best
                && !target.text.is_empty()
                && target.text != row.text
            {
                best = distance;
                target.translation = row.text;
            }
        }
        self
    }

    pub fn local(text: &str) -> Value {
        let text = text.trim_start_matches('\u{feff}');
        Self::parse(text, YRC.is_match(text)).encode()
    }

    // Parse, choose timings, align translations and encode in one operation.
    // Null alone signals "no matching data" to the provider's fallback loop.
    pub fn provider(data: &Value) -> Value {
        if data["pureMusic"] == true {
            return Self {
                instrumental: true,
                ..Self::default()
            }
            .encode();
        }
        let text = |key: &str| data[key]["lyric"].as_str().unwrap_or("");
        let timed = match text("yrc") {
            "" => text("klyric"),
            value => value,
        };
        for (input, yrc) in [(timed, true), (text("lrc"), false)] {
            if input.is_empty() {
                continue;
            }
            let lyrics = Self::parse(input, yrc);
            if lyrics.instrumental || !lyrics.lines.is_empty() {
                return lyrics.translated(text("tlyric")).encode();
            }
        }
        Value::Null
    }

    fn encode(self) -> Value {
        if (!self.instrumental && self.lines.is_empty())
            || self.lines.len() > MAX_ROWS
            || self
                .lines
                .iter()
                .map(|line| units(&line.text) + units(&line.translation))
                .sum::<usize>()
                > MAX_UNITS
            || self
                .lines
                .iter()
                .map(|line| line.words.as_ref().map_or(0, Vec::len))
                .sum::<usize>()
                > MAX_WORDS
        {
            return json!({});
        }
        let mut lines = Vec::new();
        for group in self.lines.chunk_by(|a, b| ms(a.seconds) == ms(b.seconds)) {
            let line = combine(group);
            let Some(time) = ms(line.seconds) else {
                return json!({});
            };
            let Some(words) = fragments(&line) else {
                return json!({});
            };
            lines.push(
                json!({"ms":time,"text":line.text,"translation":line.translation,"words":words}),
            );
        }
        json!({"instrumental":self.instrumental,"lines":lines})
    }
}

fn ms(seconds: f64) -> Option<i64> {
    let value = (seconds * 1000.0).round_ties_even();
    (value.is_finite() && value >= i64::MIN as f64 && value < i64::MAX as f64)
        .then_some(value as i64)
}

fn combine(group: &[Line]) -> Line {
    if group.len() == 1 {
        return group[0].clone();
    }
    let mut seen = HashSet::new();
    let mut plain = Vec::new();
    let mut timed = Vec::new();
    for row in group {
        if let Some(word) = row.words.as_ref().and_then(|words| words.first()) {
            if seen.insert((&row.text, Some(word.time.to_bits()))) {
                timed.push(row);
            }
        } else if !row.text.is_empty() && seen.insert((&row.text, None)) {
            plain.push(row.text.as_str());
        }
    }
    if timed.is_empty() {
        return Line {
            text: plain.join(" · "),
            ..group[0].clone()
        };
    }
    let text: String = timed.iter().map(|row| row.text.as_str()).collect();
    let translation = group
        .iter()
        .map(|row| row.translation.as_str())
        .find(|s| !s.is_empty())
        .or_else(|| plain.into_iter().find(|s| *s != text))
        .unwrap_or_default()
        .to_owned();
    let words = timed
        .iter()
        .flat_map(|row| row.words.iter().flatten().cloned())
        .collect();
    Line {
        seconds: timed[0].seconds,
        text,
        translation,
        words: Some(words),
    }
}

fn fragments(line: &Line) -> Option<Vec<Value>> {
    let Some(words) = &line.words else {
        return Some(Vec::new());
    };
    let mut previous = line.seconds;
    for word in words {
        if word.time < previous {
            return Some(Vec::new());
        }
        previous = word.time;
    }
    let text = line.text.encode_utf16().collect::<Vec<_>>();
    let mut offset = 0;
    let mut fragments = Vec::new();
    for word in words {
        let count = word.count.min(text.len() - offset);
        if count == 0 {
            continue;
        }
        let part = String::from_utf16_lossy(&text[offset..offset + count]);
        fragments.push(json!({"ms":ms(word.time)?,"durationMs":ms(word.duration)?,"text":part}));
        offset += count;
    }
    Some(fragments)
}

// Offline diagnostic endpoint shared by Brim's integration check and cargo test.
pub fn check() -> bool {
    let empty = Lyrics::parse("[00:00]暂无歌词\n[00:02]测试行", false);
    if empty.lines.len() != 1
        || empty.lines[0].seconds != 2.0
        || empty.lines[0].text != "测试行"
        || !Lyrics::parse("[00:00]纯音乐，请欣赏", false).instrumental
    {
        return false;
    }
    let local =
        Lyrics::local("[offset:50]\n[00:01]<00:01>甲<00:01.5>乙<00:02>\n[00:02]\n[00:03]丙");
    let pieces = Lyrics::local(
        "[1000,2000](1000,500,0)甲\n[1000,2000](1500,500,0)乙\n[00:01]A B\n[00:03]示例\n[00:03]sample",
    );
    let rows = &pieces["lines"];
    local["lines"].as_array().is_some_and(|v| v.len() == 2)
        && local["lines"][0]["ms"] == 1050
        && local["lines"][0]["words"][1]["durationMs"] == 500
        && rows.as_array().is_some_and(|v| v.len() == 2)
        && rows[0]["text"] == "甲乙"
        && rows[0]["words"].as_array().is_some_and(|v| v.len() == 2)
        && rows[0]["translation"] == "A B"
        && rows[1]["text"] == "示例 · sample"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brim_checks() {
        assert!(check());
    }

    #[test]
    fn provider_selects_timings_before_translation_and_falls_back_on_empty() {
        let mut payload = json!({
            "lrc": {"lyric":"[00:01]A"},
            "klyric": {"lyric":"[1000,400](1010,150,0)B"},
            "yrc": {"lyric":"[1000,400](1010,150,0)C"},
            "tlyric": {"lyric":"[00:01]T"}
        });
        let data = Lyrics::provider(&payload);
        assert_eq!(data["lines"][0]["text"], "C");
        assert_eq!(data["lines"][0]["translation"], "T");
        payload["yrc"] = Value::Null;
        assert_eq!(Lyrics::provider(&payload)["lines"][0]["text"], "B");
        payload["yrc"]["lyric"] = json!("invalid");
        assert_eq!(Lyrics::provider(&payload)["lines"][0]["text"], "A");
        payload["pureMusic"] = json!(true);
        assert_eq!(
            Lyrics::provider(&payload),
            json!({"instrumental":true,"lines":[]})
        );
        assert_eq!(Lyrics::provider(&json!({"lrc": {}})), Value::Null);
    }

    #[test]
    fn word_tags_preserve_prefix_surrogate_pairs_and_end_timestamp() {
        let result = Lyrics::local("[00:01] A<00:01.1>🐱<00:02>乙<00:03>");
        let line = &result["lines"][0];
        assert_eq!(line["text"], "A🐱乙");
        assert_eq!(line["words"][0]["text"], "A🐱");
        assert_eq!(line["words"][1]["durationMs"], 1000);
    }

    #[test]
    fn translation_uses_nearest_row_and_respects_tolerance() {
        let lyrics = Lyrics::parse("[00:01]A\n[00:02]B\n[00:05]C", false)
            .translated("[00:01.5]X\n[00:01.7]Y\n[00:06]Z")
            .encode();
        assert_eq!(lyrics["lines"][0]["translation"], "");
        assert_eq!(lyrics["lines"][1]["translation"], "Y");
        assert_eq!(lyrics["lines"][2]["translation"], "");
    }

    #[test]
    fn invalid_or_unsorted_timing_never_invents_word_boundaries() {
        let data = Lyrics::local("[1000,2200](1150,500,0)one(1050,100,0)two");
        assert_eq!(data["lines"][0]["words"], json!([]));
        assert_eq!(Lyrics::local("[00:01]无歌词"), json!({}));
        assert_eq!(
            Lyrics::local(&format!("{}text", "[00:01]".repeat(2001))),
            json!({})
        );
    }
}

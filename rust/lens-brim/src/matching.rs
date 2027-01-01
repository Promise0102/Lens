//! Recording selection from BrimDeck.Core/Lyrics.cs (Apache-2.0).
//! The caller provides metadata only. No network or player access here.
use regex::Regex;
use serde_json::Value;
use std::{collections::HashSet, sync::LazyLock};

static STRIP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[[\s\p{P}\p{S}]&&[\u0000-\uFFFF]]").unwrap());
static WORDLESS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)伴奏|纯音乐|instrumental|karaoke|off\s*vocal").unwrap());
static NOTE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\s*(?:\([^()]*\)|（[^（）]*）|\[[^\[\]]*\]|【[^【】]*】)\s*$").unwrap()
});
static FEATURED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\s+(?:feat\.?|ft\.|featuring)\s.*$").unwrap());
static VERSION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\s[-–—]\s.*(?:remaster|live|version|edit|mix|mono|stereo|acoustic|版|现场|重制)[^-–—]*$").unwrap()
});
static SPLIT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\s*(?:[/、,，&;；]|\s(?:feat\.?|ft\.|featuring)\s)\s*").unwrap()
});

#[cfg(windows)]
fn simplify(value: &str) -> String {
    use windows_sys::{
        Win32::Globalization::{LCMAP_SIMPLIFIED_CHINESE, LCMapStringEx},
        w,
    };

    if value.is_ascii() {
        return value.to_owned();
    }
    let source: Vec<_> = value.encode_utf16().chain([0]).collect();
    let mut destination = vec![0u16; source.len()];
    // Both buffers remain allocated during LCMapStringEx. The result count
    // includes the terminator because the UTF-16 source is NUL terminated.
    let count = unsafe {
        LCMapStringEx(
            w!("zh-CN"),
            LCMAP_SIMPLIFIED_CHINESE,
            source.as_ptr(),
            -1,
            destination.as_mut_ptr(),
            destination.len() as i32,
            std::ptr::null(),
            std::ptr::null(),
            0,
        )
    };
    if count > 0 {
        String::from_utf16_lossy(&destination[..count as usize - 1])
    } else {
        value.to_owned()
    }
}

#[cfg(not(windows))]
fn simplify(value: &str) -> String {
    value.to_owned()
}

fn normalized(value: &str) -> String {
    // .NET invariant casing does not expand one scalar into multiple letters.
    STRIP
        .replace_all(&simplify(value), "")
        .chars()
        .map(|ch| {
            let mut upper = ch.to_uppercase();
            let mapped = upper.next().unwrap_or(ch);
            if ch == '\u{131}' || upper.next().is_some() {
                ch
            } else {
                mapped
            }
        })
        .collect()
}

fn bare(title: &str) -> String {
    let mut title = title.trim();
    loop {
        let mut next = title;
        for suffix in [&*NOTE, &*FEATURED, &*VERSION] {
            if let Some(found) = suffix.find(next) {
                next = &next[..found.start()];
            }
        }
        next = next.trim();
        if next == title || next.is_empty() {
            return normalized(title);
        }
        title = next;
    }
}

fn names(artist: &str) -> HashSet<String> {
    SPLIT
        .split(artist)
        .map(normalized)
        .filter(|name| !name.is_empty())
        .collect()
}

fn id(value: &Value) -> Option<i64> {
    let number = if let Some(text) = value.as_str() {
        if !text.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        text.parse().ok()?
    } else {
        value.as_i64()?
    };
    (number > 0).then_some(number)
}

/// Rank exact titles first, then full artist matches, then the duration gap.
/// Retain the provider's order in a tie. Exclude an already attempted ID only
/// after the artist ambiguity check, including malformed IDs in that check.
pub fn rank(title: &str, artist: &str, seconds: f64, songs: &Value, skip: i64) -> Vec<i64> {
    let Some(songs) = songs.as_array() else {
        return vec![];
    };
    let expected = normalized(title);
    let bare_title = bare(title);
    let wordless = WORDLESS.is_match(title);
    let performers = names(artist);
    let mut matched_artist = None;
    let mut rows = Vec::new();
    for song in songs {
        let Some(their_id) = song.get("id") else {
            continue;
        };
        let gap = if seconds > 0.0 {
            (song["duration"].as_f64().unwrap_or(0.0) / 1000.0 - seconds).abs()
        } else {
            0.0
        };
        let found = song["name"].as_str().unwrap_or("");
        if gap > 2.0 || (!wordless && WORDLESS.is_match(found)) {
            continue;
        }
        let alternative = expected.is_empty() || expected != normalized(found);
        if alternative && (bare_title.is_empty() || bare_title != bare(found)) {
            continue;
        }
        let artists = song["artists"]
            .as_array()
            .map(|list| {
                list.iter()
                    .map(|item| item["name"].as_str().unwrap_or(""))
                    .collect::<Vec<_>>()
                    .join(" / ")
            })
            .unwrap_or_default();
        if artist.trim().is_empty() {
            let name = normalized(&artists);
            if matched_artist.as_ref().is_some_and(|other| other != &name) {
                return vec![];
            }
            matched_artist = Some(name);
        }
        let mut partial = false;
        if !performers.is_empty() {
            let others = names(&artists);
            let common = performers
                .iter()
                .filter(|name| {
                    others
                        .iter()
                        .any(|other| other.contains(name.as_str()) || name.contains(other.as_str()))
                })
                .count();
            if common == 0 {
                continue;
            }
            partial = common != performers.len();
        }
        if let Some(id) = id(their_id).filter(|number| *number != skip) {
            rows.push((alternative, partial, gap, id));
        }
    }
    rows.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.total_cmp(&b.2)));
    rows.into_iter().map(|row| row.3).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn exact_then_full_then_duration_then_input_order() {
        let songs = json!([
            {"name":"T (Live)","artists":[{"name":"A / B"}],"duration":9000,"id":1},
            {"name":"T","artists":[{"name":"A"}],"duration":9000,"id":2},
            {"name":"T","artists":[{"name":"B, A"}],"duration":10000,"id":"03"},
            {"name":"T","artists":[{"name":"A & B"}],"duration":9000,"id":5},
            {"name":"T","artists":[{"name":"A & B"}],"duration":9000,"id":4},
            {"name":"T (伴奏)","artists":[{"name":"A"}],"duration":9000,"id":6},
            {"name":"T","artists":[{"name":"A"}],"duration":11001,"id":7},
            {"name":"T","artists":[{"name":"B"}],"duration":9000,"id":8},
        ]);
        assert_eq!(rank("T", "A feat. B", 9.0, &songs, 8), [5, 4, 3, 2, 1]);
        assert!(rank("T", "", 9.0, &songs, 0).is_empty());
    }

    #[test]
    fn preserve_note_only_titles_and_ignore_invalid_ids() {
        assert_eq!(bare("(TEST)"), "TEST");
        assert_eq!(bare("A ft B"), "AFTB");
        assert_eq!(bare("A ft. B"), "A");
        assert_eq!(bare("A feat. X - Remaster 20 (test)"), "A");
        assert_eq!(
            rank(
                "A",
                "",
                0.0,
                &json!([
                    {"name":"A","id":"-1"},{"name":"A","id":"+1"},{"name":"A","id":1}
                ]),
                0
            ),
            [1]
        );
    }

    #[cfg(windows)]
    #[test]
    fn simplify_both_scripts_before_matching() {
        assert_eq!(normalized("測試"), normalized("测试"));
        assert_eq!(normalized("甲、貓"), normalized("甲猫"));
    }
}

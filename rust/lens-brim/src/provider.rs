//! Port of the existing BrimDeck metadata lookup and artwork cache
//! (Lyrics.cs and NeteaseSongDetails.cs, Apache-2.0). Only the shell's
//! opt-in lookup and cover operations reach the Windows transport.
use crate::{lyrics::Lyrics, matching};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, VecDeque},
    fmt::Write,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};
use url::{Position, Url};

pub const LIMIT: usize = 2 * 1024 * 1024;
const CAPACITY: usize = 200;
const ORIGIN: &str = "https://music.163.com";

pub struct Response {
    pub status: u32,
    pub location: Option<String>,
    pub body: Vec<u8>,
}

type Get<'a> = dyn FnMut(&str, Instant, bool) -> Option<Response> + 'a;

fn redirect(path: &str, location: &str) -> Option<String> {
    let next = Url::parse(ORIGIN)
        .ok()?
        .join(path)
        .ok()?
        .join(location)
        .ok()?;
    if next.scheme() != "https"
        || next.host_str() != Some("music.163.com")
        || next.port().is_some()
        || !next.username().is_empty()
        || next.password().is_some()
    {
        return None;
    }
    Some(next[Position::BeforePath..Position::AfterQuery].to_owned())
}

fn request(path: &str, end: Instant, detail: bool, send: &mut Get<'_>) -> Option<Value> {
    for attempt in 0..=1 {
        let deadline = end.min(Instant::now() + Duration::from_secs(8));
        let mut path = path.to_owned();
        for hops in 0..=2 {
            if Instant::now() >= deadline {
                break;
            }
            let Some(reply) = send(&path, deadline, detail) else {
                break;
            };
            match reply.status {
                300..=399 if !detail && hops < 2 => {
                    path = redirect(&path, reply.location.as_deref()?)?;
                }
                200..=299 if reply.body.len() <= LIMIT => {
                    let body = reply
                        .body
                        .strip_prefix(&[0xef, 0xbb, 0xbf])
                        .unwrap_or(&reply.body);
                    if let Ok(data) = serde_json::from_slice(body) {
                        return Some(data);
                    }
                    break;
                }
                408 | 500..=599 => break,
                _ => return None,
            }
        }
        let delay = Duration::from_millis(200);
        if detail || attempt != 0 || Instant::now() + delay >= end {
            break;
        }
        std::thread::sleep(delay);
    }
    None
}

fn escape(text: &str) -> String {
    let mut result = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                result.push(byte as char)
            }
            _ => {
                let _ = write!(result, "%{byte:02X}");
            }
        }
    }
    result
}

fn numeric(id: &str) -> Option<i64> {
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    id.parse::<i64>().ok().filter(|id| *id > 0)
}

fn by_id(id: i64, deadline: Instant, send: &mut Get<'_>) -> Option<Value> {
    let path = format!("/api/song/lyric?id={id}&lv=-1&kv=-1&tv=-1&yv=-1");
    let data = request(&path, deadline, false, send)?;
    let result = Lyrics::provider(&data);
    (!result.is_null()).then_some(result)
}

pub fn lookup(
    title: &str,
    artist: &str,
    id: &str,
    duration_ms: f64,
    send: &mut Get<'_>,
) -> Option<Value> {
    if title.encode_utf16().count() > 4096
        || artist.encode_utf16().count() > 4096
        || id.encode_utf16().count() > 160
    {
        return None;
    }
    let seconds = if duration_ms > 0. && duration_ms <= 604800000. {
        duration_ms / 1000.
    } else {
        0.
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    let exact = numeric(
        id.strip_prefix("netease:")
            .or_else(|| id.strip_prefix("cloudy:"))
            .unwrap_or(id),
    )
    .unwrap_or(0);
    if exact > 0
        && let Some(value) = by_id(exact, deadline, send)
    {
        return Some(value);
    }
    if title.trim().is_empty() || (artist.trim().is_empty() && seconds == 0.) {
        return None;
    }
    let words = format!("{title} {artist}");
    let path = format!(
        "/api/search/get/web?type=1&limit=8&s={}",
        escape(words.trim())
    );
    let reply = request(&path, deadline, false, send)?;
    matching::rank(title, artist, seconds, &reply["result"]["songs"], exact)
        .into_iter()
        .find_map(|id| by_id(id, deadline, send))
}

pub fn artwork(source: &str) -> Option<String> {
    if source.encode_utf16().count() > 4096 || source.contains(['\n', '\r', '\0', '\\']) {
        return None;
    }
    let url = Url::parse(source).ok()?;
    let host = url.host_str()?;
    if !matches!(url.scheme(), "http" | "https")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || !matches!(
            host,
            "p1.music.126.net" | "p2.music.126.net" | "p3.music.126.net" | "p4.music.126.net"
        )
    {
        return None;
    }
    let path = url.path();
    if !(2..=1025).contains(&path.len())
        || path.starts_with("//")
        || path.contains("..")
        || !path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-' | b'=' | b'.'))
        || !matches!(
            path.rsplit_once('.')?.1.to_ascii_lowercase().as_str(),
            "jpg" | "jpeg" | "png"
        )
    {
        return None;
    }
    Some(format!("https://{host}{path}"))
}

#[derive(Default)]
struct Cache {
    entries: HashMap<i64, String>,
    order: VecDeque<i64>,
    misses: HashMap<i64, Instant>,
    pending: HashMap<i64, Arc<OnceLock<Option<String>>>>,
}

#[derive(Default)]
pub struct Covers(Mutex<Cache>);

impl Covers {
    pub fn get(&self, song_id: &str, send: &mut Get<'_>) -> Option<String> {
        let raw = song_id.strip_prefix("netease:").unwrap_or(song_id);
        if raw.len() > 16 || raw.starts_with('0') {
            return None;
        }
        let id = numeric(raw)?;
        let pending = {
            let mut cache = self.0.lock().ok()?;
            if let Some(known) = cache.entries.get(&id) {
                return Some(known.clone());
            }
            if cache
                .misses
                .get(&id)
                .is_some_and(|until| *until > Instant::now())
            {
                return None;
            }
            Arc::clone(cache.pending.entry(id).or_default())
        };
        // No global lock is held during the HTTP exchange. A second request
        // for the same ID shares the single in-flight result.
        pending
            .get_or_init(|| {
                let path = format!("/api/song/detail?ids=[{id}]");
                let end = Instant::now() + Duration::from_secs(4);
                let found = request(&path, end, true, send).and_then(|doc| {
                    doc["songs"]
                        .as_array()?
                        .iter()
                        .filter(|item| item["id"].as_i64() == Some(id))
                        .find_map(|item| artwork(item["album"]["picUrl"].as_str()?))
                });
                let mut cache = self.0.lock().ok()?;
                cache.pending.remove(&id);
                if let Some(url) = &found {
                    cache.entries.insert(id, url.clone());
                    cache.misses.remove(&id);
                    cache.order.push_back(id);
                    if cache.order.len() > CAPACITY
                        && let Some(old) = cache.order.pop_front()
                    {
                        cache.entries.remove(&old);
                    }
                } else {
                    let now = Instant::now();
                    cache.misses.retain(|_, until| *until > now);
                    if cache.misses.len() >= CAPACITY {
                        cache.misses.clear();
                    }
                    cache.misses.insert(id, now + Duration::from_secs(120));
                }
                found
            })
            .clone()
    }
}

// The in-process diagnostic uses only these six synthetic responses and does
// not share a cache or transport with the running application.
pub fn fixture() -> bool {
    let covers = Covers::default();
    let mut paths = vec![];
    let mut fake = |path: &str, _deadline: Instant, _detail: bool| {
        paths.push(path.to_owned());
        let body = match path {
            "/api/song/lyric?id=100&lv=-1&kv=-1&tv=-1&yv=-1" => {
                json!({"yrc":{"lyric":"[900,800](900,300,0)甲(1200,500,0)乙"},"lrc":{"lyric":"[00:00]fallback"}})
            }
            "/api/song/lyric?id=101&lv=-1&kv=-1&tv=-1&yv=-1" => {
                json!({"lrc":{"lyric":"[00:00]暂无歌词\n[00:02]无歌词"}})
            }
            "/api/search/get/web?type=1&limit=8&s=Test%20Row" => {
                json!({"result":{"songs":[{"name":"Test","duration":8500,"artists":[{"name":"Row"}],"id":115},{"name":"Test","duration":5000,"artists":[{"name":"Row"}],"id":102}]}})
            }
            "/api/song/lyric?id=102&lv=-1&kv=-1&tv=-1&yv=-1" => {
                json!({"yrc":{"lyric":"[0,1000](0,1000,0)暂无歌词"},"lrc":{"lyric":"[00:03.125]found"}})
            }
            "/api/song/detail?ids=[100]" => {
                json!({"songs":[{"id":99,"album":{"picUrl":"https://p1.music.126.net/wrong.jpg"}},{"id":100,"album":{"picUrl":"http://p2.music.126.net/ok.png?drop=1"}}]})
            }
            "/api/song/detail?ids=[101]" => {
                json!({"songs":[{"id":101,"album":{"picUrl":"https://other.invalid/wrong.jpg"}}]})
            }
            _ => {
                return Some(Response {
                    status: 404,
                    body: vec![],
                    location: None,
                });
            }
        };
        Some(Response {
            status: 200,
            body: body.to_string().into_bytes(),
            location: None,
        })
    };
    let Some(exact) = lookup("Test", "Row", "netease:100", 5000., &mut fake) else {
        return false;
    };
    let Some(second) = lookup("Test", "Row", "netease:101", 5000., &mut fake) else {
        return false;
    };
    let artwork = covers.get("netease:100", &mut fake);
    exact["lines"][0]["text"] == "甲乙"
        && exact["lines"][0]["words"]
            .as_array()
            .is_some_and(|w| w.len() == 2)
        && second["lines"][0]["text"] == "found"
        && second["lines"][0]["ms"] == 3125
        && artwork.as_deref() == Some("https://p2.music.126.net/ok.png")
        && covers.get("100", &mut fake) == artwork
        && covers.get("101", &mut fake).is_none()
        && covers.get("101", &mut fake).is_none()
        && covers.get("qq:100", &mut fake).is_none()
        && paths.len() == 6
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn synthetic_lookup_ranking_translation_and_cover_cache() {
        assert!(fixture());
    }
    #[test]
    fn redirects_are_same_https_origin_and_limited() {
        for location in [
            "http://music.163.com/x",
            "//other.invalid/x",
            "https://user@music.163.com/x",
            "https://music.163.com:444/x",
        ] {
            assert!(redirect("/a", location).is_none());
        }
        assert_eq!(redirect("/a/b", "../c?x=1").as_deref(), Some("/c?x=1"));
        let mut calls = 0;
        assert!(
            lookup("", "", "100", 0., &mut |_, _, _| {
                calls += 1;
                Some(Response {
                    status: 302,
                    location: Some("/redirect".into()),
                    body: vec![],
                })
            })
            .is_none()
        );
        assert_eq!(calls, 3);
    }
    #[test]
    fn reject_untrusted_artwork_and_limit_input_before_dispatch() {
        for url in [
            "http://fake.music.126.net/a.jpg",
            "https://p1.music.126.net:8080/a.jpg",
            "https://user@p1.music.126.net/a.png",
            "https://p1.music.126.net/a.html",
        ] {
            assert!(artwork(url).is_none());
        }
        assert_eq!(escape("甲 A+B"), "%E7%94%B2%20A%2BB");
        assert!(
            lookup("", "", "qq:1", 0., &mut |_, _, _| panic!(
                "no request expected"
            ))
            .is_none()
        );
        assert!(
            lookup(&"x".repeat(4097), "B", "1", 0., &mut |_, _, _| panic!(
                "oversize"
            ))
            .is_none()
        );
    }
}

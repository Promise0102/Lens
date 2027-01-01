//! Only accept labels from the host's validated playback bar. Slice the
//! original UTF-16 without replacing invalid or non-BMP code units.
use super::Text;

fn trim(s: &[u16]) -> &[u16] {
    let non_space = |c: &u16| !matches!(*c, 32 | 9 | 0xa0 | 0x3000);
    match (s.iter().position(non_space), s.iter().rposition(non_space)) {
        (Some(a), Some(b)) => &s[a..=b],
        _ => &[],
    }
}
fn equal(s: &[u16], label: &str) -> bool {
    s.iter()
        .copied()
        .map(ascii_lower)
        .eq(label.encode_utf16().map(ascii_lower))
}
fn ascii_lower(c: u16) -> u16 {
    if (65..=90).contains(&c) { c + 32 } else { c }
}
fn any(s: &[u16], labels: &[&str]) -> bool {
    labels.iter().any(|l| equal(s, l))
}
fn visible(s: &[u16]) -> bool {
    (1..=256).contains(&s.len())
        && !s
            .iter()
            .any(|&c| matches!(c,0..=31|127|0x2028..=0x202e|0x2066..=0x2069))
        && !any(
            s,
            &[
                "网易云音乐",
                "NetEase Cloud Music",
                "CloudMusic",
                "设置",
                "播放列表",
                "本地音乐",
                "歌单",
                "推荐",
                "歌词",
                "桌面歌词",
                "未在播放",
                "未播放",
                "暂停",
                "播放",
                "未知歌曲",
            ],
        )
}
fn title(input: &[u16]) -> Option<(&[u16], &[u16])> {
    let mut s = trim(input);
    if !(1..=560).contains(&s.len()) {
        return None;
    }
    for suffix in [
        " - 网易云音乐",
        " | 网易云音乐",
        " · 网易云音乐",
        " - NetEase Cloud Music",
        " | NetEase Cloud Music",
        " - CloudMusic",
        " [网易云音乐]",
        " (网易云音乐)",
    ] {
        let n = suffix.encode_utf16().count();
        if s.len() > n && equal(&s[s.len() - n..], suffix) {
            s = trim(&s[..s.len() - n]);
            break;
        }
    }
    let split = [45, 0x2013]
        .iter()
        .find_map(|&separator| s.windows(3).rposition(|t| t == [32, separator, 32]))?;
    let a = trim(&s[..split]);
    let b = trim(&s[split + 3..]);
    (visible(a) && visible(b)).then_some((a, b))
}
#[repr(C)]
#[derive(Default)]
struct Title {
    name: Text,
    artist: Text,
}
#[unsafe(no_mangle)]
extern "C" fn lens_player_title(input: Text) -> Title {
    let view = |s: &[u16]| Text {
        ptr: s.as_ptr(),
        size: s.len(),
    };
    title(input.view()).map_or_else(Title::default, |(a, b)| Title {
        name: view(a),
        artist: view(b),
    })
}

fn clock(input: &[u16]) -> i32 {
    let s = trim(input);
    if !(4..=8).contains(&s.len()) {
        return -1;
    }
    let mut fields = [0; 3];
    let mut n = 0;
    for t in s.split(|&c| c == 58) {
        if n >= 3 || t.is_empty() || t.len() > 2 || n > 0 && t.len() != 2 {
            return -1;
        }
        for &c in t {
            if !(48..=57).contains(&c) {
                return -1;
            }
            fields[n] = fields[n] * 10 + i32::from(c - 48);
        }
        n += 1;
    }
    match fields {
        [m, s, _] if n == 2 && s < 60 => 60 * m + s,
        [h, m, s] if n == 3 && h < 24 && m < 60 && s < 60 => 3600 * h + 60 * m + s,
        _ => -1,
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_player_clock(input: Text) -> i32 {
    clock(input.view())
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Timeline {
    elapsed: i32,
    total: i32,
    fraction: f64,
}
impl Default for Timeline {
    fn default() -> Self {
        Self {
            elapsed: -1,
            total: 0,
            fraction: 0.,
        }
    }
}
impl Timeline {
    pub(super) fn measured(self) -> Option<(f64, f64)> {
        let position = f64::from(self.elapsed) + self.fraction;
        let total = f64::from(self.total);
        (self.elapsed >= 0
            && (1..86400).contains(&self.total)
            && (0.0..1.0).contains(&self.fraction)
            && position <= total)
            .then_some((position, total))
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_player_timed(time: Timeline) -> bool {
    time.measured().is_some()
}
fn after_label<'a>(s: &'a [u16], labels: &[&str]) -> Option<&'a [u16]> {
    for label in labels {
        let n = label.encode_utf16().count();
        if s.len() > n && equal(&s[..n], label) {
            let value = trim(&s[n..]);
            return Some(if matches!(value.first(), Some(58 | 0xff1a)) {
                trim(&value[1..])
            } else {
                value
            });
        }
    }
    None
}
#[unsafe(no_mangle)]
extern "C" fn lens_player_duration(input: Text) -> i32 {
    after_label(input.view(), &["总时长", "时长", "Duration"]).map_or(-1, |s| clock(s).max(0))
}
fn pair(input: &[u16]) -> Timeline {
    let trimmed = trim(input);
    let s = after_label(
        trimmed,
        &["播放进度", "进度", "Playback position", "Playback progress"],
    )
    .unwrap_or(trimmed);
    for split in [
        &[47_u16][..],
        &[0xff0f],
        &[32, 111, 102, 32],
        &[32, 47, 32],
        &[32, 45, 32],
        &[32],
    ] {
        if let Some(i) = s.windows(split.len()).position(|w| w == split) {
            let t = Timeline {
                elapsed: clock(&s[..i]),
                total: clock(&s[i + split.len()..]),
                fraction: 0.,
            };
            if t.measured().is_some() {
                return t;
            }
        }
    }
    Timeline::default()
}
#[unsafe(no_mangle)]
extern "C" fn lens_player_pair(input: Text) -> Timeline {
    pair(input.view())
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Range {
    value: f64,
    minimum: f64,
    maximum: f64,
}
#[unsafe(no_mangle)]
extern "C" fn lens_player_range(r: Range) -> bool {
    r.minimum == 0.
        && r.maximum > 0.
        && r.maximum <= 86_400_000.
        && (0.0..=r.maximum).contains(&r.value)
}
// A generic 0..100 slider has no temporal unit. Without explicit units,
// accept a scale only if corroborated by a separate duration or clock.
#[unsafe(no_mangle)]
extern "C" fn lens_player_resolve(
    r: Range,
    total: i32,
    current: i32,
    seconds: bool,
    ms: bool,
) -> Timeline {
    let fail = Timeline::default();
    if !lens_player_range(r) || seconds && ms {
        return fail;
    }
    let (value, max) = (r.value, r.maximum);
    let normalized = matches!(max, 1. | 100. | 1000. | 10000.);
    let close = |v: f64, n: i32| (v - f64::from(n)).abs() < 1.05;
    let total = if total <= 0 {
        let observed = !normalized && current > 0;
        let duration = if seconds || !ms && observed && close(value, current) {
            max
        } else if ms || observed && close(value / 1000., current) {
            max / 1000.
        } else {
            return fail;
        };
        if !(1.0..86400.).contains(&duration) {
            return fail;
        }
        duration.ceil() as i32
    } else {
        let units = close(max, total);
        let millis = close(max / 1000., total);
        if total >= 86400 || seconds && !units || ms && !millis || !normalized && !units && !millis
        {
            return fail;
        }
        total
    };
    let pos = if seconds || !ms && close(max, total) {
        value
    } else if ms || close(max / 1000., total) {
        value / 1000.
    } else {
        (value / max) * f64::from(total)
    };
    if !(0.0..=f64::from(total)).contains(&pos)
        || current >= 0 && (pos - f64::from(current)).abs() > 1.1
    {
        return fail;
    }
    Timeline {
        elapsed: pos as i32,
        total,
        fraction: pos.fract(),
    }
}
#[repr(C)]
struct Favorite {
    value: i32,
    recognized: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_player_favorite(name: Text, toggle: i32, pressed: Text) -> Favorite {
    let s = name.view();
    let state = if any(
        s,
        &[
            "取消喜欢",
            "取消喜爱",
            "移除喜欢",
            "从我喜欢的音乐中移除",
            "已喜欢",
            "Unlike",
            "Remove from liked songs",
        ],
    ) {
        1
    } else if any(
        s,
        &[
            "喜欢",
            "喜欢这首歌",
            "添加到我喜欢的音乐",
            "Like this song",
            "Add to liked songs",
        ],
    ) {
        0
    } else if any(s, &["like", "heart", "喜欢歌曲"]) {
        -1
    } else {
        return Favorite {
            value: -1,
            recognized: false,
        };
    };
    let aria = if equal(pressed.view(), "true") {
        1
    } else if equal(pressed.view(), "false") {
        0
    } else {
        -1
    };
    let actual = if toggle >= 0 { toggle } else { aria };
    let value = if toggle >= 0 && aria >= 0 && toggle != aria
        || actual >= 0 && state >= 0 && state != actual
    {
        -1
    } else if actual >= 0 {
        actual
    } else {
        state
    };
    Favorite {
        value,
        recognized: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }
    #[test]
    fn title_uses_last_separator_without_stripping_versions() {
        assert_eq!(
            title(&w("  A - 😀 - 艺人 | 网易云音乐 ")),
            Some((w("A - 😀").as_slice(), w("艺人").as_slice()))
        );
        for x in [
            "歌单 - AB",
            "A - \u{202e}B",
            "网易云音乐",
            "A - 未知歌曲",
            "A\tB - C",
        ] {
            assert_eq!(title(&w(x)), None);
        }
    }
    #[test]
    fn paired_labels_require_real_times() {
        assert_eq!(
            pair(&w("播放进度： 01:23 / 04:56")).measured(),
            Some((83., 296.))
        );
        assert_eq!(
            pair(&w("Playback progress 0:31 of 1:00")).measured(),
            Some((31., 60.))
        );
        assert_eq!(clock(&w("23:59:59")), 86399);
        for t in [
            "1:2",
            "1:2:03",
            "0:65",
            "24:00:00",
            "03:00 / 01:40",
            "闹钟 0:01 / 0:12",
        ] {
            assert_eq!(clock(&w(t)), -1);
            assert_eq!(pair(&w(t)).measured(), None);
        }
    }
    #[test]
    fn range_clock_uses_units_without_guessing_progress() {
        let r = Range {
            minimum: 0.,
            value: 25.,
            maximum: 100.,
        };
        assert_eq!(lens_player_resolve(r, 0, -1, false, false).measured(), None);
        assert_eq!(
            lens_player_resolve(r, 240, -1, false, false).measured(),
            Some((60., 240.))
        );
        assert_eq!(
            lens_player_resolve(r, 240, 3, false, false).measured(),
            None
        );
        let ms = Range {
            minimum: 0.,
            value: 31750.,
            maximum: 200000.,
        };
        assert_eq!(
            lens_player_resolve(ms, 200, 31, false, true).measured(),
            Some((31.75, 200.))
        );
        assert_eq!(
            lens_player_resolve(ms, 200, 31, true, true).measured(),
            None
        );
        assert!(!lens_player_range(Range {
            value: f64::NAN,
            ..r
        }));
    }
}

#[cfg(test)]
pub(super) fn test_clock(elapsed: i32, total: i32) -> Timeline {
    Timeline {
        elapsed,
        total,
        fraction: 0.,
    }
}

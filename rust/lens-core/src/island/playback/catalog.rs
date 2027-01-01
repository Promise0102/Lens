//! Recording matching, adapted from BrimDeck.Core/Lyrics.cs MatchText,
//! ArtistNames, FitOf and FindNetease (Apache-2.0). Keep version remarks
//! because live and studio recordings can require different timestamps.
use super::{Bytes, Text, Writer};

// Use the same UCRT character classification and Chinese mapping as the
// Windows player. Work in UTF-16 units so surrogate pairs survive the fold.
#[cfg(target_os = "windows")]
mod locale {
    unsafe extern "C" {
        fn iswspace(c: u16) -> i32;
        fn iswpunct(c: u16) -> i32;
        fn towlower(c: u16) -> u16;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LCMapStringEx(
            locale: *const u16,
            flags: u32,
            src: *const u16,
            n: i32,
            dst: *mut u16,
            capacity: i32,
            version: *const (),
            reserved: *const (),
            sort: isize,
        ) -> i32;
    }
    pub(super) fn space(c: u16) -> bool {
        unsafe { iswspace(c) != 0 }
    }
    pub(super) fn punctuation(c: u16) -> bool {
        unsafe { iswpunct(c) != 0 }
    }
    pub(super) fn lower(c: u16) -> u16 {
        unsafe { towlower(c) }
    }
    pub(super) fn simplify(input: Vec<u16>) -> Vec<u16> {
        const ZH_CN: [u16; 6] = [122, 104, 45, 67, 78, 0];
        const SIMPLIFIED_CHINESE: u32 = 0x02000000;
        let Ok(n) = i32::try_from(input.len()) else {
            return input;
        };
        let mut output = vec![0; input.len()];
        // Both slices contain n writable/readable units, the locale is terminated.
        let converted = unsafe {
            LCMapStringEx(
                ZH_CN.as_ptr(),
                SIMPLIFIED_CHINESE,
                input.as_ptr(),
                n,
                output.as_mut_ptr(),
                n,
                std::ptr::null(),
                std::ptr::null(),
                0,
            )
        };
        if converted == n { output } else { input }
    }
}
#[cfg(not(target_os = "windows"))]
mod locale {
    pub(super) fn space(c: u16) -> bool {
        char::from_u32(c.into()).is_some_and(char::is_whitespace)
    }
    pub(super) fn punctuation(c: u16) -> bool {
        c < 128 && (c as u8).is_ascii_punctuation()
    }
    pub(super) fn lower(c: u16) -> u16 {
        if c < 128 {
            (c as u8).to_ascii_lowercase().into()
        } else {
            c
        }
    }
    pub(super) fn simplify(input: Vec<u16>) -> Vec<u16> {
        input
    }
}

pub(super) fn normal(s: &[u16]) -> Vec<u16> {
    let result: Vec<_> = s
        .iter()
        .copied()
        .filter(|&c| {
            !locale::space(c)
                && !locale::punctuation(c)
                && !matches!(
                    c,
                    0xb7 | 0x30fb | 0x3001 | 0xff08 | 0xff09 | 0x3010 | 0x3011 | 0x300a | 0x300b
                )
        })
        .map(locale::lower)
        .collect();
    if result.iter().any(|&c| (0x3400..=0xfaff).contains(&c)) {
        locale::simplify(result)
    } else {
        result
    }
}
fn separator(c: u16) -> bool {
    matches!(
        c,
        47 | 0xff0f | 44 | 0xff0c | 0x3001 | 38 | 0xff06 | 59 | 0xff1b
    )
}

fn featured(input: &[u16]) -> Vec<u16> {
    let mut out = Vec::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        if i > 0 && matches!(input[i], 70 | 102) && locale::space(input[i - 1]) {
            let end = (i..input.len()).find(|&p| matches!(input[p], 32 | 9));
            if let Some(end) = end
                && end - i <= 9
            {
                let token = String::from_utf16_lossy(&input[i..end]).to_ascii_lowercase();
                if matches!(
                    token.as_str(),
                    "feat" | "feat." | "ft" | "ft." | "featuring"
                ) {
                    out.push(47);
                    i = end;
                    continue;
                }
            }
        }
        out.push(input[i]);
        i += 1;
    }
    out
}
fn search(s: &[u16]) -> Vec<u16> {
    let mut out = Vec::with_capacity(s.len());
    let mut space = false;
    for c in featured(s) {
        if separator(c) || locale::space(c) {
            space = !out.is_empty();
            continue;
        }
        if space {
            out.push(32);
            space = false;
        }
        out.push(c);
    }
    out
}
pub(super) fn artists(s: &[u16]) -> Vec<Vec<u16>> {
    let mut out: Vec<_> = featured(s)
        .split(|&c| separator(c))
        .map(normal)
        .filter(|name| !name.is_empty())
        .map(|name| {
            if name == [106, 97, 121] {
                "周杰伦".encode_utf16().collect()
            } else {
                name
            }
        })
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_catalog_text(input: Text, query: bool, out: Writer) {
    let text = if query {
        search(input.view())
    } else {
        normal(input.view())
    };
    out.write(String::from_utf16_lossy(&text).as_bytes());
}
pub(super) fn catalog_id(v: &[u8]) -> Option<&[u8]> {
    let v = v.strip_prefix(b"netease:").unwrap_or(v);
    ((1..=16).contains(&v.len()) && v[0] != b'0' && v.iter().all(u8::is_ascii_digit)).then_some(v)
}

#[derive(Clone, Copy)]
#[repr(C)]
struct Row {
    id: Bytes,
    title: Bytes,
    artist: Bytes,
    length: f64,
}
#[repr(C)]
#[derive(Debug, PartialEq)]
struct Pick {
    index: usize,
    score: f64,
}
fn version(title: &[u16]) -> bool {
    title
        .iter()
        .any(|&c| matches!(c, 40 | 0xff08 | 91 | 0x3010))
}
fn select(title: &[u16], artist: &[u16], duration: f64, skip: &[u8], rows: &[Row]) -> Option<Pick> {
    let has_version = version(title);
    let title = normal(title);
    let credits = artists(artist);
    if title.is_empty() || credits.is_empty() && (!artist.is_empty() || duration <= 1.) {
        return None;
    }
    let mut inferred = None;
    let mut best: Option<Pick> = None;
    for (index, row) in rows.iter().enumerate() {
        let Some(id) = catalog_id(row.id.bytes()) else {
            continue;
        };
        if skip == id || !(0.0..=86400.).contains(&row.length) {
            continue;
        }
        let raw: Vec<_> = row.title.string().encode_utf16().collect();
        if normal(&raw) != title {
            continue;
        }
        let names = artists(&row.artist.string().encode_utf16().collect::<Vec<_>>());
        if names.is_empty() || !credits.is_empty() && names != credits {
            continue;
        }
        let mut score = if !has_version && version(&raw) {
            20.
        } else {
            0.
        };
        if duration > 1. {
            if row.length > 1. {
                let gap = (row.length - duration).abs();
                if gap > 2. {
                    continue;
                }
                score += gap;
            } else {
                score += 9.;
            }
        }
        if credits.is_empty() {
            if row.length <= 1. {
                continue;
            }
            if inferred.as_ref().is_some_and(|old| old != &names) {
                return None;
            }
            inferred = Some(names);
        }
        if best.as_ref().is_none_or(|b| score < b.score) {
            best = Some(Pick { index, score });
        }
    }
    best
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_catalog_match(
    title: Text,
    artist: Text,
    duration: f64,
    skip: Bytes,
    rows: *const Row,
    count: usize,
) -> Pick {
    // The host borrows immutable UTF-8 strings from the same response for this call.
    let rows = if count == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(rows, count) }
    };
    select(title.view(), artist.view(), duration, skip.bytes(), rows).unwrap_or(Pick {
        index: count,
        score: 0.,
    })
}
#[repr(C)]
struct Step {
    duration: f64,
    keep_if_empty: bool,
    retry_if_empty: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_catalog_step(
    duration: f64,
    length: f64,
    second: bool,
    pure: bool,
) -> Step {
    Step {
        duration: if length > 0. { length } else { duration },
        keep_if_empty: !second,
        retry_if_empty: !second && duration > 1. && !pure,
    }
}
const _: () = assert!(size_of::<Row>() == 56 && size_of::<Pick>() == 16 && size_of::<Step>() == 16);

#[cfg(test)]
mod tests {
    use super::*;
    fn text(v: &str) -> Vec<u16> {
        v.encode_utf16().collect()
    }
    fn row(id: &'static str, artist: &'static str, length: f64) -> Row {
        Row {
            id: Bytes::new(id),
            title: Bytes::new("A 😀"),
            artist: Bytes::new(artist),
            length,
        }
    }
    #[test]
    fn names_keep_versions_and_handle_featured_credits() {
        assert_eq!(normal(&text("A（Live）😀")), normal(&text("a (live) 😀")));
        assert_ne!(normal(&text("A")), normal(&text("A (Live)")));
        assert_eq!(search(&text("  A  Ft. 张 / C ＆ Z ")), text("A 张 C Z"));
        assert_eq!(
            artists(&text("A featuring JAY / A")),
            artists(&text("周杰伦、a"))
        );
        #[cfg(target_os = "windows")]
        assert_eq!(normal(&text("臺灣音樂")), normal(&text("台湾音乐")));
    }
    #[test]
    fn avoid_unrelated_recordings_and_ambiguous_unknown_credit() {
        let t = text("a😀");
        let names = text("A & B");
        let rows = [
            row("netease:69", "A", 180.),
            row("netease:70", "B, A", 183.),
            row("netease:71", "B/A", 0.),
            row("72", "B／A", 182.),
            row("netease:73", "A;B", 181.),
        ];
        assert_eq!(select(&t, &names, 180., b"", &rows).unwrap().index, 4);
        assert_eq!(select(&t, &names, 180., b"73", &rows).unwrap().index, 3);
        assert!(select(&t, &[], 180., b"", &rows).is_none());
        assert!(select(&t, &[], 180., b"", &rows[3..]).is_some());
        assert!(select(&t, &[], 0., b"", &rows).is_none());
        for id in ["", "0", "007", "netease:", "qq:42", "12345678901234567"] {
            assert!(catalog_id(id.as_bytes()).is_none());
        }
    }
    #[test]
    fn retry_only_once_without_discarding_the_first_cover() {
        let first = lens_island_catalog_step(90., 0., false, false);
        assert!(first.retry_if_empty && first.keep_if_empty && first.duration == 90.);
        for (length, second, pure) in [(0., false, false), (90., true, false), (90., false, true)] {
            let step = lens_island_catalog_step(length, 0., second, pure);
            assert!(!step.retry_if_empty && step.keep_if_empty != second);
        }
    }
}

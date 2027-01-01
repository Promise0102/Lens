//! WindSend's flat serde_yaml format. Borrow the original bytes (including
//! any pairing secrets) and decode only savePath, never the surrounding values.
use super::{Output, Text};
use std::collections::BTreeSet;

const MAX: usize = 512 * 1024;
pub(super) fn unsafe_char(c: char) -> bool {
    c.is_control() || matches!(c,'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
}

fn segment(s: &str) -> bool {
    if s.is_empty()
        || s.ends_with(['.', ' '])
        || s.encode_utf16().count() > 255
        || s.chars().any(|c| unsafe_char(c) || "<>:\"|?*".contains(c))
    {
        return false;
    }
    let stem = s
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    if matches!(&*stem, "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") {
        return false;
    }
    !stem
        .strip_prefix("LPT")
        .or_else(|| stem.strip_prefix("COM"))
        .is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n))
}

pub(crate) fn local(path: &str) -> Option<String> {
    let mut path = path.replace('/', "\\");
    if !(3..=32760).contains(&path.encode_utf16().count())
        || !path.as_bytes()[0].is_ascii_alphabetic()
        || !path[1..].starts_with(":\\")
    {
        return None;
    }
    if path.len() > 3 && path.ends_with('\\') {
        path.pop();
    }
    if path.len() > 3 && !path[3..].split('\\').all(segment) {
        return None;
    }
    Some(path)
}

fn trim(text: &str) -> &str {
    text.trim_matches([' ', '\t'])
}

// Only the forms emitted by WindSend are supported. Unknown YAML constructs
// must not be interpreted as path text, or rewritten by a generic serializer.
fn scalar(line: &str, decode: bool) -> Option<(&str, String)> {
    let mut value = String::new();
    if line.is_empty() || line.starts_with('#') {
        return Some(("", value));
    }
    if line.starts_with(['\'', '"']) {
        let mut chars = line.char_indices().peekable();
        let (_, quote) = chars.next()?;
        while let Some((i, mut c)) = chars.next() {
            if c == quote {
                if c == '\'' && chars.next_if(|&(_, c)| c == '\'').is_some() {
                    // Doubled apostrophe.
                } else {
                    let (raw, rest) = line.split_at(i + 1);
                    return (rest.is_empty()
                        || (rest.starts_with([' ', '\t'])
                            && (trim(rest).is_empty() || trim(rest).starts_with('#'))))
                    .then_some((raw, value));
                }
            } else if c == '\\' && quote == '"' {
                c = chars.next()?.1;
                if (decode && !"\\\"/".contains(c)) || !"0abtnvfre \"\\/N_LPuxU".contains(c) {
                    return None;
                }
            }
            if decode {
                value.push(c)
            }
        }
        return None;
    }
    let end = line
        .as_bytes()
        .windows(2)
        .position(|w| matches!(w, b" #" | b"\t#"))
        .unwrap_or(line.len());
    let raw = trim(&line[..end]);
    if raw.is_empty()
        || raw.contains(": ")
        || raw.contains(":\t")
        || raw.ends_with(':')
        || "&*!|>%@".contains(raw.chars().next()?)
        || (raw.starts_with(['{', '[']) && !matches!(raw, "{}" | "[]"))
    {
        return None;
    }
    if decode {
        value.push_str(raw)
    }
    Some((raw, value))
}

#[repr(C)]
#[derive(Debug, PartialEq)]
pub struct Span {
    begin: usize,
    length: usize,
}

fn document(text: &str, folder: &str) -> Option<(Span, String)> {
    if text.len() > MAX || text.contains(['\u{85}', '\u{2028}', '\u{2029}']) {
        return None;
    }
    let mut keys = BTreeSet::new();
    let (mut seq, mut opened, mut closed) = (false, false, false);
    let mut found = None;
    for row in super::protocol::unbom(text).split('\n') {
        let row = row.strip_suffix('\r').unwrap_or(row);
        if row.bytes().any(|c| (c < 32 && c != 9) || c == 127) {
            return None;
        }
        let line = trim(row);
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if closed {
            return None;
        }
        if line == "---" {
            if opened || !keys.is_empty() {
                return None;
            }
            opened = true;
            continue;
        }
        if line == "..." {
            closed = true;
            continue;
        }
        if let Some(item) = line.strip_prefix("- ") {
            if !seq || scalar(trim(item), false)?.0.is_empty() {
                return None;
            }
            continue;
        }
        let (key, rest) = line.split_once(':')?;
        if row.starts_with([' ', '\t'])
            || key.len() > 128
            || (!rest.is_empty() && !rest.starts_with([' ', '\t']))
        {
            return None;
        }
        let key = trim(key);
        if key.is_empty()
            || !key
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
            || !keys.insert(key)
        {
            return None;
        }
        let (raw, value) = scalar(trim(rest), key == "savePath")?;
        seq = raw.is_empty() && matches!(key, "trustedRemoteHosts" | "externalIPs");
        if key == "savePath" {
            let path = if matches!(&*value, "./" | ".\\" | ".") {
                local(folder)?
            } else {
                local(&value)?
            };
            let begin = raw.as_ptr() as usize - text.as_ptr() as usize;
            found = Some((
                Span {
                    begin,
                    length: raw.len(),
                },
                path,
            ));
        }
    }
    found
}

#[unsafe(no_mangle)]
extern "C" fn lens_link_local(path: Text, out: Output) -> bool {
    path.read(32760 * 3)
        .and_then(local)
        .is_some_and(|s| out.emit(&s))
}

#[unsafe(no_mangle)]
extern "C" fn lens_link_config(data: Text, folder: Text, span: &mut Span, out: Output) -> bool {
    let Some((path, dir)) = data.read(MAX).zip(folder.read(32760 * 3)) else {
        return false;
    };
    let Some((pos, dest)) = document(path, dir) else {
        return false;
    };
    *span = pos;
    out.emit(&dest)
}

#[unsafe(no_mangle)]
extern "C" fn lens_link_quote(path: Text, size: usize, span: Span, out: Output) -> bool {
    let Some(path) = path.read(32760 * 3).and_then(local) else {
        return false;
    };
    if size > MAX || span.begin > size || span.length == 0 || span.length > size - span.begin {
        return false;
    }
    let quoted = format!("'{}'", path.replace('\'', "''"));
    size - span.length + quoted.len() <= MAX && out.emit(&quoted)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_names() {
        for path in [
            r"X:\con.in",
            r"X:\Lpt²",
            r"X:\Nul .file",
            r"X:\.\a",
            r"X:\a\\b",
            r"X:\a\\",
            r"X:\..\folder",
            r"X:\a:b",
            r"\\unc\f",
            r"\\?\X:\dir",
            "X:\\foo\u{2068}",
            "X:\\ok\0x",
        ] {
            assert_eq!(local(path), None, "{path}");
        }
        assert_eq!(local("X:/测试/").as_deref(), Some("X:\\测试"));
    }
    #[test]
    fn exact_slice_and_duplicate_rejection() {
        let raw = "'X:/中文 ''ok'' #1'";
        let body = format!(
            "\u{feff}---\r\nsecret: 'test'\r\nsavePath:  {raw} # ok\ntrustedRemoteHosts:\n  - ::1\n"
        );
        let (span, path) = document(&body, "X:\\app").unwrap();
        assert_eq!(&body[span.begin..span.begin + span.length], raw);
        assert_eq!(path, "X:\\中文 'ok' #1");
        for extra in [
            "savePath: .",
            "   other: 1",
            "secret: test",
            "key: [bad]",
            "bad: |",
            "test:\u{85}a",
        ] {
            assert!(document(&(body.clone() + extra), "X:\\app").is_none());
        }
    }
}

mod page;
mod session;
mod view;

use super::{
    storage::{Files, Output, Slice},
    text::{Text, note_space},
};
use serde::Serialize;
const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAX_NOTES: usize = 500;
const MAX_TITLE: usize = 600;
const MAX_BODY: usize = 1_000_000;
const MAX_TIME: i64 = 253_402_300_799_999;
use serde_json::Value;
use std::{collections::HashSet, ffi::c_void};
#[repr(C)]
struct Note {
    id: Text,
    title: Text,
    body: Text,
    created: i64,
    updated: i64,
}
#[unsafe(no_mangle)]
extern "C" fn lens_note_utf8(s: Text) -> bool {
    s.read().is_some_and(|s| !s.contains('\0'))
}
#[unsafe(no_mangle)]
extern "C" fn lens_note_id(id: Text) -> bool {
    (1..=64).contains(&id.len)
        && id
            .bytes()
            .iter()
            .all(|c| matches!(c,b'a'..=b'z'|b'0'..=b'9'|b'-'))
}
#[unsafe(no_mangle)]
extern "C" fn lens_note_valid(n: &Note) -> bool {
    lens_note_id(n.id)
        && n.title.len <= MAX_TITLE
        && n.body.len <= MAX_BODY
        && n.created >= 0
        && n.updated >= n.created
        && n.title
            .read()
            .is_some_and(|t| !t.contains(['\r', '\n', '\0']))
        && lens_note_utf8(n.body)
}
#[unsafe(no_mangle)]
extern "C" fn lens_note_count(s: Text) -> usize {
    s.prefix().chars().filter(|&c| !note_space(c)).count()
}
#[unsafe(no_mangle)]
extern "C" fn lens_note_preview(s: Text, limit: usize, out: *mut u8) -> usize {
    let mut bytes = 0;
    for c in preview(s.prefix(), limit) {
        let mut buf = [0; 4];
        let ch = c.encode_utf8(&mut buf);
        // SAFETY: output has room for min(input bytes, 4 * limit).
        // Whitespace collapsing cannot increase the number of bytes.
        unsafe {
            std::ptr::copy_nonoverlapping(ch.as_ptr(), out.add(bytes), ch.len());
        }
        bytes += ch.len();
    }
    bytes
}
fn preview(s: &str, limit: usize) -> impl Iterator<Item = char> + '_ {
    s.split(note_space)
        .filter(|word| !word.is_empty())
        .flat_map(|word| std::iter::once(' ').chain(word.chars()))
        .skip(1)
        .take(limit)
}

type Append = extern "C" fn(*mut c_void, &Note, bool) -> bool;
type Desktop = extern "C" fn(*mut c_void, Text, Text) -> bool;
fn load(
    root: &Value,
    mut append: impl FnMut(&Note, bool) -> bool,
    mut desktop: impl FnMut(&str, &Value) -> bool,
) -> Option<bool> {
    if root.get("version")?.as_f64()? as i32 != 1 {
        return None;
    }
    let entries = root.get("notes")?.as_array()?;
    if entries.len() > MAX_NOTES {
        return None;
    }
    let pinned = root.get("pinnedId").and_then(Value::as_str);
    let mut ids = HashSet::new();
    let mut notes = Vec::with_capacity(entries.len());
    for e in entries {
        let id = e.get("id")?.as_str()?;
        let row = Note {
            id: Text::new(id),
            title: Text::new(e.get("title")?.as_str()?),
            body: Text::new(e.get("body")?.as_str()?),
            created: e.get("createdAt")?.as_i64()?,
            updated: e.get("updatedAt")?.as_i64()?,
        };
        if row.updated > MAX_TIME || !lens_note_valid(&row) || !ids.insert(id) {
            return None;
        }
        notes.push((row, Some(id) == pinned));
    }
    notes.sort_by_key(|(n, _)| std::cmp::Reverse(n.updated));
    for (note, pin) in notes {
        if !append(&note, pin) {
            return None;
        }
    }
    let Some(layout) = root.get("desktopNotes") else {
        return Some(false);
    };
    let entries = layout.as_array()?;
    if entries.len() > MAX_NOTES {
        return None;
    }
    for e in entries {
        let id = e.get("id")?.as_str()?;
        // Removing the id rejects both unknown and repeated desktop references.
        if !ids.remove(id) || !desktop(id, e.get("preferences")?) {
            return None;
        }
    }
    Some(true)
}
#[unsafe(no_mangle)]
extern "C" fn lens_notes_decode(
    input: Text,
    ctx: *mut c_void,
    append: Append,
    desktop: Desktop,
    known: &mut bool,
) -> bool {
    if input.len > MAX_BYTES {
        return false;
    }
    if let Some(layout) = input.json().and_then(|root| {
        load(
            &root,
            |note, pin| append(ctx, note, pin),
            |id, prefs| desktop(ctx, Text::new(id), Text::new(&prefs.to_string())),
        )
    }) {
        *known = layout;
        return true;
    }
    false
}
// These fields are in the order used by the original ordered JSON object.
// Serialize references to the host text to avoid copying large bodies.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Entry<'a> {
    body: &'a str,
    created_at: i64,
    id: &'a str,
    title: &'a str,
    updated_at: i64,
}
#[derive(Serialize)]
struct Placement<'a> {
    id: &'a str,
    preferences: Value,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Document<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    desktop_notes: Option<Vec<Placement<'a>>>,
    notes: Vec<Entry<'a>>,
    pinned_id: &'a str,
    version: u8,
}
#[repr(C)]
struct Widget {
    id: Text,
    preferences: Text,
}
#[repr(C)]
struct Input {
    notes: Slice<Note>,
    pinned: Text,
    desktop: Slice<Widget>,
    layout_known: bool,
}
impl Input {
    fn encode(&self) -> Option<String> {
        let mut notes = Vec::with_capacity(self.notes.get().len());
        for note in self.notes.get() {
            notes.push(Entry {
                id: note.id.read()?,
                title: note.title.read()?,
                body: note.body.read()?,
                created_at: note.created,
                updated_at: note.updated,
            });
        }
        let desktop_notes = if self.layout_known {
            let mut items = Vec::new();
            for item in self.desktop.get() {
                items.push(Placement {
                    id: item.id.read()?,
                    preferences: item.preferences.json()?,
                });
            }
            Some(items)
        } else {
            None
        };
        serde_json::to_string(&Document {
            notes,
            pinned_id: self.pinned.read()?,
            desktop_notes,
            version: 1,
        })
        .ok()
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_notes_encode(input: &Input, ctx: *mut c_void, send: Output) -> bool {
    input.encode().is_some_and(|s| send(ctx, Text::new(&s)))
}
#[derive(Clone, Copy, PartialEq)]
#[repr(i32)]
enum LoadStatus {
    Fresh,
    Loaded,
    Failed,
}
#[unsafe(no_mangle)]
extern "C" fn lens_notes_load(
    files: &mut Files,
    path: Text,
    ctx: *mut c_void,
    append: Append,
    desktop: Desktop,
    known: &mut bool,
) -> LoadStatus {
    let Some(path) = path.read().filter(|p| !p.is_empty()) else {
        return LoadStatus::Failed;
    };
    match files.exists(path) {
        None => return LoadStatus::Failed,
        Some(false) => return LoadStatus::Fresh,
        Some(true) => {}
    }
    let Some(data) = files.read(path, MAX_BYTES) else {
        return LoadStatus::Failed;
    };
    let text = Text {
        data: data.as_ptr(),
        len: data.len(),
    };
    if lens_notes_decode(text, ctx, append, desktop, known) {
        LoadStatus::Loaded
    } else {
        LoadStatus::Failed
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_notes_save(files: &Files, path: Text, input: &Input) -> bool {
    let Some(path) = path.read().filter(|p| !p.is_empty()) else {
        return false;
    };
    if input.notes.get().len() > MAX_NOTES {
        return false;
    }
    input
        .encode()
        .is_some_and(|text| text.len() <= MAX_BYTES && files.replace(path, &text).is_ok())
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absent_layout_and_explicit_empty_layout_are_distinct() {
        let mut input = Input {
            notes: Slice::new(&[]),
            pinned: Text::new(""),
            desktop: Slice::new(&[]),
            layout_known: false,
        };
        assert_eq!(
            input.encode().unwrap(),
            r#"{"notes":[],"pinnedId":"","version":1}"#
        );
        input.layout_known = true;
        assert_eq!(
            input.encode().unwrap(),
            r#"{"desktopNotes":[],"notes":[],"pinnedId":"","version":1}"#
        );
    }
}

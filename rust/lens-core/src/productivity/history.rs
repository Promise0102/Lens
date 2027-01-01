//! Reminder delivery history. Commit new keys only after the primary
//! replacement succeeds. A failed backup is a warning, not a lost commit.
use super::{schedule::DAY, text::Text};
use std::{collections::BTreeSet, ffi::c_void, io::Write};
type History = BTreeSet<(String, i64)>;
#[repr(C)]
#[derive(Clone, Copy)]
struct Entry {
    id: Text,
    at: i64,
    index: usize,
}
#[repr(C)]
struct Forecast {
    expired: usize,
    count: usize,
    next: i64,
    has_next: bool,
}
// ErrorCode from reminder_ledger.h. Write/replace failures are returned by
// the host, including backup failures after a successful primary replace.
const OK: i32 = 0;
const INVALID_JSON: i32 = 4;
const UNSUPPORTED: i32 = 5;
const INVALID_KEY: i32 = 6;
const BACKUP_WRITE: i32 = 10;
const BACKUP_REPLACE: i32 = 11;
#[unsafe(no_mangle)]
extern "C" fn lens_history_new() -> *mut History {
    Box::into_raw(Box::default())
}
#[unsafe(no_mangle)]
extern "C" fn lens_history_drop(ptr: *mut History) {
    // SAFETY: the owning unique_ptr invokes this exactly once for the
    // corresponding allocation returned by lens_history_new.
    unsafe {
        drop(Box::from_raw(ptr));
    }
}
fn decode(text: Text) -> Result<History, i32> {
    let root = text.json().ok_or(INVALID_JSON)?;
    let version = root["version"].as_i64().ok_or(INVALID_JSON)?;
    if version != 1 {
        return Err(UNSUPPORTED);
    }
    let mut history = History::new();
    for row in root["handled"].as_array().ok_or(INVALID_JSON)? {
        let id = row["taskId"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or(INVALID_JSON)?;
        let at = row["at"].as_i64().ok_or(INVALID_JSON)?;
        history.insert((id.to_owned(), at));
    }
    Ok(history)
}
#[unsafe(no_mangle)]
extern "C" fn lens_history_decode(out: &mut History, data: *const u8, len: usize) -> i32 {
    match decode(Text { data, len }) {
        Ok(h) => {
            *out = h;
            OK
        }
        Err(e) => e,
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_history_has(history: &History, e: Entry) -> bool {
    e.id.read()
        .is_some_and(|id| history.contains(&(id.to_owned(), e.at)))
}
#[unsafe(no_mangle)]
extern "C" fn lens_history_plan(
    history: &History,
    ptr: *mut Entry,
    len: usize,
    now: i64,
    out: &mut Forecast,
) {
    if len == 0 {
        return;
    }
    // SAFETY: one writable vector of entries, with borrowed task IDs
    // pointing into the immutable snapshot, lives through this call.
    let rows = unsafe { std::slice::from_raw_parts_mut(ptr, len) };
    rows.sort_unstable_by(|a, b| {
        a.at.cmp(&b.at)
            .then_with(|| a.id.bytes().cmp(b.id.bytes()))
            .then(a.index.cmp(&b.index))
    });
    let mut previous = None::<Entry>;
    for i in 0..len {
        let e = rows[i];
        if previous.is_some_and(|p| p.at == e.at && p.id.bytes() == e.id.bytes()) {
            continue;
        }
        previous = Some(e);
        if lens_history_has(history, e) {
            continue;
        }
        if now < e.at {
            out.next = e.at;
            out.has_next = true;
            break;
        }
        if now.abs_diff(e.at) > DAY as u64 {
            out.expired += 1;
        }
        rows[out.count] = e;
        out.count += 1;
    }
}
fn encode(history: &History, added: &History) -> Option<Vec<u8>> {
    let mut bytes = br#"{"handled":["#.to_vec();
    for (index, (id, at)) in history.union(added).enumerate() {
        if index > 0 {
            bytes.push(b',');
        }
        write!(&mut bytes, "{{\"at\":{at},\"taskId\":").ok()?;
        serde_json::to_writer(&mut bytes, id).ok()?;
        bytes.push(b'}');
    }
    bytes.extend_from_slice(br#"],"version":1}"#);
    Some(bytes)
}
type Save = extern "C" fn(*mut c_void, *const u8, usize) -> i32;
#[unsafe(no_mangle)]
extern "C" fn lens_history_mark(
    history: &mut History,
    ptr: *const Entry,
    len: usize,
    ctx: *mut c_void,
    save: Save,
    error: &mut i32,
) -> bool {
    if len == 0 {
        return true;
    }
    // SAFETY: host owns the input entries for the complete transaction.
    let entries = unsafe { std::slice::from_raw_parts(ptr, len) };
    let mut added = History::new();
    for e in entries {
        let Some(id) = e.id.read().filter(|s| !s.is_empty()) else {
            *error = INVALID_KEY;
            return false;
        };
        let key = (id.to_owned(), e.at);
        if !history.contains(&key) {
            added.insert(key);
        }
    }
    if added.is_empty() {
        return true;
    }
    let Some(bytes) = encode(history, &added) else {
        *error = INVALID_KEY;
        return false;
    };
    *error = save(ctx, bytes.as_ptr(), bytes.len());
    if !matches!(*error, OK | BACKUP_WRITE | BACKUP_REPLACE) {
        return false;
    }
    history.extend(added);
    true
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_json_merges_in_id_then_time_order() {
        let old = History::from([("z".into(), 5), ("a".into(), 10)]);
        let extra = History::from([("a".into(), -2), ("x\n".into(), 0)]);
        let bytes = encode(&old, &extra).unwrap();
        assert_eq!(bytes,br#"{"handled":[{"at":-2,"taskId":"a"},{"at":10,"taskId":"a"},{"at":0,"taskId":"x\n"},{"at":5,"taskId":"z"}],"version":1}"#);
        assert_eq!(
            decode(Text::new(std::str::from_utf8(&bytes).unwrap())),
            Ok(&old | &extra)
        );
        assert_eq!(decode(Text::new(r#"{"version":2}"#)), Err(UNSUPPORTED));
    }
}

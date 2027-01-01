//! Newest-first session inbox. Only the persisted reminder projection crosses
//! the file boundary. Message text, conversation keys and battery notices do not.
use super::content::{BODY, TITLE, hidden, missing_body, wide};
use super::{Bytes, Forget, Sources, Text, Value, Writer, borrow, c_void, clipped, json, message};
use std::collections::VecDeque;
const LIMIT: usize = 20;

#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    None,
    App,
    Task,
    Calendar,
    Pomodoro,
    Battery,
    Countdown,
    Weather,
    Reminder,
}
fn source(kind: &str, english: bool) -> (&'static str, Action) {
    use Action::*;
    let (zh, en, action) = match kind {
        "todo" => ("待办提醒", "To-do", Calendar),
        "pomodoro" => ("番茄钟", "Pomodoro", Pomodoro),
        "countdown" => ("倒数日", "Countdown", Countdown),
        "water" => ("喝水", "Water", Reminder),
        "stand" => ("久坐", "Stand", Reminder),
        "sleep" => ("睡眠", "Sleep", Reminder),
        "off-work" => ("下班", "Off work", Reminder),
        "severe" => ("恶劣天气", "Severe weather", Weather),
        "rain" => ("降雨", "Rain", Weather),
        "temperature" => ("降温", "Temperature drop", Weather),
        "battery" => ("外设电量", "Peripheral battery", Battery),
        "qq" => ("QQ", "QQ", App),
        "wechat" => ("微信", "WeChat", App),
        "ai" => ("AI 消息", "AI messages", None),
        _ => ("", "", None),
    };
    (if english { en } else { zh }, action)
}
fn private(kind: &str) -> bool {
    message(kind) || kind == "battery"
}
fn task_id(raw: &str) -> String {
    if raw.len() <= 128 && !raw.contains('\0') {
        raw.into()
    } else {
        String::new()
    }
}
fn slot(kind: &str) -> usize {
    match kind {
        "wechat" => 0,
        "qq" => 1,
        "ai" => 2,
        _ => 3,
    }
}

#[derive(Default)]
struct Entry {
    kind: String,
    title: Vec<u16>,
    body: Vec<u16>,
    time: i64,
    task: String,
    id: u64,
    hidden: bool,
    key: Vec<u8>,
    thread: Vec<u16>,
    app: Vec<u16>,
}
impl Entry {
    fn redact(&mut self) {
        *self = Self {
            kind: std::mem::take(&mut self.kind),
            time: self.time,
            id: self.id,
            hidden: true,
            ..Self::default()
        };
    }
}
#[derive(Default)]
pub struct History {
    rows: VecDeque<Entry>,
    last_id: u64,
    generation: [u64; 4],
}
impl History {
    fn load(&mut self, bytes: &[u8], valid: extern "C" fn(i64) -> bool) -> bool {
        let Ok(doc) =
            serde_json::from_slice::<Value>(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))
        else {
            return false;
        };
        let Some(rows) = doc["entries"]
            .as_array()
            .filter(|_| doc["version"].as_f64() == Some(1.0))
        else {
            return false;
        };
        let mut rewrite = false;
        for row in rows {
            let (Some(kind), Some(time)) = (row["kind"].as_str(), row["displayedAt"].as_i64())
            else {
                continue;
            };
            if source(kind, false).0.is_empty() || !valid(time) {
                continue;
            }
            if private(kind) || self.rows.len() >= LIMIT {
                rewrite = true;
                continue;
            }
            let (Some(title), Some(body)) = (row["title"].as_str(), row["body"].as_str()) else {
                continue;
            };
            if title.is_empty()
                || title.encode_utf16().count() > 128
                || body.encode_utf16().count() > 512
            {
                continue;
            }
            let task = if kind == "todo" {
                task_id(row["taskId"].as_str().unwrap_or_default())
            } else {
                String::new()
            };
            self.last_id += 1;
            self.rows.push_back(Entry {
                kind: kind.into(),
                title: wide(title),
                body: wide(body),
                time,
                task,
                id: self.last_id,
                ..Entry::default()
            });
        }
        rewrite
    }
    fn saved(&self) -> Value {
        let entries: Vec<_> = self
            .rows
            .iter()
            .filter(|row| !private(&row.kind))
            .map(|row| {
                let mut value = json!({"kind":row.kind,"title":String::from_utf16_lossy(&row.title),
                "body":String::from_utf16_lossy(&row.body),"displayedAt":row.time});
                if !row.task.is_empty() {
                    value["taskId"] = json!(row.task)
                }
                value
            })
            .collect();
        json!({"version":1,"entries":entries})
    }
    fn delete(&mut self, id: u64, save: impl FnOnce(Value) -> bool) -> bool {
        let Some(index) = self.rows.iter().position(|row| row.id == id) else {
            return false;
        };
        let Some(row) = self.rows.remove(index) else {
            return false;
        };
        if !private(&row.kind) && !save(self.saved()) {
            self.rows.insert(index, row);
            return false;
        }
        true
    }
    fn trim(&mut self, limits: [i32; 3], mut forget: impl FnMut(u64)) {
        // Each actual chat row counts. "All" is a view and has no extra quota.
        let caps = [limits[0], limits[1], limits[2], LIMIT as i32];
        let mut used = [0; 4];
        self.rows.retain(|row| {
            let i = slot(&row.kind);
            used[i] += 1;
            let keep = used[i] <= caps[i];
            if !keep {
                forget(row.id)
            }
            keep
        })
    }
    fn shown(&mut self, pending: &mut Prepared, s: Sources, now: i64) -> Change {
        // One callback may be copied to multiple displays. Consume it even if
        // the source has already been revoked by the time a monitor paints.
        let Some(mut row) = pending.row.take() else {
            return Change::default();
        };
        if message(&row.kind) {
            if !s.active(&row.kind) || self.generation[slot(&row.kind)] != pending.generation {
                return Change::default();
            }
            if !s.preview {
                row.redact()
            } else if !row.key.is_empty()
                && let Some(i) = self
                    .rows
                    .iter()
                    .position(|old| old.kind == row.kind && !old.hidden && old.key == row.key)
            {
                let old = &mut self.rows[i];
                // A late shell-only duplicate must not undo a preview. Explicit
                // revocation uses redact() and increments the generation above.
                if old.title == row.title && old.body == row.body
                    || matches!(row.kind.as_str(), "wechat" | "qq")
                        && missing_body(&row.title, &row.body)
                        && !missing_body(&old.title, &old.body)
                {
                    return Change::default();
                }
                let id = old.id;
                old.title = row.title;
                old.body = row.body;
                if !row.thread.is_empty() {
                    old.thread = row.thread;
                }
                if !row.app.is_empty() {
                    old.app = row.app;
                }
                self.rows.make_contiguous()[..=i].rotate_right(1);
                return Change { id, save: false };
            }
        }
        row.time = now;
        self.last_id += 1;
        row.id = self.last_id;
        let change = Change {
            id: row.id,
            save: !private(&row.kind),
        };
        self.rows.push_front(row);
        change
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_inbox_create() -> *mut History {
    Box::into_raw(Box::default())
}
/// # Safety
/// Called once on the owning UI thread after closing all displays.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_inbox_drop(h: *mut History) {
    if !h.is_null() {
        drop(unsafe { Box::from_raw(h) })
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_inbox_load(
    h: &mut History,
    bytes: Bytes,
    valid: extern "C" fn(i64) -> bool,
) -> bool {
    h.load(bytes.bytes(), valid)
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_inbox_encode(h: &History, out: Writer) {
    out.put(h.saved())
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_inbox_delete(
    h: &mut History,
    id: u64,
    ctx: *mut c_void,
    save: extern "C" fn(*mut c_void, Bytes) -> bool,
) -> bool {
    h.delete(id, |v| save(ctx, Bytes::new(&v.to_string())))
}
#[repr(C)]
pub struct Destination {
    action: Action,
    key: Bytes,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_inbox_open(h: &History, id: u64, can_task: bool) -> Destination {
    let Some(row) = h.rows.iter().find(|row| row.id == id) else {
        return Destination {
            action: Action::None,
            key: Bytes::new(""),
        };
    };
    let (_, action) = source(&row.kind, false);
    if can_task && action == Action::Calendar && !row.task.is_empty() {
        Destination {
            action: Action::Task,
            key: Bytes::new(&row.task),
        }
    } else {
        Destination {
            action,
            key: Bytes::new(&row.kind),
        }
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_inbox_forget(h: &mut History, forget: Forget) -> bool {
    for kind in ["qq", "wechat", "ai"] {
        if forget.affects(kind) {
            h.generation[slot(kind)] += 1
        }
    }
    let mut changed = false;
    for row in &mut h.rows {
        if !row.hidden && forget.affects(&row.kind) {
            row.redact();
            changed = true
        }
    }
    changed
}
#[repr(C)]
pub struct View {
    kind: Bytes,
    name: Text,
    title: Text,
    body: Text,
    thread: Text,
    app: Text,
    id: u64,
    time: i64,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_inbox_view(
    h: &mut History,
    limits: &[i32; 3],
    english: bool,
    ctx: *mut c_void,
    erase: extern "C" fn(*mut c_void, u64),
    emit: extern "C" fn(*mut c_void, &View),
) {
    h.trim(*limits, |id| erase(ctx, id));
    let (title, body) = hidden(english);
    for row in &h.rows {
        let name = wide(source(&row.kind, english).0);
        emit(
            ctx,
            &View {
                kind: Bytes::new(&row.kind),
                name: borrow(&name),
                title: borrow(if row.hidden { &title } else { &row.title }),
                body: borrow(if row.hidden { &body } else { &row.body }),
                thread: borrow(&row.thread),
                app: borrow(&row.app),
                id: row.id,
                time: row.time,
            },
        )
    }
}
pub struct Prepared {
    generation: u64,
    row: Option<Entry>,
}
#[repr(C)]
pub struct Input {
    kind: Bytes,
    task: Bytes,
    key: Bytes,
    title: Text,
    body: Text,
    thread: Text,
    app: Text,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_inbox_prepare(h: &History, input: &Input) -> *mut Prepared {
    let kind = input.kind.string();
    let chat = message(kind);
    let title = clipped(input.title.view(), if chat { TITLE } else { 128 });
    if title.is_empty() || source(kind, false).0.is_empty() {
        return std::ptr::null_mut();
    }
    let row = Entry {
        kind: kind.into(),
        title: title.into(),
        body: clipped(input.body.view(), if chat { BODY } else { 512 }).into(),
        task: if chat {
            String::new()
        } else {
            task_id(input.task.string())
        },
        key: if chat && input.key.bytes().len() <= 256 {
            input.key.bytes().to_vec()
        } else {
            vec![]
        },
        thread: clipped(input.thread.view(), 300).into(),
        app: clipped(input.app.view(), 100).into(),
        ..Entry::default()
    };
    Box::into_raw(Box::new(Prepared {
        generation: h.generation[slot(kind)],
        row: Some(row),
    }))
}
/// # Safety
/// The last native shared callback releases its unique Rust allocation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_inbox_release(p: *mut Prepared) {
    if !p.is_null() {
        drop(unsafe { Box::from_raw(p) })
    }
}
#[repr(C)]
#[derive(Default)]
pub struct Change {
    id: u64,
    save: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_inbox_shown(
    h: &mut History,
    p: &mut Prepared,
    s: Sources,
    now: i64,
) -> Change {
    h.shown(p, s, now)
}

#[cfg(test)]
mod tests {
    use super::*;
    extern "C" fn valid(t: i64) -> bool {
        (1..=32535215999).contains(&t)
    }
    fn row(kind: &str, body: &str) -> Prepared {
        Prepared {
            generation: 0,
            row: Some(Entry {
                kind: kind.into(),
                title: wide("x"),
                body: wide(body),
                key: vec![7],
                thread: wide("y"),
                app: wide("z"),
                ..Entry::default()
            }),
        }
    }
    #[test]
    fn persistence_excludes_private_rows_and_restores_failed_delete() {
        let mut h = History::default();
        let data=br#"{"version":1,"entries":[{"displayedAt":1,"kind":"ai"},{"displayedAt":1,"kind":"todo","title":"x","body":"y","taskId":"a\u0000b"},{"displayedAt":1,"kind":"unknown"}]}"#;
        assert!(h.load(data, valid));
        assert_eq!(h.rows.len(), 1);
        assert!(h.rows[0].task.is_empty());
        let before = h.saved();
        assert!(!h.delete(1, |v| {
            assert_eq!(v["entries"], json!([]));
            false
        }));
        for source in ["qq", "wechat", "ai", "battery"] {
            let s = Sources {
                qq: true,
                wechat: true,
                ai: true,
                preview: true,
                ..Sources::default()
            };
            assert!(!h.shown(&mut row(source, "a"), s, 2).save);
        }
        assert_eq!(before, h.saved());
        assert!(h.delete(2, |_| panic!()));
        assert!(h.delete(1, |_| true));
        assert_eq!(h.saved()["entries"], json!([]));
    }
    #[test]
    fn wechat_revisions_keep_text_and_never_persist_the_conversation() {
        let mut h = History::default();
        let s = Sources {
            wechat: true,
            preview: true,
            ..Sources::default()
        };
        let hint = || {
            let mut hint = row("wechat", "收到一条消息");
            hint.row.as_mut().unwrap().title = wide("微信提醒");
            hint
        };
        assert_eq!(h.shown(&mut hint(), s, 1).id, 1);
        let mut full = row("wechat", "one\ntwo");
        full.row.as_mut().unwrap().thread.clear();
        assert_eq!(h.shown(&mut full, s, 2).id, 1);
        assert_eq!(h.shown(&mut hint(), s, 3).id, 0);
        assert_eq!(h.rows.len(), 1);
        assert_eq!(h.rows[0].body, wide("one\ntwo"));
        assert_eq!(h.rows[0].thread, wide("y"));
        assert_eq!(h.saved()["entries"], json!([]));
        let mut other = hint();
        other.row.as_mut().unwrap().key = vec![8];
        assert_eq!(h.shown(&mut other, s, 4).id, 2);
        assert!(lens_inbox_forget(
            &mut h,
            Forget {
                wechat: true,
                ..Forget::default()
            }
        ));
        assert!(h.rows.iter().all(|row| row.hidden && row.body.is_empty()));
        assert_eq!(h.shown(&mut row("wechat", "late"), s, 5).id, 0);
    }
    #[test]
    fn mirrors_revisions_and_privacy_epoch() {
        let mut h = History::default();
        let s = Sources {
            qq: true,
            preview: true,
            ..Sources::default()
        };
        let mut first = row("qq", "a");
        assert_eq!(h.shown(&mut first, s, 1).id, 1);
        assert_eq!(h.shown(&mut first, s, 2).id, 0);
        assert_eq!(h.shown(&mut row("qq", "a"), s, 3).id, 0);
        assert_eq!(h.shown(&mut row("todo", "b"), s, 4).id, 2);
        assert_eq!(h.shown(&mut row("qq", "c"), s, 5).id, 1);
        assert_eq!(h.rows[0].time, 1);
        assert_eq!(h.rows[0].body, wide("c"));
        assert!(lens_inbox_forget(
            &mut h,
            Forget {
                qq: true,
                ..Forget::default()
            }
        ));
        assert!(
            h.rows[0].hidden
                && h.rows[0].key.is_empty()
                && h.rows[0].thread.is_empty()
                && h.rows[0].app.is_empty()
        );
        assert_eq!(h.shown(&mut row("qq", "d"), s, 6).id, 0);
        let mut removed = vec![];
        h.trim([4, 0, 4], |id| removed.push(id));
        assert_eq!(removed, [1]);
    }
}

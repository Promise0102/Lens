//! Opt-in, local only. Begin at EOF and decode only the fields needed for notifications.
use crate::{
    files,
    hub::{Event, Notice},
    wire,
};
use chrono::DateTime;
use crossbeam_channel::{Sender, bounded, select};
use notify::{Config, RecommendedWatcher, RecursiveMode, Watcher};
use regex::Regex;
use serde::Deserialize;
use serde_json::value::RawValue;
use std::{
    collections::HashMap,
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{
        Arc, LazyLock,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime},
};
use zeroize::Zeroizing;

const LINE: usize = 96 << 10;
const READ: u64 = 4 << 20;
static ROLLOUT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)^[0-9]{4}/[0-9]{2}/[0-9]{2}/rollout-[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}-[0-9]{2}-[0-9]{2}(?:[.][0-9]+)?-([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})[.]jsonl$"
).unwrap()
});

fn short(s: &str, limit: usize) -> String {
    static PRIVATE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)(?:[a-z]:[\\/]|\\\\|/(?:users|home|root|etc|tmp)/|https?://|authorization:|bearer\s+|sk-[a-z0-9_-]{12,}|-----BEGIN |(?:token|password|api[_-]?key|passwd)\s*[:=]|powershell(?:\.exe)?\s|cmd(?:\.exe)?\s+/|[a-z0-9_+/=-]{48,})"
    ).unwrap()
    });
    static CONTROL: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]").unwrap());
    if s.contains(['`', '\r', '\n', '{', '}']) || PRIVATE.is_match(s) {
        return String::new();
    }
    let clean = CONTROL.replace_all(s, "");
    let mut chars = clean.trim().chars();
    let mut out: String = chars.by_ref().take(limit).collect();
    if chars.next().is_some() {
        out.pop();
        out.push('…');
    }
    out
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Question {
    title: String,
    question: String,
    #[serde(alias = "isSecret")]
    is_secret: bool,
    options: Option<Vec<Box<RawValue>>>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Payload {
    r#type: String,
    name: String,
    turn_id: String,
    call_id: String,
    source: Option<Box<RawValue>>,
    error: Option<Box<RawValue>>,
    arguments: Option<Box<RawValue>>,
    questions: Vec<Question>,
}

#[derive(Deserialize)]
struct Record {
    #[serde(default)]
    timestamp: String,
    r#type: String,
    payload: Payload,
}

fn options(q: Question) -> Vec<String> {
    #[derive(Deserialize)]
    struct Label {
        label: String,
    }
    q.options
        .into_iter()
        .flatten()
        .filter_map(|raw| {
            serde_json::from_str::<String>(raw.get()).ok().or_else(|| {
                serde_json::from_str::<Label>(raw.get())
                    .ok()
                    .map(|v| v.label)
            })
        })
        .map(|v| short(&v, 64))
        .filter(|s| !s.is_empty())
        .take(6)
        .collect()
}

fn arguments(raw: &RawValue) -> Option<Vec<Question>> {
    #[derive(Deserialize)]
    struct Args {
        questions: Vec<Question>,
    }
    if raw.get().len() > 48 << 10 {
        return None;
    }
    let decoded;
    let json = if raw.get().starts_with('"') {
        decoded = serde_json::from_str::<String>(raw.get()).ok()?;
        decoded.as_str()
    } else {
        raw.get()
    };
    Some(serde_json::from_str::<Args>(json).ok()?.questions)
}

struct Position {
    end: u64,
    created: SystemTime,
    skip: bool,
    agent: bool,
}

struct Tail {
    sessions: PathBuf,
    index: PathBuf,
    enabled: SystemTime,
    epoch: u64,
    positions: HashMap<PathBuf, Position>,
    seen: HashMap<[u8; 32], Instant>,
    tx: Sender<Event>,
    stopped: Arc<AtomicBool>,
}

impl Tail {
    fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    fn title(&self, id: &str) -> String {
        #[derive(Deserialize)]
        struct Title {
            id: String,
            thread_name: String,
        }
        let mut title = String::new();
        if let Some((mut f, meta)) = files::open(&self.index, u64::MAX, true) {
            let offset = meta.len().saturating_sub(READ);
            let mut buf = Zeroizing::new(Vec::new());
            if f.seek(SeekFrom::Start(offset)).is_ok() && f.take(READ).read_to_end(&mut buf).is_ok()
            {
                for line in buf.split(|&b| b == b'\n').skip(usize::from(offset != 0)) {
                    if self.stopped() {
                        break;
                    }
                    if line.len() > 16384
                        || !line
                            .windows(id.len())
                            .any(|w| w.eq_ignore_ascii_case(id.as_bytes()))
                    {
                        continue;
                    }
                    if let Ok(row) = serde_json::from_slice::<Title>(line) {
                        if row.id.eq_ignore_ascii_case(id) {
                            title = short(&row.thread_name, 60);
                        }
                    }
                }
            }
        }
        if title.is_empty() {
            "未命名对话".into()
        } else {
            title
        }
    }

    fn once(&mut self, id: &str, kind: &str, key: &str) -> bool {
        let digest = wire::hash(format!("{id}\0{kind}\0{key}").as_bytes());
        if self
            .seen
            .get(&digest)
            .is_some_and(|at| at.elapsed().as_secs() < 300)
        {
            return false;
        }
        if self.seen.len() >= 512 {
            self.seen.retain(|_, at| at.elapsed().as_secs() <= 60);
            if self.seen.len() >= 512 {
                self.seen.clear();
            }
        }
        self.seen.insert(digest, Instant::now());
        true
    }

    fn emit(&self, note: Notice) {
        if !self.stopped() {
            let _ = self.tx.try_send(Event::Internal(self.epoch, note));
        }
    }

    fn line(&mut self, id: &str, p: &mut Position, line: &[u8]) {
        let Ok(rec) = serde_json::from_slice::<Record>(line) else {
            return;
        };
        let v = rec.payload;
        if rec.r#type == "session_meta" {
            p.agent = v.source.is_some_and(|s| s.get().contains("subagent"));
            return;
        }
        if !rec.timestamp.is_empty() {
            let Ok(time) = DateTime::parse_from_rfc3339(&rec.timestamp) else {
                return;
            };
            let stamp = SystemTime::from(time);
            let now = SystemTime::now();
            if stamp < self.enabled - Duration::from_secs(1)
                || stamp < now - Duration::from_secs(180)
                || stamp > now + Duration::from_secs(120)
            {
                return;
            }
        }
        if rec.r#type == "event_msg"
            && matches!(v.r#type.as_str(), "task_complete" | "turn_complete")
        {
            let key = if v.turn_id.is_empty() {
                rec.timestamp
            } else {
                v.turn_id
            };
            if v.error.is_none() && !key.is_empty() && self.once(id, "done", &key) {
                self.emit(Notice {
                    kind: "done".into(),
                    app: "Codex".into(),
                    title: self.title(id),
                    ..Notice::default()
                });
            }
            return;
        }
        let questions = match (rec.r#type.as_str(), v.r#type.as_str()) {
            ("response_item", "function_call")
                if matches!(
                    v.name.as_str(),
                    "request_user_input"
                        | "request_user_input_async"
                        | "functions.request_user_input"
                        | "functions.request_user_input_async"
                ) =>
            {
                v.arguments
                    .as_deref()
                    .and_then(arguments)
                    .unwrap_or_default()
            }
            ("event_msg", "request_user_input" | "request_user_input_async") => v.questions,
            _ => return,
        };
        if !(1..=8).contains(&questions.len()) {
            return;
        }
        let title = self.title(id);
        for q in questions {
            if q.is_secret {
                continue;
            }
            let text = short(
                if q.question.is_empty() {
                    &q.title
                } else {
                    &q.question
                },
                160,
            );
            if !text.is_empty() && self.once(id, "choice", &format!("{}\0{}", v.call_id, text)) {
                self.emit(Notice {
                    kind: "choice".into(),
                    app: "Codex".into(),
                    title: title.clone(),
                    question: text,
                    options: options(q),
                });
            }
        }
    }

    fn update(&mut self, path: &Path, initial: bool) {
        let Ok(rel) = path.strip_prefix(&self.sessions) else {
            return;
        };
        let key = rel.to_string_lossy().replace('\\', "/");
        let Some(caps) = ROLLOUT.captures(&key) else {
            return;
        };
        if initial {
            // Establish EOF from metadata alone, without reading old transcripts.
            if let Ok(info) = fs::symlink_metadata(path) {
                if let Ok(created) = info.created() {
                    self.positions.insert(
                        path.into(),
                        Position {
                            end: info.len(),
                            created,
                            skip: false,
                            agent: false,
                        },
                    );
                }
            }
            return;
        }
        let Some((mut f, info)) = files::open(path, u64::MAX, true) else {
            return;
        };
        let Ok(created) = info.created() else { return };
        let mut pos = self
            .positions
            .remove(path)
            .filter(|p| p.created == created && p.end <= info.len())
            .unwrap_or(Position {
                end: if created < self.enabled {
                    info.len()
                } else {
                    0
                },
                created,
                skip: false,
                agent: false,
            });
        if !pos.agent && info.len() > pos.end {
            let id = caps[1].to_ascii_lowercase();
            if info.len() - pos.end > READ {
                pos.end = info.len() - READ;
                pos.skip = true;
            }
            let mut buf = Zeroizing::new(Vec::new());
            if f.seek(SeekFrom::Start(pos.end)).is_ok()
                && f.take(info.len() - pos.end).read_to_end(&mut buf).is_ok()
            {
                for chunk in buf.split_inclusive(|&b| b == b'\n') {
                    if self.stopped() || pos.agent {
                        break;
                    }
                    if chunk.last() != Some(&b'\n') {
                        if !pos.skip && chunk.len() < LINE {
                            break;
                        }
                        pos.skip = true;
                    } else {
                        if !pos.skip && chunk.len() <= LINE {
                            self.line(&id, &mut pos, chunk);
                        }
                        pos.skip = false;
                    }
                    pos.end += chunk.len() as u64;
                }
            }
        }
        self.positions.insert(path.into(), pos);
    }

    fn scan(&mut self, path: &Path, depth: u8, initial: bool) {
        if !files::safe_path(path) {
            return;
        }
        let Ok(entries) = fs::read_dir(path) else {
            return;
        };
        for entry in entries.flatten() {
            if self.stopped() {
                break;
            }
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if depth == 3 {
                self.update(&entry.path(), initial);
            } else if name.len() == if depth == 0 { 4 } else { 2 }
                && name.bytes().all(|c| c.is_ascii_digit())
            {
                self.scan(&entry.path(), depth + 1, initial);
            }
        }
    }
}

pub struct Watch {
    stop: Sender<()>,
    stopped: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        let _ = self.stop.try_send(());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub fn start(epoch: u64, tx: Sender<Event>) -> Option<Watch> {
    let root = std::env::var_os("CODEX_HOME")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join(".codex")))?;
    watch_at(&root, epoch, tx, None)
}

fn watch_at(
    home: &Path,
    epoch: u64,
    tx: Sender<Event>,
    ready: Option<Sender<()>>,
) -> Option<Watch> {
    let sessions = home.join("sessions");
    if !files::safe_path(&sessions) {
        return None;
    }
    let stopped = Arc::new(AtomicBool::new(false));
    let mut tail = Tail {
        sessions: sessions.clone(),
        index: home.join("session_index.jsonl"),
        enabled: SystemTime::now(),
        epoch,
        tx,
        stopped: stopped.clone(),
        positions: HashMap::new(),
        seen: HashMap::new(),
    };
    let (stop, cancel) = bounded(1);
    let (updates, events) = bounded(64);
    let overflow = Arc::new(AtomicBool::new(false));
    let flag = overflow.clone();
    let mut watcher = RecommendedWatcher::new(
        move |event: notify::Result<notify::Event>| {
            if updates.try_send(event).is_err() {
                flag.store(true, Ordering::Release);
            }
        },
        Config::default().with_follow_symlinks(false),
    )
    .ok()?;
    watcher.watch(&sessions, RecursiveMode::Recursive).ok()?;
    let worker = thread::Builder::new().spawn(move || {
        let _watcher = watcher;
        tail.scan(&sessions, 0, true);
        if let Some(tx) = ready { let _ = tx.try_send(()); }
        while !tail.stopped() {
            select! {
                recv(cancel) -> _ => break,
                recv(events) -> event => {
                    let Ok(event) = event else { break };
                    match event {
                        Ok(e) if !e.need_rescan() && !overflow.swap(false, Ordering::AcqRel) => {
                            for path in e.paths { if !tail.stopped() { tail.update(&path, false); } }
                        }
                        _ => tail.scan(&sessions, 0, false),
                    }
                }
            }
        }
    }).ok()?;
    Some(Watch {
        stop,
        stopped,
        worker: Some(worker),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn redact_sensitive_and_control_fields() {
        for s in [
            "https://example.test",
            "x\nz",
            "token=fake",
            "cmd /c task",
            r"C:\mock",
            "/home/demo",
            "api_key = x",
            "Bearer fake",
        ] {
            assert!(short(s, 60).is_empty());
        }
        assert_eq!(short("含\u{202e}方向控制", 60), "含方向控制");
        assert_eq!(short(&"文".repeat(100), 60).chars().count(), 60);
    }

    fn append(path: &Path, text: &str) {
        let mut f = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap();
        f.write_all(text.as_bytes()).unwrap();
    }

    #[test]
    fn opt_in_eof_partial_lines_and_revocation() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join(r"sessions\2026\01\02");
        fs::create_dir_all(&root).unwrap();
        let id = "12345678-0000-4000-8000-100000000001";
        let path = root.join(format!("rollout-2026-01-02T01-02-03-{id}.jsonl"));
        let index = dir.path().join("session_index.jsonl");
        append(
            &index,
            &format!("{{\"id\":\"{id}\",\"thread_name\":\"模拟\"}}\n"),
        );
        let done = "{\"type\":\"event_msg\",\"payload\":{\"type\":\"task_complete\",\"turn_id\":\"ok\",\"last_agent_message\":\"ignore\"}}\n";
        append(&path, done);
        let (tx, rx) = bounded(16);
        let (ready, start) = bounded(1);
        let watch = watch_at(dir.path(), 3, tx, Some(ready)).unwrap();
        start.recv_timeout(Duration::from_secs(4)).unwrap();
        append(
            &path,
            concat!(
                "{\"type\":\"event_msg\",\"payload\":{\"type\":\"request_user_input\",\"questions\":[{\"question\":\"PIN?\",\"isSecret\":true}]}}\n",
                "{\"type\":\"event_msg\",\"payload\":{\"type\":\"turn_complete\",\"turn_id\":\"x\",\"error\":true}}\n",
                "{\"timestamp\":\"2020-01-01T00:00:00Z\",\"type\":\"event_msg\",\"payload\":{\"type\":\"task_complete\",\"turn_id\":\"old\"}}\n",
                "{\"type\":\"response_item\",\"payload\":{\"type\":\"function_call_output\",\"output\":\"task_complete\"}}\n"
            ),
        );
        append(&path, &format!("{}\n", "a".repeat(LINE * 2)));
        append(
            &path,
            r#"{"type":"response_item","payload":{"type":"function_call","name":"request_user_input_async","#,
        );
        assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());
        append(
            &path,
            r#""call_id":"test","arguments":"{\"questions\":[{\"title\":\"选择？\",\"options\":[\"甲\",{\"label\":\"乙\"}]}]}"}}"#,
        );
        append(&path, "\n");
        let Event::Internal(3, choice) = rx.recv_timeout(Duration::from_secs(4)).unwrap() else {
            panic!()
        };
        assert_eq!(
            (
                choice.kind.as_str(),
                choice.title.as_str(),
                choice.question.as_str()
            ),
            ("choice", "模拟", "选择？")
        );
        assert_eq!(choice.options, ["甲", "乙"]);
        append(&path, done);
        append(&path, done);
        let Event::Internal(3, notice) = rx.recv_timeout(Duration::from_secs(4)).unwrap() else {
            panic!()
        };
        assert_eq!(notice.kind, "done");
        assert!(notice.question.is_empty());
        let agent =
            root.join("rollout-2026-01-02T01-02-03-12345678-0000-4000-8000-100000000002.jsonl");
        append(
            &agent,
            "{\"type\":\"session_meta\",\"payload\":{\"source\":{\"subagent\":\"task\"}}}\n",
        );
        append(&agent, done);
        assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());
        drop(watch);
        append(&path, done);
        assert!(rx.is_empty());
    }
}

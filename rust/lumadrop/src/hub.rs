//! The main loop owns all state. Bounded queues keep a slow phone independent.
use crate::{
    credentials::Credentials,
    files,
    wire::{self, Identity, Link, Pending},
};
use crossbeam_channel::Sender;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{BufRead, Read},
    net::{Ipv4Addr, Shutdown, TcpStream},
    path::Path,
    sync::{
        Arc, LazyLock,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Command {
    action: String,
    id: String,
    paths: Vec<String>,
    kind: String,
    app: String,
    enabled: Option<bool>,
}

pub enum Event {
    Stop,
    Command(Command),
    Authenticated(u64, Identity, bool, Link),
    Closed(u64),
    Internal(u64, Notice),
}

pub fn input(mut stdin: impl BufRead, tx: Sender<Event>) {
    const MAX: u64 = 256 << 10;
    let mut line = Vec::new();
    loop {
        line.clear();
        match stdin.by_ref().take(MAX + 1).read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => break,
            Ok(n) if n > MAX as usize => break,
            _ => {}
        }
        let Ok(cmd) = serde_json::from_slice::<Command>(&line) else {
            continue;
        };
        if cmd.action == "stop" || tx.send(Event::Command(cmd)).is_err() {
            break;
        }
    }
    let _ = tx.send(Event::Stop);
}

#[derive(Debug, Serialize, Default)]
pub struct Notice {
    pub kind: String,
    pub app: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub question: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
}

struct Connection {
    local: Ipv4Addr,
    raw: Arc<TcpStream>,
}

impl Drop for Connection {
    fn drop(&mut self) {
        let _ = self.raw.shutdown(Shutdown::Both);
    }
}

struct Phone {
    tag: u64,
    files_only: bool,
    link: Link,
    conn: Connection,
}

pub struct Hub {
    pub tx: Sender<Event>,
    pub history: Vec<Identity>,
    pub waiting: bool,
    pub heartbeat: Duration,
    pending: HashMap<u64, Connection>,
    live: HashMap<String, Phone>,
    serial: u64,
    codex: bool,
    epoch: Arc<AtomicU64>,
    seen: HashMap<[u8; 32], Instant>,
}

impl Hub {
    pub fn new(dir: &Path, tx: Sender<Event>) -> Self {
        let mut history = Vec::new();
        if let Some(rows) = files::limited(&dir.join("phones.json"), 4096)
            .and_then(|b| serde_json::from_slice::<Vec<Identity>>(&b).ok())
            .filter(|r| r.len() <= 2)
        {
            for id in rows {
                if wire::valid_id(&id.id)
                    && wire::valid_name(&id.name)
                    && !history.iter().any(|i: &Identity| i.id == id.id)
                {
                    history.push(id);
                }
            }
        }
        Self {
            tx,
            history,
            waiting: true,
            heartbeat: Duration::from_secs(12),
            pending: HashMap::new(),
            live: HashMap::new(),
            serial: 0,
            codex: false,
            epoch: Arc::default(),
            seen: HashMap::new(),
        }
    }

    pub fn state(&self) -> Value {
        if self.waiting {
            return json!({"type": "waiting"});
        }
        let phones: Vec<_> = self.history.iter().map(|row| {
            json!({"id": row.id, "name": row.name, "online": self.live.contains_key(&row.id)})
        }).collect();
        json!({"type": "devices", "phones": phones})
    }

    pub fn subscription(&self) -> Option<u64> {
        (!self.waiting && self.codex && self.live.values().any(|p| !p.files_only))
            .then(|| self.epoch.load(Ordering::Acquire))
    }

    pub fn accept(&mut self, local: Ipv4Addr, stream: TcpStream, creds: Arc<Credentials>) {
        if self.pending.len() >= 4 || stream.set_nonblocking(false).is_err() {
            return;
        }
        self.serial = self.serial.wrapping_add(1);
        let tag = self.serial;
        let raw = Arc::new(stream);
        self.pending.insert(
            tag,
            Connection {
                local,
                raw: raw.clone(),
            },
        );
        let tx = self.tx.clone();
        let epoch = self.epoch.clone();
        let heartbeat = self.heartbeat;
        if thread::Builder::new()
            .spawn(move || {
                wire::session(raw, &creds, heartbeat, &epoch, |id, mode, link| {
                    let _ = tx.send(Event::Authenticated(tag, id, mode, link));
                });
                let _ = tx.send(Event::Closed(tag));
            })
            .is_err()
        {
            self.pending.remove(&tag);
        }
    }

    pub fn disconnect(&mut self, local: Ipv4Addr) {
        self.pending.retain(|_, c| c.local != local);
        self.live.retain(|_, p| p.conn.local != local);
    }

    fn register(&mut self, tag: u64, id: Identity, files_only: bool, link: Link) -> bool {
        let Some(conn) = self.pending.remove(&tag) else {
            return false;
        };
        if self.live.len() >= 2 && !self.live.contains_key(&id.id) {
            return false;
        }
        self.history.retain(|row| row.id != id.id);
        self.history
            .sort_by_key(|row| !self.live.contains_key(&row.id));
        self.history.truncate(1);
        self.history.insert(0, id.clone());
        // Replacing the same ID shuts down its old connection and discards queued work.
        self.live.insert(
            id.id.clone(),
            Phone {
                tag,
                files_only,
                link,
                conn,
            },
        );
        let _ = self.live[&id.id].link.ready.try_send(());
        true
    }

    pub fn handle(&mut self, event: Event) -> bool {
        match event {
            Event::Authenticated(tag, id, mode, link) => return self.register(tag, id, mode, link),
            Event::Closed(tag) => {
                self.pending.remove(&tag);
                let n = self.live.len();
                self.live.retain(|_, p| p.tag != tag);
                return n != self.live.len();
            }
            Event::Command(job) => match job.action.as_str() {
                "send"
                    if wire::valid_id(&job.id)
                        && (1..=32).contains(&job.paths.len())
                        && job.paths.iter().all(|s| files::local(s)) =>
                {
                    if let Some(p) = self.live.get(&job.id) {
                        let _ = p.link.files.try_send(job.paths);
                    }
                }
                "codex" => {
                    if let Some(enabled) = job.enabled {
                        if self.codex != enabled {
                            self.codex = enabled;
                            self.revoke();
                        }
                        return true;
                    }
                }
                "notify" => self.notify(
                    Notice {
                        kind: job.kind,
                        app: job.app,
                        ..Notice::default()
                    },
                    None,
                ),
                _ => {}
            },
            Event::Internal(epoch, note)
                if self.subscription() == Some(epoch) && note.app == "Codex" =>
            {
                self.notify(note, Some(epoch))
            }
            _ => {}
        }
        false
    }

    pub fn revoke(&mut self) {
        self.epoch.fetch_add(1, Ordering::AcqRel);
        self.seen.clear();
    }

    fn notify(&mut self, mut note: Notice, epoch: Option<u64>) {
        static APP: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"^[\pL\p{Nd} _+\-]{1,32}$").unwrap());
        note.app = note.app.trim().into();
        if !matches!(note.kind.as_str(), "done" | "choice" | "progress")
            || note.app.len() > 64
            || !APP.is_match(&note.app)
            || !self.live.values().any(|p| !p.files_only)
        {
            return;
        }
        let Ok(bytes) = serde_json::to_vec(&note) else {
            return;
        };
        if bytes.len() > 8192 {
            return;
        }
        let digest = wire::hash(&bytes);
        let interval = Duration::from_secs(if note.kind == "progress" { 10 } else { 1 });
        if self
            .seen
            .get(&digest)
            .is_some_and(|at| at.elapsed() < interval)
        {
            return;
        }
        if self.seen.len() >= 128 {
            self.seen
                .retain(|_, at| at.elapsed() < Duration::from_secs(10));
            if self.seen.len() >= 128 {
                if let Some((&oldest, _)) = self.seen.iter().min_by_key(|(_, t)| *t) {
                    self.seen.remove(&oldest);
                }
            }
        }
        self.seen.insert(digest, Instant::now());
        let mut frame = vec![2];
        frame.extend((bytes.len() as u16).to_be_bytes());
        frame.extend(bytes);
        let frame = Arc::new(frame);
        for p in self.live.values().filter(|p| !p.files_only) {
            let _ = p.link.notes.try_send(Pending {
                frame: frame.clone(),
                epoch,
            });
        }
    }
}

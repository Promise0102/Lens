//! LumaDrop/1 framing. Each phone has exactly one ordered I/O loop.
use crate::{credentials::Credentials, files};
use aws_lc_rs::{
    digest, hmac,
    rand::{SecureRandom, SystemRandom},
};
use crossbeam_channel::{Receiver, Sender, bounded, select};
use rustls::{ServerConnection, StreamOwned};
use serde::{Deserialize, Serialize};
use std::{
    io::{self, Read, Write},
    net::TcpStream,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
pub struct Identity {
    pub id: String,
    pub name: String,
}

pub fn valid_id(s: &str) -> bool {
    s.len() == 32
        && s.bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

pub fn valid_name(s: &str) -> bool {
    s.len() <= 120 && !s.trim().is_empty() && !s.chars().any(files::forbidden)
}

pub fn hash(data: &[u8]) -> [u8; 32] {
    digest::digest(&digest::SHA256, data)
        .as_ref()
        .try_into()
        .unwrap()
}

pub fn identity(install: &[u8]) -> String {
    use std::fmt::Write;
    let mut id = String::with_capacity(32);
    for b in &hash(install)[..16] {
        write!(id, "{b:02x}").unwrap();
    }
    id
}

pub struct Pending {
    pub frame: Arc<Vec<u8>>,
    pub epoch: Option<u64>,
}

pub struct Link {
    pub ready: Sender<()>,
    pub files: Sender<Vec<String>>,
    pub notes: Sender<Pending>,
}

// Stream timeouts alone would restart on every partial TLS record. Recompute
// against one absolute deadline for each challenge, write or acknowledgement.
struct Timed {
    stream: Arc<TcpStream>,
    until: Instant,
}

impl Timed {
    fn remaining(&self) -> io::Result<Duration> {
        self.until
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
            .ok_or(io::ErrorKind::TimedOut.into())
    }
}

impl Read for Timed {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        self.stream.set_read_timeout(Some(self.remaining()?))?;
        self.stream.as_ref().read(b)
    }
}

impl Write for Timed {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.stream.set_write_timeout(Some(self.remaining()?))?;
        self.stream.as_ref().write(b)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

type Socket = StreamOwned<ServerConnection, Timed>;

fn challenge(c: &mut Socket, key: &[u8]) -> Option<(Identity, bool)> {
    let mut nonce = [0; 32];
    SystemRandom::new().fill(&mut nonce).ok()?;
    c.write_all(&nonce).ok()?;
    c.flush().ok()?;
    let mut header = [0; 34];
    c.read_exact(&mut header).ok()?;
    let len = usize::from(u16::from_be_bytes([header[32], header[33]]));
    if !(1..=120).contains(&len) {
        return None;
    }
    let mut payload = vec![0; len + 32];
    c.read_exact(&mut payload).ok()?;
    let (name, mac) = payload.split_at(len);
    let key = hmac::Key::new(hmac::HMAC_SHA256, key);
    let matches = |scope: &[u8]| {
        let msg = [scope, &nonce, &header, name].concat();
        hmac::verify(&key, &msg, mac).is_ok()
    };
    let files_only = !matches(b"LumaDrop/1");
    if files_only && !matches(b"LumaDrop/1-files") {
        return None;
    }
    let name = std::str::from_utf8(name).ok()?;
    valid_name(name).then(|| {
        (
            Identity {
                id: identity(&header[..32]),
                name: name.into(),
            },
            files_only,
        )
    })
}

fn send(c: &mut Socket, data: &[u8]) -> io::Result<()> {
    c.sock.until = Instant::now() + Duration::from_secs(30);
    c.write_all(data)?;
    c.flush()
}

fn ack(c: &mut Socket, want: u8, seconds: u64) -> io::Result<()> {
    c.sock.until = Instant::now() + Duration::from_secs(seconds);
    let mut reply = [0];
    c.read_exact(&mut reply)?;
    if reply != [want] {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}

fn file(c: &mut Socket, path: &Path, buf: &mut [u8]) -> io::Result<()> {
    // Only the local parent supplies paths. Invalid or vanished files emit no frame.
    let Some((mut f, info)) = files::open(path, 4 << 30, false) else {
        return Ok(());
    };
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return Ok(());
    };
    let mut left = info.len();
    let mut header = vec![1];
    header.extend((name.len() as u16).to_be_bytes());
    header.extend(name.as_bytes());
    header.extend(left.to_be_bytes());
    send(c, &header)?;
    while left != 0 {
        let size = left.min(buf.len() as u64) as usize;
        f.read_exact(&mut buf[..size])?;
        send(c, &buf[..size])?;
        left -= size as u64;
    }
    ack(c, 1, 90)
}

fn serve(
    mut c: Socket,
    files: Receiver<Vec<String>>,
    notes: Receiver<Pending>,
    epoch: &AtomicU64,
    heartbeat: Duration,
) -> io::Result<()> {
    send(&mut c, &[1])?;
    let mut next = Instant::now() + heartbeat;
    loop {
        select! {
            recv(files) -> paths => {
                let Ok(batch) = paths else { return Ok(()) };
                let mut buf = vec![0; 64 << 10];
                for path in batch {
                    file(&mut c, Path::new(&path), &mut buf)?;
                }
            }
            recv(notes) -> item => {
                let Ok(note) = item else { return Ok(()) };
                if note.epoch.is_some_and(|n| n != epoch.load(Ordering::Acquire)) {
                    continue;
                }
                send(&mut c, &note.frame)?;
                ack(&mut c, 2, 10)?;
            }
            default(next.saturating_duration_since(Instant::now())) => {
                send(&mut c, &[0])?;
                ack(&mut c, 0, 8)?;
            }
        }
        next = Instant::now() + heartbeat;
    }
}

pub fn session(
    stream: Arc<TcpStream>,
    creds: &Credentials,
    heartbeat: Duration,
    epoch: &AtomicU64,
    register: impl FnOnce(Identity, bool, Link),
) -> Option<()> {
    let conn = ServerConnection::new(creds.server.clone()).ok()?;
    let io = Timed {
        stream,
        until: Instant::now() + Duration::from_secs(10),
    };
    let mut c = StreamOwned::new(conn, io);
    let (phone, files_only) = challenge(&mut c, &creds.key[..])?;
    let (files, batches) = bounded(4);
    let (notes, messages) = bounded(24);
    let (ready, registered) = bounded(1);
    register(
        phone,
        files_only,
        Link {
            ready,
            files,
            notes,
        },
    );
    registered.recv_timeout(Duration::from_secs(10)).ok()?;
    serve(c, batches, messages, epoch, heartbeat).ok()
}

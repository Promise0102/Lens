use crate::{
    credentials::{self, Credentials, Stamp},
    hub::Hub,
};
use std::{
    collections::{HashMap, HashSet},
    io,
    net::{Ipv4Addr, TcpListener},
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetIpAddrTable, MIB_IPADDRROW_XP, MIB_IPADDRTABLE,
};

pub fn local(ip: Ipv4Addr) -> bool {
    ip.is_private() || matches!(ip.octets(), [100, 64..=127, _, _])
}

fn addresses() -> HashSet<Ipv4Addr> {
    let mut size = 0;
    // SAFETY: first ask for size, then supply a u32-aligned buffer of that size.
    unsafe { GetIpAddrTable(std::ptr::null_mut(), &mut size, 0) };
    if !(4..=16 << 20).contains(&size) {
        return HashSet::new();
    }
    let mut words = vec![0u32; (size as usize).div_ceil(4)];
    if unsafe { GetIpAddrTable(words.as_mut_ptr().cast(), &mut size, 0) } != 0 {
        return HashSet::new();
    }
    let offset = std::mem::offset_of!(MIB_IPADDRTABLE, table) / 4;
    words[offset..]
        .chunks_exact(size_of::<MIB_IPADDRROW_XP>() / 4)
        .take(words[0] as usize)
        .map(|row| Ipv4Addr::from(row[0].to_ne_bytes()))
        .filter(|ip| local(*ip))
        .collect()
}

pub struct Network {
    creds: Option<Arc<Credentials>>,
    stamp: Option<Stamp>,
    listeners: HashMap<Ipv4Addr, TcpListener>,
    next: Instant,
    retry: Duration,
}

impl Network {
    pub fn new() -> Self {
        Self {
            creds: None,
            stamp: None,
            listeners: HashMap::new(),
            next: Instant::now(),
            retry: Duration::from_secs(1),
        }
    }

    fn refresh(&mut self, home: &Path, hub: &mut Hub) {
        let stamp = credentials::stamp(home);
        if stamp.is_none() || self.creds.is_none() || self.stamp != stamp {
            let fresh = stamp.and_then(|_| Credentials::load(home)).map(Arc::new);
            if !self
                .creds
                .as_ref()
                .zip(fresh.as_ref())
                .is_some_and(|(a, b)| a.same_pair(b))
            {
                for (ip, _) in self.listeners.drain() {
                    hub.disconnect(ip);
                }
            }
            self.creds = fresh;
            self.stamp = stamp;
        }
        if self.creds.is_some() {
            let found = addresses();
            self.listeners.retain(|ip, _| {
                if found.contains(ip) {
                    return true;
                }
                hub.disconnect(*ip);
                false
            });
            for ip in found {
                if self.listeners.contains_key(&ip) {
                    continue;
                }
                if let Ok(listener) = TcpListener::bind((ip, 6780)) {
                    if listener.set_nonblocking(true).is_ok() {
                        self.listeners.insert(ip, listener);
                    }
                }
            }
        }
        self.next = Instant::now()
            + if self.listeners.is_empty() {
                let wait = self.retry;
                self.retry = (self.retry * 2).min(Duration::from_secs(8));
                wait
            } else {
                self.retry = Duration::from_secs(1);
                Duration::from_secs(10)
            };
    }

    pub fn poll(&mut self, home: &Path, hub: &mut Hub) -> bool {
        let mut changed = false;
        if Instant::now() >= self.next {
            self.refresh(home, hub);
            changed = true;
        }
        if let Some(creds) = &self.creds {
            self.listeners.retain(|local_ip, listener| {
                // Bound work per cycle so stdin/stop cannot be starved by new peers.
                for _ in 0..8 {
                    match listener.accept() {
                        Ok((stream, addr)) => {
                            if matches!(addr.ip(), std::net::IpAddr::V4(ip) if local(ip)) {
                                hub.accept(*local_ip, stream, creds.clone());
                            }
                        }
                        Err(err) if err.kind() == io::ErrorKind::WouldBlock => break,
                        Err(err) if err.kind() == io::ErrorKind::ConnectionAborted => continue,
                        Err(_) => {
                            hub.disconnect(*local_ip);
                            changed = true;
                            return false;
                        }
                    }
                }
                true
            });
        }
        hub.waiting = self.listeners.is_empty();
        changed
    }

    pub fn wait(&self) -> Duration {
        let left = self.next.saturating_duration_since(Instant::now());
        if self.listeners.is_empty() {
            left
        } else {
            left.min(Duration::from_millis(80))
        }
    }
}

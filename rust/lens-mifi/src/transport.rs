//! Same-origin, read-only card transport. Neither credentials nor complete
//! responses are written to disk or passed to the desktop card pipe.
use crate::{settings, values::Data};
use std::{
    ffi::c_void,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use url::{Host, Url};
use windows::{
    Win32::Networking::WinHttp::*,
    core::{HSTRING, PCWSTR, w},
};
use zeroize::Zeroizing;

#[derive(Clone)]
pub struct Transport {
    origin: Url,
    proof: Arc<Zeroizing<String>>,
    stop: Arc<AtomicBool>,
}
struct Http(*mut c_void);
impl Drop for Http {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}
impl Http {
    fn handle(ptr: *mut c_void) -> Option<Self> {
        (!ptr.is_null()).then_some(Self(ptr))
    }
}

const PATHS: [(&str, usize); 3] = [
    ("/api/info", 65536),
    ("/api/current_band", 65536),
    ("/api/sms", 2 << 20),
];
impl Transport {
    pub fn reachable(origin: &str) -> bool {
        if cfg!(feature = "fixture") {
            return false;
        }
        let Some(origin) = settings::parse(origin) else {
            return false;
        };
        #[cfg(test)]
        if origin.host_str() != Some("127.0.0.1") {
            return false;
        }
        let probe = Self {
            origin,
            proof: Arc::new(Zeroizing::new(String::new())),
            stop: Arc::default(),
        };
        probe
            .get("/", 0)
            .is_some_and(|(status, _)| (200..300).contains(&status))
    }
    pub fn new(origin: &str, proof: String) -> Option<Self> {
        let proof = Zeroizing::new(proof);
        if proof.is_empty() || proof.len() > 4096 || !proof.bytes().all(|b| b.is_ascii_graphic()) {
            return None;
        }
        let origin = settings::parse(origin)?;
        if cfg!(feature = "fixture") {
            return None;
        }
        #[cfg(test)]
        if origin.host_str() != Some("127.0.0.1") {
            return None;
        }
        Some(Self {
            origin,
            proof: Arc::new(proof),
            stop: Arc::default(),
        })
    }
    pub fn at_origin(&self, origin: &str) -> bool {
        !self.stop.load(Ordering::Acquire) && self.origin.as_str() == origin
    }
    pub fn matches(&self, origin: &str, proof: &str) -> bool {
        self.at_origin(origin) && self.proof.as_str() == proof
    }
    pub fn cancel(&self) {
        self.stop.store(true, Ordering::Release);
    }
    fn get(&self, path: &str, limit: usize) -> Option<(u32, String)> {
        let deadline = Instant::now() + Duration::from_secs(7);
        let host = match self.origin.host()? {
            Host::Domain(s) => s.into(),
            Host::Ipv4(i) => i.to_string(),
            Host::Ipv6(i) => i.to_string(),
        };
        let port = self.origin.port_or_known_default()?;
        let secure = if self.origin.scheme() == "https" {
            WINHTTP_FLAG_SECURE
        } else {
            WINHTTP_OPEN_REQUEST_FLAGS(0)
        };
        let null = PCWSTR::null();
        let disabled =
            WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_AUTHENTICATION;
        if self.stop.load(Ordering::Acquire) {
            return None;
        }
        // SAFETY: all handles are local to this thread. Buffers and request
        // headers live until the synchronous WinHTTP calls have returned.
        unsafe {
            let agent = Http::handle(WinHttpOpen(
                w!("Lens-WiFi"),
                WINHTTP_ACCESS_TYPE_NO_PROXY,
                null,
                null,
                0,
            ))?;
            WinHttpSetTimeouts(agent.0, 2000, 2500, 3000, 5000).ok()?;
            let connection = Http::handle(WinHttpConnect(agent.0, &HSTRING::from(host), port, 0))?;
            let req = Http::handle(WinHttpOpenRequest(
                connection.0,
                w!("GET"),
                &HSTRING::from(path),
                null,
                null,
                std::ptr::null(),
                secure,
            ))?;
            WinHttpSetOption(
                Some(req.0),
                WINHTTP_OPTION_DISABLE_FEATURE,
                Some(&disabled.to_ne_bytes()),
            )
            .ok()?;
            let mut headers = Zeroizing::new(
                "Cache-Control: no-store\r\n"
                    .encode_utf16()
                    .collect::<Vec<_>>(),
            );
            if !self.proof.is_empty() {
                headers.reserve(self.proof.len() + 32);
                headers.extend("Authorization: Bearer ".encode_utf16());
                headers.extend(self.proof.encode_utf16());
                headers.extend([13, 10]);
            }
            if self.stop.load(Ordering::Acquire) {
                return None;
            }
            WinHttpSendRequest(req.0, Some(&headers), None, 0, 0, 0).ok()?;
            WinHttpReceiveResponse(req.0, std::ptr::null_mut()).ok()?;
            let mut status = 0u32;
            let mut n = 4u32;
            WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null,
                Some((&mut status as *mut u32).cast()),
                &mut n,
                std::ptr::null_mut(),
            )
            .ok()?;
            if status != 200 || limit == 0 {
                return Some((status, String::new()));
            }
            let mut data = Vec::new();
            let mut bytes = [0u8; 8192];
            while Instant::now() < deadline && !self.stop.load(Ordering::Acquire) {
                WinHttpReadData(req.0, bytes.as_mut_ptr().cast(), bytes.len() as u32, &mut n)
                    .ok()?;
                if n == 0 {
                    return Some((200, String::from_utf8(data).ok()?));
                }
                if data.len() + n as usize > limit {
                    return None;
                }
                data.extend(&bytes[..n as usize]);
            }
        }
        None
    }
    pub fn read(&self) -> Data {
        let (tx, rx) = mpsc::channel();
        let until = Instant::now() + Duration::from_secs(7);
        for (i, (path, limit)) in PATHS.iter().enumerate() {
            let sender = tx.clone();
            let worker = self.clone();
            thread::spawn(move || {
                let _ = sender.send((i, worker.get(path, *limit)));
            });
        }
        drop(tx);
        let mut out = Data::default();
        while Instant::now() < until && !self.stop.load(Ordering::Acquire) {
            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok((_, Some((401 | 403, _)))) => {
                    self.cancel();
                    return Data {
                        unauthorized: true,
                        ..Default::default()
                    };
                }
                Ok((i, Some((200, v)))) => match i {
                    0 => out.info = Some(v),
                    1 => out.band = Some(v),
                    _ => out.inbox = Some(v),
                },
                Err(mpsc::RecvTimeoutError::Disconnected) => return out,
                _ => {}
            }
        }
        // A timeout affects this sample only. A later heartbeat may recover.
        if self.stop.load(Ordering::Acquire) {
            Data::default()
        } else {
            out
        }
    }
}

#[cfg(all(test, not(feature = "fixture")))]
#[test]
fn loopback_endpoints_status_and_cancel() {
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}/", listener.local_addr().unwrap());
    let service = thread::spawn(move || {
        for i in 0..9 {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut lines = BufReader::new(&socket).lines().map(Result::unwrap);
            let line = lines.next().unwrap();
            let path = line.split_whitespace().nth(1).unwrap();
            assert!(
                lines
                    .by_ref()
                    .take_while(|s| !s.is_empty())
                    .any(|s| s.eq_ignore_ascii_case("Authorization: Bearer sample-session"))
            );
            let body = match path {
                "/api/info" => r#"{"thermal_temp":35.2}"#,
                "/api/current_band" => r#"{"Code":0,"Data":{"network_type":"4G LTE","band":"B3"}}"#,
                "/api/sms" => {
                    r#"[{"id":1,"sender":"tester","timestamp":1734242200,"content":"sample"}]"#
                }
                _ => panic!("unexpected path"),
            };
            let code = if i / 3 == 1 && path == "/api/sms" {
                "302 Found\r\nLocation: /unexpected"
            } else if i == 8 {
                "401 Unauthorized"
            } else {
                "200 OK"
            };
            write!(socket,"HTTP/1.1 {code}\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap();
        }
    });
    let t = Transport::new(&origin, "sample-session".into()).unwrap();
    assert!(t.matches(&origin, "sample-session"));
    assert!(!t.matches("http://127.0.0.1/", "sample-session"));
    let mut card = crate::values::Card::default();
    card.update(&t.read(), 1);
    let packet = card.packet(false, 1);
    for needle in ["4G LTE", "tester", "35.2", "B3"] {
        assert!(packet.contains(needle));
    }
    assert!(!packet.contains("sample-session"));
    let d = t.read();
    assert!(d.inbox.is_none() && d.info.is_some());
    let d = t.read();
    assert!(d.unauthorized && d.inbox.is_none());
    service.join().unwrap();
    t.cancel();
    assert!(t.read().inbox.is_none());
}

#[cfg(all(test, not(feature = "fixture")))]
#[test]
fn root_health_never_sends_a_session() {
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}/", listener.local_addr().unwrap());
    let service = thread::spawn(move || {
        for code in ["200 OK", "302 Found\r\nLocation: /unused"] {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut lines = BufReader::new(&socket).lines().map(Result::unwrap);
            assert!(lines.next().unwrap().starts_with("GET / "));
            for header in lines.take_while(|s| !s.is_empty()) {
                assert!(!header.to_ascii_lowercase().starts_with("authorization:"));
                assert!(!header.to_ascii_lowercase().starts_with("cookie:"));
            }
            write!(
                socket,
                "HTTP/1.1 {code}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
            )
            .unwrap();
        }
    });
    assert!(Transport::reachable(&origin));
    assert!(!Transport::reachable(&origin));
    service.join().unwrap();
}

#[cfg(all(test, not(feature = "fixture")))]
#[test]
fn cancellation_stops_an_inflight_read() {
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}/", listener.local_addr().unwrap());
    let t = Transport::new(&origin, "synthetic".into()).unwrap();
    let current = t.clone();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(current.read());
    });
    let (_socket, _) = listener.accept().unwrap();
    t.cancel();
    let sample = rx.recv_timeout(Duration::from_millis(3500)).unwrap();
    assert!(sample.inbox.is_none() && sample.info.is_none() && sample.band.is_none());
}

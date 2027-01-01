//! Synthetic peers only. The production listener and real Codex home are never opened.
use super::*;
use crate::credentials::Credentials;
use aws_lc_rs::hmac;
use crossbeam_channel::Receiver;
use rcgen::{BasicConstraints, CertificateParams, DnType, IsCa, Issuer, KeyPair};
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, Read},
    net::{Ipv4Addr, TcpListener, TcpStream},
    process::{Command, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};

const KEY: [u8; 32] = [0xab; 32];
const TIMEOUT: Duration = Duration::from_secs(5);
type Client = StreamOwned<ClientConnection, TcpStream>;

struct Lab {
    dir: tempfile::TempDir,
    server: Arc<Credentials>,
    tls: Arc<ClientConfig>,
    ca: Vec<u8>,
    hub: Hub,
    events: Receiver<Event>,
}

impl Lab {
    fn new() -> Self {
        Self::with_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
    }

    fn with_versions(versions: &[&'static rustls::SupportedProtocolVersion]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let mut root = CertificateParams::new(Vec::new()).unwrap();
        root.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        root.distinguished_name
            .push(DnType::CommonName, "LumaDrop test CA");
        let key = KeyPair::generate().unwrap();
        let ca = root.self_signed(&key).unwrap();
        let issuer = Issuer::new(root, key);
        let secret = KeyPair::generate().unwrap();
        let leaf = CertificateParams::new(vec!["localhost".to_string()])
            .unwrap()
            .signed_by(&secret, &issuer)
            .unwrap();
        fs::create_dir(home.join("tls")).unwrap();
        fs::write(home.join(r"tls\cert.pem"), leaf.pem()).unwrap();
        fs::write(home.join(r"tls\key.pem"), secret.serialize_pem()).unwrap();
        fs::write(
            home.join("config.yaml"),
            format!("secretKeyHex: {}", "ab".repeat(32)),
        )
        .unwrap();
        let server = Arc::new(Credentials::load(home).unwrap());
        let mut store = RootCertStore::empty();
        store.add(ca.der().clone()).unwrap();
        let tls = ClientConfig::builder_with_provider(
            rustls::crypto::aws_lc_rs::default_provider().into(),
        )
        .with_protocol_versions(versions)
        .unwrap()
        .with_root_certificates(store)
        .with_no_client_auth();
        let (tx, events) = bounded(64);
        let mut hub = Hub::new(home, tx);
        hub.waiting = false;
        hub.heartbeat = Duration::from_secs(30);
        Self {
            dir,
            server,
            tls: tls.into(),
            ca: ca.der().to_vec(),
            hub,
            events,
        }
    }

    fn dispatch(&mut self) {
        let event = self.events.recv_timeout(TIMEOUT).expect("worker timed out");
        self.hub.handle(event);
    }

    fn cmd(&mut self, job: Value) {
        self.hub
            .handle(Event::Command(serde_json::from_value(job).unwrap()));
    }

    fn peer(&mut self, marker: u8, scope: &[u8], accepted: bool) -> Client {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let stream = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        stream.set_read_timeout(Some(TIMEOUT)).unwrap();
        self.hub.accept(
            Ipv4Addr::LOCALHOST,
            listener.accept().unwrap().0,
            self.server.clone(),
        );
        let mut c = Client::new(
            ClientConnection::new(self.tls.clone(), "localhost".try_into().unwrap()).unwrap(),
            stream,
        );
        let mut nonce = [0; 32];
        c.read_exact(&mut nonce).unwrap();
        let name = format!("手机{marker}");
        let mut data = vec![marker; 32];
        data.extend((name.len() as u16).to_be_bytes());
        data.extend(name.as_bytes());
        let mac = hmac::sign(
            &hmac::Key::new(hmac::HMAC_SHA256, &KEY),
            &[scope, &nonce, &data].concat(),
        );
        data.extend(mac.as_ref());
        c.write_all(&data).unwrap();
        c.flush().unwrap();
        loop {
            let event = self.events.recv_timeout(TIMEOUT).unwrap();
            let connected = matches!(event, Event::Authenticated(..));
            self.hub.handle(event);
            if connected || !accepted {
                break;
            }
        }
        let mut reply = [0];
        assert_eq!(c.read_exact(&mut reply).is_ok(), accepted);
        if accepted {
            assert_eq!(reply, [1]);
        }
        c
    }

    fn file(&mut self, marker: u8, name: &str, bytes: &[u8]) {
        let file = self.dir.path().join(name);
        fs::write(&file, bytes).unwrap();
        self.cmd(json!({"action":"send","id": wire::identity(&[marker;32]),"paths":[file]}));
    }
}

fn ack(c: &mut Client, kind: u8) {
    c.write_all(&[kind]).unwrap();
    c.flush().unwrap();
}

fn frame(c: &mut Client, want: u8) -> Vec<u8> {
    let mut header = [0; 3];
    c.read_exact(&mut header).unwrap();
    assert_eq!(header[0], want);
    let mut data = vec![0; u16::from_be_bytes([header[1], header[2]]) as usize];
    c.read_exact(&mut data).unwrap();
    data
}

fn note(c: &mut Client) -> Value {
    let v = serde_json::from_slice(&frame(c, 2)).unwrap();
    ack(c, 2);
    v
}

fn file(c: &mut Client, name: &str, expected: &[u8]) {
    assert_eq!(frame(c, 1), name.as_bytes());
    let mut n = [0; 8];
    c.read_exact(&mut n).unwrap();
    assert_eq!(u64::from_be_bytes(n), expected.len() as u64);
    let mut data = vec![0; expected.len()];
    c.read_exact(&mut data).unwrap();
    assert_eq!(data, expected);
    ack(c, 1);
}

#[test]
fn tls13_hybrid_and_tls12_clients() {
    let mut modern = Lab::with_versions(&[&rustls::version::TLS13]);
    let client = modern.peer(11, b"LumaDrop/1", true);
    assert_eq!(
        client.conn.negotiated_key_exchange_group().unwrap().name(),
        rustls::NamedGroup::X25519MLKEM768
    );
    let mut legacy = Lab::with_versions(&[&rustls::version::TLS12]);
    assert_eq!(
        legacy.peer(12, b"LumaDrop/1", true).conn.protocol_version(),
        Some(rustls::ProtocolVersion::TLSv1_2)
    );
}

#[test]
fn input_waiting_eof_and_unknown_fields() {
    let (tx, rx) = bounded(16);
    let dir = tempfile::tempdir().unwrap();
    let mut hub = Hub::new(dir.path(), tx.clone());
    let data = b"{bad}\n{\"action\":\"stop\",\"extra\":1}\n{\"action\":\"codex\",\"enabled\":true}\n{\"action\":\"stop\"}\n{\"action\":\"codex\",\"enabled\":false}\n";
    hub::input(&data[..], tx.clone());
    assert_eq!(hub.state(), json!({"type":"waiting"}));
    assert!(hub.handle(rx.recv().unwrap()));
    assert!(matches!(rx.recv().unwrap(), Event::Stop));
    assert!(rx.is_empty());
    hub.waiting = false;
    assert_eq!(hub.state(), json!({"type":"devices","phones":[]}));
    hub::input(&b""[..], tx.clone());
    assert!(matches!(rx.recv().unwrap(), Event::Stop));
    hub::input(&vec![b'x'; 256 * 1024 + 1][..], tx);
    assert!(matches!(rx.recv().unwrap(), Event::Stop));
}

#[test]
fn file_and_address_guards() {
    for s in [
        "127.0.0.1",
        "169.254.0.1",
        "0.0.0.0",
        "8.8.8.8",
        "100.128.0.1",
    ] {
        assert!(!network::local(s.parse().unwrap()));
    }
    for s in [
        "10.1.2.3",
        "172.16.0.1",
        "192.168.0.1",
        "100.64.0.1",
        "100.127.255.255",
    ] {
        assert!(network::local(s.parse().unwrap()));
    }
    for name in [
        r"\\host\share\x",
        r"\\?\C:\x",
        r"C:\dir\..\x",
        r"C:\test:secret",
        r"C:\nul",
        r"C:\COM1.txt",
        r"C:\lpt¹",
        r"C:relative",
        "relative",
        "D:\\a\u{2028}b",
        "D:\\a\u{2029}b",
        "D:\\a\u{2067}b",
    ] {
        assert!(!files::local(name));
    }
    let tmp = tempfile::tempdir().unwrap();
    let f = tmp.path().join("mock");
    fs::write(&f, b"123").unwrap();
    assert!(files::open(&f, 3, false).is_some());
    assert!(files::open(&f, 2, false).is_none());
    assert!(files::open(tmp.path(), 100, false).is_none());
    fs::hard_link(&f, tmp.path().join("alias")).unwrap();
    assert!(files::open(&f, 100, true).is_none());
    let good = format!("secretKeyHex: '{}'", "ab".repeat(32));
    for bad in [
        format!("{good}\n{good}"),
        format!(" {good}"),
        "secretKeyHex: 1234".into(),
    ] {
        assert!(credentials::parse_key(bad.as_bytes()).is_none());
    }
    assert_eq!(*credentials::parse_key(good.as_bytes()).unwrap(), KEY);
}

#[test]
fn tls_scopes_dedup_and_replacement() {
    let mut lab = Lab::new();
    let _bad = lab.peer(1, b"invalid-scope", false);
    assert!(lab.hub.history.is_empty());
    lab.cmd(json!({"action":"codex","enabled":true}));
    let mut a = lab.peer(11, b"LumaDrop/1-files", true);
    assert!(lab.hub.subscription().is_none());
    let mut b = lab.peer(22, b"LumaDrop/1", true);
    let _third = lab.peer(33, b"LumaDrop/1", false);
    let epoch = lab.hub.subscription().unwrap();
    for _ in 0..20 {
        lab.hub.handle(Event::Internal(
            epoch,
            hub::Notice {
                kind: "choice".into(),
                app: "Codex".into(),
                title: "模拟".into(),
                question: "选项？".into(),
                options: vec!["一".into(), "二".into()],
            },
        ));
    }
    assert_eq!(note(&mut b)["question"], "选项？");
    let payload = vec![0x55; 180001];
    lab.file(22, "文件.bin", &payload);
    lab.file(11, "空文件.txt", &[]);
    file(&mut b, "文件.bin", &payload);
    file(&mut a, "空文件.txt", &[]);
    let mut fresh = lab.peer(11, b"LumaDrop/1", true);
    lab.cmd(json!({"action":"notify","app":"Lens","kind":"progress"}));
    assert_eq!(note(&mut fresh)["app"], "Lens");
    assert_eq!(note(&mut b)["app"], "Lens");
    assert!(a.read_exact(&mut [0]).is_err());
    lab.cmd(json!({"action":"codex","enabled":false}));
    lab.hub.handle(Event::Internal(
        epoch,
        hub::Notice {
            kind: "done".into(),
            app: "Codex".into(),
            ..Default::default()
        },
    ));
    lab.file(11, "新会话.txt", b"test");
    file(&mut fresh, "新会话.txt", b"test");
    files::save(lab.dir.path(), &lab.hub.history).unwrap();
    let saved = fs::read_to_string(lab.dir.path().join("phones.json")).unwrap();
    assert!(!saved.contains("online") && !saved.contains("secret"));
    let mut restored = Hub::new(lab.dir.path(), lab.hub.tx.clone());
    restored.waiting = false;
    assert_eq!(restored.history.len(), 2);
    assert_eq!(restored.state()["phones"][0]["online"], false);
    lab.hub.disconnect(Ipv4Addr::LOCALHOST);
    assert!(fresh.read_exact(&mut [0]).is_err() && b.read_exact(&mut [0]).is_err());
}

#[test]
fn heartbeat_and_rejected_ack() {
    let mut lab = Lab::new();
    lab.hub.heartbeat = Duration::from_millis(40);
    let mut c = lab.peer(41, b"LumaDrop/1", true);
    for reply in [0, 1] {
        let mut tick = [1];
        c.read_exact(&mut tick).unwrap();
        assert_eq!(tick, [0]);
        ack(&mut c, reply);
    }
    lab.dispatch();
    assert_eq!(lab.hub.state()["phones"][0]["online"], false);
}

#[test]
#[ignore = "requires the dedicated compiled Phone.java fixture"]
fn jvm_phone() {
    let mut lab = Lab::new();
    lab.hub.heartbeat = Duration::from_millis(600);
    lab.cmd(json!({"action":"codex","enabled":true}));
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let work = std::env::var_os("LENS_JVM_FIXTURE").unwrap();
    let mut child = Command::new("java.exe")
        .args([
            "-XX:-UsePerfData",
            "-Djava.io.tmpdir=.",
            "-Duser.home=.",
            "-cp",
            ".",
            "Phone",
        ])
        .current_dir(work)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    input
        .write_all(&u32::from(listener.local_addr().unwrap().port()).to_be_bytes())
        .unwrap();
    input
        .write_all(&(lab.ca.len() as u32).to_be_bytes())
        .unwrap();
    input.write_all(&lab.ca).unwrap();
    input.write_all(&KEY).unwrap();
    drop(input);
    let mut output = io::BufReader::new(child.stdout.take().unwrap()).lines();
    let until = Instant::now() + Duration::from_secs(12);
    for _ in 0..2 {
        let socket = loop {
            assert!(Instant::now() < until && child.try_wait().unwrap().is_none());
            match listener.accept() {
                Ok((conn, _)) => break conn,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(10))
                }
                Err(e) => panic!("{e}"),
            }
        };
        lab.hub
            .accept(Ipv4Addr::LOCALHOST, socket, lab.server.clone());
        lab.dispatch();
    }
    assert_eq!(output.next().unwrap().unwrap(), "paired");
    let bytes: Vec<_> = (0..180001).map(|i| (i % 251) as u8).collect();
    lab.file(22, "图像.bin", &bytes);
    lab.file(11, "空文件.txt", &[]);
    assert_eq!(output.next().unwrap().unwrap(), "files");
    lab.hub.handle(Event::Internal(
        lab.hub.subscription().unwrap(),
        hub::Notice {
            kind: "choice".into(),
            app: "Codex".into(),
            title: "测试任务".into(),
            question: "请选择导出格式".into(),
            options: vec!["表格".into(), "图像".into()],
        },
    ));
    lab.file(11, "仅文件.txt", &bytes);
    assert_eq!(output.next().unwrap().unwrap(), "notified");
    assert!(child.wait().unwrap().success());
}

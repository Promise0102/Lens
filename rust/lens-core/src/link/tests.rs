use super::*;
use serde_json::Value;

const ID: &str = "0123456789abcdef0123456789abcdef";
fn devices() -> Frame {
    protocol::frame(&format!(
        "\u{feff}{}\r",
        json!({"type":"devices","phones":[{"id":ID,"name":"模拟\u{202e}设备","online":true}]})
    ))
    .unwrap()
}

#[derive(Default)]
struct Fake {
    lines: Vec<String>,
    ops: Vec<Op>,
    fail: Option<Op>,
    paste: bool,
    active: bool,
}
impl Fake {
    fn port(&mut self) -> Host {
        extern "C" fn invoke(ctx: *mut c_void, op: Op, data: Text, _: i32, _: *const Look) -> i32 {
            let f = unsafe { &mut *ctx.cast::<Fake>() };
            f.ops.push(op);
            if op == Op::ExitStatus {
                return -1;
            }
            if Some(op) == f.fail {
                return 0;
            }
            match op {
                Op::Active | Op::HasDrop => return f.active.into(),
                Op::Enqueue | Op::Save => f
                    .lines
                    .push(data.read(512 * 1024).unwrap_or_default().into()),
                Op::PasteEnabled => return f.paste.into(),
                Op::PasteEnable => f.paste = true,
                Op::PasteDisable => f.paste = false,
                Op::Stop => f.active = false,
                Op::OtherInstance | Op::MissingConfig => return 0,
                _ => {}
            }
            1
        }
        extern "C" fn query(ctx: *mut c_void, q: Query) -> Text {
            match q {
                Query::Folder => "X:\\mock".into(),
                Query::Start => {
                    unsafe { (*ctx.cast::<Fake>()).active = true };
                    "".into()
                }
            }
        }
        Host {
            ctx: std::ptr::from_mut(self).cast(),
            invoke,
            query,
        }
    }
}

#[test]
fn commands_are_exact_and_cannot_authorize_a_send() {
    for action in [
        r#""enable","value":null"#,
        r#""enable","action":"disable""#,
        r#""send""#,
        r#""codex","value":1"#,
        r#""watchProgress","value":"ABCDEF0123456789""#,
        r#""pasteLimit","value":1.0"#,
    ] {
        let raw = format!(r#"{{"version":1,"scope":"link","action":{action}}}"#);
        assert_eq!(protocol::command(&raw), None, "{raw}");
    }
    let raw =
        json!({"scope":"link","action":"pasteAppearance","version":1,"value":Look::default()})
            .to_string();
    assert_eq!(
        protocol::command(&raw),
        Some(Command::Appearance(Look::default()))
    );
    assert_eq!(
        protocol::command(&raw.replace("\"width\":", r#""w\u0069dth":316,"width":"#)),
        None
    );
}
#[test]
fn staging_failure_reverts_the_hook_and_pending_option() {
    let mut fake = Fake {
        fail: Some(Op::Save),
        ..Fake::default()
    };
    let h = fake.port();
    let mut s = Session::new(false);
    s.receive(&h, Command::Paste(true));
    assert!(!fake.paste);
    assert_eq!(s.error, "pasteUnavailable");
    s.receive(&h, Command::Limit(1));
    assert_eq!(s.limit, crate::paste::DEFAULT_LIMIT);
    assert!(!fake.ops.contains(&Op::Limit));
    fake.fail = Some(Op::SetFolder);
    assert!(!s.choose(&h, "X:\\new"));
    assert_eq!(s.pending, "");
    assert_eq!(fake.lines.len(), 2);
    let saved: Value = serde_json::from_str(&fake.lines[1]).unwrap();
    assert_eq!(saved["pendingFolder"], "");
}
#[test]
fn device_frame_state_and_identifier_privacy() {
    let mut fake = Fake {
        active: true,
        ..Fake::default()
    };
    let h = fake.port();
    let mut s = Session::new(false);
    s.drain(&h, false, Some(devices()));
    assert_eq!(s.phones[0].name, "模拟 设备");
    let state = s.state(&h, &Progress::default(), &[]);
    assert!(!state.contains(ID));
    assert!(!state.contains("paths"));
    assert_eq!(
        serde_json::from_str::<Value>(&state).unwrap()["channel"],
        "ready"
    );
    s.receive(&h, Command::Codex(true));
    s.drain(&h, false, Some(Frame::Waiting));
    assert!(!s.phones[0].online && s.codex);
    s.drain(&h, true, None);
    assert!(!s.codex && !s.ready);
    assert!(fake.ops.contains(&Op::DropFailed));
}
#[test]
fn send_is_all_or_nothing_and_counts_escaped_bytes() {
    let mut fake = Fake {
        active: true,
        ..Fake::default()
    };
    let h = fake.port();
    let Frame::Devices(rows) = devices() else {
        panic!()
    };
    let good = r"X:\a.apk".to_owned();
    for bad in [
        r"\\share\x",
        r"X:\x:secret",
        "X:\\\0a",
        "relative",
        "X:/root",
    ] {
        assert!(!protocol::send(&h, &rows, ID, &[good.clone(), bad.into()]));
    }
    let escaped = format!("X:\\{}", "\\".repeat(32764));
    assert!(!protocol::send(&h, &rows, ID, &vec![escaped; 5]));
    assert!(fake.lines.is_empty());
    fake.fail = Some(Op::Ordinary);
    assert!(!protocol::send(&h, &rows, ID, std::slice::from_ref(&good)));
    fake.fail = Some(Op::Enqueue);
    assert!(!protocol::send(&h, &rows, ID, std::slice::from_ref(&good)));
    fake.fail = None;
    assert!(protocol::send(&h, &rows, ID, std::slice::from_ref(&good)));
    assert_eq!(
        fake.lines,
        vec![json!({"action":"send","id":ID,"paths":[good]}).to_string()]
    );
}
#[test]
fn notification_requires_opt_in() {
    assert_eq!(protocol::notification("choice", "Codex", false), None);
    assert_eq!(protocol::notification("other", "Codex", true), None);
    assert_eq!(
        protocol::notification("progress", "fixture.EXE", false).unwrap(),
        r#"{"action":"notify","app":"fixture","kind":"progress"}"#
    );
}
#[test]
fn verification_denies_external_effects() {
    let mut fake = Fake::default();
    let h = fake.port();
    let mut s = Session::new(true);
    for cmd in [
        Command::Enable,
        Command::Paste(true),
        Command::Scan,
        Command::Codex(true),
        Command::Open,
        Command::Choose,
        Command::Refresh,
    ] {
        assert_eq!(s.receive(&h, cmd) as i32, Dialog::Handled as i32);
    }
    assert!(!fake.active && !fake.paste && fake.lines.is_empty());
    assert!(!fake.ops.contains(&Op::Scan));
}

#[test]
fn positional_arrays_and_duplicate_phone_keys_are_invalid() {
    assert_eq!(protocol::command(r#"[1,"link","enable"]"#), None);
    assert_eq!(
        protocol::command(
            r#"{"version":1,"scope":"link","action":"pasteAppearance","value":[0,0,0,0,15,13,316,85,0]}"#
        ),
        None
    );
    assert!(protocol::frame(r#"["devices",[]]"#).is_none());
    assert!(
        protocol::frame(
            r#"{"type":"devices","phones":[["0123456789abcdef0123456789abcdef","mock",true]]}"#
        )
        .is_none()
    );
    assert!(protocol::frame(r#"{"type":"devices","phones":[],"phones":[]}"#).is_none());
}

#[test]
fn native_send_checks_opt_in_and_utf16_before_touching_the_file_system() {
    extern "C" fn path(ctx: *const c_void, _: usize) -> Wide {
        let p = unsafe { &*ctx.cast::<Vec<u16>>() };
        Wide {
            ptr: p.as_ptr(),
            len: p.len(),
        }
    }
    let mut f = Fake::default();
    let h = f.port();
    let mut s = Session::new(false);
    s.drain(&h, false, Some(devices()));
    let send = |s: &Session, v: &Vec<u16>, count| {
        lens_link_send(s, &h, ID.into(), std::ptr::from_ref(v).cast(), count, path)
    };
    let good: Vec<_> = r"X:\文件".encode_utf16().collect();
    assert!(!send(&s, &good, 1));
    f.active = true;
    assert!(!send(&s, &good, 0));
    assert!(!send(&s, &good, 33));
    assert!(!send(&s, &[good.clone(), vec![0xd800]].concat(), 1));
    let mut edge = good.clone();
    edge.resize(32768, 65);
    assert!(!send(&s, &edge, 1));
    assert!(!f.ops.contains(&Op::Ordinary));
    edge.pop();
    assert!(send(&s, &edge, 1));
    assert!(send(&s, &good, 32));
    assert_eq!(f.lines.len(), 2);
    s.verification = true;
    assert!(!send(&s, &good, 1));
}

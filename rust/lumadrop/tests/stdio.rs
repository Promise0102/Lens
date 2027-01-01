//! The test cwd has no pairing files, so the helper cannot open a network listener.
use std::{
    io::Write,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[test]
fn empty_private_home_waits_then_exits_on_stop_or_eof() {
    for stop in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_lumadrop"))
            .arg("--stdio")
            .current_dir(dir.path())
            .env("CODEX_HOME", dir.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut pipe = child.stdin.take().unwrap();
        pipe.write_all(b"{\"action\":\"codex\",\"enabled\":true}\n")
            .unwrap();
        if stop {
            pipe.write_all(b"{\"action\":\"stop\"}\n").unwrap();
        } else {
            drop(pipe);
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        while child.try_wait().unwrap().is_none() {
            if Instant::now() > deadline {
                let _ = child.kill();
                panic!("helper did not exit");
            }
            thread::sleep(Duration::from_millis(20));
        }
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success());
        assert!(out.stderr.is_empty());
        assert_eq!(out.stdout, b"{\"type\":\"waiting\"}\n");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}

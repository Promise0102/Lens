use super::*;
use std::cell::RefCell;

#[test]
fn accepts_only_empty_and_both_tray_spellings() {
    assert_eq!(parse(std::iter::empty::<&str>()), Some(Launch::Interactive));
    for flag in ["--tray-only", "-tray-only"] {
        assert_eq!(parse([flag].into_iter()), Some(Launch::Tray));
        assert_eq!(parse([flag, "extra"].into_iter()), None);
    }
    for flag in [
        "",
        "lume://login",
        "--login-callback",
        "--tray-only ",
        "--TRAY-ONLY",
    ] {
        assert_eq!(parse([flag].into_iter()), None);
    }
}

#[derive(Default)]
struct FakeShell {
    primary: Option<bool>,
    calls: RefCell<Vec<&'static str>>,
}
struct Guard<'a>(&'a FakeShell);
impl Drop for Guard<'_> {
    fn drop(&mut self) {
        self.0.calls.borrow_mut().push("close");
    }
}
impl<'a> Shell for &'a FakeShell {
    type Instance = Guard<'a>;
    fn claim(&self) -> Result<(Self::Instance, bool), ()> {
        self.calls.borrow_mut().push("claim");
        Ok((Guard(self), self.primary.ok_or(())?))
    }
    fn activate(&self) {
        self.calls.borrow_mut().push("activate");
    }
    fn run(&self, hidden: bool) -> i32 {
        self.calls
            .borrow_mut()
            .push(if hidden { "hidden" } else { "open" });
        7
    }
}

#[test]
fn lock_spans_the_entire_session_and_duplicates_do_not_reinitialize() {
    for (primary, mode, result, expected) in [
        (true, Launch::Interactive, 7, vec!["claim", "open", "close"]),
        (true, Launch::Tray, 7, vec!["claim", "hidden", "close"]),
        (
            false,
            Launch::Interactive,
            0,
            vec!["claim", "activate", "close"],
        ),
        (false, Launch::Tray, 0, vec!["claim", "close"]),
    ] {
        let shell = FakeShell {
            primary: Some(primary),
            ..FakeShell::default()
        };
        assert_eq!(start(&&shell, Some(mode)), result);
        assert_eq!(*shell.calls.borrow(), expected);
    }
    let no_handle = FakeShell::default();
    assert_eq!(start(&&no_handle, None), 2);
    assert!(no_handle.calls.borrow().is_empty());
    assert_eq!(start(&&no_handle, Some(Launch::Interactive)), 1);
}

#[derive(Default)]
struct FakeDesktop {
    state: Status,
    queue: std::collections::VecDeque<Status>,
    log: Vec<&'static str>,
    failed_stop: bool,
    failed_pump: bool,
}
impl Desktop for FakeDesktop {
    fn status(&self) -> Status {
        self.state
    }
    fn show(&mut self) -> i32 {
        self.state.opening = false;
        self.log.push("show");
        9
    }
    fn pump(&mut self) -> Result<bool, ()> {
        self.log.push("pump");
        if self.failed_pump {
            Err(())
        } else if let Some(state) = self.queue.pop_front() {
            self.state = state;
            Ok(true)
        } else {
            Ok(false)
        }
    }
    fn shutdown(&mut self, quit: bool) -> bool {
        self.log.push(if quit { "quit" } else { "stop" });
        !self.failed_stop
    }
}

#[test]
fn pump_error_is_not_a_normal_quit() {
    for (failed_pump, result) in [(false, 0), (true, 1)] {
        let mut desktop = FakeDesktop {
            failed_pump,
            ..FakeDesktop::default()
        };
        assert_eq!(drive(&mut desktop, true, true), result);
        assert_eq!(desktop.log, ["pump", "quit"]);
    }
}

#[test]
fn hidden_tray_opens_later_and_drains_reposted_quit() {
    let mut desktop = FakeDesktop::default();
    desktop.queue.push_back(Status {
        opening: true,
        ..Status::default()
    });
    desktop.queue.push_back(Status {
        exiting: true,
        awaiting_quit: true,
        ..Status::default()
    });
    assert_eq!(drive(&mut desktop, true, true), 9);
    assert_eq!(desktop.log, ["pump", "show", "pump", "pump", "quit"]);
}

#[test]
fn no_tray_or_no_work_stops_and_cleanup_failure_is_reported() {
    let mut desktop = FakeDesktop::default();
    assert_eq!(drive(&mut desktop, false, true), 9);
    assert_eq!(desktop.log, ["show", "stop"]);
    let mut desktop = FakeDesktop {
        failed_stop: true,
        ..FakeDesktop::default()
    };
    assert_eq!(drive(&mut desktop, true, false), 1);
    assert_eq!(desktop.log, ["stop"]);
}

#[test]
fn active_widget_keeps_desktop_alive_but_exit_blocks_reopen() {
    let mut desktop = FakeDesktop::default();
    desktop.state.has_work = true;
    desktop.queue.push_back(Status {
        opening: true,
        exiting: true,
        ..Status::default()
    });
    assert_eq!(drive(&mut desktop, false, true), 9);
    assert_eq!(desktop.log, ["show", "pump", "stop"]);
}

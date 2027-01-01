//! Shell controls for the independent minimize-animation hosts. Only the
//! adapter can start or stop a host or commit settings to its existing store.
use super::Minimize;
use crate::{
    pages::{Input, commands::lens_page_command},
    widgets::wire::{Ptr, Sink, Str},
};
use serde_json::json;
const OK: i32 = -1;
const SAVE: i32 = -2;
const ROLLBACK: i32 = -3;

#[repr(C)]
pub struct Session {
    preferences: Minimize,
    loaded: i32,
    error: i32,
    stopped: bool,
    restored: bool,
}
#[repr(C)]
pub struct Snapshot {
    running: bool,
    x64: bool,
    x86: bool,
    hosts: u32,
    hooks: u32,
    workers: u32,
    entries: u32,
    pending: u32,
    system_error: u32,
    error: Str,
}
#[repr(i32)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step {
    Start,
    Configure,
    Stop,
    Save,
    Running,
}
type Run = extern "C" fn(Ptr, Step, &Minimize) -> i32;
#[repr(C)]
pub struct Result {
    ok: bool,
    notify: bool,
}
#[repr(i32)]
#[derive(PartialEq, Debug)]
pub enum Message {
    Ignore,
    State,
    Apply,
}

impl Session {
    fn restore(&mut self, mut run: impl FnMut(Step, &Minimize) -> i32) -> Result {
        if self.stopped {
            return Result {
                ok: false,
                notify: false,
            };
        }
        let previous = std::mem::replace(&mut self.restored, true);
        if previous || !self.preferences.enabled {
            let ok = !self.preferences.enabled || run(Step::Running, &self.preferences) == OK;
            return Result { ok, notify: false };
        }
        let status = run(Step::Start, &self.preferences);
        if status != OK {
            self.error = status
        }
        Result {
            ok: status == OK,
            notify: true,
        }
    }
    fn apply(&mut self, next: Minimize, mut run: impl FnMut(Step, &Minimize) -> i32) -> Result {
        if self.stopped {
            return Result {
                ok: false,
                notify: false,
            };
        }
        let configure = |p: &Minimize| {
            if p.enabled {
                Step::Configure
            } else {
                Step::Stop
            }
        };
        let status = run(configure(&next), &next);
        self.error = if status != OK {
            status
        } else if run(Step::Save, &next) != OK {
            if run(configure(&self.preferences), &self.preferences) == OK {
                SAVE
            } else {
                ROLLBACK
            }
        } else {
            self.preferences = next;
            self.loaded = 1;
            self.restored = true;
            0
        };
        Result {
            ok: status == OK && self.error == 0,
            notify: true,
        }
    }
    fn state(&self, s: &Snapshot, applied: bool, saved: bool) -> String {
        let p = self.preferences;
        let error = match self.error {
            SAVE => "save",
            ROLLBACK => "rollback",
            _ => s.error.get().unwrap_or("runtime"),
        };
        let load = match self.loaded {
            1 => "loaded",
            2 => "recovered",
            3 => "failed",
            _ => "fresh",
        };
        json!({"version":1,"type":"minimize-state","enabled":p.enabled,"running":s.running,
            "durationMs":p.duration_ms,"restore":p.restore,"launch":p.launch,
            "multiMonitor":p.multi_monitor,"unhideTaskbar":p.unhide_taskbar,
            "unhideDurationMs":p.unhide_duration_ms,"engine":if p.engine==0{"modern"}else{"classic"},
            "x64":s.x64,"x86":s.x86,"hosts":s.hosts,"hooks":s.hooks,"workers":s.workers,
            "entries":s.entries,"pendingCleanup":s.pending,"loadStatus":load,"error":error,
            "systemError":s.system_error,"result":if applied{"applied"}else{"snapshot"},"saved":saved}).to_string()
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_minimize_restore(m: &mut Session, ctx: Ptr, run: Run) -> Result {
    m.restore(|s, p| run(ctx, s, p))
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_minimize_apply(
    m: &mut Session,
    next: Minimize,
    ctx: Ptr,
    run: Run,
) -> Result {
    m.apply(next, |s, p| run(ctx, s, p))
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_minimize_state(
    m: &Session,
    s: &Snapshot,
    applied: bool,
    saved: bool,
    out: Sink,
) -> bool {
    out.send(&m.state(s, applied, saved))
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_minimize_message(
    m: &Session,
    raw: Input,
    next: &mut Minimize,
) -> Message {
    if m.stopped {
        return Message::Ignore;
    }
    extern "C" fn no_city(_: *const u8, _: usize) -> i32 {
        -1
    }
    // SAFETY: this synchronous native call lends an immutable UTF-16 message.
    match unsafe { lens_page_command(raw, false, no_city) } {
        1 => Message::State,
        code @ 254..=7218 => {
            *next = m.preferences;
            if next.edit(code - 254) {
                Message::Apply
            } else {
                Message::Ignore
            }
        }
        _ => Message::Ignore,
    }
}
const _: () =
    assert!(size_of::<Minimize>() == 24 && size_of::<Session>() == 36 && size_of::<Result>() == 2);
#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<Snapshot>() == 48);

#[cfg(test)]
mod tests {
    use super::*;
    fn initial() -> Session {
        Session {
            preferences: Minimize {
                enabled: true,
                duration_ms: 900,
                restore: false,
                launch: false,
                multi_monitor: true,
                unhide_taskbar: false,
                unhide_duration_ms: 200,
                engine: 1,
                dock_only: false,
                close: false,
            },
            loaded: 2,
            error: 0,
            stopped: false,
            restored: false,
        }
    }
    #[test]
    fn page_and_session_share_reset_and_command_bounds() {
        let m = initial();
        let mut next = m.preferences;
        let mut send = |s: &str| {
            let text: Vec<_> = s.encode_utf16().collect();
            unsafe {
                lens_minimize_message(
                    &m,
                    Input {
                        data: text.as_ptr(),
                        len: text.len(),
                    },
                    &mut next,
                )
            }
        };
        assert_eq!(send("v1|ready"), Message::State);
        assert_eq!(send("v1|minimize|durationMs|049"), Message::Ignore);
        assert_eq!(send("v1|minimize|durationMs|2001"), Message::Ignore);
        assert_eq!(send("v1|minimize|reset"), Message::Apply);
        assert!(next.enabled && next.launch && next.restore);
        assert_eq!((next.duration_ms, next.engine), (450, 1));
    }
    #[test]
    fn failed_save_reinstalls_the_previous_runtime_and_keeps_pending_cleanup_visible() {
        for can_restore in [false, true] {
            let mut m = initial();
            let old = m.preferences;
            let mut steps = Vec::new();
            let result = m.apply(
                Minimize {
                    enabled: false,
                    ..old
                },
                |s, p| {
                    steps.push(s);
                    match s {
                        Step::Save => 1,
                        Step::Configure => {
                            assert_eq!(*p, old);
                            if can_restore { OK } else { 7 }
                        }
                        _ => OK,
                    }
                },
            );
            assert_eq!(steps, [Step::Stop, Step::Save, Step::Configure]);
            assert!(result.notify && !result.ok);
            assert_eq!(m.preferences, old);
            let snap = Snapshot {
                running: true,
                x64: true,
                x86: false,
                hosts: 1,
                hooks: 2,
                workers: 1,
                entries: 1,
                pending: 1,
                system_error: 0,
                error: Str::default(),
            };
            let state: serde_json::Value =
                serde_json::from_str(&m.state(&snap, true, false)).unwrap();
            assert_eq!(state["pendingCleanup"], 1);
            assert_eq!(
                state["error"],
                if can_restore { "save" } else { "rollback" }
            );
        }
    }
    #[test]
    fn startup_only_notifies_once_and_shutdown_blocks_changes() {
        let mut m = initial();
        assert!(
            m.restore(|s, _| {
                assert_eq!(s, Step::Start);
                OK
            })
            .notify
        );
        assert!(
            !m.restore(|s, _| {
                assert_eq!(s, Step::Running);
                OK
            })
            .notify
        );
        m.stopped = true;
        assert!(!m.apply(m.preferences, |_, _| panic!()).ok);
    }
}

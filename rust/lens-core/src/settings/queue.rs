//! The UI and worker serialize these transitions under the same native mutex.
//! The slot remains occupied until a completion has reached the UI, so a new
//! command cannot publish a snapshot ahead of an older one.
use super::{Sink, Str};

#[derive(Clone, Copy, Default, PartialEq)]
#[repr(i32)]
enum Slot {
    #[default]
    Idle,
    Restore,
    Save,
    Completed,
}
#[derive(Default)]
#[repr(C)]
struct Queue {
    slot: Slot,
    requested: bool,
}
#[derive(Debug, PartialEq)]
#[repr(i32)]
enum Decision {
    Reject,
    Handled,
    Start,
    Busy,
}

#[unsafe(no_mangle)]
extern "C" fn lens_settings_preflight(q: &Queue, restore: bool, error: Str) -> Decision {
    if restore && q.requested {
        return Decision::Handled;
    }
    if q.slot == Slot::Idle {
        return Decision::Start;
    }
    if restore {
        return Decision::Reject;
    }
    if error.get() == Some("") {
        Decision::Busy
    } else {
        Decision::Handled
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_settings_accepted(q: &mut Queue, restore: bool) {
    q.requested |= restore;
    q.slot = if restore { Slot::Restore } else { Slot::Save };
}
#[unsafe(no_mangle)]
extern "C" fn lens_settings_completed(q: &mut Queue) {
    q.slot = Slot::Completed;
}
#[unsafe(no_mangle)]
extern "C" fn lens_settings_drained(q: &mut Queue) {
    q.slot = Slot::Idle;
}
#[unsafe(no_mangle)]
extern "C" fn lens_settings_flush_on_exit(q: &Queue) -> bool {
    q.slot == Slot::Save
}
#[unsafe(no_mangle)]
extern "C" fn lens_settings_session_error(current: Str, error: Str, out: Sink) {
    let current = current.get().unwrap_or_default();
    if !matches!(
        current,
        "performance-rollback" | "performance-runtime" | "balanced-rollback" | "balanced-runtime"
    ) {
        out.send(error.get().unwrap_or_default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restore_coalesces_but_only_writes_are_flushed() {
        let mut q = Queue::default();
        let empty = Str::default();
        assert_eq!(lens_settings_preflight(&q, false, empty), Decision::Start);
        lens_settings_accepted(&mut q, false);
        assert!(lens_settings_flush_on_exit(&q));
        assert_eq!(lens_settings_preflight(&q, true, empty), Decision::Reject);
        lens_settings_completed(&mut q);
        assert!(!lens_settings_flush_on_exit(&q));
        assert_eq!(lens_settings_preflight(&q, false, empty), Decision::Busy);
        assert_eq!(
            lens_settings_preflight(&q, false, Str::new("performance-rollback")),
            Decision::Handled
        );
        lens_settings_drained(&mut q);
        assert_eq!(lens_settings_preflight(&q, true, empty), Decision::Start);
        lens_settings_accepted(&mut q, true);
        assert!(!lens_settings_flush_on_exit(&q));
        assert_eq!(lens_settings_preflight(&q, true, empty), Decision::Handled);
    }
}

//! Preserve the existing manager's versioned replies. A completed command
//! can fail, and saved preferences do not imply that the OS applied them.
use crate::{desktop_icons, taskbar};
use serde_json::json;
use std::ffi::c_void;

type Sink = extern "C" fn(*mut c_void, *const u8, usize);
#[repr(C)]
pub struct Text {
    data: *const u8,
    size: usize,
}

impl Text {
    fn value(&self) -> &str {
        if self.size == 0 {
            return "";
        }
        // Borrowed from the native snapshot until the synchronous callback returns.
        let bytes = unsafe { std::slice::from_raw_parts(self.data, self.size) };
        std::str::from_utf8(bytes).unwrap_or_default()
    }
}
#[repr(C)]
pub struct Icons {
    active: desktop_icons::Preferences,
    stored: desktop_icons::Preferences,
    running: bool,
    completed: bool,
    saved: bool,
    desktops: u32,
    hidden: u32,
    pending: u32,
    load: i32,
    session_error: Text,
    runtime_error: Text,
}

#[repr(C)]
pub struct Taskbar {
    requested: taskbar::Preferences,
    status: taskbar::Status,
    applying: bool,
    load: i32,
    revision: u64,
    hresult: i32,
    registered: u32,
    backgrounds: u32,
    changed: u32,
    effect: Text,
    stage: Text,
    kind: Text,
    mode: Text,
    error: Text,
}

#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<Icons>() == 80 && size_of::<Taskbar>() == 160);

fn icons_message(m: &Icons) -> String {
    let p = if m.running { m.active } else { m.stored };
    let load = match m.load {
        1 => "loaded",
        2 => "recovered",
        3 => "failed",
        _ => "fresh",
    };
    let error = if m.session_error.size > 0 {
        m.session_error.value()
    } else if p.enabled || m.pending != 0 {
        m.runtime_error.value()
    } else {
        ""
    };
    json!({
        "version":1,"type":"icons-state","enabled":p.enabled,"running":m.running,
        "enableAutoHide":p.auto_hide,"autoHideDelay":p.delay,"showIconsOnAnyInput":p.show_on_input,
        "manuallyHidden":p.manual,"desktops":m.desktops,"autoHidden":m.hidden,"pendingRestores":m.pending,
        "loadStatus":load,"error":error,"result":if m.completed {"applied"} else {"snapshot"},"saved":m.saved
    }).to_string()
}

fn taskbar_message(m: &Taskbar) -> String {
    let p = m.requested;
    let s = &m.status;
    let load = match m.load {
        1 => "loaded",
        2 => "failed",
        _ => "fresh",
    };
    json!({
        "version":1,"type":"taskbar-state","enabled":p.enabled,"transparentTaskbar":p.transparent,
        "autoHideTaskbar":p.auto_hide,"hideBehavior":if p.hide_behavior==1 {"fully-hidden"} else {"auto-hide"},
        "running":s.running,"applying":m.applying,"pendingRecovery":s.recovery,"taskbars":s.taskbars,
        "hideApplied":s.hide_applied,"effectiveAutoHide":s.effective_hide,"fullyHidden":s.fully_hidden,
        "autoHideDemand":s.demand,"effectStatus":m.effect.value(),"stage":m.stage.value(),
        "taskbarType":m.kind.value(),"hresult":m.hresult,"registeredTaskbars":m.registered,
        "backgrounds":m.backgrounds,"appliedTaskbars":m.changed,"mode":m.mode.value(),
        "error":m.error.value(),"loadStatus":load,"revision":m.revision
    }).to_string()
}

/// # Safety
/// Input text ranges must remain readable for the duration of this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_icons_message(m: &Icons, context: *mut c_void, write: Sink) {
    let message = icons_message(m);
    write(context, message.as_ptr(), message.len());
}

/// # Safety
/// Input text ranges must remain readable for the duration of this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_taskbar_message(m: &Taskbar, context: *mut c_void, write: Sink) {
    let message = taskbar_message(m);
    write(context, message.as_ptr(), message.len());
}

#[cfg(test)]
mod tests {
    use super::*;
    fn text(s: &'static str) -> Text {
        Text {
            data: s.as_ptr(),
            size: s.len(),
        }
    }

    #[test]
    fn saving_icon_preferences_does_not_hide_visibility_failure() {
        let p = desktop_icons::Preferences {
            enabled: true,
            auto_hide: true,
            delay: 3,
            show_on_input: true,
            manual: false,
        };
        let msg = Icons {
            active: p,
            stored: p,
            running: true,
            completed: true,
            saved: true,
            desktops: 1,
            hidden: 0,
            pending: 1,
            load: 2,
            session_error: text(""),
            runtime_error: text("visibility"),
        };
        let data: serde_json::Value = serde_json::from_str(&icons_message(&msg)).unwrap();
        assert_eq!(data["loadStatus"], "recovered");
        assert_eq!(data["result"], "applied");
        assert_eq!(data["saved"], true);
        assert_eq!(data["error"], "visibility");
    }

    #[test]
    fn queued_taskbar_edit_and_confirmed_runtime_state_are_independent() {
        let status = taskbar::lens_taskbar_status(
            &taskbar::State::default(),
            taskbar::Preferences::default(),
            true,
            1,
        );
        let requested = taskbar::Preferences {
            enabled: true,
            transparent: true,
            auto_hide: true,
            hide_behavior: 1,
        };
        let msg = Taskbar {
            requested,
            status,
            applying: true,
            load: 1,
            revision: u64::MAX,
            hresult: -1,
            registered: 1,
            backgrounds: 0,
            changed: 0,
            effect: text("pending"),
            stage: text("awaiting-core-report"),
            kind: text("xaml"),
            mode: text("windows11-x64"),
            error: text(""),
        };
        let data: serde_json::Value = serde_json::from_str(&taskbar_message(&msg)).unwrap();
        assert_eq!(data["enabled"], true);
        assert_eq!(data["running"], false);
        assert_eq!(data["pendingRecovery"], true);
        assert_eq!(data["hideBehavior"], "fully-hidden");
        assert_eq!(data["revision"], u64::MAX);
        assert!(data.get("saved").is_none());
    }
}

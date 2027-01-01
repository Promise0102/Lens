//! Taskbar transparency is confirmed by the current Explorer/core pair.
// A running child or a partial background count alone is insufficient.
use super::{CLASSIC, NONE, Status, journal::lens_taskbar_retry_required};
use crate::widgets::{paint::Wide, wire::Str};
use serde_json::Value;
use std::ffi::c_char;

const ACCESS: i32 = 23;
const RESTART: i32 = 24;
const TIMEOUT: i32 = 25;
const UNCONFIRMED: i32 = 26;
const FAILURE: i32 = 27;
#[repr(C)]
pub struct Report {
    effect: [u8; 16],
    kind: [u8; 8],
    stage: [u8; 97],
    hr: i32,
    registered: u32,
    backgrounds: u32,
    applied: u32,
    error: i32,
    valid: bool,
    ready: bool,
}
fn field<const N: usize>(s: &str) -> [u8; N] {
    let mut buf = [0; N];
    buf[..s.len()].copy_from_slice(s.as_bytes());
    buf
}
fn decode(text: &str, pid: u32, explorer: u32) -> Option<Report> {
    if pid == 0 || text.len() > 65536 {
        return None;
    }
    let doc: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let number = |key: &str| u32::try_from(doc[key].as_u64()?).ok();
    let owner = number("explorerPid")?;
    if number("schemaVersion")? != 1 || number("pid")? != pid || explorer != 0 && owner != explorer
    {
        return None;
    }
    let registered = number("registeredTaskbars")?;
    let backgrounds = number("backgrounds")?;
    let applied = number("appliedTaskbars")?;
    if applied > backgrounds || backgrounds > registered || registered > 32 {
        return None;
    }
    let kind = match doc.get("taskbarType") {
        None => "unknown",
        Some(v) => v.as_str()?,
    };
    let mut effect = doc["effectStatus"].as_str()?;
    let mut stage = doc["stage"].as_str()?;
    if !matches!(kind, "unknown" | "classic" | "mixed" | "xaml")
        || !matches!(
            effect,
            "inactive" | "initializing" | "pending" | "applied" | "failed"
        )
        || stage.len() > 96
        || !stage
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.:-".contains(&b))
    {
        return None;
    }
    let hr = i32::try_from(doc["hresult"].as_i64()?).ok()?;
    let ready = doc["serviceReady"].as_bool()?;
    let mut valid = true;
    if effect == "applied" && (!ready || explorer == 0 || registered == 0 || applied != registered)
    {
        valid = false;
        effect = "pending";
        stage = "invalid-effect-confirmation";
    }
    let error = if effect != "failed" {
        NONE
    } else {
        match hr as u32 {
            0x80070005 => ACCESS,
            0x80070102 => TIMEOUT,
            0x80070666 | 0x80070020 => RESTART,
            _ if ready => UNCONFIRMED,
            _ => FAILURE,
        }
    };
    Some(Report {
        effect: field(effect),
        kind: field(kind),
        stage: field(stage),
        hr,
        registered,
        backgrounds,
        applied,
        error,
        valid,
        ready,
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_taskbar_report(raw: Str, pid: u32, explorer: u32, out: &mut Report) -> bool {
    let Some(parsed) = raw.get().and_then(|text| decode(text, pid, explorer)) else {
        return false;
    };
    *out = parsed;
    true
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_taskbar_fresh(now: u64, written: u64) -> bool {
    written.saturating_sub(now) <= 10_000_000 && now.saturating_sub(written) <= 50_000_000
}

fn dialog(text: &str) -> i32 {
    if text.contains("已更新。请重启 Windows")
        || text.contains("has been updated. Please restart Windows")
    {
        return RESTART;
    }
    if text.contains("Failed to initialize XAML Diagnostics.") {
        let lower = text.to_ascii_lowercase();
        for (code, error) in [("0x80070005", ACCESS), ("0x80070102", TIMEOUT)] {
            if let Some((_, tail)) = lower.split_once(code)
                && !tail.as_bytes().first().is_some_and(u8::is_ascii_hexdigit)
            {
                return error;
            }
        }
    }
    FAILURE
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_taskbar_dialog(raw: Wide) -> i32 {
    dialog(&String::from_utf16_lossy(raw.units()))
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_taskbar_failure(previous: i32, valid: bool, ready: bool, error: i32) -> i32 {
    if !valid || lens_taskbar_retry_required(previous) {
        previous
    } else if ready {
        NONE
    } else if error != NONE {
        error
    } else {
        previous
    }
}

#[repr(C)]
pub struct Effect {
    override_status: *const c_char,
    kind: *const c_char,
    stage: *const c_char,
    registered: u32,
    applied: u32,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_taskbar_external(s: &Status) -> bool {
    s.preferences.enabled && s.preferences.transparent && s.mode != CLASSIC
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_taskbar_effect(s: &Status, external: Str) -> Effect {
    let mut plan = Effect {
        override_status: std::ptr::null(),
        kind: std::ptr::null(),
        stage: std::ptr::null(),
        registered: 0,
        applied: 0,
    };
    if !s.preferences.enabled || !s.preferences.transparent {
        return plan;
    }
    let applied = if s.mode == CLASSIC {
        let ok = s.running && s.error == NONE;
        plan.override_status = if ok { c"applied" } else { c"pending" }.as_ptr();
        plan.kind = c"classic".as_ptr();
        plan.stage = c"classic-accent".as_ptr();
        plan.registered = s.taskbars as u32;
        if ok {
            plan.applied = plan.registered
        }
        ok
    } else {
        if external.get() == Some("inactive") {
            plan.override_status = c"initializing".as_ptr()
        }
        external.get() == Some("applied")
    };
    if s.error != NONE && !s.running && !applied {
        plan.override_status = c"failed".as_ptr()
    }
    plan
}
#[repr(C)]
pub struct Accent {
    state: u32,
    flags: u32,
    color: u32,
    animation: u32,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_taskbar_accent() -> Accent {
    // ACCENT_ENABLE_TRANSPARENTGRADIENT needs flag 2 to honor the zero tint.
    Accent {
        state: 2,
        flags: 2,
        color: 0,
        animation: 0,
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_taskbar_mode_for(build: u32, arm64: bool, amd64: bool) -> i32 {
    if build < 22000 {
        CLASSIC
    } else if arm64 {
        3
    } else if amd64 {
        2
    } else {
        0
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_taskbar_auto_hide(state: usize, enabled: bool) -> usize {
    if enabled { state | 1 } else { state & !1 }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_taskbar_reveal(now: u64, requested: u32, interacting: bool) -> u64 {
    if requested != 0 {
        now.saturating_add(requested.min(30000) as u64)
    } else if interacting {
        now.saturating_add(1000)
    } else {
        0
    }
}
#[repr(i32)]
#[derive(Debug, PartialEq)]
pub enum Step {
    Apply,
    Tick,
    Maintain,
    Shutdown,
}
#[repr(C)]
pub struct Work {
    watch: bool,
    step: Step,
    report_failure: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_taskbar_work(
    s: &Status,
    request: bool,
    enable: bool,
    reloaded: bool,
    failed: bool,
) -> Work {
    let active = s.active || request && enable;
    let step = if failed && active {
        Step::Shutdown
    } else if request {
        Step::Apply
    } else if !reloaded && lens_taskbar_retry_required(s.error) && (s.active || s.recovery) {
        Step::Maintain
    } else {
        Step::Tick
    };
    Work {
        watch: s.recovery || active,
        step,
        report_failure: failed && active,
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_taskbar_idle(s: &Status, failed: bool) -> bool {
    (!s.active || failed) && !s.recovery
}
#[cfg(target_pointer_width = "64")]
const _: () = assert!(
    size_of::<Report>() == 148
        && size_of::<Work>() == 12
        && size_of::<Effect>() == 32
        && size_of::<Accent>() == 16
);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::taskbar::{Preferences, State, lens_taskbar_status};
    use serde_json::json;
    #[test]
    fn require_current_pid_and_complete_report() {
        let mut doc = json!({"schemaVersion":1,"pid":7,"explorerPid":8,"registeredTaskbars":2,"backgrounds":2,"appliedTaskbars":2,
            "effectStatus":"applied","serviceReady":true,"hresult":0,"stage":"ready","taskbarType":"xaml"});
        let raw = &doc.to_string();
        assert!(decode(raw, 7, 8).unwrap().valid);
        assert!(!decode(raw, 7, 0).unwrap().valid);
        assert!(decode(raw, 9, 8).is_none() && decode(raw, 7, 9).is_none());
        doc["appliedTaskbars"] = json!(1);
        let report = decode(&doc.to_string(), 7, 8).unwrap();
        assert_eq!(report.stage, field("invalid-effect-confirmation"));
        assert!(!report.valid);
        doc["effectStatus"] = json!("failed");
        doc["hresult"] = json!(0x80070005u32 as i32);
        assert_eq!(decode(&doc.to_string(), 7, 8).unwrap().error, ACCESS);
        doc["stage"] = json!("untrusted text");
        assert!(decode(&doc.to_string(), 7, 8).is_none());
        assert!(lens_taskbar_fresh(50000000, 0));
        assert!(!lens_taskbar_fresh(50000001, 0));
        assert!(!lens_taskbar_fresh(0, 10000001));
    }
    #[test]
    fn blocked_initialization_waits_for_retry_and_hiding_continues() {
        assert_eq!(
            dialog("Failed to initialize XAML Diagnostics. 0X80070005"),
            ACCESS
        );
        assert_eq!(
            dialog("Failed to initialize XAML Diagnostics. 0x80070005a"),
            FAILURE
        );
        assert_eq!(lens_taskbar_failure(RESTART, true, true, NONE), RESTART);
        let mut s = lens_taskbar_status(
            &State {
                mode: 2,
                error: RESTART,
                ..State::default()
            },
            Preferences {
                enabled: true,
                transparent: true,
                ..Preferences::default()
            },
            false,
            1,
        );
        assert_eq!(
            lens_taskbar_work(&s, false, false, false, false).step,
            Step::Maintain
        );
        assert_eq!(
            lens_taskbar_work(&s, false, false, true, false).step,
            Step::Tick
        );
        assert_eq!(
            lens_taskbar_work(&s, true, true, false, true).step,
            Step::Shutdown
        );
        s.recovery = true;
        assert!(!lens_taskbar_idle(&s, true));
        assert!(lens_taskbar_external(&s));
        s.mode = CLASSIC;
        assert!(!lens_taskbar_external(&s));
        assert_eq!(lens_taskbar_effect(&s, Str::default()).applied, 0);
        s.error = NONE;
        s.running = true;
        assert_eq!(lens_taskbar_effect(&s, Str::default()).applied, 1);
        assert_eq!(lens_taskbar_reveal(21, 35000, false), 30021);
        assert_eq!(lens_taskbar_auto_hide(0x101, false), 0x100);
    }
}

//! Notification policy. The host owns platform access checks, windows and
//! file I/O. Policy never asks the OS for access or retrieves a message.
mod alerts;
pub mod content;
pub mod events;
mod history;
pub mod queue;

pub use alerts::{Lease, Visibility, voice_position};
pub use events::Seen;
pub use queue::Batch;

use super::{
    Text, c_void,
    display::{Bytes, readings::ascii},
    preferences::Writer,
    reminders::MAX_AGE,
};
use serde_json::{Value, json};

fn borrow(value: &[u16]) -> Text {
    Text {
        ptr: value.as_ptr(),
        size: value.len(),
    }
}
fn eq(raw: &[u16], value: &str) -> bool {
    raw.iter().copied().eq(value.encode_utf16())
}
fn clipped(mut text: &[u16], limit: usize) -> &[u16] {
    text = &text[..text.len().min(limit)];
    if matches!(text.last(), Some(0xd800..=0xdbff)) {
        &text[..text.len() - 1]
    } else {
        text
    }
}
fn message(kind: &str) -> bool {
    matches!(kind, "qq" | "wechat" | "ai")
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_notice_is_message(kind: Bytes) -> bool {
    message(kind.string())
}

// The layout matches NotificationReceiverOptions. Summary consent and
// preview consent are distinct and neither can imply system listener access.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Options {
    pub enabled: bool,
    pub qq: bool,
    pub wechat: bool,
    pub preview: bool,
    pub summaries: bool,
    pub ai: bool,
}
impl Options {
    pub fn listening(self) -> bool {
        self.enabled && (self.qq || self.wechat || self.ai)
    }
    pub fn selected(self, source: &str) -> bool {
        self.enabled
            && match source {
                "qq" => self.qq,
                "wechat" => self.wechat,
                "ai" => self.ai,
                _ => false,
            }
    }
    pub fn summary(self) -> bool {
        self.enabled && self.wechat && self.summaries && self.preview
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_notice_selected(o: &Options, source: Bytes) -> bool {
    o.selected(source.string())
}
#[repr(C)]
pub struct Access {
    pub listening: bool,
    pub preview: bool,
    pub header: bool,
    pub summary: bool,
}
pub fn access(o: &Options, denied: bool, unlocked: bool, system: bool) -> Access {
    let listening = o.listening();
    Access {
        listening,
        preview: listening && o.preview && !denied && unlocked,
        header: listening && !o.preview && !denied && !system,
        summary: o.summary() && unlocked,
    }
}
pub fn revoked(available: bool, old_denied: bool, allowed: bool, denied: bool) -> bool {
    available && (!allowed || denied) || denied && !old_denied
}
pub fn channel(enabled: bool, allowed: bool, usable: bool) -> u32 {
    if !enabled {
        0
    } else if allowed && usable {
        1
    } else {
        2
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_notice_display(state: i32, protected: bool) -> bool {
    // QUERY_USER_NOTIFICATION_STATE: BUSY, ACCEPTS_NOTIFICATIONS, APP.
    !protected && matches!(state, 2 | 5 | 7)
}
#[repr(C)]
#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub struct Sources {
    qq: bool,
    wechat: bool,
    ai: bool,
    tasks: bool,
    preview: bool,
    summaries: bool,
}
impl Sources {
    fn active(self, source: &str) -> bool {
        match source {
            "qq" => self.qq,
            "wechat" => self.wechat,
            "ai" => self.ai || self.tasks,
            _ => false,
        }
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_notice_active(s: Sources, kind: Bytes) -> bool {
    s.active(kind.string())
}
#[repr(C)]
#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub struct Forget {
    qq: bool,
    wechat: bool,
    ai: bool,
}
impl Forget {
    fn affects(self, kind: &str) -> bool {
        match kind {
            "qq" => self.qq,
            "wechat" => self.wechat,
            "ai" => self.ai,
            _ => false,
        }
    }
}
#[repr(C)]
pub struct Transition {
    sources: Sources,
    forget: Forget,
    drain: bool,
    stop_tasks: bool,
    wake: bool,
    clear_reminders: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_notice_sync(
    old: Sources,
    o: &Options,
    tasks: bool,
    countdown: bool,
    clear: bool,
) -> Transition {
    let s = Sources {
        qq: o.enabled && o.qq,
        wechat: o.enabled && o.wechat,
        ai: o.enabled && o.ai,
        tasks: o.enabled && tasks,
        preview: o.enabled && o.preview,
        summaries: o.summary(),
    };
    let off = old.preview && !s.preview;
    Transition {
        sources: s,
        forget: Forget {
            qq: old.qq && (!s.qq || off),
            wechat: old.wechat && (!s.wechat || off || old.summaries && !s.summaries),
            ai: old.ai && (!s.ai || off) || old.tasks && (!s.tasks || off),
        },
        drain: s != old && o.enabled && s.preview == old.preview,
        stop_tasks: !s.tasks || off,
        wake: o.enabled && (o.listening() || tasks || countdown),
        clear_reminders: o.enabled && clear && s == old,
    }
}
#[repr(C)]
pub struct Status {
    qq: Bytes,
    wechat: Bytes,
    ai: Bytes,
    epoch: u64,
}
impl Status {
    fn qq_available(&self) -> bool {
        matches!(self.qq.string(), "connected" | "attention")
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_notice_privacy(
    s: Sources,
    old: &Status,
    new: &Status,
    new_lock: bool,
) -> Forget {
    // A missed revocation invalidates all cached text, even after access returns.
    if new_lock || old.epoch != new.epoch {
        return Forget {
            qq: s.qq,
            wechat: s.wechat,
            ai: s.ai || s.tasks,
        };
    }
    let lost = |value: &str| matches!(value, "disabled" | "denied" | "error");
    Forget {
        qq: s.qq && old.qq_available() && lost(new.qq.string()),
        wechat: s.wechat
            && matches!(
                old.wechat.string(),
                "listening" | "attention" | "requesting"
            )
            && (lost(new.wechat.string()) || new.wechat.string() == "access-required"),
        ai: s.ai && old.ai.string() == "connected" && lost(new.ai.string()),
    }
}
#[repr(C)]
pub struct Runtime {
    status: Status,
    age: u64,
    options: Options,
    care: bool,
    weather: bool,
    available: bool,
    failed: bool,
    codex_ready: bool,
    realtime: bool,
    summary: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_notice_runtime(r: &Runtime, base: Text, out: Writer) {
    let o = r.options;
    let ready = o.enabled && r.codex_ready;
    let state = |wanted, available| match (wanted, o.enabled, available) {
        (false, _, _) => "off",
        (_, false, _) => "island-off",
        (_, _, false) => "waiting",
        _ => "active",
    };
    let runtime = json!({"islandEnabled":o.enabled,"care":state(r.care,true),
        "weather":state(r.weather,r.available&&!r.failed&&r.age<=MAX_AGE),
        "qq":r.status.qq.string(),"wechat":r.status.wechat.string(),"ai":r.status.ai.string(),
        "codexReady":ready,"qqRealtime":o.enabled&&r.realtime,"summaryAvailable":o.enabled&&r.summary});
    if base.view().is_empty() {
        out.put(runtime);
        return;
    }
    let Ok(Value::Object(mut ui)) = serde_json::from_str(&String::from_utf16_lossy(base.view()))
    else {
        return;
    };
    let receiving = o.enabled
        && (o.qq && r.status.qq_available()
            || o.wechat
                && (matches!(r.status.wechat.string(), "listening" | "attention")
                    || o.summary() && r.summary)
            || o.ai && r.status.ai.string() == "connected"
            || ready);
    ui.insert("runtime".into(), runtime);
    ui.insert("receiving".into(), json!(receiving));
    ui.insert(
        "availability".into(),
        json!(if receiving { "ready" } else { "not-connected" }),
    );
    out.write(ascii(Value::Object(ui)).as_bytes())
}

pub struct Connection {
    pub qq: &'static str,
    pub wechat: &'static str,
    pub ai: &'static str,
    pub system: bool,
    pub realtime: bool,
    pub attention: bool,
    pub clear_qq: bool,
}
pub fn connection(
    o: &Options,
    channel: u32,
    allowed: bool,
    denied: bool,
    events: bool,
    apartment: bool,
    window: bool,
    requesting: bool,
) -> Connection {
    let channel = if denied { 2 } else { channel };
    let system = channel == 1;
    let mut clear_qq = false;
    let qq = if !o.qq {
        "disabled"
    } else if requesting {
        "requesting"
    } else if denied {
        "denied"
    } else {
        match channel {
            0 => "disabled",
            1 => "connected",
            2 if window => "attention",
            2 => "package-required",
            3 => "access-required",
            4 => {
                clear_qq = true;
                "denied"
            }
            _ => {
                clear_qq = true;
                "error"
            }
        }
    };
    let wechat = if !o.wechat {
        ""
    } else if requesting {
        "requesting"
    } else if denied {
        "denied"
    } else if system {
        "listening"
    } else if window {
        "attention"
    } else if apartment {
        "access-required"
    } else {
        "error"
    };
    Connection {
        qq,
        wechat,
        ai: if o.ai && !apartment { "error" } else { "" },
        system,
        realtime: o.qq && system && events && allowed,
        attention: o.qq && channel == 2,
        clear_qq,
    }
}
pub fn starting(o: &Options, error: bool) -> [&'static str; 3] {
    let value = |active: bool, initial: &'static str| {
        if !o.enabled || !active {
            "disabled"
        } else if error {
            "error"
        } else {
            initial
        }
    };
    [
        value(o.qq, "access-required"),
        value(o.wechat, "starting"),
        value(o.ai, "starting"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opt_ins_are_independent_and_off_is_absolute() {
        for mask in 0..512 {
            let on = |bit: u32| mask & (1 << bit) != 0;
            let o = Options {
                enabled: on(0),
                qq: on(1),
                wechat: on(2),
                preview: on(3),
                summaries: on(4),
                ai: on(5),
            };
            let a = access(&o, on(6), on(7), on(8));
            assert_eq!(
                a.preview,
                on(0) && (on(1) || on(2) || on(5)) && on(3) && !on(6) && on(7)
            );
            assert_eq!(a.summary, on(0) && on(2) && on(3) && on(4) && on(7));
            assert_eq!(
                a.header,
                on(0) && (on(1) || on(2) || on(5)) && !on(3) && !on(6) && !on(8)
            );
        }
    }
    #[test]
    fn wechat_revocation_forgets_preview_even_before_access_epoch_changes() {
        let s = Sources {
            wechat: true,
            preview: true,
            summaries: true,
            ..Default::default()
        };
        let status = |state: &'static str| Status {
            qq: Bytes::new("disabled"),
            wechat: Bytes::new(state),
            ai: Bytes::new("disabled"),
            epoch: 3,
        };
        for old in ["listening", "attention", "requesting"] {
            for next in ["denied", "disabled", "error", "access-required"] {
                assert!(lens_notice_privacy(s, &status(old), &status(next), false).wechat);
            }
        }
        assert!(!lens_notice_privacy(s, &status("attention"), &status("listening"), false).wechat);
        assert!(!lens_notice_privacy(s, &status("denied"), &status("denied"), false).wechat);
        assert!(lens_notice_privacy(s, &status("denied"), &status("denied"), true).wechat);
    }
    #[test]
    fn wechat_only_distinguishes_banner_fallback_and_winrt_permission() {
        let o = Options {
            enabled: true,
            wechat: true,
            preview: true,
            ..Default::default()
        };
        let status = |allowed: bool, denied, window, requesting| {
            connection(
                &o,
                if allowed { 1 } else { 2 },
                allowed,
                denied,
                false,
                true,
                window,
                requesting,
            )
            .wechat
        };
        assert_eq!(status(false, false, true, false), "attention");
        assert_eq!(status(false, false, false, false), "access-required");
        assert_eq!(status(false, false, true, true), "requesting");
        assert_eq!(status(false, true, true, false), "denied");
        assert_eq!(status(true, false, true, false), "listening");
    }
    #[test]
    fn task_loss_and_preview_loss_revoke_cached_rows() {
        let o = Options {
            enabled: true,
            qq: true,
            wechat: true,
            preview: true,
            summaries: true,
            ai: true,
        };
        let old = lens_notice_sync(Sources::default(), &o, true, false, false).sources;
        let change = lens_notice_sync(old, &o, false, false, false);
        assert!(change.stop_tasks && change.forget.ai && change.drain);
        let change = lens_notice_sync(
            old,
            &Options {
                preview: false,
                ..o
            },
            true,
            false,
            true,
        );
        assert!(change.stop_tasks && !change.drain && !change.clear_reminders);
        assert!(change.forget.qq && change.forget.wechat && change.forget.ai);
    }
}

//! MiFi's native window provides runtime and drawing ports. Only the enabled
//! widget starts a feed. Device login remains outside the desktop process.
mod paint;

use super::*;
use crate::widgets::{
    paint::wide,
    session::{FailurePolicy, Host, lens_widget_action},
    settings::{Files, Limits, Window},
};
const DEFAULT_ADDRESS: &str = "http://192.168.66.1:6677/";
fn address(text: &str) -> Option<String> {
    let data = codec::object(text)?;
    let url = data["Url"].as_str()?;
    let authority = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let host = authority.strip_suffix('/').unwrap_or(authority);
    (url.len() <= 220
        && !host.is_empty()
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b":.-%[]".contains(&b)))
    .then(|| url.to_owned())
}
#[unsafe(no_mangle)]
extern "C" fn lens_mifi_address(files: &Files, path: Str, out: Writer) {
    let value = path
        .get()
        .and_then(|s| files.text(s, 16384))
        .and_then(|s| address(&s));
    out.send(value.as_deref().unwrap_or(DEFAULT_ADDRESS));
}
#[repr(C)]
struct Poll {
    last_packet: u64,
    next_address: u64,
}
#[unsafe(no_mangle)]
extern "C" fn lens_mifi_poll(
    p: &mut Poll,
    now: u64,
    packet: bool,
    loading: bool,
    offline: &mut bool,
) -> bool {
    if packet {
        p.last_packet = now;
    }
    *offline = loading && now.saturating_sub(p.last_packet) > 18000;
    if now < p.next_address {
        return false;
    }
    p.next_address = now.saturating_add(10000);
    true
}

#[repr(i32)]
#[derive(Clone, Copy, PartialEq)]
enum Error {
    None,
    Layer,
    Runtime,
    Save,
    Rollback,
}
impl Error {
    fn name(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Layer => "layer",
            Self::Runtime => "runtime",
            Self::Save => "save",
            Self::Rollback => "rollback",
        }
    }
}
#[repr(C)]
struct State {
    prefs: Window,
    error: Error,
    show: bool,
}
#[repr(C)]
struct Card<'a> {
    runtime: Host,
    limits: Limits,
    files: &'a Files,
    path: Str,
    reset: extern "C" fn(Ptr) -> bool,
    open: extern "C" fn(Ptr, Wide),
    stop: extern "C" fn(Ptr),
}
#[repr(i32)]
enum Reply {
    Ignore,
    State,
    Paint,
    Button,
}
impl Card<'_> {
    fn launch(&self, action: &str) {
        wide(action, |s| (self.open)(self.runtime.ctx, s));
    }
    fn change(&self, state: &mut State, mut next: Window, reset: bool) -> Reply {
        next.solid = false;
        // This widget reports a failed rollback even when the original error
        // was placement. Other widgets keep their existing layer precedence.
        state.error = match self.runtime.apply(
            &state.prefs,
            &mut next,
            self.limits,
            FailurePolicy::RollbackFirst,
        ) {
            Ok(()) => Error::None,
            Err("save") => Error::Save,
            Err("layer") => Error::Layer,
            Err("rollback") => Error::Rollback,
            Err(_) => Error::Runtime,
        };
        if state.error != Error::None {
            return Reply::State;
        }
        state.prefs = next;
        if reset {
            if !(self.reset)(self.runtime.ctx) {
                state.error = Error::Save;
            }
            return Reply::Paint;
        }
        Reply::State
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_mifi_load(s: &mut State, files: &Files, path: Str, limits: Limits) {
    s.prefs.constrain(limits);
    s.prefs.solid = false;
    s.error = Error::None;
    s.show = path
        .get()
        .and_then(|p| files.text(&format!("{p}.button"), 64))
        .as_deref()
        != Some("hidden");
}
#[unsafe(no_mangle)]
extern "C" fn lens_mifi_restore(s: &mut State, c: &Card) -> bool {
    let ok = (c.runtime.run)(c.runtime.ctx, &s.prefs, false);
    if ok {
        s.error = Error::None;
    } else {
        s.error = if (c.runtime.layer)(c.runtime.ctx) {
            Error::Layer
        } else {
            Error::Runtime
        };
        (c.stop)(c.runtime.ctx);
    }
    ok
}
#[unsafe(no_mangle)]
extern "C" fn lens_mifi_state(s: &State, running: bool, out: Writer) {
    out.send(
        &json!({"version":1,"type":"mifi-state","enabled":s.prefs.enabled,"running":running,
        "showButton":s.show,"material":s.prefs.material(),"error":s.error.name()})
        .to_string(),
    )
}
#[unsafe(no_mangle)]
extern "C" fn lens_mifi_native(s: &mut State, c: &Card, action: i32, bounds: &Window) -> Reply {
    if action == 1 {
        c.launch("open");
        return Reply::Ignore;
    }
    let mut next = s.prefs;
    if !lens_widget_action(action, &mut next, bounds, c.limits, false) {
        return Reply::Ignore;
    }
    c.change(s, next, action == 2)
}
#[unsafe(no_mangle)]
extern "C" fn lens_mifi_message(s: &mut State, c: &Card, input: Wide) -> Reply {
    let Some(cmd) = features::message(input, "mifi", 512) else {
        return Reply::Ignore;
    };
    let action = cmd["action"].as_str().unwrap_or_default();
    let mut next = s.prefs;
    match action {
        "material" | "resetMaterial" => {
            let reset = action == "resetMaterial";
            let value = if reset {
                "liquid-glass"
            } else {
                cmd["value"].as_str().unwrap_or_default()
            };
            if !features::MATERIALS.contains(&value) {
                return Reply::State;
            }
            next.set_material(value);
            c.change(s, next, reset)
        }
        "showButton" | "hideButton" => {
            let show = action == "showButton";
            let ok = c.path.get().is_some_and(|p| {
                !p.is_empty()
                    && c.files.replace(
                        &format!("{p}.button"),
                        if show { "shown" } else { "hidden" },
                    )
            });
            if !ok {
                s.error = Error::Save;
                return Reply::State;
            }
            s.error = Error::None;
            s.show = show;
            Reply::Button
        }
        "enable" | "disable" => {
            next.enabled = action == "enable";
            c.change(s, next, false)
        }
        "open" | "monitor" | "advanced" | "sms" | "traffic" => {
            c.launch(action);
            Reply::State
        }
        _ => Reply::Ignore,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn address_and_refresh_limits() {
        for url in ["http://localhost:8000", "https://[::1]/"] {
            assert_eq!(
                address(&json!({"Url":url}).to_string()).as_deref(),
                Some(url)
            );
        }
        for url in [
            "http:///",
            "file://device",
            "https://user@host",
            "http://host/path",
            "http://host/?q",
        ] {
            assert_eq!(address(&json!({"Url":url}).to_string()), None);
        }
        let mut p = Poll {
            last_packet: 0,
            next_address: 0,
        };
        let mut offline = false;
        assert!(lens_mifi_poll(&mut p, 100, true, true, &mut offline));
        assert!(!lens_mifi_poll(&mut p, 10099, false, true, &mut offline));
        assert!(lens_mifi_poll(&mut p, 18100, false, true, &mut offline));
        assert!(!offline);
        assert!(!lens_mifi_poll(&mut p, 18101, false, true, &mut offline));
        assert!(offline);
    }
}

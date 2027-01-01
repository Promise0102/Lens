use super::{Command::*, Session};
use serde_json::Value;

// Unknown fields may include thousands of organizer items or notes. Skip them
// during deserialization instead of constructing a second document tree.
#[derive(Default, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Metadata {
    #[serde(rename = "type")]
    kind: String,
    result: Value,
    cache_write_failed: Value,
    error: Value,
    catalog_error: Value,
    weather_error: Value,
    material_status: Value,
    load_status: Value,
    status: Value,
    enabled: Value,
    running: Value,
    mode: Value,
    pending_recovery: Value,
}

const PAGES: [&str; 21] = [
    "home",
    "clock",
    "calendar",
    "performance",
    "almanac",
    "weather",
    "organizer",
    "icons",
    "taskbar",
    "minimize",
    "applicationSettings",
    "music",
    "music",
    "radial",
    "dock",
    "todayTodo",
    "dynamicIsland",
    "spectrum",
    "pomodoro",
    "countdown",
    "moments",
];

impl Session {
    pub(super) fn open(&self, page: u32, section: &str) {
        if self.exiting.get() {
            return;
        }
        let Some(name) = PAGES.get(page as usize) else {
            return;
        };
        let section = match page {
            9 if !self.config.minimize => return,
            10 => "general",
            11 if !self.config.player() => return,
            12 => "desktop",
            13 if !self.config.radial => return,
            13 | 16 => section,
            _ => "",
        };
        let message = if page == 0 {
            None
        } else {
            let mut value = serde_json::json!({"version":1, "type":"navigate", "page":name});
            if !section.is_empty() {
                value["section"] = Value::String(section.to_owned());
            }
            Some(value.to_string())
        };
        self.navigation.replace(message);
        if self.visible.get() {
            self.command(Present);
            self.navigate();
        } else {
            self.opening.set(true);
            self.command(Wake);
        }
    }

    pub(super) fn navigate(&self) {
        if self.exiting.get()
            || !self.ready.get()
            || self.navigation.borrow().is_none()
            || self.command(PageReady) == 0
        {
            return;
        }
        if let Some(message) = self.navigation.take() {
            self.text(PostNavigation, &message);
        }
    }

    pub(super) fn post(&self, input: &[u16]) -> bool {
        if self.config.verification {
            return true;
        }
        // Large documents are forwarded untouched and never enter diagnostics.
        // Only successful snapshots that ready/resume will regenerate can be skipped.
        let foreground = self.foreground();
        if input.len() > 262_144 {
            return true;
        }
        let Ok(raw) = String::from_utf16(input) else {
            return true;
        };
        if !raw.contains("-state\"") {
            return true;
        }
        let Ok(value) = serde_json::from_str::<Metadata>(&raw) else {
            return true;
        };
        let kind = value.kind.as_str();
        if !foreground && replaceable(kind, &value) {
            return false;
        }
        if kind.len() < 7 || !kind.ends_with("-state") || kind.starts_with("music") {
            return true;
        }
        let mut signature = String::new();
        for (field, item) in [
            ("error", &value.error),
            ("catalogError", &value.catalog_error),
            ("weatherError", &value.weather_error),
            ("materialStatus", &value.material_status),
            ("loadStatus", &value.load_status),
            ("status", &value.status),
            ("enabled", &value.enabled),
            ("running", &value.running),
            ("mode", &value.mode),
            ("pendingRecovery", &value.pending_recovery),
        ] {
            let text = match item {
                Value::String(s) => s.as_str(),
                Value::Bool(true) => "true",
                Value::Bool(false) => "false",
                _ => continue,
            };
            signature.push(' ');
            signature.push_str(field);
            signature.push('=');
            signature.push_str(text);
        }
        if !signature.is_empty() && self.traced.borrow().get(kind) != Some(&signature) {
            let message = format!("{kind}{signature}");
            self.traced.borrow_mut().insert(kind.to_owned(), signature);
            self.text(Trace, &message);
        }
        true
    }
}

fn replaceable(kind: &str, value: &Metadata) -> bool {
    if value.result != "snapshot"
        || value.error != ""
        || value.load_status == "failed"
        || value.material_status == "transparent-fallback"
    {
        return false;
    }
    match kind {
        "performance-state"
        | "spectrum-state"
        | "almanac-state"
        | "todayTodo-state"
        | "dock-state"
        | "organizer-state"
        | "dynamicIsland-state"
        | "music-desktop-state" => true,
        "weather-state" => value.weather_error == "" && value.cache_write_failed == false,
        _ => false,
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lens_desktop_open(
    session: &Session,
    page: u32,
    section: *const u8,
    len: usize,
) {
    let bytes = if len == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(section, len) }
    };
    session.open(page, std::str::from_utf8(bytes).unwrap_or_default());
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lens_desktop_post(session: &Session, input: *const u16, len: usize) -> bool {
    len == 0 || session.post(unsafe { std::slice::from_raw_parts(input, len) })
}

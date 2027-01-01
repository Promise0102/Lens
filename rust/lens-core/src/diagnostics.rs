//! In-memory diagnostic policy. The host serializes access to each collector,
//! supplies only existing local inputs and owns all filesystem operations.
mod notices;
mod state;
#[cfg(test)]
mod tests;

use serde::Deserialize;
use serde_json::Value;
use state::{Event, State, bounded, redacted};
use std::ffi::c_void;
use std::time::{SystemTime, UNIX_EPOCH};

#[repr(C)]
struct Text {
    data: *const u8,
    len: usize,
}
impl Text {
    fn bytes(&self) -> &[u8] {
        if self.len == 0 || self.data.is_null() {
            return &[];
        }
        // SAFETY: the synchronous C++ boundary lends this range until return.
        unsafe { std::slice::from_raw_parts(self.data, self.len) }
    }
    fn text(&self) -> &str {
        std::str::from_utf8(self.bytes()).unwrap_or_default()
    }
}
type Sink = extern "C" fn(*mut c_void, *const u8, usize);
fn send(context: *mut c_void, sink: Sink, text: &str) {
    sink(context, text.as_ptr(), text.len());
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Command {
    version: u32,
    scope: String,
    action: String,
}

#[unsafe(no_mangle)]
extern "C" fn lens_diagnostic_command(input: Text) -> i32 {
    let bytes = input.bytes();
    if bytes.len() > 512 || !bytes.is_ascii() || !bytes.trim_ascii_start().starts_with(b"{") {
        return -1;
    }
    let Ok(command) = serde_json::from_slice::<Command>(bytes) else {
        return -1;
    };
    if command.version != 1 || command.scope != "diagnostics" {
        return -1;
    }
    match command.action.as_str() {
        "snapshot" => 0,
        "clear" => 1,
        _ => -1,
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_diagnostic_bound(input: Text, context: *mut c_void, sink: Sink) {
    send(context, sink, &bounded(input.text()));
}

#[unsafe(no_mangle)]
extern "C" fn lens_diagnostic_new() -> *mut State {
    Box::into_raw(Box::default())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lens_diagnostic_free(state: *mut State) {
    // SAFETY: exactly one native Collector owns the pointer returned by new.
    unsafe {
        drop(Box::from_raw(state));
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_diagnostic_restore(state: &mut State, input: Text) -> bool {
    let Some(value) = State::restore(input.bytes()) else {
        return false;
    };
    *state = value;
    true
}

#[unsafe(no_mangle)]
extern "C" fn lens_diagnostic_clear(state: &mut State) {
    state.clear();
}

#[unsafe(no_mangle)]
extern "C" fn lens_diagnostic_revision(state: &State) -> u64 {
    state.revision
}

#[unsafe(no_mangle)]
extern "C" fn lens_diagnostic_snapshot(state: &State, context: *mut c_void, sink: Sink) {
    send(context, sink, &state.snapshot().to_string());
}

#[unsafe(no_mangle)]
extern "C" fn lens_diagnostic_start(
    state: &mut State,
    module: Text,
    action: Text,
    context: *mut c_void,
    sink: Sink,
) {
    send(context, sink, &state.start(module.text(), action.text()));
}

#[repr(C)]
struct EventInput {
    at: u64,
    first_at: u64,
    repeat_count: u32,
    operation_id: Text,
    module: Text,
    kind: Text,
    action: Text,
    status: Text,
    error: Text,
    expected: Text,
    actual: Text,
}
#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<EventInput>() == 152);

#[unsafe(no_mangle)]
extern "C" fn lens_diagnostic_event(state: &mut State, input: &EventInput, complete: bool) -> bool {
    let event = Event {
        at: if input.at == 0 { now() } else { input.at },
        first_at: input.first_at,
        repeat_count: input.repeat_count,
        operation_id: redacted(input.operation_id.text()),
        module: redacted(input.module.text()),
        kind: bounded(input.kind.text()),
        action: redacted(input.action.text()),
        status: redacted(input.status.text()),
        error: redacted(input.error.text()),
        expected: redacted(input.expected.text()),
        actual: redacted(input.actual.text()),
    };
    if complete {
        state.complete(event)
    } else {
        state.record(event)
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_diagnostic_begin(state: &mut State, module: Text, revision: u64) {
    state.begin_configuration(module.text(), revision);
}

#[unsafe(no_mangle)]
extern "C" fn lens_diagnostic_observe(
    state: &mut State,
    input: Text,
    configure: bool,
    native: *const c_void,
    is_unsigned: extern "C" fn(*const c_void, *const u8, usize) -> bool,
    changed: &mut bool,
) -> bool {
    let Ok(message) = serde_json::from_slice(input.bytes()) else {
        return false;
    };
    let Some(dirty) = state.observe(message, configure, now(), |key| {
        native.is_null() || is_unsigned(native, key.as_ptr(), key.len())
    }) else {
        return false;
    };
    *changed = dirty;
    true
}

// Stable PageCommand IDs from pages::commands. Diagnostic coverage is narrower
// than command routing: exclude color pickers, location settings and capture.
fn command_module(command: i32) -> &'static str {
    match command {
        11..=26 => "clock",
        27..=36 | 40 => "calendar",
        41..=46 => "performance",
        48..=53 => "almanac",
        54..=60 | 62..=75 => "weather",
        76..=152 => "organizer",
        180..=244 => "icons",
        245..=253 => "taskbar",
        254..=7218 => "minimize",
        7219..=7224 | 7227..=11321 => "radial",
        11322..=16069 | 28747..=28748 | 28751..=30711 => "dock",
        2_964_051..=2_964_329 => "pomodoro",
        2_964_330..=5_897_266 => "countdown",
        5_897_267..=5_897_952 => "moments",
        _ => "",
    }
}

fn strip_state(kind: &str) -> &str {
    kind.strip_suffix("-state")
        .filter(|name| !name.is_empty())
        .unwrap_or(kind)
}
fn message_module(message: &Value) -> &str {
    match message["type"].as_str().unwrap_or_default() {
        "settings" => "clock",
        "calendar-settings" => "calendar",
        other => strip_state(other),
    }
}

fn latest_event(state: &Value) -> String {
    let Some(event) = state["events"].as_array().and_then(|events| events.last()) else {
        return String::new();
    };
    let text = |key: &str| event[key].as_str().unwrap_or_default();
    format!(
        "{}|{}|{}|{}|{}",
        text("module"),
        text("kind"),
        event["firstAt"].as_u64().unwrap_or(0),
        text("error"),
        event["repeatCount"].as_u64().unwrap_or(1)
    )
}

#[unsafe(no_mangle)]
extern "C" fn lens_diagnostic_module(command: i32, context: *mut c_void, sink: Sink) {
    send(context, sink, command_module(command));
}

#[unsafe(no_mangle)]
extern "C" fn lens_diagnostic_module_for_message(input: Text, context: *mut c_void, sink: Sink) {
    if let Ok(message) = serde_json::from_slice(input.bytes()) {
        send(context, sink, message_module(&message));
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_diagnostic_latest(input: Text, context: *mut c_void, sink: Sink) {
    if let Ok(state) = serde_json::from_slice(input.bytes()) {
        send(context, sink, &latest_event(&state));
    }
}

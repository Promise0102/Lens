//! Only bounded, redacted fields enter the collector. In particular, loading an
//! older snapshot goes through the same allowlists as observing a new message.
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};

const MAX_EVENTS: usize = 80;
const MAX_HEALTH: usize = 64;
const MAX_FIELD: usize = 240;
const MAX_OPERATIONS: usize = 128;
const REPEAT_INTERVAL: u64 = 60_000;

pub(super) fn bounded(value: &str) -> String {
    let mut text = String::with_capacity(value.len().min(MAX_FIELD));
    for c in value.chars() {
        let c = match c {
            '\n' | '\r' | '\t' => ' ',
            '\0'..='\x1f' => continue,
            _ => c,
        };
        if text.len() + c.len_utf8() > MAX_FIELD {
            break;
        }
        text.push(c);
    }
    text
}

fn sensitive(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    lower.starts_with('/')
        || (bytes.len() > 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
        || [
            "token",
            "cookie",
            "secret",
            "password",
            "authorization",
            "bearer",
            "access_key",
            "access-token",
            "session",
            "://",
            "\\",
        ]
        .iter()
        .any(|part| lower.contains(part))
}

pub(super) fn redacted(text: &str) -> String {
    let value = bounded(text);
    if sensitive(&value) {
        "[redacted]".into()
    } else {
        value
    }
}

fn code(text: &str) -> String {
    let value = bounded(text);
    if value.len() > 96
        || sensitive(&value)
        || !value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-.:".contains(&c))
    {
        "redacted".into()
    } else {
        value
    }
}

fn field(message: &Value, key: &str) -> String {
    code(message[key].as_str().unwrap_or_default())
}

fn value_text(value: Option<&Value>) -> String {
    match value {
        None => String::new(),
        Some(Value::String(text)) => redacted(text),
        Some(other) => redacted(&other.to_string()),
    }
}

fn health_fields(message: &Value, is_unsigned: impl Fn(&str) -> bool) -> Map<String, Value> {
    let mut result = Map::new();
    for key in [
        "status",
        "result",
        "error",
        "action",
        "mode",
        "layout",
        "loadStatus",
        "catalogStatus",
        "catalogError",
        "weatherError",
        "materialStatus",
    ] {
        let text = field(message, key);
        if !text.is_empty() {
            result.insert(key.into(), text.into());
        }
    }
    for key in [
        "enabled",
        "running",
        "visible",
        "loaded",
        "layersVisible",
        "transparentTaskbar",
        "autoHideTaskbar",
        "applying",
        "pendingRecovery",
        "playerAvailable",
        "pauseFullscreen",
        "loading",
        "hasWeather",
    ] {
        if let Some(flag) = message[key].as_bool() {
            result.insert(key.into(), flag.into());
        }
    }
    for key in [
        "visibleItems",
        "pinned",
        "added",
        "taskbars",
        "desktops",
        "autoHidden",
        "pendingRestores",
        "count",
        "hosts",
        "hooks",
        "pendingCleanup",
    ] {
        if let Some(number) = message[key].as_u64()
            && is_unsigned(key)
        {
            result.insert(key.into(), number.into());
        }
    }
    result
}

fn terminal(status: &str) -> bool {
    matches!(
        status,
        "completed"
            | "success"
            | "ready"
            | "failed"
            | "error"
            | "rejected"
            | "cancelled"
            | "canceled"
    )
}

fn failed(status: &str) -> bool {
    matches!(status, "failed" | "error" | "rejected" | "degraded")
}

fn error_present(error: &str) -> bool {
    !matches!(error, "" | "none" | "ok")
}

fn error_code(message: &Value, kind: &str) -> String {
    let mut error = field(message, "error");
    if error.is_empty() && kind == "wallpaper-state" {
        error = field(message, "catalogError");
        if error == "WALLPAPER_CATALOG_CACHED" {
            error.clear();
        }
        if error.is_empty()
            && let Some(display) = message["displays"]
                .as_array()
                .and_then(|items| items.iter().find(|item| field(item, "state") == "failed"))
        {
            error = field(display, "error");
            if error.is_empty() {
                error = "display-failed".into();
            }
        }
    }
    if error.is_empty() && kind == "weather-state" {
        let weather = field(message, "weatherError");
        if !matches!(weather.as_str(), "cancelled" | "retry-delayed") {
            error = weather;
        }
    }
    if kind == "taskbar-state" && error == "cancelled" {
        error.clear();
    }
    if error.is_empty() && field(message, "loadStatus") == "failed" {
        return "load-failed".into();
    }
    error
}

#[derive(Default, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(super) struct Event {
    pub at: u64,
    pub first_at: u64,
    pub repeat_count: u32,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub operation_id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub module: String,
    pub kind: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub action: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub status: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub error: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub expected: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub actual: String,
}

impl Event {
    fn valid(&self) -> bool {
        matches!(
            self.kind.as_str(),
            "operation" | "error" | "effect-mismatch"
        )
    }

    fn matches(&self, other: &Self) -> bool {
        self.module == other.module
            && self.kind == other.kind
            && self.action == other.action
            && self.status == other.status
            && self.error == other.error
            && self.expected == other.expected
            && self.actual == other.actual
    }

    fn key(&self) -> String {
        format!("{}|{}|{}", self.module, self.expected, self.actual)
    }
}

struct Operation {
    id: String,
    module: String,
    action: String,
}

#[derive(Default)]
pub(super) struct State {
    pub revision: u64,
    events: VecDeque<Event>,
    health: Map<String, Value>,
    mismatches: BTreeMap<String, Event>,
    operations: VecDeque<Operation>,
    pending: BTreeMap<String, (String, u64)>,
}

impl State {
    pub fn start(&mut self, module: &str, action: &str) -> String {
        static COUNTER: AtomicU64 = AtomicU64::new(1);
        let id = format!("op-{}", COUNTER.fetch_add(1, Ordering::Relaxed));
        if self.operations.len() == MAX_OPERATIONS {
            self.operations.pop_front();
        }
        self.operations.push_back(Operation {
            id: id.clone(),
            module: redacted(module),
            action: redacted(action),
        });
        id
    }

    fn finish(&mut self, id: &str) {
        self.operations.retain(|op| op.id != id);
    }

    pub fn complete(&mut self, mut event: Event) -> bool {
        let mismatch = !event.expected.is_empty()
            && !event.actual.is_empty()
            && event.expected != event.actual;
        let failure = mismatch || failed(&event.status) || error_present(&event.error);
        if let Some(op) = self
            .operations
            .iter()
            .find(|op| op.id == event.operation_id)
        {
            if event.module.is_empty() {
                event.module.clone_from(&op.module);
            }
            if event.action.is_empty() {
                event.action.clone_from(&op.action);
            }
        }
        if failure || terminal(&event.status) {
            self.finish(&event.operation_id);
        }
        event.kind = if mismatch {
            "effect-mismatch"
        } else {
            "operation"
        }
        .into();
        failure && self.record(event)
    }

    pub fn record(&mut self, mut event: Event) -> bool {
        if !event.valid() {
            return false;
        }
        if let Some(last) = self.events.back_mut().filter(|last| last.matches(&event)) {
            if event.at.saturating_sub(last.at) < REPEAT_INTERVAL {
                return false;
            }
            last.at = event.at;
            last.repeat_count = last.repeat_count.saturating_add(1);
        } else {
            if event.first_at == 0 {
                event.first_at = event.at;
            }
            event.repeat_count = event.repeat_count.max(1);
            self.append(event);
        }
        self.revision += 1;
        true
    }

    fn append(&mut self, event: Event) {
        if self.events.len() == MAX_EVENTS {
            self.events.pop_front();
        }
        self.events.push_back(event);
    }

    fn update_health(
        &mut self,
        module: &str,
        kind: &str,
        message: &Value,
        now: u64,
        is_unsigned: impl Fn(&str) -> bool,
    ) {
        if module.is_empty()
            || !(kind.contains("-state") || matches!(kind, "calendar-settings" | "settings"))
        {
            return;
        }
        let mut fields = health_fields(message, is_unsigned);
        if let Some(old) = self.health.get(module).and_then(Value::as_object)
            && old.len() == fields.len() + usize::from(old.contains_key("at"))
            && fields.iter().all(|(k, v)| old.get(k) == Some(v))
        {
            return;
        }
        fields.insert("at".into(), now.into());
        self.health.insert(module.into(), fields.into());
        if self.health.len() > MAX_HEALTH
            && let Some(key) = self.health.keys().next().cloned()
        {
            self.health.remove(&key);
        }
        self.revision += 1;
    }

    pub fn begin_configuration(&mut self, module: &str, revision: u64) {
        if let Some((previous, _)) = self.pending.remove(module) {
            self.finish(&previous);
        }
        let id = self.start(module, "configure");
        self.pending.insert(module.into(), (id, revision));
    }

    fn pair_configuration(&mut self, message: &mut Value) {
        let module = super::message_module(message).to_owned();
        let Some((id, revision)) = self.pending.get(&module) else {
            return;
        };
        if module == "taskbar" && message["revision"].as_u64().unwrap_or(0) <= *revision {
            return; // An older request cannot complete this operation.
        }
        message["operationId"] = Value::String(id.clone());
        message["action"] = "configure".into();
        let complete = message["error"].as_str().is_some_and(|v| !v.is_empty())
            || matches!(message["result"].as_str(), Some("failed" | "cancelled"))
            || message["saved"] == true
            || (module == "taskbar"
                && message["applying"] != true
                && message["pendingRecovery"] != true);
        if complete && let Some((id, _)) = self.pending.remove(&module) {
            self.finish(&id);
        }
    }

    pub fn observe(
        &mut self,
        mut message: Value,
        configure: bool,
        now: u64,
        is_unsigned: impl Fn(&str) -> bool,
    ) -> Option<bool> {
        if !message.is_object() {
            return None;
        }
        if configure {
            self.pair_configuration(&mut message);
        }
        let before = self.revision;
        let kind = field(&message, "type");
        let mut module = field(&message, "module");
        if module.is_empty() {
            module = super::strip_state(&kind).into();
        }
        self.update_health(&module, &kind, &message, now, is_unsigned);

        let result = field(&message, "result");
        let status = field(&message, "status");
        let mut event = Event {
            at: now,
            module,
            kind: "error".into(),
            operation_id: field(&message, "operationId"),
            action: field(&message, "action"),
            status: if status.is_empty() {
                result.clone()
            } else {
                status
            },
            error: error_code(&message, &kind),
            expected: value_text(message.get("expected")),
            actual: value_text(message.get("actual")),
            ..Default::default()
        };
        let values = message.get("expected").zip(message.get("actual"));
        let equal = values.is_some_and(|(left, right)| equivalent(left, right));
        let mut mismatch = values.is_some() && !equal && event.expected != event.actual;
        let dock = kind == "dock-state";
        let taskbar = kind == "taskbar-state";
        let settled =
            taskbar && message["applying"] == false && message["pendingRecovery"] == false;
        // Native observations must be settled, enabled and unambiguous.
        if !mismatch
            && dock
            && message["enabled"] == true
            && message["running"] == true
            && message["layersVisible"] == false
        {
            mismatch = true;
            event.expected = "layers-visible".into();
            event.actual = "hidden".into();
            event.error = "dock-layers-hidden".into();
        }
        if !mismatch
            && settled
            && message["enabled"] == true
            && message["transparentTaskbar"] == true
            && message["taskbars"].as_i64().is_some_and(|count| count > 0)
            && message["running"] == false
        {
            mismatch = true;
            event.expected = "transparent-taskbar-active".into();
            event.actual = "not-running".into();
            event.error = "taskbar-runtime-not-running".into();
        }
        let failure =
            mismatch || failed(&event.status) || failed(&result) || error_present(&event.error);
        if !event.operation_id.is_empty()
            && (terminal(&event.status)
                || terminal(&result)
                || failure
                || (message["saved"] == true && result == "applied")
                || settled)
        {
            self.finish(&event.operation_id);
        }
        let mut changed = false;
        if mismatch {
            event.kind = "effect-mismatch".into();
            let key = event.key();
            if self
                .mismatches
                .get(&key)
                .is_none_or(|old| old.error != event.error)
            {
                self.mismatches.insert(key, event.clone());
                if self.mismatches.len() > MAX_HEALTH {
                    self.mismatches.pop_first();
                }
                changed = true;
            }
        } else if !event.module.is_empty()
            && (equal
                || (dock
                    && (message["enabled"] == false
                        || message["running"] == true
                        || message["layersVisible"] == true))
                || (taskbar
                    && (message["enabled"] != true
                        || message["transparentTaskbar"] != true
                        || (message["running"] == true
                            && message["applying"] != true
                            && message["pendingRecovery"] != true))))
        {
            let count = self.mismatches.len();
            self.mismatches
                .retain(|_, active| active.module != event.module);
            changed = count != self.mismatches.len();
        }
        if failure {
            self.record(event);
        }
        Some(changed || self.revision != before)
    }

    pub fn clear(&mut self) {
        *self = Self {
            revision: self.revision + 1,
            ..Default::default()
        };
    }

    pub fn snapshot(&self) -> Value {
        let mismatches: Vec<_> = self
            .mismatches
            .values()
            .map(|event| {
                json!({
                    "component": event.module, "expected": event.expected, "actual": event.actual,
                    "confidence": "confirmed", "reason": event.error,
                })
            })
            .collect();
        json!({"schemaVersion":1, "revision":self.revision, "events":self.events,
               "health":self.health, "mismatches":mismatches})
    }

    pub fn restore(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > 256 * 1024 {
            return None;
        }
        let doc: Value = serde_json::from_slice(bytes).ok()?;
        if doc["schemaVersion"].as_u64() != Some(1) {
            return None;
        }
        let revision = number(&doc, "revision", 0)?;
        if revision > 9_007_199_254_740_991 {
            return None;
        }
        let mut state = Self {
            revision,
            ..Default::default()
        };
        if let Some(items) = doc["events"].as_array() {
            for item in items.iter().filter(|item| item.is_object()) {
                let at = number(item, "at", 0)?;
                let event = Event {
                    at,
                    first_at: number(item, "firstAt", at)?,
                    repeat_count: number(item, "repeatCount", 1)?.try_into().ok()?,
                    operation_id: field(item, "operationId"),
                    module: field(item, "module"),
                    kind: field(item, "kind"),
                    action: field(item, "action"),
                    status: field(item, "status"),
                    error: field(item, "error"),
                    expected: redacted(item["expected"].as_str().unwrap_or_default()),
                    actual: redacted(item["actual"].as_str().unwrap_or_default()),
                };
                // Older releases reported a cached catalog and superseded requests as failures.
                if event.kind == "error"
                    && (event.error == "WALLPAPER_CATALOG_CACHED"
                        || (event.module == "taskbar" && event.error == "cancelled"))
                {
                    continue;
                }
                if event.valid() {
                    state.append(event);
                }
            }
        }
        if let Some(items) = doc["health"].as_object() {
            for (key, item) in items {
                if state.health.len() == MAX_HEALTH || !item.is_object() {
                    break;
                }
                let module = code(key);
                if matches!(module.as_str(), "" | "redacted") || module.len() > 64 {
                    continue;
                }
                let mut safe = health_fields(item, |_| true);
                if let Some(at) = item["at"].as_u64() {
                    safe.insert("at".into(), at.into());
                }
                state.health.insert(module, safe.into());
            }
        }
        if let Some(items) = doc["mismatches"].as_array() {
            for item in items {
                if state.mismatches.len() == MAX_HEALTH {
                    break;
                }
                let event = Event {
                    module: field(item, "component"),
                    kind: "effect-mismatch".into(),
                    error: field(item, "reason"),
                    expected: redacted(item["expected"].as_str().unwrap_or_default()),
                    actual: redacted(item["actual"].as_str().unwrap_or_default()),
                    ..Default::default()
                };
                if !event.module.is_empty()
                    && !event.expected.is_empty()
                    && !event.actual.is_empty()
                {
                    state.mismatches.insert(event.key(), event);
                }
            }
        }
        Some(state)
    }
}

fn number(item: &Value, key: &str, default: u64) -> Option<u64> {
    item.get(key).map_or(Some(default), Value::as_u64)
}

// nlohmann compares integer and floating point values numerically, including
// when those values occur inside an array or a structured observation.
fn equivalent(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(a), Value::Number(b)) if a.is_f64() || b.is_f64() => {
            a.as_f64() == b.as_f64()
        }
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| equivalent(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(k, v)| b.get(k).is_some_and(|w| equivalent(v, w)))
        }
        _ => left == right,
    }
}

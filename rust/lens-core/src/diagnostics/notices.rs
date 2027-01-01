//! Local alerts consume only the host's existing field projection. The first
//! pass receives metadata even when preview is enabled. A rejected event
//! never requests a body. History retains only short-lived fingerprints.
use super::Text;
use serde_json::Value;
use std::collections::{VecDeque, hash_map::DefaultHasher};
use std::ffi::c_void;
use std::hash::{Hash, Hasher};

// Invoked by the host's existing streaming JSON filter, before it keeps a
// field. Nested arguments are projected only for approved question requests.
#[unsafe(no_mangle)]
extern "C" fn lens_notice_field(depth: i32, preview: bool, arguments: bool, key: Text) -> bool {
    let key = key.text();
    let question = matches!(key, "title" | "question" | "isSecret" | "is_secret");
    if arguments {
        return preview
            && match depth {
                1 => key == "questions",
                2..=3 => question,
                _ => false,
            };
    }
    match depth {
        1 => matches!(key, "type" | "timestamp" | "payload"),
        2 => {
            matches!(
                key,
                "type"
                    | "name"
                    | "source"
                    | "thread_source"
                    | "turn_id"
                    | "call_id"
                    | "error"
                    | "parent_thread_id"
                    | "delivery"
                    | "item"
                    | "namespace"
                    | "questions"
            ) || (preview
                && matches!(
                    key,
                    "arguments" | "last_agent_message" | "last_assistant_message"
                ))
        }
        3 => matches!(
            key,
            "subagent" | "internal" | "type" | "id" | "delivery" | "questions"
        ),
        4..=6 => preview && question,
        _ => false,
    }
}

fn field<'a>(record: &'a Value, name: &str) -> &'a str {
    record[name]
        .as_str()
        .filter(|s| s.len() <= 256)
        .unwrap_or_default()
}

fn main_thread(record: &Value) -> bool {
    let meta = &record["payload"];
    let source = &meta["source"];
    record["type"] == "session_meta"
        && meta["parent_thread_id"].is_null()
        && (source.is_string() || source.is_object())
        && source.get("subagent").is_none()
        && source.get("internal").is_none()
        && source != "subagent"
        && source != "internal"
        && matches!(field(meta, "thread_source"), "" | "user")
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(i32)]
enum Kind {
    Reject,
    Done,
    Request,
    Delivery,
    ItemDelivery,
}

fn classify(record: &Value) -> Option<(Kind, &str)> {
    let payload = &record["payload"];
    if !payload["error"].is_null() {
        return None;
    }
    let kind = field(record, "type");
    let event = field(payload, "type");
    let (kind, id) = match (kind, event) {
        ("event_msg", "task_complete" | "turn_complete") => (Kind::Done, field(payload, "turn_id")),
        ("event_msg", "agent_message" | "item_completed") => {
            let (delivery, item) = if event == "item_completed" {
                let item = &payload["item"];
                if field(item, "type") != "AgentMessage" {
                    return None;
                }
                (Kind::ItemDelivery, item)
            } else {
                (Kind::Delivery, payload)
            };
            if field(item, "delivery") != "async" || item["questions"].as_array()?.is_empty() {
                return None;
            }
            let id = field(item, "id");
            (
                delivery,
                if id.is_empty() {
                    field(record, "timestamp")
                } else {
                    id
                },
            )
        }
        _ => {
            let name = match (kind, event) {
                ("event_msg", name) => name,
                ("response_item", "function_call")
                    if payload["namespace"].is_null()
                        || field(payload, "namespace") == "functions" =>
                {
                    field(payload, "name")
                }
                _ => return None,
            };
            if !matches!(
                name,
                "request_user_input"
                    | "request_user_input_async"
                    | "functions.request_user_input"
                    | "functions.request_user_input_async"
            ) {
                return None;
            }
            (Kind::Request, field(payload, "call_id"))
        }
    };
    (!id.is_empty()).then_some((kind, id))
}

fn hidden(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    if [
        "<think>",
        "<analysis>",
        "<reasoning>",
        "<|",
        "<system>",
        "<developer>",
        "bearer ",
        "private key-----",
        "ghp_",
        "github_pat_",
        "sk-proj-",
        "access_token",
        "refresh_token",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
    {
        return true;
    }
    for label in [
        "password",
        "passwd",
        "secret",
        "api_key",
        "api-key",
        "api key",
        "apikey",
        "authorization",
        "token",
        "cookie",
        "密码",
        "口令",
        "验证码",
        "密钥",
        "令牌",
    ] {
        for (at, _) in lower.match_indices(label) {
            let rest =
                lower[at + label.len()..].trim_start_matches([' ', '\t', '\x60', '*', '"', '\'']);
            if rest.starts_with(['=', ':', '：', '是', '为']) {
                return true;
            }
        }
    }
    ["sk-", "eyJ"].iter().any(|marker| {
        text.match_indices(marker).any(|(at, _)| {
            text.len() - at >= 18 && (at == 0 || !text.as_bytes()[at - 1].is_ascii_alphanumeric())
        })
    })
}

fn preview(text: &str) -> String {
    let text = text.split("<oai-mem-citation>").next().unwrap_or_default();
    if text.is_empty() || text.len() > 256 * 1024 || hidden(text) {
        return String::new();
    }
    let mut clean: String = text
        .chars()
        .map(|ch| match ch {
            '\n' | '\r' => ch,
            '\0'..='\x1f' | '\x7f' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => ' ',
            _ => ch,
        })
        .collect();
    clean.truncate(clean.trim_end_matches([' ', '\n', '\r']).len());
    if clean.encode_utf16().count() > 8192 {
        let mut units = 0;
        if let Some((at, _)) = clean.char_indices().find(|(_, c)| {
            units += c.len_utf16();
            units > 8191
        }) {
            clean.truncate(at);
            clean.push('…');
        }
    }
    clean
}

fn questions(input: &[u8]) -> String {
    let Ok(Value::Array(items)) = serde_json::from_slice(input) else {
        return String::new();
    };
    let mut text = String::new();
    for item in items {
        if !item.is_object()
            || ["isSecret", "is_secret"].iter().any(|key| {
                item.get(*key)
                    .is_some_and(|flag| flag.as_bool() != Some(false))
            })
        {
            continue;
        }
        let Some(question) = item["question"]
            .as_str()
            .filter(|s| !s.is_empty())
            .or_else(|| item["title"].as_str())
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(question);
    }
    preview(&text)
}

fn fingerprint(data: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    data.hash(&mut hasher);
    hasher.finish()
}

struct Question {
    thread: usize,
    text: u64,
    at: u64,
    delivery: bool,
}

#[derive(Default)]
struct History {
    seen: VecDeque<u64>,
    recent: VecDeque<Question>,
}

impl History {
    fn accept(&mut self, metadata: &Value, thread: usize, at: u64, since: u64, now: u64) -> Kind {
        if at < since || at.saturating_add(180_000) < now || at > now.saturating_add(2_000) {
            return Kind::Reject;
        }
        let Some((kind, id)) = classify(metadata) else {
            return Kind::Reject;
        };
        let key = fingerprint((thread, kind == Kind::Done, id));
        if self.seen.contains(&key) {
            return Kind::Reject;
        }
        if self.seen.len() == 512 {
            self.seen.pop_front();
        }
        self.seen.push_back(key);
        kind
    }

    fn render(
        &mut self,
        kind: Kind,
        thread: usize,
        now: u64,
        enabled: bool,
        input: &Text,
    ) -> Option<(&'static str, String)> {
        let done = kind == Kind::Done;
        if kind == Kind::Reject {
            return None;
        }
        let mut body = if !enabled {
            String::new()
        } else if done {
            preview(input.text())
        } else {
            questions(input.bytes())
        };
        if !done {
            // The same question can arrive as a tool request and a later
            // async delivery, sometimes without a shared call identifier.
            let delivery = matches!(kind, Kind::Delivery | Kind::ItemDelivery);
            let text = fingerprint(&body);
            while self
                .recent
                .front()
                .is_some_and(|q| now.saturating_sub(q.at) > 5000)
            {
                self.recent.pop_front();
            }
            if let Some(twin) = self
                .recent
                .iter()
                .position(|q| q.thread == thread && q.delivery != delivery && q.text == text)
            {
                self.recent.remove(twin);
                return None;
            }
            if self.recent.len() == 32 {
                self.recent.pop_front();
            }
            self.recent.push_back(Question {
                thread,
                text,
                at: now,
                delivery,
            });
        }
        let title = if body.is_empty() {
            body = if done {
                "任务已完成"
            } else {
                "需要你选择，请在 Codex 中查看"
            }
            .into();
            "Codex"
        } else if done {
            "Codex · 任务已完成"
        } else {
            "Codex · 需要你选择"
        };
        Some((title, body))
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_notice_new() -> *mut History {
    Box::into_raw(Box::default())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lens_notice_free(history: *mut History) {
    // SAFETY: the worker's unique_ptr owns the allocation from lens_notice_new.
    unsafe {
        drop(Box::from_raw(history));
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_notice_reset(history: &mut History) {
    *history = History::default();
}

#[unsafe(no_mangle)]
extern "C" fn lens_notice_main_thread(metadata: Text) -> bool {
    serde_json::from_slice(metadata.bytes()).is_ok_and(|value| main_thread(&value))
}

#[unsafe(no_mangle)]
extern "C" fn lens_notice_accept(
    history: &mut History,
    metadata: Text,
    thread: usize,
    at: u64,
    since: u64,
    now: u64,
) -> Kind {
    let Ok(value) = serde_json::from_slice(metadata.bytes()) else {
        return Kind::Reject;
    };
    history.accept(&value, thread, at, since, now)
}

type Sink = extern "C" fn(*mut c_void, *const u16, usize, *const u16, usize);
#[unsafe(no_mangle)]
extern "C" fn lens_notice_render(
    history: &mut History,
    kind: Kind,
    thread: usize,
    tick: u64,
    preview: bool,
    body: Text,
    context: *mut c_void,
    sink: Sink,
) {
    if let Some((title, body)) = history.render(kind, thread, tick, preview, &body) {
        let title: Vec<_> = title.encode_utf16().collect();
        let body: Vec<_> = body.encode_utf16().collect();
        sink(
            context,
            title.as_ptr(),
            title.len(),
            body.as_ptr(),
            body.len(),
        );
    }
}

#[cfg(test)]
mod tests;

//! A message never supplies a launch target. Keep desktop identities, UTF-16
//! limits and repeated row boundaries consistent with the Windows listener.
use super::brim;
use lens_core::island::notifications::{Options, content as policy, events};
pub(super) use policy::{BODY, TITLE};
use serde_json::{Value, json};
use std::hash::{DefaultHasher, Hash, Hasher};

unsafe extern "C" {
    fn towlower(c: u16) -> u16;
    fn iswspace(c: u16) -> i32;
}
pub(super) fn lower(value: &[u16]) -> Vec<u16> {
    value.iter().map(|&c| unsafe { towlower(c) }).collect()
}
fn space(c: u16) -> bool {
    unsafe { iswspace(c) != 0 }
}
pub(super) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}
pub(super) fn clean(s: &[u16], max: usize) -> Vec<u16> {
    policy::clean(s, max, space)
}
pub(super) fn app_path(source: &str, id: &[u16], target: &[u16]) -> bool {
    if target.len() > 32767 {
        return false;
    }
    let path = lower(target);
    policy::path(
        source,
        &path,
        id,
        id.len() == target.len() && lower(id) == path,
    )
}
pub(super) fn executable(source: &str, path: &[u16]) -> bool {
    path.len() <= 32767 && policy::exe(source, &lower(path))
}
pub(super) fn identified(source: &str, id: &[u16]) -> bool {
    policy::aumid(source, id) || app_path(source, id, id)
}
pub(super) fn source(o: Options, id: &[u16]) -> Option<&'static str> {
    if o.selected("qq") && identified("qq", id) {
        Some("qq")
    } else if o.selected("wechat") && identified("wechat", id) {
        Some("wechat")
    } else if o.selected("ai") && !policy::ai_name(id).is_empty() {
        Some("ai")
    } else {
        None
    }
}
pub(super) fn field(row: &Value, name: &str, max: usize) -> Vec<u16> {
    row.get(name)
        .and_then(Value::as_str)
        .filter(|s| name == "body" || s.len() <= 4 * max)
        .map(|s| clean(&s.encode_utf16().take(max + 1).collect::<Vec<_>>(), max))
        .unwrap_or_default()
}

#[derive(Default, Debug)]
pub(super) struct Notice {
    pub source: &'static str,
    pub id: String,
    pub title: Vec<u16>,
    pub body: Vec<u16>,
    pub conversation: Vec<u16>,
    pub app: Vec<u16>,
    // Receiver-local. These fields are not persisted or forwarded to the UI.
    pub pid: u32,
    pub revision: bool,
    pub system_key: Option<String>,
}
pub(super) fn fingerprint(s: &[u16]) -> usize {
    let mut hash = DefaultHasher::new();
    s.hash(&mut hash);
    hash.finish() as usize
}
impl Notice {
    pub fn new(source: &'static str, id: String) -> Self {
        Self {
            source,
            id,
            ..Default::default()
        }
    }
    pub fn key(&self) -> (&str, &str) {
        (self.source, &self.id)
    }
    pub fn normalize(&mut self) {
        (self.title, self.body) = policy::normalize(
            self.source,
            std::mem::take(&mut self.title),
            std::mem::take(&mut self.body),
            space,
        )
    }
    pub fn label_ai(&mut self, app: &str) {
        if self.source == "ai" && !app.is_empty() {
            self.app = wide(app);
            policy::label(&self.app, &mut self.title, &mut self.body, space)
        }
    }
    pub fn placeholder(&self) -> bool {
        policy::placeholder(&self.title, &self.body)
    }
    pub fn hash(&self) -> usize {
        if self.title.is_empty() && self.body.is_empty() {
            0
        } else {
            fingerprint(&[&self.title[..], &[10], &self.body[..]].concat()).max(1)
        }
    }
}

#[derive(Default)]
pub(super) struct Content {
    title: Vec<u16>,
    pub body: Vec<u16>,
    last: Vec<u16>,
    rows: Vec<String>,
}
impl Content {
    pub fn add(&mut self, raw: &[u16], heading: bool, same_bounds: bool) {
        let text = clean(raw, BODY);
        let plan = policy::line(
            &text,
            heading,
            same_bounds && text == self.last,
            !self.title.is_empty(),
            self.body.len(),
        );
        if plan == policy::Line::Skip {
            return;
        }
        self.rows.push(String::from_utf16_lossy(&text));
        self.last = text;
        if plan == policy::Line::Heading {
            self.title.clone_from(&self.last)
        } else if plan == policy::Line::Body {
            if !self.body.is_empty() {
                self.body.push(10);
            }
            self.body.extend(clean(&self.last, BODY - self.body.len()));
        }
    }
    pub fn publish(mut self, out: &mut Notice) {
        if self.body.is_empty() {
            self.body = std::mem::take(&mut self.title)
        }
        out.title = self.title;
        out.body = self.body;
    }
    pub fn toast(self, out: &mut Notice, id: &[u16], name: &str) {
        if self.rows.is_empty() {
            return self.publish(out);
        }
        let result = brim::invoke(
            json!({"op":"toast","appId":String::from_utf16_lossy(id),"name":name,"lines":self.rows}),
        );
        self.publish_result(out, &result)
    }
    pub fn publish_result(self, out: &mut Notice, result: &Value) {
        if result["source"] == out.source {
            let title = field(result, "title", TITLE);
            let body = field(result, "body", BODY);
            if !body.is_empty() || (!title.is_empty() && self.rows.len() == 1) {
                out.title = title;
                out.body = body;
                return;
            }
        }
        self.publish(out)
    }
}

#[derive(Default, Clone)]
pub(super) struct Version {
    stamp: events::Banner,
    source: &'static str,
    hint: bool,
}
impl Version {
    pub fn update(&mut self, item: &Notice, serial: &mut u64) -> Option<u64> {
        let v = events::Version {
            heading: fingerprint(&item.title),
            body: fingerprint(&item.body),
            length: item.body.len(),
            prefix: fingerprint(&item.body[..self.stamp.length.min(item.body.len())]),
            empty: fingerprint(&[]),
            same_source: item.source == self.source,
            has_title: !item.title.is_empty(),
        };
        let hint = item.source == "wechat" && item.placeholder();
        let previous = self.stamp.label;
        let fills_hint = v.same_source
            && self.hint
            && !hint
            && (self.stamp.heading == v.empty || self.stamp.heading == v.heading);
        if !events::banner(&mut self.stamp, &v, serial) {
            return None;
        }
        if fills_hint {
            self.stamp.label = previous;
        }
        self.hint = hint;
        self.source = item.source;
        Some(self.stamp.label)
    }
}

pub(super) fn summaries(result: &Value, allowed: &[u32], serial: &mut u64) -> Vec<Notice> {
    let Some(rows) = result["items"].as_array() else {
        return vec![];
    };
    rows.iter()
        .filter_map(|row| {
            let pid = u32::try_from(row.get("pid")?.as_u64()?).ok()?;
            if pid == 0 || !allowed.contains(&pid) {
                return None;
            }
            let title = field(row, "title", TITLE);
            let body = field(row, "body", BODY);
            if title.is_empty() || !row["body"].is_string() {
                return None;
            }
            *serial = serial.wrapping_add(1);
            let conversation = [wide(&format!("{pid}:")), title.clone()].concat();
            Some(Notice {
                source: "wechat",
                id: format!("wechat:summary:{serial}"),
                title,
                body,
                conversation,
                pid,
                revision: row["revision"] == true,
                ..Default::default()
            })
        })
        .collect()
}

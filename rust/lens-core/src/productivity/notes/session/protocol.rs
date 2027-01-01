//! Version 1 WebView protocol, keyed multipart saves and ASCII-only replies.
use super::*;
use std::fmt::Write;

const MAX_PARTS: i64 = 2000;

// Reject nested input before a repeated key could overwrite it. Ordinary
// duplicate scalar keys retain the original last-value behavior.
#[derive(serde::Deserialize)]
#[serde(try_from = "Value")]
struct Scalar(Value);
impl TryFrom<Value> for Scalar {
    type Error = &'static str;
    fn try_from(value: Value) -> Result<Self, Self::Error> {
        match value {
            Value::Array(_) | Value::Object(_) => Err("expected scalar"),
            _ => Ok(Self(value)),
        }
    }
}

pub(super) enum Command {
    Snapshot,
    Create(bool),
    Open(String),
    Delete(String),
    Pin(String, bool),
    OpenWindow,
    Enable(bool),
    Save(Part),
}

pub(super) struct Part {
    pub id: String,
    title: String,
    text: String,
    pub index: i64,
    count: i64,
    base: Option<i64>,
}

impl Command {
    pub fn parse(input: &[u16]) -> Option<Self> {
        if input.is_empty() || input.len() > 8192 || input.contains(&0) {
            return None;
        }
        let text = String::from_utf16(input).ok()?;
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        let fields: BTreeMap<String, Scalar> = serde_json::from_str(text).ok()?;
        let field = |key: &str| fields.get(key).map(|v| &v.0);
        if field("version")?.as_f64()? as i32 != 1 || field("scope")? != "notes" {
            return None;
        }
        let id = || {
            field("id")?
                .as_str()
                .filter(|id| lens_note_id(Text::new(id)))
                .map(str::to_owned)
        };
        let flag = || field("value")?.as_bool();
        let action = field("action")?.as_str()?;
        Some(match (action, fields.len()) {
            ("snapshot", 3) => Self::Snapshot,
            ("create" | "createDesktop", 3) => Self::Create(action == "createDesktop"),
            ("openWindow", 3) => Self::OpenWindow,
            ("open", 4) => Self::Open(id()?),
            ("delete", 4) => Self::Delete(id()?),
            ("setEnabled" | "setActive", 4) => Self::Enable(flag()?),
            ("pin", 5) => Self::Pin(id()?, flag()?),
            ("save", n) if n == 8 + usize::from(fields.contains_key("baseUpdatedAt")) => {
                let index = field("index")?.as_i64()?;
                let count = field("count")?.as_i64()?;
                if !(1..=MAX_PARTS).contains(&count) || !(0..count).contains(&index) {
                    return None;
                }
                let base = match field("baseUpdatedAt") {
                    Some(v) => Some(v.as_i64().filter(|n| (0..=MAX_TIME).contains(n))?),
                    None => None,
                };
                Self::Save(Part {
                    id: id()?,
                    title: field("title")?.as_str()?.to_owned(),
                    text: field("part")?.as_str()?.to_owned(),
                    index,
                    count,
                    base,
                })
            }
            _ => return None,
        })
    }
}

pub(super) struct Pending {
    pub title: String,
    pub body: String,
    pub base: Option<i64>,
    count: i64,
    next: i64,
}
#[derive(Default)]
pub(super) struct Saves(BTreeMap<(String, String), Pending>);
impl Saves {
    pub fn push(&mut self, source: &str, part: Part) -> Result<Option<Pending>, &'static str> {
        let key = (source.to_owned(), part.id);
        let mut save = if part.index == 0 {
            Pending {
                title: part.title,
                count: part.count,
                next: 0,
                body: String::new(),
                base: part.base,
            }
        } else {
            // Removing on receipt ensures a malformed continuation aborts only this save.
            let pending = self.0.remove(&key).ok_or("invalid")?;
            if pending.count != part.count
                || pending.next != part.index
                || pending.title != part.title
                || pending.base != part.base
            {
                return Err("invalid");
            }
            pending
        };
        if save.body.len() + part.text.len() > MAX_BODY {
            self.0.remove(&key);
            return Err("limit");
        }
        save.body.push_str(&part.text);
        save.next += 1;
        if save.next == save.count {
            self.0.remove(&key);
            Ok(Some(save))
        } else {
            self.0.insert(key, save);
            Ok(None)
        }
    }
}

pub(super) fn ascii(value: Value) -> String {
    let json = value.to_string();
    let mut output = String::new();
    let mut start = 0;
    for (i, ch) in json.char_indices() {
        if ch < '\u{7f}' {
            continue;
        }
        output.push_str(&json[start..i]);
        for unit in ch.encode_utf16(&mut [0; 2]) {
            let _ = write!(output, "\\u{unit:04x}");
        }
        start = i + ch.len_utf8();
    }
    if start == 0 {
        return json;
    }
    output.push_str(&json[start..]);
    output
}

impl Item {
    pub(super) fn message(&self, kind: &str) -> String {
        ascii(
            json!({"version":1,"type":kind,"id":self.id,"title":self.title,"body":self.body,
                     "createdAt":self.created,"updatedAt":self.updated}),
        )
    }
    fn summary(&self) -> &Value {
        // An immutable revision can appear in every chunk acknowledgement.
        self.summary.get_or_init(|| json!({"id":self.id,"title":self.title,"preview":preview(&self.body,80).collect::<String>(),
               "createdAt":self.created,"updatedAt":self.updated,"bytes":self.body.len(),
               "chars":lens_note_count(Text::new(&self.body))}))
    }
}

impl Session {
    pub(super) fn state(&self, result: &str, id: &str, saved: bool) -> String {
        let doc = self.document.borrow();
        let prefs = self.prefs.get();
        let load = match self.load.get() {
            None => "not-restored",
            Some(LoadStatus::Failed) => "failed",
            Some(LoadStatus::Loaded) => "loaded",
            Some(LoadStatus::Fresh) => "fresh",
        };
        let status = self
            .host
            .views
            .map(|v| (v.status)(self.host.ctx))
            .unwrap_or_default();
        ascii(json!({
            "version":1,"type":"notes-state","enabled":prefs.enabled,"running":!self.stopped.get() && status.running,
            "windowOpen":status.page,"locked":prefs.locked,
            "material":if prefs.frosted {"frosted-glass"} else {"liquid-glass"},
            "loadStatus":load,"error":self.error.get(),"pinnedId":doc.pin,
            "desktopIds":doc.desktop.iter().map(|(id,_)|id).collect::<Vec<_>>(),
            "notes":doc.notes.iter().map(|note|note.summary()).collect::<Vec<_>>(),
            "result":result,"savedId":id,"saved":saved
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_scope_fields_and_save_bounds() {
        let parse = |s: &str| Command::parse(&s.encode_utf16().collect::<Vec<_>>()).is_some();
        let command = |fields: &str| format!(r#"{{"version":1,"scope":"notes",{fields}}}"#);
        assert!(parse(&command(
            r#""action":"pin","id":"n-1","value":false"#
        )));
        for fields in [
            r#""action":"pin","id":"n-1","value":0"#,
            r#""action":"create","extra":false"#,
            r#""action":"open","id":"Bad""#,
            r#""action":[],"action":"snapshot""#,
            r#""action":"save","id":"n","title":"","part":"","index":0,"count":2001"#,
            r#""action":"save","id":"n","title":"","part":"","index":1,"count":1"#,
            r#""action":"save","id":"n","title":"","part":"","index":0,"count":1,"baseUpdatedAt":null"#,
            r#""action":"save","id":"n","title":"","part":[],"index":0,"count":1"#,
        ] {
            assert!(!parse(&command(fields)), "{fields}");
        }
        assert!(Command::parse(&[0xd83d]).is_none());
        assert!(!parse(&format!(
            "{}{}",
            " ".repeat(8192),
            command(r#""action":"create""#)
        )));
        assert_eq!(ascii(json!("汉😀")), r#""\u6c49\ud83d\ude00""#);
    }
    #[test]
    fn different_editors_keep_distinct_pending_saves() {
        let mut saves = Saves::default();
        let part = |text: &str, index| Part {
            id: "n".into(),
            title: "t".into(),
            text: text.into(),
            index,
            count: 2,
            base: Some(7),
        };
        for (source, text) in [("a", "first"), ("b", "second")] {
            assert!(matches!(saves.push(source, part(text, 0)), Ok(None)));
        }
        let mut stale = part("x", 1);
        stale.base = Some(8);
        assert!(matches!(saves.push("a", stale), Err("invalid")));
        assert!(matches!(saves.push("a", part("x", 1)), Err("invalid")));
        assert_eq!(
            saves.push("b", part("!", 1)).unwrap().unwrap().body,
            "second!"
        );
        assert!(matches!(
            saves.push("a", part(&"x".repeat(MAX_BODY), 0)),
            Ok(None)
        ));
        assert!(matches!(saves.push("a", part("中", 1)), Err("limit")));
    }
}

//! The manager can change preferences and monitor a selected bar. File sends
//! have a separate, local drag/drop entry point and no manager command.
use super::{Host, Op};
use crate::paste;
use serde::de::{MapAccess, Visitor, value::MapAccessDeserializer};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};

pub(super) const MAX_FILES: usize = 32;
pub(super) const MAX_PATH_UNITS: usize = 32767;
pub(super) const MAX_LINE: usize = 256 * 1024;
pub(super) const MAX_FRAME: usize = 16384;
pub(super) const MAX_PREFS: usize = 160 * 1024;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[repr(C)]
pub struct Look {
    pub(crate) position: i32,
    pub(crate) material: i32,
    pub(crate) offset_x: i32,
    pub(crate) offset_y: i32,
    pub(crate) radius: i32,
    pub(crate) font_size: i32,
    pub(crate) width: i32,
    pub(crate) opacity: i32,
    pub(crate) accent: i32,
}
impl Default for Look {
    fn default() -> Self {
        Self {
            position: 0,
            material: 0,
            offset_x: 0,
            offset_y: 0,
            radius: 15,
            font_size: 13,
            width: 316,
            opacity: 85,
            accent: 0x6769ee,
        }
    }
}
impl Look {
    pub(crate) fn normalized(mut self) -> Self {
        if !(0..=4).contains(&self.position) {
            self.position = 0;
        }
        if !(0..=3).contains(&self.material) {
            self.material = 0;
        }
        self.offset_x = self.offset_x.clamp(-400, 400);
        self.offset_y = self.offset_y.clamp(-400, 400);
        self.radius = self.radius.clamp(0, 28);
        self.font_size = self.font_size.clamp(11, 18);
        self.width = self.width.clamp(260, 480);
        self.opacity = self.opacity.clamp(20, 100);
        if !(0..=0xffffff).contains(&self.accent) {
            self.accent = Self::default().accent;
        }
        self
    }
    fn valid(&self) -> bool {
        *self == self.normalized()
    }
    fn restore(mut value: Value) -> Option<Self> {
        let fields = value.as_object_mut()?;
        if fields.len() == 4
            && ["position", "material", "offsetX", "offsetY"]
                .iter()
                .all(|k| fields.contains_key(*k))
        {
            let defaults = json!(Look::default());
            for k in ["radius", "fontSize", "width", "opacity", "accent"] {
                fields.insert(k.to_owned(), defaults[k].clone());
            }
        }
        serde_json::from_value::<Self>(value)
            .ok()
            .filter(Self::valid)
    }
}

fn limit(value: i32) -> bool {
    (paste::MIN_LIMIT..=paste::MAX_LIMIT).contains(&value)
}
fn valid_id(id: &str, len: usize) -> bool {
    id.len() == len && id.bytes().all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f'))
}

// serde derives also accept positional sequences. Require the object form at
// each boundary while retaining serde's duplicate-key detection.
#[derive(Debug)]
struct Object<T>(T);
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct ObjectVisitor<T>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for ObjectVisitor<T> {
            type Value = Object<T>;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a Link JSON object")
            }
            fn visit_map<M: MapAccess<'de>>(self, map: M) -> Result<Self::Value, M::Error> {
                T::deserialize(MapAccessDeserializer::new(map)).map(Object)
            }
        }
        d.deserialize_map(ObjectVisitor(std::marker::PhantomData))
    }
}

#[derive(Deserialize, Default)]
#[serde(untagged)]
enum Payload {
    Toggle(bool),
    Limit(i32),
    Appearance(Object<Look>),
    Watch(String),
    #[default]
    #[serde(skip)]
    Missing,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Message {
    version: u8,
    scope: String,
    action: String,
    #[serde(default)]
    value: Payload,
}
#[derive(PartialEq, Debug)]
pub(super) enum Command {
    Codex(bool),
    Paste(bool),
    Limit(i32),
    Appearance(Look),
    Watch(String),
    Scan,
    Stop,
    Clear,
    Choose,
    Open,
    Restart,
    Snapshot,
    Enable,
    Disable,
    Refresh,
    Apk,
}
pub(super) fn command(text: &str) -> Option<Command> {
    if text.encode_utf16().count() > 512 || !text.contains("\"link\"") {
        return None;
    }
    let Object(m): Object<Message> = serde_json::from_str(unbom(text)).ok()?;
    if m.version != 1 || m.scope != "link" {
        return None;
    }
    use Command::*;
    Some(match (m.action.as_str(), m.value) {
        ("codex", Payload::Toggle(v)) => Codex(v),
        ("pasteHistory", Payload::Toggle(v)) => Paste(v),
        ("pasteAppearance", Payload::Appearance(Object(v))) if v.valid() => Appearance(v),
        ("pasteLimit", Payload::Limit(v)) if limit(v) => Limit(v),
        ("watchProgress", Payload::Watch(id)) if valid_id(&id, 16) => Watch(id),
        (action, Payload::Missing) => match action {
            "clearPasteHistory" => Clear,
            "chooseReceiveFolder" => Choose,
            "openReceiveFolder" => Open,
            "restartLink" => Restart,
            "snapshot" => Snapshot,
            "enable" => Enable,
            "disable" => Disable,
            "refresh" => Refresh,
            "openApk" => Apk,
            "scanProgress" => Scan,
            "stopProgress" => Stop,
            _ => return None,
        },
        _ => return None,
    })
}

pub(super) struct Preferences {
    pub enabled: bool,
    pub pending: String,
    pub look: Option<Look>,
    pub limit: Option<i32>,
}
pub(super) fn preferences(text: &str) -> Option<Preferences> {
    if text.len() > MAX_PREFS {
        return None;
    }
    let mut data: Value = serde_json::from_str(unbom(text)).ok()?;
    let fields = data.as_object_mut()?;
    let look = fields.remove("pasteAppearance").and_then(Look::restore);
    let count = fields
        .remove("pasteLimit")
        .and_then(|v| i32::try_from(v.as_i64()?).ok())
        .filter(|&i| limit(i));
    if fields.len() != 3 || fields.get("version")?.as_u64()? != 1 {
        return None;
    }
    let folder = fields.get("pendingFolder")?.as_str()?;
    Some(Preferences {
        enabled: fields.get("pasteHistory")?.as_bool()?,
        pending: if folder.encode_utf16().count() <= 32767
            && !folder.chars().any(|c| c < ' ' || c == '\x7f')
        {
            folder.to_owned()
        } else {
            String::new()
        },
        look,
        limit: count,
    })
}

pub(super) fn unbom(s: &str) -> &str {
    s.strip_prefix('\u{feff}').unwrap_or(s)
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub(super) struct Phone {
    pub id: String,
    pub name: String,
    pub online: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Devices {
    #[serde(rename = "type")]
    kind: String,
    phones: Vec<Object<Phone>>,
}
#[derive(Debug)]
pub enum Frame {
    Waiting,
    Devices(Vec<Phone>),
}
pub(super) fn frame(raw: &str) -> Option<Frame> {
    if raw.len() > MAX_FRAME {
        return None;
    }
    let raw = unbom(raw.strip_suffix('\r').unwrap_or(raw));
    if raw == r#"{"type":"waiting"}"# {
        return Some(Frame::Waiting);
    }
    let Object(mut devices): Object<Devices> = serde_json::from_str(raw).ok()?;
    if devices.kind != "devices" || devices.phones.len() > 2 {
        return None;
    }
    let mut last = None;
    for Object(phone) in &mut devices.phones {
        if !valid_id(&phone.id, 32)
            || last == Some(&phone.id)
            || phone.name.is_empty()
            || phone.name.encode_utf16().count() > 512
        {
            return None;
        }
        last = Some(&phone.id);
        phone.name = phone.name.replace(super::receive::unsafe_char, " ");
        if phone
            .name
            .chars()
            .all(|c| c.is_whitespace() || c == '\u{feff}')
        {
            phone.name = "Android".to_owned();
        }
    }
    Some(Frame::Devices(
        devices
            .phones
            .into_iter()
            .map(|Object(phone)| phone)
            .collect(),
    ))
}

pub(super) fn notification(kind: &str, app: &str, codex: bool) -> Option<String> {
    // GetStringTypeW in the native host has already checked the complete name.
    if !(kind == "progress" || (codex && matches!(kind, "done" | "choice")))
        || app.is_empty()
        || app.len() > 64
    {
        return None;
    }
    let stem = app
        .get(app.len().saturating_sub(4)..)
        .filter(|ext| app.len() > 4 && ext.eq_ignore_ascii_case(".exe"))
        .map_or(app, |_| &app[..app.len() - 4]);
    let name: String = stem
        .replace(['.', '(', ')'], " ")
        .chars()
        .take(32)
        .collect();
    let name = name.trim_matches(' ');
    (!name.is_empty()).then(|| json!({"action":"notify","app":name,"kind":kind}).to_string())
}

pub(super) fn send<S: AsRef<str> + Serialize>(
    host: &Host,
    phones: &[Phone],
    id: &str,
    paths: &[S],
) -> bool {
    if !host.ready()
        || !valid_id(id, 32)
        || !(1..=MAX_FILES).contains(&paths.len())
        || !phones.iter().any(|p| p.online && p.id == id)
    {
        return false;
    }
    let mut bytes = 0;
    for path in paths {
        let path = path.as_ref();
        let b = path.as_bytes();
        bytes += path.len();
        if !(4..=MAX_PATH_UNITS).contains(&path.encode_utf16().count())
            || !b[0].is_ascii_alphabetic()
            || b[1] != b':'
            || b[2] != b'\\'
            || b[2..].contains(&b':')
            || b.contains(&0)
            || bytes > MAX_LINE
            || !host.text(Op::Ordinary, path)
        {
            return false;
        }
    }
    // The queue receives the whole request once, after all checks. Allow space
    // for the newline added by the writer, including JSON escape expansion.
    #[derive(Serialize)]
    struct Send<'a, S> {
        action: &'static str,
        id: &'a str,
        paths: &'a [S],
    }
    let Ok(line) = serde_json::to_string(&Send {
        action: "send",
        id,
        paths,
    }) else {
        return false;
    };
    line.len() < MAX_LINE && host.text(Op::Enqueue, &line)
}

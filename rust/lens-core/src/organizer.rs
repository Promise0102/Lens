//! Desktop organizer. Models store references only. The Windows source handles
//! enumeration, Unicode keys and recycle validation. The host supplies Shell
//! objects, known folders, the settings store and the original worker thread.
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

mod cache;
mod desktop;
mod drop;
mod editor;
mod items;
mod ffi;
mod gestures;
mod groups;
mod interaction;
mod motion;
mod windows;
mod view;
mod paint;
mod pointer;
mod session;
mod store;
#[cfg(windows)]
mod source;
#[cfg(windows)]
pub(crate) use source::path_key;
#[cfg(test)]
mod tests;

const DEFAULT: &str = "default";
const APPS: &str = "d0c00000-0000-4000-8000-000000000001";
const FILES: &str = "d0c00000-0000-4000-8000-000000000002";
const INBOX: &str = "d0c00000-0000-4000-8000-000000000003";
const MAX_CATEGORIES: usize = 64;
const MAX_STORED: usize = MAX_CATEGORIES + 7;
const MAX_WINDOWS: usize = 16;
const MAX_TEXT: usize = 1024 * 1024;
type Key<'a> = &'a dyn Fn(&str) -> String;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
#[repr(i32)]
enum Change {
    Invalid,
    Unchanged,
    Changed,
    Limit,
}

impl From<bool> for Change {
    fn from(changed: bool) -> Self {
        if changed {
            Self::Changed
        } else {
            Self::Unchanged
        }
    }
}

// Wire names and native enum discriminants are both stable. Accept ONLY string
// enum values in JSON (serde's default also accepts externally tagged objects).
macro_rules! codes {
    ($name:ident, $($variant:ident = $n:literal : $text:literal),+) => {
        #[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
        #[repr(i32)]
        #[serde(try_from = "String")]
        enum $name { $(#[serde(rename = $text)] $variant = $n),+ }
        impl $name {
            fn from_int(n:i32) -> Option<Self> { match n { $($n => Some(Self::$variant),)+ _ => None } }
        }
        impl TryFrom<String> for $name {
            type Error = &'static str;
            fn try_from(text:String)->Result<Self,Self::Error>{
                match text.as_str(){ $($text => Ok(Self::$variant),)+ _=>Err("unknown organizer code") }
            }
        }
    };
}
codes!(Kind, File=0:"file", Folder=1:"folder", Shortcut=2:"shortcut");
codes!(Mode, Expanded=0:"expanded", Collapsed=1:"collapsed");
codes!(Layout, Icons=0:"icons", List=1:"list");
codes!(Accent, None=0:"none", Blue=1:"blue", Green=2:"green", Amber=3:"amber", Rose=4:"rose", Purple=5:"purple");
codes!(Role, None=0:"none", Applications=1:"applications", Files=2:"files");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Bounds {
    height: i32,
    width: i32,
    x: i32,
    y: i32,
}
impl Bounds {
    fn valid(self) -> bool {
        (-100_000..=100_000).contains(&self.x)
            && (-100_000..=100_000).contains(&self.y)
            && (120..=10_000).contains(&self.width)
            && (160..=10_000).contains(&self.height)
    }
    fn new_window() -> Self {
        Self {
            x: 0,
            y: 0,
            width: 260,
            height: 680,
        }
    }
}

fn off(v: &bool) -> bool {
    !v
}
fn on() -> bool {
    true
}
fn no_accent(v: &Accent) -> bool {
    *v == Accent::None
}
fn none() -> Accent {
    Accent::None
}
fn no_role(v: &Role) -> bool {
    *v == Role::None
}
fn unassigned() -> Role {
    Role::None
}
fn zero(v: &i32) -> bool {
    *v == 0
}
fn spacing() -> i32 {
    8
}
fn legacy_scale() -> i32 {
    100
}

// Declaration order matches the sorted v2 JSON emitted by the old store.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Item {
    #[serde(default, skip_serializing_if = "off")]
    desktop: bool,
    id: String,
    kind: Kind,
    name: String,
    path: String,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Collection {
    #[serde(default = "none", skip_serializing_if = "no_accent")]
    accent: Accent,
    #[serde(default)]
    acrylic: bool,
    #[serde(
        default,
        deserialize_with = "store::nonempty",
        skip_serializing_if = "String::is_empty"
    )]
    active: String,
    #[serde(deserialize_with = "store::bounds")]
    bounds: Option<Bounds>,
    #[serde(
        default = "unassigned",
        deserialize_with = "store::role",
        skip_serializing_if = "no_role"
    )]
    desktop_role: Role,
    #[serde(
        default,
        deserialize_with = "store::nonempty",
        skip_serializing_if = "Vec::is_empty"
    )]
    dismissed: Vec<String>,
    enabled: bool,
    // These two fields were introduced together. Missing pairs migrate to false.
    #[serde(default, deserialize_with = "store::present_bool")]
    frosted: Option<bool>,
    #[serde(default, skip_serializing_if = "zero")]
    glass_slot: i32,
    #[serde(default = "legacy_scale")]
    icon_scale: i32,
    #[serde(default = "spacing")]
    icon_spacing: i32,
    id: String,
    #[serde(deserialize_with = "store::objects")]
    items: Vec<Item>,
    layout: Layout,
    #[serde(default, deserialize_with = "store::present_bool")]
    locked: Option<bool>,
    mode: Mode,
    #[serde(
        default,
        deserialize_with = "store::nonempty",
        skip_serializing_if = "String::is_empty"
    )]
    parent: String,
    #[serde(default = "on")]
    show_names: bool,
    title: String,
    #[serde(default)]
    transparent: bool,
    version: u8,
    #[serde(default, skip_serializing_if = "off")]
    window_hidden: bool,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NewEntries {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    collection: String,
    #[serde(default, skip_serializing_if = "off")]
    default_tabs_merged: bool,
    enabled: bool,
    #[serde(
        default,
        deserialize_with = "store::nonempty",
        skip_serializing_if = "Vec::is_empty"
    )]
    ignored: Vec<String>,
    #[serde(default, skip_serializing_if = "off")]
    replacement_collection: bool,
    seeded: bool,
}
impl Default for NewEntries {
    fn default() -> Self {
        Self {
            collection: String::new(),
            default_tabs_merged: false,
            enabled: true,
            ignored: vec![],
            replacement_collection: false,
            seeded: false,
        }
    }
}
fn initial(v: &NewEntries) -> bool {
    *v == NewEntries::default()
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct State {
    #[serde(deserialize_with = "store::objects")]
    collections: Vec<Collection>,
    #[serde(default, skip_serializing_if = "off")]
    manual_only: bool,
    #[serde(
        default,
        deserialize_with = "store::object",
        skip_serializing_if = "initial"
    )]
    new_entries: NewEntries,
    #[serde(
        default,
        deserialize_with = "store::nonempty",
        skip_serializing_if = "Vec::is_empty"
    )]
    retired_desktop: Vec<Role>,
    version: u8,
}
impl Default for State {
    fn default() -> Self {
        Self {
            collections: vec![Collection::new(DEFAULT, "桌面收纳")],
            manual_only: false,
            new_entries: NewEntries::default(),
            retired_desktop: vec![],
            version: 2,
        }
    }
}

fn valid_id(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

fn normalize(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    if !(3..=32767 * 4).contains(&bytes.len())
        || !bytes[0].is_ascii_alphabetic()
        || bytes[1] != b':'
        || !matches!(bytes[2], b'/' | b'\\')
        || bytes[2..].iter().any(|&b| b < 32 || b == b':')
        || input.encode_utf16().count() > 32767
    {
        return None;
    }
    let mut path = String::with_capacity(input.len());
    path.push_str(&input[..2]);
    path.push('\\');
    for part in input[3..].split(['\\', '/']) {
        match part {
            "" | "." => (),
            ".." => {
                if let Some(last) = path.rfind('\\') {
                    path.truncate(last.max(3));
                }
            }
            _ => {
                if path.len() > 3 {
                    path.push('\\');
                }
                path.push_str(part);
            }
        }
    }
    Some(path)
}

fn space(ch: char) -> bool {
    ch == '\u{feff}' || (ch.is_whitespace() && ch != '\u{85}')
}
fn title(s: &str) -> Option<String> {
    if s.len() > MAX_TEXT {
        return None;
    }
    let s = s.trim_matches(|ch: char| ch.is_ascii_control() || space(ch));
    if s.is_empty() || s.chars().take(81).count() > 80 {
        return None;
    }
    Some(s.replace(|c: char| c.is_ascii_control(), " "))
}
fn display(path: &str, kind: Kind) -> &str {
    let name = path
        .rsplit(['\\', '/'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(path);
    if kind == Kind::Shortcut
        && name.len() > 4
        && name.as_bytes()[name.len() - 4..].eq_ignore_ascii_case(b".lnk")
    {
        &name[..name.len() - 4]
    } else {
        name
    }
}
fn terms(query: &str) -> impl Iterator<Item = &str> {
    query.split(space).filter(|part| !part.is_empty())
}
fn valid_paths(paths: &[String], key: Key) -> bool {
    let mut seen = HashSet::with_capacity(paths.len());
    paths
        .iter()
        .all(|p| normalize(p).as_ref() == Some(p) && seen.insert(key(p)))
}

impl Collection {
    fn new(id: &str, title: &str) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            version: 1,
            bounds: None,
            enabled: true,
            locked: Some(false),
            frosted: Some(false),
            transparent: false,
            acrylic: false,
            mode: Mode::Expanded,
            layout: Layout::Icons,
            accent: Accent::None,
            icon_scale: 70,
            icon_spacing: spacing(),
            show_names: true,
            desktop_role: Role::None,
            items: vec![],
            dismissed: vec![],
            parent: String::new(),
            active: String::new(),
            glass_slot: 0,
            window_hidden: false,
        }
    }
    fn valid(&self, key: Key) -> bool {
        if self.version != 1
            || (self.id != DEFAULT && !valid_id(&self.id))
            || title(&self.title).as_ref() != Some(&self.title)
            || !self.bounds.is_none_or(Bounds::valid)
            || !(50..=120).contains(&self.icon_scale)
            || !(0..=24).contains(&self.icon_spacing)
            || !(0..MAX_WINDOWS as i32).contains(&self.glass_slot)
            || (self.desktop_role == Role::None && !self.dismissed.is_empty())
            || !valid_paths(&self.dismissed, key)
        {
            return false;
        }
        let mut ids = HashSet::with_capacity(self.items.len());
        let mut paths = HashSet::with_capacity(self.items.len());
        self.items.iter().all(|i| {
            let identity = key(&i.path);
            valid_id(&i.id)
                && ids.insert(&i.id)
                && !identity.is_empty()
                && paths.insert(identity)
                && normalize(&i.path).as_ref() == Some(&i.path)
                && i.name == display(&i.path, i.kind)
        })
    }
    fn add(&mut self, batch: Vec<Item>, key: Key) -> Change {
        if !self.valid(key) {
            return Change::Invalid;
        }
        let mut ids: HashSet<_> = self.items.iter().map(|i| i.id.as_str()).collect();
        let mut paths: HashSet<_> = self.items.iter().map(|i| key(&i.path)).collect();
        let mut additions = vec![];
        for item in &batch {
            let Some(path) = normalize(&item.path) else {
                return Change::Invalid;
            };
            let identity = key(&path);
            if identity.is_empty() {
                return Change::Invalid;
            }
            if !paths.insert(identity) {
                continue;
            }
            if !valid_id(&item.id) || !ids.insert(&item.id) {
                return Change::Invalid;
            }
            additions.push(Item {
                id: item.id.clone(),
                kind: item.kind,
                desktop: item.desktop,
                name: display(&path, item.kind).into(),
                path,
            });
        }
        if additions.is_empty() {
            return Change::Unchanged;
        }
        self.items.append(&mut additions);
        Change::Changed
    }
    fn rename(&mut self, text: &str) -> Change {
        let Some(next) = title(text) else {
            return Change::Invalid;
        };
        if self.title == next {
            return Change::Unchanged;
        }
        self.title = next;
        Change::Changed
    }
    fn reset(&mut self) -> Change {
        let label = match self.desktop_role {
            Role::Applications => "桌面",
            Role::Files => "文件",
            Role::None if self.id == DEFAULT => "桌面收纳",
            Role::None if self.id == INBOX => "新增",
            Role::None => "新建收纳",
        };
        if self.title == label
            && self.bounds.is_none()
            && self.icon_scale == 70
            && self.icon_spacing == spacing()
            && self.show_names
            && self.accent == Accent::None
        {
            return Change::Unchanged;
        }
        self.title = label.into();
        self.bounds = None;
        self.icon_scale = 70;
        self.icon_spacing = spacing();
        self.show_names = true;
        self.accent = Accent::None;
        Change::Changed
    }
}

// Return a permutation only after every ID has been accounted for. The host
// applies it by moving references without copying their path/name strings.
fn permutation<'a>(ids: impl Iterator<Item = &'a str>, order: &[&str]) -> Option<Vec<usize>> {
    let mut positions: HashMap<_, _> = ids.enumerate().map(|(n, id)| (id, n)).collect();
    if positions.len() != order.len() {
        return None;
    }
    order.iter().map(|id| positions.remove(id)).collect()
}

impl State {
    fn find(&self, id: &str) -> Option<usize> {
        self.collections.iter().position(|c| c.id == id)
    }
    fn role(&self, role: Role) -> Option<usize> {
        self.collections.iter().position(|c| c.desktop_role == role)
    }
    fn valid(&self, key: Key) -> bool {
        let fresh = &self.new_entries;
        if self.version != 2
            || self.collections.is_empty()
            || self.collections.len() > MAX_STORED
            || self.category_count() > MAX_CATEGORIES
            || (!fresh.collection.is_empty() && !valid_id(&fresh.collection))
            || !valid_paths(&fresh.ignored, key)
        {
            return false;
        }
        let mut ids = HashSet::new();
        for (i, c) in self.collections.iter().enumerate() {
            if !ids.insert(&c.id)
                || !c.valid(key)
                || (c.desktop_role != Role::None && self.role(c.desktop_role) != Some(i))
            {
                return false;
            }
            if !c.parent.is_empty()
                && (!c.active.is_empty()
                    || !self
                        .find(&c.parent)
                        .is_some_and(|p| p != i && self.collections[p].parent.is_empty()))
            {
                return false;
            }
            if !c.active.is_empty()
                && !self
                    .find(&c.active)
                    .is_some_and(|t| t == i || self.collections[t].parent == c.id)
            {
                return false;
            }
        }
        true
    }
    fn move_items(&mut self, from: &str, to: &str, ids: &[&str], key: Key) -> Change {
        let (Some(src), Some(dst)) = (self.find(from), self.find(to)) else {
            return Change::Invalid;
        };
        if ids.is_empty() {
            return Change::Invalid;
        }
        if src == dst {
            return Change::Unchanged;
        }
        let wanted: HashSet<_> = ids.iter().copied().collect();
        let target = &self.collections[dst].items;
        let mut paths: HashSet<_> = target.iter().map(|i| key(&i.path)).collect();
        let mut target_ids: HashSet<_> = target.iter().map(|i| i.id.as_str()).collect();
        let mut moved = Vec::new();
        let mut count = 0;
        for item in self.collections[src]
            .items
            .iter()
            .filter(|item| wanted.contains(item.id.as_str()))
        {
            count += 1;
            if paths.insert(key(&item.path)) {
                if !target_ids.insert(&item.id) {
                    return Change::Invalid;
                }
                moved.push(item.clone());
            }
        }
        if count != wanted.len() {
            return Change::Invalid;
        }
        self.collections[src]
            .items
            .retain(|i| !wanted.contains(i.id.as_str()));
        self.collections[dst].items.append(&mut moved);
        Change::Changed
    }
}

//! Version 1 preferences and transactional edits. Windows supplies only the
//! canonical path and comparison key. Never retain a borrowed view after return.
use super::{
    Action, Change, MAX_ORDER, MAX_PINNED, Text, View, lens_dock_edit, lens_dock_shortcut,
};
use serde_json::{Map, Value, json};
use std::{collections::HashSet, ffi::c_void};

// Wire ordinals mirror Transaction and SessionEdit in the C++ adapter.
mod op {
    pub const PIN: u32 = 3;
    pub const PIN_AT: u32 = 4;
    pub const MOVE: u32 = 5;
    pub const UNPIN: u32 = 6;
    pub const ADD: u32 = 7;
    pub const ARRANGE: u32 = 8;
    pub const CREATE: u32 = 9;
    pub const RENAME: u32 = 10;
    pub const DELETE: u32 = 11;
    pub const ADD_TO: u32 = 12;
    pub const REMOVE_FROM: u32 = 13;
    pub const REORDER: u32 = 14;
    pub const REMOVE_ADDED: u32 = 15;
    pub const HIDE: u32 = 16;
    pub const PIN_GROUP: u32 = 17;
    pub const MOVE_INTO: u32 = 18;
    pub const MOVE_OUT: u32 = 19;
    pub const CREATE_FIRST: u32 = 22;
    pub const DELETE_AND_RESTORE: u32 = 23;
    pub const UNPIN_GROUP: u32 = 24;
    pub const DROP_INTO: u32 = 25;
    pub const DROP_OUT: u32 = 26;
    pub const DROP_PINS: u32 = 27;
    pub const RECYCLED: u32 = 28;
    pub const PLACE_PIN: u32 = 29;
    pub const PLACE_MANAGER: u32 = 30;
    pub const REVEAL_MANAGER: u32 = 31;
    pub const SET_MANAGER: u32 = 32;
    pub const ARRANGE_LAUNCHPAD: u32 = 33;
    pub const FLAT_MENU: u32 = 34;
}
mod edits;
mod session;

const MAX_BYTES: usize = 512 * 1024;
const MAX_ADDED: usize = 200;
const MAX_GROUPS: usize = 32;

macro_rules! settings {
    ($($flag:ident),*; $($integer:ident: $low:literal..=$high:literal),*) => {
        #[repr(C)]
        #[allow(non_snake_case)]
        #[derive(Clone, Copy, Default)]
        struct Settings { $($flag:bool,)* $($integer:i32,)* summonMode:i32, summonShortcutCode:u32 }
        impl Settings {
            fn valid(&self)->bool {
                $(( $low..=$high ).contains(&self.$integer) &&)*
                (0..=1).contains(&self.summonMode) && lens_dock_shortcut(self.summonShortcutCode)
            }
            fn load(&mut self, obj:&mut Map<String, Value>)->Option<()> {
                $(if let Some(value)=obj.remove(stringify!($flag)) {self.$flag=value.as_bool()?;})*
                $(if let Some(value)=obj.remove(stringify!($integer)) {self.$integer=i32::try_from(value.as_i64()?).ok()?;})*
                if (121..=140).contains(&self.iconScale) { self.iconScale=120; }
                if let Some(value)=obj.remove("summonMode") {
                    self.summonMode=match value.as_str()? {"edge"=>1,"shortcut"=>0,_=>return None};
                }
                if let Some(value)=obj.remove("summonShortcutCode") {
                    self.summonShortcutCode=u32::try_from(value.as_u64()?).ok()?;
                }
                self.valid().then_some(())
            }
            fn save(self)->Map<String,Value> {
                let mut obj=Map::new();
                $(obj.insert(stringify!($flag).into(),self.$flag.into());)*
                $(obj.insert(stringify!($integer).into(),self.$integer.into());)*
                if self.showNotificationArea { obj.remove("showNotificationArea"); }
                if self.summonMode==1 {obj.insert("summonMode".into(), "edge".into());}
                obj.insert("summonShortcutCode".into(),self.summonShortcutCode.into());
                obj
            }
        }
    };
}
settings! {
 enabled,frosted,acrylic,transparent,reflection,systemTray,controlCenter,showNotificationArea,
 showRunning,runningPreview,animation,animateRestore,animateLaunch,animateClose,showStartMenu,
 launchpadEnabled,summonEnabled,launchpadMaximized,lumeVisible;
 reflectionRatio:0..=100,reflectionTransparency:0..=100,animationDuration:50..=2000,
 edge:0..=3,screen:-1..=64,iconScale:50..=120,position:0..=100,positionMode:0..=2,
 positionOffset:0..=50,bottomOffset:0..=160,iconSpacing:4..=24,launchpadScale:60..=140,
 launchpadIconScale:50..=120,lumePosition:0..=32
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CollectionView {
    id: Text,
    title: Text,
    paths: View<Text>,
}
#[repr(C)]
pub struct Snapshot {
    fields: Settings,
    identity: Text,
    pinned: View<Text>,
    added: View<Text>,
    order: View<Text>,
    removed: View<Text>,
    dock: View<Text>,
    groups: View<CollectionView>,
}
const _: () = assert!(std::mem::size_of::<Settings>() == 84);
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Request {
    action: u32,
    status: *const session::Status,
    id: Text,
    entry: Text,
    paths: View<Text>,
    from: usize,
    slot: usize,
    context: *mut c_void,
    lookup: extern "C" fn(*mut c_void, Text, bool) -> Text,
    publish: extern "C" fn(*mut c_void, *const Snapshot, Text) -> bool,
    desktop: View<Text>,
}
fn bytes(s: &str) -> Text {
    Text {
        data: s.as_ptr(),
        len: s.len(),
    }
}
fn utf8(v: &Text) -> Option<&str> {
    std::str::from_utf8(v.slice()).ok()
}
fn strings(v: &View<Text>) -> Option<Vec<String>> {
    v.slice()
        .iter()
        .map(|s| utf8(s).map(str::to_owned))
        .collect()
}
fn views(v: &[String]) -> Vec<Text> {
    v.iter().map(|s| bytes(s)).collect()
}
fn span<T>(s: &[T]) -> View<T> {
    View {
        data: s.as_ptr(),
        len: s.len(),
    }
}
impl Request {
    fn path(&self, raw: &str, normalize: bool) -> String {
        // The host scratch buffer lives until the next lookup.
        let text = (self.lookup)(self.context, bytes(raw), normalize);
        utf8(&text).unwrap_or_default().to_owned()
    }
    fn key(&self, raw: &str) -> String {
        self.path(raw, false)
    }
    fn normalized(&self, raw: &str) -> Result<(String, String), Change> {
        let s = self.path(raw, true);
        let key = self.key(&s);
        if s.is_empty() || key.is_empty() {
            return Err(Change::Invalid);
        }
        Ok((s, key))
    }
    fn unique(
        &self,
        paths: &[String],
        limit: usize,
        groups: Option<&[Group]>,
        seen: &mut HashSet<String>,
    ) -> bool {
        paths.len() <= limit
            && paths.iter().all(|s| {
                if let (Some(groups), Some(id)) = (groups, s.strip_prefix("collection:")) {
                    return valid_id(id)
                        && groups.iter().any(|g| g.id == id)
                        && seen.insert(s.clone());
                }
                self.normalized(s)
                    .is_ok_and(|(name, key)| name == *s && seen.insert(key))
            })
    }
}

#[derive(PartialEq, Eq)]
struct Group {
    id: String,
    title: String,
    paths: Vec<String>,
}
struct Store {
    fields: Settings,
    identity: String,
    pinned: Vec<String>,
    added: Vec<String>,
    order: Vec<String>,
    removed: Vec<String>,
    dock: Vec<String>,
    groups: Vec<Group>,
}
fn valid_id(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
}
fn valid_title(s: &str) -> bool {
    s.len() <= 80 && !s.contains('\0') && !s.trim_matches([' ', '\t', '\n', '\r']).is_empty()
}
fn string_list(v: Value) -> Option<Vec<String>> {
    serde_json::from_value(v).ok()
}
impl Store {
    fn borrow_copy(p: &Snapshot) -> Option<Self> {
        Some(Self {
            fields: p.fields,
            identity: utf8(&p.identity)?.to_owned(),
            pinned: strings(&p.pinned)?,
            added: strings(&p.added)?,
            order: strings(&p.order)?,
            removed: strings(&p.removed)?,
            dock: strings(&p.dock)?,
            groups: p
                .groups
                .slice()
                .iter()
                .map(|g| {
                    Some(Group {
                        id: utf8(&g.id)?.to_owned(),
                        title: utf8(&g.title)?.to_owned(),
                        paths: strings(&g.paths)?,
                    })
                })
                .collect::<Option<_>>()?,
        })
    }
    fn publish(&self, r: &Request, limited: bool) -> bool {
        let pinned = views(&self.pinned);
        let added = views(&self.added);
        let order = views(&self.order);
        let removed = views(&self.removed);
        let dock = views(&self.dock);
        let paths: Vec<_> = self.groups.iter().map(|g| views(&g.paths)).collect();
        let groups: Vec<_> = self
            .groups
            .iter()
            .zip(&paths)
            .map(|(g, items)| CollectionView {
                id: bytes(&g.id),
                title: bytes(&g.title),
                paths: span(items),
            })
            .collect();
        let out = Snapshot {
            fields: self.fields,
            identity: bytes(&self.identity),
            pinned: span(&pinned),
            added: span(&added),
            order: span(&order),
            removed: span(&removed),
            dock: span(&dock),
            groups: span(&groups),
        };
        (r.publish)(r.context, &out, bytes(if limited { "limit" } else { "" }))
    }
    fn screen_ok(&self) -> bool {
        (-1..=64).contains(&self.fields.screen)
            && (self.fields.screen > 0 || self.identity.is_empty())
            && self.identity.len() <= 1024
            && !self.identity.contains('\0')
    }
    fn valid(&self, r: &Request) -> bool {
        if !self.screen_ok()
            || !self.fields.valid()
            || self.fields.lumePosition as usize > self.pinned.len()
            || self.groups.len() > MAX_GROUPS
            || self.dock.len() > MAX_GROUPS
        {
            return false;
        }
        let mut ids = HashSet::new();
        let mut seen = HashSet::new();
        self.groups.iter().all(|g| {
            valid_id(&g.id)
                && valid_title(&g.title)
                && ids.insert(&g.id)
                && r.unique(&g.paths, MAX_ADDED, None, &mut seen)
        }) && self.dock.iter().all(|id| ids.remove(id))
            && r.unique(&self.pinned, MAX_PINNED, None, &mut HashSet::new())
            && r.unique(&self.added, MAX_ADDED, None, &mut HashSet::new())
            && r.unique(&self.removed, MAX_ORDER, None, &mut HashSet::new())
            && r.unique(
                &self.order,
                MAX_ORDER,
                Some(&self.groups),
                &mut HashSet::new(),
            )
    }
    fn decode(&mut self, raw: &[u8]) -> Option<()> {
        if raw.is_empty() || raw.len() > MAX_BYTES || raw.contains(&0) {
            return None;
        }
        let raw = raw.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(raw);
        let mut obj = serde_json::from_slice::<Map<String, Value>>(raw).ok()?;
        if obj.remove("version")?.as_f64()? != 1.0
            || !obj.contains_key("enabled")
            || !obj.contains_key("frosted")
        {
            return None;
        }
        self.fields.load(&mut obj)?;
        self.pinned = string_list(obj.remove("pinned")?)?;
        self.added = string_list(obj.remove("added")?)?;
        if let Some(v) = obj.remove("order") {
            self.order = string_list(v)?;
        }
        if let Some(v) = obj.remove("removed") {
            self.removed = string_list(v)?;
        }
        if let Some(v) = obj.remove("dockCollections") {
            self.dock = string_list(v)?;
        }
        if let Some(v) = obj.remove("screenIdentity") {
            self.identity = v.as_str()?.to_owned();
        }
        if let Some(v) = obj.remove("collections") {
            let groups = v.as_array()?;
            if groups.len() > MAX_GROUPS {
                return None;
            }
            for g in groups {
                if g.as_object()?.len() != 3 {
                    return None;
                }
                self.groups.push(Group {
                    id: g.get("id")?.as_str()?.to_owned(),
                    title: g.get("title")?.as_str()?.to_owned(),
                    paths: string_list(g.get("paths")?.clone())?,
                });
            }
        }
        obj.is_empty().then_some(())
    }
    fn encode(&self) -> Option<String> {
        if !self.screen_ok() || !(0..=1).contains(&self.fields.summonMode) {
            return None;
        }
        let mut obj = self.fields.save();
        obj.insert("version".into(), 1.into());
        if !self.identity.is_empty() {
            obj.insert("screenIdentity".into(), json!(self.identity));
        }
        for (field, items) in [
            ("pinned", &self.pinned),
            ("added", &self.added),
            ("order", &self.order),
            ("removed", &self.removed),
            ("dockCollections", &self.dock),
        ] {
            obj.insert(field.into(), json!(items));
        }
        obj.insert(
            "collections".into(),
            Value::Array(
                self.groups
                    .iter()
                    .map(|g| json!({"id":g.id,"title":g.title,"paths":g.paths}))
                    .collect(),
            ),
        );
        let result = serde_json::to_string(&obj).ok()?;
        (result.len() <= MAX_BYTES).then_some(result)
    }

    fn pin(&mut self, r: &Request, op: Action, path: &str) -> Result<bool, Change> {
        let (path, from) = if op == Action::Move {
            (String::new(), r.from)
        } else {
            let (name, key) = if op == Action::Unpin {
                (path.to_owned(), r.key(path))
            } else {
                r.normalized(path)?
            };
            (
                name,
                self.pinned
                    .iter()
                    .position(|s| r.key(s) == key)
                    .unwrap_or(self.pinned.len()),
            )
        };
        let edit = lens_dock_edit(
            op,
            self.pinned.len(),
            self.fields.lumePosition,
            from,
            r.slot,
        );
        match edit.change {
            Change::Changed => {
                let name = if from < self.pinned.len() {
                    self.pinned.remove(from)
                } else {
                    path
                };
                if op != Action::Unpin {
                    self.pinned.insert(edit.slot, name);
                }
                self.fields.lumePosition = edit.position;
                Ok(true)
            }
            Change::Unchanged => Ok(false),
            err => Err(err),
        }
    }
    fn add_to(
        &mut self,
        r: &Request,
        group: Option<usize>,
        paths: &[String],
    ) -> Result<bool, Change> {
        let mut changed = false;
        let mut moved = HashSet::new();
        let mut added: HashSet<_> = self.added.iter().map(|p| r.key(p)).collect();
        let mut members: HashSet<_> = group
            .into_iter()
            .flat_map(|i| self.groups[i].paths.iter().map(|p| r.key(p)))
            .collect();
        for raw in paths {
            let (name, key) = r.normalized(raw)?;
            if added.insert(key.clone()) {
                if self.added.len() >= MAX_ADDED {
                    return Err(Change::Limit);
                }
                self.added.push(name.clone());
                changed = true;
            }
            if let Some(i) = group {
                if members.insert(key.clone()) {
                    if self.groups[i].paths.len() >= MAX_ADDED {
                        return Err(Change::Limit);
                    }
                    self.groups[i].paths.push(name);
                    changed = true;
                }
            }
            moved.insert(key);
        }
        if let Some(i) = group {
            if changed {
                for (index, other) in self.groups.iter_mut().enumerate() {
                    if index != i {
                        other.paths.retain(|p| !moved.contains(&r.key(p)));
                    }
                }
            }
        } else {
            let n = self.removed.len();
            self.removed.retain(|p| !moved.contains(&r.key(p)));
            changed |= n != self.removed.len();
        }
        Ok(changed)
    }
    fn remove_entry(
        &mut self,
        r: &Request,
        entry: &str,
        on_desktop: Option<bool>,
    ) -> Result<bool, Change> {
        let key = r.key(entry);
        if on_desktop.is_some() && (key.is_empty() || entry.is_empty()) {
            return Err(Change::Invalid);
        }
        let hide = on_desktop == Some(true) && !self.removed.iter().any(|v| r.key(v) == key);
        if hide && self.removed.len() >= MAX_ORDER {
            return Err(Change::Limit);
        }
        let mut changed = false;
        if let Some(i) = self.added.iter().position(|v| r.key(v) == key) {
            self.added.remove(i);
            changed = true;
        }
        if hide {
            self.removed.push(entry.to_owned());
            changed = true;
        }
        if changed && on_desktop.is_some() {
            self.order
                .retain(|v| v.strip_prefix("collection:").is_some_and(valid_id) || r.key(v) != key);
        }
        Ok(changed)
    }
    fn apply(&mut self, r: &Request) -> Result<bool, Change> {
        use op::*;
        let id = utf8(&r.id).ok_or(Change::Invalid)?;
        let entry = utf8(&r.entry).ok_or(Change::Invalid)?;
        let mut paths = strings(&r.paths).ok_or(Change::Invalid)?;
        let group = self.groups.iter().position(|g| g.id == id);
        match r.action {
            PIN => self.pin(r, Action::Append, entry),
            PIN_AT => self.pin(r, Action::PinAt, entry),
            MOVE => self.pin(r, Action::Move, entry),
            UNPIN => self.pin(r, Action::Unpin, entry),
            ADD => self.add_to(r, None, &paths),
            ARRANGE => {
                if !r.unique(&paths, MAX_ORDER, Some(&self.groups), &mut HashSet::new()) {
                    return Err(Change::Invalid);
                }
                Ok(std::mem::replace(&mut self.order, paths.clone()) != paths)
            }
            CREATE => {
                if !valid_id(id) || !valid_title(entry) || self.groups.len() >= MAX_GROUPS {
                    return Err(Change::Limit);
                }
                if group.is_some() {
                    return Err(Change::Invalid);
                }
                self.groups.push(Group {
                    id: id.into(),
                    title: entry.into(),
                    paths: vec![],
                });
                Ok(true)
            }
            RENAME => {
                if !valid_title(entry) {
                    return Err(Change::Invalid);
                }
                let g = &mut self.groups[group.ok_or(Change::Invalid)?];
                Ok(std::mem::replace(&mut g.title, entry.into()) != entry)
            }
            DELETE => {
                let Some(i) = group else { return Ok(false) };
                for path in self.groups.remove(i).paths {
                    if !self.added.contains(&path) {
                        if self.added.len() >= MAX_ADDED {
                            return Err(Change::Limit);
                        }
                        self.added.push(path);
                    }
                }
                let key = format!("collection:{id}");
                self.order.retain(|s| *s != key);
                self.dock.retain(|s| s != id);
                Ok(true)
            }
            ADD_TO | PIN_GROUP | MOVE_INTO => {
                let i = group.ok_or(Change::Invalid)?;
                let mut changed = false;
                if r.action == PIN_GROUP {
                    if self.dock.iter().any(|s| s == id) {
                        return Ok(false);
                    }
                    if self.dock.len() >= MAX_GROUPS {
                        return Err(Change::Limit);
                    }
                    self.dock.insert(0, id.into());
                    paths = self.groups[i].paths.clone();
                    changed = true;
                }
                changed |= self.add_to(r, Some(i), &paths)?;
                if r.action != ADD_TO {
                    for raw in paths {
                        changed |= self.pin(r, Action::Unpin, &raw)?;
                    }
                }
                Ok(changed)
            }
            REMOVE_FROM | MOVE_OUT => {
                let i = group.ok_or(Change::Invalid)?;
                let key = r.key(entry);
                let n = self.groups[i].paths.len();
                self.groups[i].paths.retain(|p| r.key(p) != key);
                let removed = n != self.groups[i].paths.len();
                if r.action == MOVE_OUT {
                    if !removed {
                        return Err(Change::Invalid);
                    }
                    self.pin(r, Action::PinAt, entry)?;
                }
                Ok(removed)
            }
            REORDER => {
                let i = group.ok_or(Change::Invalid)?;
                if !r.unique(&paths, MAX_ADDED, None, &mut HashSet::new()) {
                    return Err(Change::Invalid);
                }
                let changed = self.groups[i].paths != paths;
                self.groups[i].paths = paths;
                Ok(changed)
            }
            REMOVE_ADDED => self.remove_entry(r, entry, None),
            HIDE => {
                let key = r.key(entry);
                self.remove_entry(r, entry, Some(paths.iter().any(|s| r.key(s) == key)))
            }
            _ => Err(Change::Invalid),
        }
    }
}

/// # Safety
/// All descriptors and their backing arrays are immutable during the call.
/// Lookup and publish must copy their inputs synchronously and must not throw.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_dock_preferences(input: &Snapshot, r: &Request) -> i32 {
    if r.action == 20 {
        // SAFETY: the session descriptor is supplied synchronously for a status request.
        let Some(info) = (unsafe { r.status.as_ref() }) else {
            return Change::Invalid as i32;
        };
        return if session::status(&input.fields, info)
            .is_some_and(|text| (r.publish)(r.context, std::ptr::null(), bytes(&text)))
        {
            Change::Changed
        } else {
            Change::Invalid
        } as i32;
    }
    let Some(mut store) = Store::borrow_copy(input) else {
        return Change::Invalid as i32;
    };
    let change = match r.action {
        0 if store.valid(r) => Change::Unchanged,
        1 if store
            .encode()
            .is_some_and(|json| (r.publish)(r.context, std::ptr::null(), bytes(&json))) =>
        {
            Change::Changed
        }
        2 if store.decode(r.entry.slice()).is_some()
            && store.valid(r)
            && store.publish(r, false) =>
        {
            Change::Changed
        }
        0..=2 => Change::Invalid,
        21 => {
            if r.from == 39 {
                store.identity.clear();
            }
            if session::update(&mut store.fields, r.from, r.slot) && store.publish(r, false) {
                Change::Changed
            } else {
                Change::Invalid
            }
        }
        op::CREATE_FIRST..=op::FLAT_MENU => match store.edit_session(r) {
            Ok((true, limited)) if store.publish(r, limited) => Change::Changed,
            Ok((true, _)) => Change::Invalid,
            Ok((false, true)) => Change::Limit,
            Ok((false, false)) => Change::Unchanged,
            Err(e) => e,
        },
        _ => match store.apply(r) {
            Ok(true) if store.publish(r, false) => Change::Changed,
            Ok(true) => Change::Invalid,
            Ok(false) => Change::Unchanged,
            Err(e) => e,
        },
    };
    change as i32
}

/// # Safety
/// The UTF-8 bytes must be readable for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_dock_collection_id(text: Text) -> bool {
    utf8(&text).is_some_and(valid_id)
}

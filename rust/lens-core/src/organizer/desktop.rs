use super::*;
use std::collections::BTreeMap;

pub(super) struct Entry {
    pub item: Item,
    pub application: bool,
}
impl Entry {
    fn role(&self) -> Role {
        if self.application {
            Role::Applications
        } else {
            Role::Files
        }
    }
}
#[derive(Default)]
pub(super) struct SyncResult {
    pub changed: bool,
    pub limited: bool,
}

// The index after the last tab denotes the global ignored list. A manual
// collection may refer to the same desktop path as an automatic tab.
pub(super) fn dismiss_target(
    manual: bool,
    enabled: bool,
    ignored: bool,
    tabs: impl ExactSizeIterator<Item = (Role, bool)>,
) -> Option<usize> {
    if manual {
        return None;
    }
    let fallback = (enabled && !ignored).then_some(tabs.len());
    let mut target = None;
    for (i, (role, has_path)) in tabs.enumerate() {
        if role == Role::None {
            continue;
        }
        if has_path {
            return None;
        }
        if target.is_none() || role == Role::Applications {
            target = Some(i);
        }
    }
    target.or(fallback)
}

impl State {
    pub(super) fn desktop() -> Self {
        let mut state = Self::default();
        let root = &mut state.collections[0];
        root.title = "桌面".into();
        root.desktop_role = Role::Applications;
        root.bounds = Some(Bounds::new_window());
        let mut files = Collection::new(FILES, "文件");
        files.parent = DEFAULT.into();
        files.desktop_role = Role::Files;
        state.collections.push(files);
        state.add_inbox(INBOX, false);
        state.new_entries.default_tabs_merged = true;
        state
    }
    fn role_id(&self, r: Role) -> Option<String> {
        self.role(r).map(|i| self.collections[i].id.clone())
    }
    fn add_inbox(&mut self, id: &str, replacement: bool) {
        let mut c = Collection::new(
            id,
            if replacement {
                "新增图标"
            } else {
                "新增"
            },
        );
        if replacement {
            c.bounds = Some(Bounds::new_window());
            self.new_entries.replacement_collection = true;
        }
        if let Some(h) = self
            .role_id(Role::Applications)
            .and_then(|id| self.host(&id))
        {
            c.parent.clone_from(&self.collections[h].id);
        }
        self.collections.push(c);
        self.new_entries.collection = id.into();
        self.sync_groups();
    }
    fn merge_default_tab(&mut self, id: &str) {
        let Some(to) = self
            .role_id(Role::Applications)
            .and_then(|name| self.host(&name))
        else {
            return;
        };
        let Some(from) = self.host(id) else {
            return;
        };
        if from == to {
            return;
        }
        let target = self.collections[to].id.clone();
        let active = self.collections[self.active(to)].id.clone();
        let old = &self.collections[from];
        if old.id != id || self.children(id).next().is_some() {
            self.detach(
                id,
                old.bounds.unwrap_or(Bounds {
                    x: 0,
                    y: 0,
                    width: 420,
                    height: 392,
                }),
            );
        }
        if self.merge(id, &target) == Change::Changed {
            self.activate(&target, &active);
        }
    }
    pub(super) fn ensure_desktop(&mut self, restore: bool) -> bool {
        if self.manual_only {
            return false;
        }
        let mut changed = restore && !self.retired_desktop.is_empty();
        if restore {
            self.retired_desktop.clear();
        }
        let mut roles_changed = false;
        for (role, id, title) in [
            (Role::Applications, APPS, "桌面"),
            (Role::Files, FILES, "文件"),
        ] {
            if self.role(role).is_some() || self.retired_desktop.contains(&role) {
                continue;
            }
            let found = self.collections.iter_mut().find(|c| {
                c.desktop_role == Role::None
                    && (c.title == title
                        || (role == Role::Applications && c.id == DEFAULT && c.title == "桌面收纳"))
            });
            if let Some(c) = found {
                c.desktop_role = role;
                c.title = title.into();
            } else {
                if self.collections.len() >= MAX_CATEGORIES || self.find(id).is_some() {
                    continue;
                }
                let mut next = Collection::new(id, title);
                next.desktop_role = role;
                self.collections.push(next);
            }
            roles_changed = true;
            changed = true;
        }
        if roles_changed
            && let (Some(app), Some(files)) =
                (self.role_id(Role::Applications), self.role_id(Role::Files))
            && let Some(h) = self.host(&app)
        {
            let target = self.collections[h].id.clone();
            if self.merge(&files, &target) == Change::Changed {
                self.activate(&target, &app);
            }
        }
        let fresh = &self.new_entries;
        if fresh.collection.is_empty() && self.find(INBOX).is_some() {
            self.new_entries.collection = INBOX.into();
            changed = true;
        } else if self.collections.len() < MAX_CATEGORIES
            && (fresh.collection.is_empty()
                || (!fresh.replacement_collection
                    && fresh.collection != INBOX
                    && self.find(&fresh.collection).is_none()
                    && self.find(INBOX).is_none()))
        {
            self.add_inbox(INBOX, false);
            changed = true;
        }
        if !self.new_entries.default_tabs_merged {
            if let Some(files) = self.role_id(Role::Files) {
                self.merge_default_tab(&files);
            }
            let inbox = self.new_entries.collection.clone();
            if !inbox.is_empty() {
                self.merge_default_tab(&inbox);
            }
            self.new_entries.default_tabs_merged = true;
            changed = true;
        }
        changed
    }
    pub(super) fn dismiss(&mut self, path: String) {
        let tabs = self
            .collections
            .iter()
            .map(|c| (c.desktop_role, c.dismissed.contains(&path)));
        let dest = dismiss_target(
            self.manual_only,
            self.new_entries.enabled,
            self.new_entries.ignored.contains(&path),
            tabs,
        );
        if let Some(i) = dest {
            if let Some(tab) = self.collections.get_mut(i) {
                tab.dismissed.push(path);
            } else {
                self.new_entries.ignored.push(path);
            }
        }
    }
    // Called on a private snapshot. Only a complete scan and a valid result
    // may commit changes to the host. No path is opened, moved or deleted.
    pub(super) fn sync_desktop(
        &mut self,
        complete: bool,
        entries: Vec<Entry>,
        key: Key,
        replacement: &str,
    ) -> SyncResult {
        if self.manual_only || !complete {
            return SyncResult::default();
        }
        let mut changed = self.ensure_desktop(false);
        let mut limited = false;
        let roles = [self.role(Role::Applications), self.role(Role::Files)];
        let target = |role| roles[usize::from(role == Role::Files)];
        if roles == [None, None] && !self.new_entries.enabled {
            return SyncResult {
                changed: changed && self.valid(key),
                limited,
            };
        }
        // The original map is ordered by normalized UTF-8 bytes. First duplicate wins.
        let mut live = BTreeMap::new();
        for entry in entries {
            if valid_id(&entry.item.id)
                && normalize(&entry.item.path).as_ref() == Some(&entry.item.path)
            {
                live.entry(key(&entry.item.path)).or_insert(entry);
            }
        }
        let present: HashSet<_> = self
            .collections
            .iter()
            .flat_map(|c| c.items.iter().map(|i| key(&i.path)))
            .collect();
        let mut dismissed = HashSet::new();
        for i in roles.into_iter().flatten() {
            let paths = &mut self.collections[i].dismissed;
            let n = paths.len();
            paths.retain(|path| {
                let k = key(path);
                !present.contains(&k) && dismissed.insert(k)
            });
            changed |= n != paths.len();
        }
        for k in dismissed {
            live.remove(&k);
        }
        let mut inbox = self.find(&self.new_entries.collection).filter(|&i| {
            let c = &self.collections[i];
            self.new_entries.enabled
                && c.desktop_role == Role::None
                && (self.new_entries.replacement_collection || c.title == "新增")
        });
        let fresh = &mut self.new_entries;
        let collecting = fresh.enabled && fresh.seeded;
        if fresh.enabled {
            let n = fresh.ignored.len();
            fresh.ignored.retain(|path| {
                let k = key(path);
                !present.contains(&k) && live.remove(&k).is_some()
            });
            changed |= n != fresh.ignored.len();
        } else if fresh.seeded || !fresh.ignored.is_empty() {
            fresh.seeded = false;
            fresh.ignored.clear();
            changed = true;
        }
        if let Some(i) = inbox {
            let items = &mut self.collections[i].items;
            let n = items.len();
            items.retain(|item| !item.desktop || live.contains_key(&key(&item.path)));
            changed |= n != items.len();
        }
        let custom: HashSet<_> = self
            .collections
            .iter()
            .filter(|c| c.desktop_role == Role::None)
            .flat_map(|c| c.items.iter().map(|i| key(&i.path)))
            .collect();
        let mut moving = vec![];
        let mut moving_keys = HashSet::new();
        let mut retained = HashSet::new();
        for i in roles.into_iter().flatten() {
            let c = &mut self.collections[i];
            for mut item in std::mem::take(&mut c.items) {
                let identity = key(&item.path);
                let Some(entry) = live.get(&identity) else {
                    if item.desktop {
                        changed = true;
                    } else {
                        c.items.push(item);
                    }
                    continue;
                };
                let name = display(&entry.item.path, entry.item.kind);
                changed |= !item.desktop || item.kind != entry.item.kind || item.name != name;
                item.desktop = true;
                item.kind = entry.item.kind;
                item.name = name.into();
                if entry.role() != c.desktop_role && target(entry.role()).is_some() {
                    moving_keys.insert(identity);
                    moving.push(Entry {
                        item,
                        application: entry.application,
                    });
                    changed = true;
                } else {
                    retained.insert(identity);
                    c.items.push(item);
                }
            }
        }
        let mut arrived = vec![];
        for (identity, entry) in live {
            if retained.contains(&identity)
                || custom.contains(&identity)
                || moving_keys.contains(&identity)
            {
                continue;
            }
            if collecting {
                arrived.push(entry.item);
            } else if fresh.enabled && target(entry.role()).is_none() {
                fresh.ignored.push(entry.item.path);
                changed = true;
            } else {
                moving.push(entry);
            }
        }
        if fresh.enabled && !fresh.seeded {
            fresh.seeded = true;
            changed = true;
        }
        if !arrived.is_empty() {
            if inbox.is_none() {
                if self.collections.len() >= MAX_CATEGORIES
                    || !valid_id(replacement)
                    || self.find(replacement).is_some()
                {
                    limited = true;
                } else {
                    self.add_inbox(replacement, true);
                    inbox = Some(self.collections.len() - 1);
                }
            }
            if let Some(i) = inbox {
                self.collections[i].enabled = true;
                let parent = &self.collections[i].parent;
                if !parent.is_empty()
                    && parent != DEFAULT
                    && let Some(h) = self.find(parent)
                {
                    self.collections[h].enabled = true;
                }
                for mut item in arrived {
                    item.desktop = true;
                    item.name = display(&item.path, item.kind).into();
                    self.collections[i].items.push(item);
                }
                changed = true;
            }
        }
        for entry in moving {
            let Some(i) = target(entry.role()) else {
                continue;
            };
            let mut item = entry.item;
            if retained.insert(key(&item.path)) {
                item.desktop = true;
                item.name = display(&item.path, item.kind).into();
                self.collections[i].items.push(item);
                changed = true;
            }
        }
        SyncResult {
            changed: changed && self.valid(key),
            limited,
        }
    }
}

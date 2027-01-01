use super::*;

pub(super) fn activation<'a>(
    host: &str,
    parent: &str,
    active: &str,
    tab: &'a str,
    owner: &str,
) -> Result<&'a str, Change> {
    if !parent.is_empty() || (tab != host && owner != host) {
        return Err(Change::Invalid);
    }
    let next = if tab == host { "" } else { tab };
    if active == next {
        return Err(Change::Unchanged);
    }
    Ok(next)
}

pub(super) fn archived(manual: bool, inbox: &str, id: &str, role: Role) -> bool {
    manual
        && (matches!(id, DEFAULT | APPS | FILES | INBOX)
            || role != Role::None
            || (!inbox.is_empty() && inbox == id))
}
pub(super) fn visible(id: &str, parent: &str, hidden: bool, enabled: bool) -> bool {
    parent.is_empty() && !hidden && (enabled || id == DEFAULT)
}

#[derive(Clone, Copy)]
struct Style {
    frosted: Option<bool>,
    transparent: bool,
    acrylic: bool,
    layout: Layout,
    scale: i32,
    spacing: i32,
    names: bool,
}
impl Collection {
    fn style(&self) -> Style {
        Style {
            frosted: self.frosted,
            transparent: self.transparent,
            acrylic: self.acrylic,
            layout: self.layout,
            scale: self.icon_scale,
            spacing: self.icon_spacing,
            names: self.show_names,
        }
    }
    fn copy_style(&mut self, s: Style) {
        self.frosted = s.frosted;
        self.transparent = s.transparent;
        self.acrylic = s.acrylic;
        self.layout = s.layout;
        self.icon_scale = s.scale;
        self.icon_spacing = s.spacing;
        self.show_names = s.names;
    }
    pub(super) fn visible(&self) -> bool {
        visible(&self.id, &self.parent, self.window_hidden, self.enabled)
    }
    fn member(&self, host: &str) -> bool {
        self.id == host || self.parent == host
    }
}

impl State {
    pub(super) fn archived(&self, c: &Collection) -> bool {
        archived(
            self.manual_only,
            &self.new_entries.collection,
            &c.id,
            c.desktop_role,
        )
    }
    pub(super) fn category_count(&self) -> usize {
        self.collections
            .iter()
            .filter(|c| !self.archived(c))
            .count()
    }
    fn windows(&self) -> impl Iterator<Item = &Collection> {
        self.collections
            .iter()
            .filter(|c| c.parent.is_empty() && !self.archived(c))
    }
    pub(super) fn window_count(&self) -> usize {
        self.windows().count()
    }
    pub(super) fn first_window(&self) -> Option<usize> {
        let first = self
            .windows()
            .find(|c| c.visible())
            .or_else(|| self.windows().next())?;
        self.find(&first.id)
    }
    pub(super) fn has_visible(&self) -> bool {
        self.windows().any(Collection::visible)
    }
    pub(super) fn host(&self, id: &str) -> Option<usize> {
        let i = self.find(id)?;
        let parent = &self.collections[i].parent;
        if parent.is_empty() {
            Some(i)
        } else {
            self.find(parent)
        }
    }
    pub(super) fn children(&self, host: &str) -> impl Iterator<Item = usize> {
        self.collections
            .iter()
            .enumerate()
            .filter_map(move |(i, c)| (c.parent == host).then_some(i))
    }
    pub(super) fn active(&self, host: usize) -> usize {
        let h = &self.collections[host];
        self.find(&h.active)
            .filter(|&i| self.collections[i].member(&h.id))
            .unwrap_or(host)
    }
    pub(super) fn activate(&mut self, host: &str, tab: &str) -> Change {
        let (Some(h), Some(t)) = (self.find(host), self.find(tab)) else {
            return Change::Invalid;
        };
        let c = &self.collections[h];
        match activation(host, &c.parent, &c.active, tab, &self.collections[t].parent) {
            Ok(value) => {
                self.collections[h].active = value.into();
                Change::Changed
            }
            Err(status) => status,
        }
    }
    pub(super) fn sync_groups(&mut self) {
        for i in 0..self.collections.len() {
            let parent = &self.collections[i].parent;
            if parent.is_empty() {
                continue;
            }
            let Some(h) = self.find(parent) else {
                continue;
            };
            let host = &self.collections[h];
            let (style, locked, mode) = (host.style(), host.locked, host.mode);
            let tab = &mut self.collections[i];
            tab.copy_style(style);
            tab.locked = locked;
            tab.mode = mode;
            tab.window_hidden = false;
            tab.glass_slot = 0;
            if tab.id != DEFAULT {
                tab.enabled = true;
            }
            tab.bounds = None;
            tab.active.clear();
        }
    }
    // Host geometry and material belong to the window, accents and references to
    // the individual tab. The default tab always retains the module switch.
    fn promote(&mut self, h: usize, next: usize) {
        let host = &self.collections[h];
        let (style, locked, mode, bounds, hidden, slot, enabled, active) = (
            host.style(),
            host.locked,
            host.mode,
            host.bounds,
            host.window_hidden,
            host.glass_slot,
            host.enabled,
            host.active.clone(),
        );
        let tab = &mut self.collections[next];
        tab.copy_style(style);
        tab.parent.clear();
        tab.locked = locked;
        tab.mode = mode;
        tab.bounds = bounds;
        tab.window_hidden = hidden;
        tab.glass_slot = slot;
        tab.active = active;
        if tab.id != DEFAULT {
            tab.enabled = enabled;
        }
    }
    fn promote_first(&mut self, h: usize) -> bool {
        let old = self.collections[h].id.clone();
        let Some(next) = self.children(&old).next() else {
            return false;
        };
        self.promote(h, next);
        let heir = &mut self.collections[next];
        if heir.active == old || heir.active == heir.id {
            heir.active.clear();
        }
        let name = heir.id.clone();
        for c in &mut self.collections {
            if c.parent == old {
                c.parent.clone_from(&name);
            }
        }
        true
    }
    pub(super) fn merge(&mut self, source: &str, target: &str) -> Change {
        let (Some(src), Some(dst)) = (self.host(source), self.host(target)) else {
            return Change::Invalid;
        };
        if src == dst {
            return Change::Invalid;
        }
        let host = &self.collections[dst];
        let (to, from, mode, s) = (
            host.id.clone(),
            self.collections[src].id.clone(),
            host.mode,
            host.style(),
        );
        let (mut moved, mut kept): (Vec<_>, Vec<_>) =
            self.collections.drain(..).partition(|c| c.member(&from));
        for c in &mut moved {
            c.parent.clone_from(&to);
            c.active.clear();
            c.bounds = None;
            if c.id != DEFAULT {
                c.enabled = true;
            }
            c.mode = mode;
            c.layout = s.layout;
            c.icon_scale = s.scale;
            c.icon_spacing = s.spacing;
            c.show_names = s.names;
        }
        let at = kept
            .iter()
            .rposition(|c| c.member(&to))
            .map_or(0, |i| i + 1);
        if let Some(host) = kept.iter_mut().find(|c| c.id == to) {
            host.active.clone_from(&moved[0].id);
        }
        kept.splice(at..at, moved);
        self.collections = kept;
        Change::Changed
    }
    pub(super) fn detach(&mut self, id: &str, bounds: Bounds) -> Change {
        let (Some(i), Some(h)) = (self.find(id), self.host(id)) else {
            return Change::Invalid;
        };
        if !bounds.valid() {
            return Change::Invalid;
        }
        if i == h {
            if !self.promote_first(h) {
                return Change::Unchanged;
            }
        } else {
            let host = &mut self.collections[h];
            if host.active == id {
                host.active.clear();
            }
            let style = host.style();
            let c = &mut self.collections[i];
            c.copy_style(style);
            c.locked = Some(false);
            c.glass_slot = 0;
            c.parent.clear();
        }
        let tab = &mut self.collections[i];
        tab.active.clear();
        tab.bounds = Some(bounds);
        tab.mode = Mode::Expanded;
        tab.window_hidden = false;
        if id != DEFAULT {
            tab.enabled = true;
            tab.glass_slot = 0;
        }
        Change::Changed
    }
    pub(super) fn move_tab(&mut self, id: &str, to: usize) -> Change {
        let Some(h) = self.host(id) else {
            return Change::Invalid;
        };
        let old = self.collections[h].id.clone();
        if !self.collections[h].parent.is_empty() {
            return Change::Invalid;
        }
        let mut order = vec![h];
        order.extend(self.children(&old));
        let Some(from) = order.iter().position(|&n| self.collections[n].id == id) else {
            return Change::Invalid;
        };
        let to = to.min(order.len() - 1);
        if from == to {
            return Change::Unchanged;
        }
        let tab = order.remove(from);
        order.insert(to, tab);
        if order[0] != h {
            self.promote(h, order[0]);
            let head = &mut self.collections[order[0]];
            if head.active.is_empty() {
                head.active.clone_from(&old);
            } else if head.active == head.id {
                head.active.clear();
            }
            let next = head.id.clone();
            for c in &mut self.collections {
                if c.member(&old) {
                    c.parent.clone_from(&next);
                }
            }
        }
        // Only slots owned by this group participate in the permutation.
        let mut slots = order.clone();
        slots.sort_unstable();
        for (pos, dst) in slots.into_iter().enumerate() {
            let src = order[pos];
            if src == dst {
                continue;
            }
            self.collections.swap(src, dst);
            if let Some(other) = order[pos + 1..].iter_mut().find(|v| **v == dst) {
                *other = src;
            }
        }
        self.sync_groups();
        Change::Changed
    }
    pub(super) fn custom_windows(&mut self) {
        self.manual_only = true;
        self.new_entries.enabled = false;
        self.new_entries.default_tabs_merged = true;
        for h in 0..self.collections.len() {
            let host = &self.collections[h];
            if !host.parent.is_empty() || !self.archived(host) {
                continue;
            }
            let host_is_root = host.id == DEFAULT;
            let children: Vec<_> = self
                .children(&host.id)
                .filter(|&i| !self.archived(&self.collections[i]))
                .collect();
            if let Some((&next, rest)) = children.split_first() {
                self.promote(h, next);
                if host_is_root {
                    self.collections[next].enabled = true;
                }
                let id = self.collections[next].id.clone();
                for &i in rest {
                    self.collections[i].parent.clone_from(&id);
                }
            }
        }
        for i in 0..self.collections.len() {
            let c = &self.collections[i];
            if self.archived(c) {
                let c = &mut self.collections[i];
                c.parent.clear();
                c.active.clear();
                c.window_hidden = true;
                c.glass_slot = 0;
            } else if !c.active.is_empty()
                && (c.active == c.id
                    || !self
                        .find(&c.active)
                        .is_some_and(|t| !self.archived(&self.collections[t])))
            {
                self.collections[i].active.clear();
            }
        }
        self.sync_groups();
        if !self.has_visible()
            && let Some(root) = self.find(DEFAULT)
        {
            self.collections[root].enabled = false;
        }
    }
    pub(super) fn create(&mut self, id: &str, label: &str, bounds: Option<Bounds>) -> Change {
        let Some(label) = title(label) else {
            return Change::Invalid;
        };
        if (id != DEFAULT && !valid_id(id))
            || self.find(id).is_some()
            || !bounds.is_none_or(Bounds::valid)
        {
            return Change::Invalid;
        }
        if self.category_count() >= MAX_CATEGORIES || self.collections.len() >= MAX_STORED {
            return Change::Limit;
        }
        let mut c = Collection::new(id, &label);
        c.bounds = bounds;
        self.collections.push(c);
        Change::Changed
    }
    pub(super) fn prune(&mut self) -> Change {
        let n = self.collections.len();
        let parents: HashSet<_> = self
            .collections
            .iter()
            .filter(|c| !c.parent.is_empty())
            .map(|c| c.parent.clone())
            .collect();
        self.collections.retain(|c| {
            matches!(c.id.as_str(), DEFAULT | INBOX)
                || c.desktop_role != Role::None
                || !c.parent.is_empty()
                || c.enabled
                || !c.items.is_empty()
                || parents.contains(&c.id)
        });
        (n != self.collections.len()).into()
    }
    pub(super) fn delete(&mut self, id: &str, tab: bool) -> Change {
        let Some(i) = self.find(id) else {
            return Change::Invalid;
        };
        if id == DEFAULT || self.collections.len() == 1 {
            return Change::Invalid;
        }
        if !tab {
            self.collections.remove(i);
            return Change::Changed;
        }
        let c = &self.collections[i];
        if c.parent.is_empty() {
            self.promote_first(i);
        } else if let Some(h) = self.find(&c.parent)
            && self.collections[h].active == id
        {
            self.collections[h].active.clear();
        }
        let removed = self.collections.remove(i);
        if removed.desktop_role == Role::None {
            for item in removed.items.into_iter().filter(|i| i.desktop) {
                self.dismiss(item.path);
            }
        } else if !self.retired_desktop.contains(&removed.desktop_role) {
            self.retired_desktop.push(removed.desktop_role);
            self.retired_desktop.sort_by_key(|r| *r as i32);
        }
        Change::Changed
    }
    pub(super) fn edit_window(
        &mut self,
        op: i32,
        id: &str,
        label: &str,
        pos: Bounds,
        selected: &mut String,
    ) -> Change {
        if self.find(DEFAULT).is_none() {
            return Change::Invalid;
        }
        if op == 0 {
            if self.window_count() >= MAX_WINDOWS {
                return Change::Limit;
            }
            if !valid_id(id) {
                return Change::Invalid;
            }
            let result = self.create(id, label, Some(pos));
            if result != Change::Changed {
                return result;
            }
            let source = if selected.is_empty() {
                DEFAULT
            } else {
                selected.as_str()
            };
            if let Some(h) = self.host(source) {
                let s = self.collections[h].style();
                self.collections.last_mut().unwrap().copy_style(s);
            }
            *selected = id.into();
            let root = self.find(DEFAULT).unwrap();
            self.collections[root].enabled = true;
            return Change::Changed;
        }
        let Some(h) = self.host(id) else {
            return Change::Invalid;
        };
        let host = &self.collections[h];
        if self.archived(host) {
            return Change::Invalid;
        }
        let name = host.id.clone();
        match op {
            1 => {
                if self.activate(&name, id) == Change::Invalid {
                    return Change::Invalid;
                }
                *selected = name;
            }
            2 => {
                self.collections[h].window_hidden = false;
                self.collections[h].enabled = true;
                *selected = name;
            }
            3 => self.collections[h].window_hidden = true,
            4 => {
                let successor = if name != id {
                    Some(name)
                } else {
                    self.children(id)
                        .next()
                        .map(|i| self.collections[i].id.clone())
                };
                if self.delete(id, true) != Change::Changed {
                    return Change::Invalid;
                }
                if self.new_entries.collection == id {
                    self.new_entries.enabled = false;
                    self.new_entries.replacement_collection = true;
                }
                if selected == id || self.find(selected).is_none() {
                    *selected = successor
                        .or_else(|| self.first_window().map(|i| self.collections[i].id.clone()))
                        .unwrap_or_default();
                }
            }
            5 => {
                if self.window_count() >= MAX_WINDOWS {
                    return Change::Limit;
                }
                if self.detach(id, pos) != Change::Changed {
                    return Change::Invalid;
                }
                *selected = id.into();
            }
            _ => return Change::Invalid,
        }
        self.sync_groups();
        let root = self.find(DEFAULT).unwrap();
        if matches!(op, 2 | 5) {
            self.collections[root].enabled = true;
        }
        if self.manual_only && !self.has_visible() {
            self.collections[root].enabled = false;
        }
        Change::Changed
    }
}

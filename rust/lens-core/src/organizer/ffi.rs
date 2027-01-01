//! Borrowed ABI in core/organizer/organizer_ffi.h. All callbacks are synchronous.
//! A key or file-read callback lends its scratch buffer until the next callback.
//! The host builds a separate result and commits it only after the call returns.
use super::*;
use std::ffi::c_void;
use std::mem::{offset_of, size_of};

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct View<T> {
    data: *const T,
    len: usize,
}
pub(super) type Text = View<u8>;
impl<T> View<T> {
    pub(super) fn new(s: &[T]) -> Self {
        Self {
            data: s.as_ptr(),
            len: s.len(),
        }
    }
    pub(super) fn slice(&self) -> &[T] {
        if self.len == 0 {
            return &[];
        }
        // SAFETY: only the matching native adapter and new() produce descriptors;
        // the underlying arrays remain immutable until their consumer returns.
        unsafe { std::slice::from_raw_parts(self.data, self.len) }
    }
}
impl Text {
    pub(super) fn text(&self) -> Option<&str> {
        std::str::from_utf8(self.slice()).ok()
    }
    fn string(&self) -> Option<String> {
        self.text().map(str::to_owned)
    }
}
impl View<Text> {
    pub(super) fn strings(&self) -> Option<Vec<&str>> {
        self.slice().iter().map(Text::text).collect()
    }
}
pub(super) fn bytes(s: &str) -> Text {
    View::new(s.as_bytes())
}
fn texts(values: &[String]) -> Vec<Text> {
    values.iter().map(|s| bytes(s)).collect()
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Position {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}
impl From<Position> for Bounds {
    fn from(v: Position) -> Self {
        Self {
            x: v.x,
            y: v.y,
            width: v.width,
            height: v.height,
        }
    }
}
impl From<Bounds> for Position {
    fn from(v: Bounds) -> Self {
        Self {
            x: v.x,
            y: v.y,
            width: v.width,
            height: v.height,
        }
    }
}

#[repr(C)]
struct Row {
    id: Text,
    path: Text,
    name: Text,
    kind: i32,
    desktop: bool,
    application: bool,
}
impl Row {
    fn item(&self) -> Option<Item> {
        Some(Item {
            id: self.id.string()?,
            path: self.path.string()?,
            name: self.name.string()?,
            kind: Kind::from_int(self.kind)?,
            desktop: self.desktop,
        })
    }
    fn borrow(i: &Item) -> Self {
        Self {
            id: bytes(&i.id),
            path: bytes(&i.path),
            name: bytes(&i.name),
            kind: i.kind as i32,
            desktop: i.desktop,
            application: false,
        }
    }
}
#[repr(C)]
struct Tab {
    id: Text,
    title: Text,
    parent: Text,
    active: Text,
    items: View<Row>,
    dismissed: View<Text>,
    bounds: Position,
    mode: i32,
    layout: i32,
    accent: i32,
    role: i32,
    scale: i32,
    spacing: i32,
    slot: i32,
    positioned: bool,
    enabled: bool,
    locked: bool,
    frosted: bool,
    transparent: bool,
    acrylic: bool,
    names: bool,
    hidden: bool,
}
impl Tab {
    fn read(&self) -> Option<Collection> {
        Some(Collection {
            id: self.id.string()?,
            title: self.title.string()?,
            parent: self.parent.string()?,
            active: self.active.string()?,
            items: self
                .items
                .slice()
                .iter()
                .map(Row::item)
                .collect::<Option<_>>()?,
            dismissed: self
                .dismissed
                .slice()
                .iter()
                .map(Text::string)
                .collect::<Option<_>>()?,
            bounds: self.positioned.then(|| self.bounds.into()),
            mode: Mode::from_int(self.mode)?,
            layout: Layout::from_int(self.layout)?,
            accent: Accent::from_int(self.accent)?,
            desktop_role: Role::from_int(self.role)?,
            icon_scale: self.scale,
            icon_spacing: self.spacing,
            glass_slot: self.slot,
            enabled: self.enabled,
            locked: Some(self.locked),
            frosted: Some(self.frosted),
            transparent: self.transparent,
            acrylic: self.acrylic,
            show_names: self.names,
            window_hidden: self.hidden,
            version: 1,
        })
    }
    fn borrow(c: &Collection, items: &[Row], dismissed: &[Text]) -> Self {
        Self {
            id: bytes(&c.id),
            title: bytes(&c.title),
            parent: bytes(&c.parent),
            active: bytes(&c.active),
            items: View::new(items),
            dismissed: View::new(dismissed),
            bounds: c.bounds.unwrap_or_else(Bounds::new_window).into(),
            mode: c.mode as i32,
            layout: c.layout as i32,
            accent: c.accent as i32,
            role: c.desktop_role as i32,
            scale: c.icon_scale,
            spacing: c.icon_spacing,
            slot: c.glass_slot,
            positioned: c.bounds.is_some(),
            enabled: c.enabled,
            locked: c.locked.unwrap_or(false),
            frosted: c.frosted.unwrap_or(false),
            transparent: c.transparent,
            acrylic: c.acrylic,
            names: c.show_names,
            hidden: c.window_hidden,
        }
    }
}
#[repr(C)]
struct Model {
    tabs: View<Tab>,
    inbox: Text,
    ignored: View<Text>,
    manual: bool,
    apps_retired: bool,
    files_retired: bool,
    enabled: bool,
    seeded: bool,
    merged: bool,
    replacement: bool,
}
impl Model {
    fn read(&self) -> Option<State> {
        let mut retired_desktop = vec![];
        if self.apps_retired {
            retired_desktop.push(Role::Applications);
        }
        if self.files_retired {
            retired_desktop.push(Role::Files);
        }
        Some(State {
            collections: self
                .tabs
                .slice()
                .iter()
                .map(Tab::read)
                .collect::<Option<_>>()?,
            manual_only: self.manual,
            retired_desktop,
            version: 2,
            new_entries: NewEntries {
                collection: self.inbox.string()?,
                enabled: self.enabled,
                seeded: self.seeded,
                default_tabs_merged: self.merged,
                replacement_collection: self.replacement,
                ignored: self
                    .ignored
                    .slice()
                    .iter()
                    .map(Text::string)
                    .collect::<Option<_>>()?,
            },
        })
    }
}

#[derive(PartialEq, Eq, Clone, Copy)]
#[repr(i32)]
#[allow(dead_code)] // Constructed by the matching native adapter.
enum Action {
    Default,
    Desktop,
    Validate,
    Encode,
    Decode,
    Load,
    Save,
    Create,
    Remove,
    Merge,
    Detach,
    MoveTab,
    SyncGroups,
    Custom,
    Prune,
    DeleteTab,
    Edit,
    Add,
    RemoveItem,
    RemoveFrom,
    Dismiss,
    MoveItems,
    Rename,
    Reset,
    Ensure,
    Restore,
    Scan,
    FirstWindow,
    HasVisible,
    WindowCount,
    CategoryCount,
    MergeDrop,
    MoveSlot,
    DetachDrop,
    CloseWindow,
    Setting,
    Shown,
    Instance,
    Snapshot,
    Message,
    Recycled,
    Runtime,
}
#[repr(C)]
struct Live {
    id: Text,
    material: i32,
    transparent: bool,
}
#[repr(C)]
struct Page {
    live: View<Live>,
    counts: View<usize>,
    load: i32,
    applied: bool,
    saved: bool,
}
#[repr(u8)]
#[derive(Clone, Copy)]
enum WindowStep {
    Retire,
    Stop,
    Show,
}
#[repr(C)]
struct WindowPlan {
    steps: [WindowStep; MAX_STORED],
    enabled: bool,
}
const _: () = {
    use std::mem::size_of;
    assert!(size_of::<WindowPlan>() == 72);
    assert!(size_of::<Live>() == size_of::<Text>() + 8);
    assert!(size_of::<Page>() == size_of::<Text>() * 2 + 8);
};
#[repr(i32)]
enum FileAction {
    Exists,
    Read,
    Write,
    Rename,
    Remove,
}
type Normalize = extern "C" fn(*mut c_void, Text) -> Text;
type FileFn = extern "C" fn(*mut c_void, FileAction, Text, Text, *mut Text) -> bool;
#[repr(C)]
struct Request {
    model: Model,
    id: Text,
    arg: Text,
    selected: Text,
    ids: View<Text>,
    batch: View<Row>,
    bounds: Position,
    index: usize,
    operation: i32,
    positioned: bool,
    complete: bool,
    context: *mut c_void,
    key: Option<Normalize>,
    emit: extern "C" fn(*mut c_void, *const Model, Text) -> bool,
    file: Option<FileFn>,
    parameter: u32,
    page: *const Page,
    plan: *mut WindowPlan,
}
#[repr(C)]
struct Reply {
    status: Change,
    limited: bool,
    activate: bool,
    load: store::Load,
    count: usize,
    dismiss: usize,
}
impl Reply {
    fn status(status: Change) -> Self {
        Self {
            status,
            limited: false,
            load: store::Load::Failed,
            count: 0,
            dismiss: usize::MAX,
            activate: false,
        }
    }
}
const _: () = {
    let word = size_of::<usize>();
    assert!(size_of::<Text>() == 2 * word && size_of::<Position>() == 16);
    assert!(size_of::<Row>() == 6 * word + 8 && size_of::<Model>() == 6 * word + 8);
    assert!(offset_of!(Tab, positioned) == 12 * word + 44 && Action::CategoryCount as i32 == 30);
};
struct Files(*mut c_void, FileFn);
impl Files {
    fn call(&mut self, op: FileAction, path: &str, data: &[u8]) -> Option<Text> {
        let mut out = bytes("");
        (self.1)(self.0, op, bytes(path), View::new(data), &mut out).then_some(out)
    }
}
impl store::Files for Files {
    fn exists(&mut self, path: &str) -> bool {
        self.call(FileAction::Exists, path, &[]).is_some()
    }
    fn read_bounded(&mut self, path: &str) -> Option<Vec<u8>> {
        let raw = self.call(FileAction::Read, path, &[])?;
        (raw.len <= store::LIMIT).then(|| raw.slice().to_vec())
    }
    fn write(&mut self, path: &str, data: &[u8]) -> bool {
        self.call(FileAction::Write, path, data).is_some()
    }
    fn rename(&mut self, path: &str, to: &str) -> bool {
        self.call(FileAction::Rename, path, to.as_bytes()).is_some()
    }
    fn remove(&mut self, path: &str) {
        self.call(FileAction::Remove, path, &[]);
    }
}
impl Request {
    // Multi-selection deletes call this once per reference. Borrow the focus
    // list and dismissal sets, and return indices without rebuilding all tabs.
    fn removal(&self, action: Action) -> Option<Reply> {
        let mut result = Reply::status(Change::Changed);
        let tabs = self.model.tabs.slice();
        let has = |values: &View<Text>, path: &str| {
            values.slice().iter().any(|v| v.slice() == path.as_bytes())
        };
        let path = if action == Action::Dismiss {
            self.id.text()?
        } else {
            let (i, id) = if action == Action::RemoveItem {
                (0, self.id.text()?)
            } else {
                (
                    tabs.iter().position(|c| c.id.slice() == self.id.slice())?,
                    self.arg.text()?,
                )
            };
            let tab = tabs.get(i)?;
            let Some(item) = self
                .batch
                .slice()
                .first()
                .filter(|r| r.id.slice() == id.as_bytes())
            else {
                return Some(Reply::status(Change::Unchanged));
            };
            result.count = self.index;
            if !item.desktop {
                return Some(result);
            }
            let path = item.path.text()?;
            if tab.role != Role::None as i32 {
                if !has(&tab.dismissed, path) {
                    result.dismiss = i;
                }
                return Some(result);
            }
            if action == Action::RemoveItem {
                return Some(result);
            }
            path
        };
        let rows = tabs.iter().map(|c| {
            (
                Role::from_int(c.role).unwrap_or(Role::None),
                has(&c.dismissed, path),
            )
        });
        if let Some(dest) = desktop::dismiss_target(
            self.model.manual,
            self.model.enabled,
            has(&self.model.ignored, path),
            rows,
        ) {
            result.dismiss = dest;
        }
        Some(result)
    }
    fn send(&self, state: &State, selected: &str) -> bool {
        let fresh = &state.new_entries;
        let ignored = texts(&fresh.ignored);
        let storage: Vec<_> = state
            .collections
            .iter()
            .map(|c| {
                (
                    c.items.iter().map(Row::borrow).collect::<Vec<_>>(),
                    texts(&c.dismissed),
                )
            })
            .collect();
        let tabs: Vec<_> = state
            .collections
            .iter()
            .zip(&storage)
            .map(|(c, (items, dismissed))| Tab::borrow(c, items, dismissed))
            .collect();
        let model = Model {
            tabs: View::new(&tabs),
            inbox: bytes(&fresh.collection),
            ignored: View::new(&ignored),
            manual: state.manual_only,
            apps_retired: state.retired_desktop.contains(&Role::Applications),
            files_retired: state.retired_desktop.contains(&Role::Files),
            enabled: fresh.enabled,
            seeded: fresh.seeded,
            merged: fresh.default_tabs_merged,
            replacement: fresh.replacement_collection,
        };
        (self.emit)(self.context, &model, bytes(selected))
    }
    fn run(&self, action: Action) -> Option<Reply> {
        use Action::*;
        let key = |s: &str| {
            self.key
                .and_then(|f| f(self.context, bytes(s)).string())
                .unwrap_or_default()
        };
        if self.key.is_none()
            && matches!(
                action,
                Validate | Decode | Load | Save | Add | MoveItems | Scan | Recycled
            )
        {
            return None;
        }
        if matches!(action, RemoveItem | RemoveFrom | Dismiss) {
            return self.removal(action);
        }
        let mut result = Reply::status(Change::Changed);
        let mut state = match action {
            Default => State::default(),
            Desktop => State::desktop(),
            Decode => store::decode(self.id.slice(), &key)?,
            Load => {
                let (load, s) =
                    store::load(&mut Files(self.context, self.file?), self.id.text()?, &key);
                result.load = load;
                s
            }
            _ => self.model.read()?,
        };
        let id = self.id.text()?;
        let arg = self.arg.text()?;
        let mut selected = self.selected.string()?;
        let bounds: Bounds = self.bounds.into();
        result.status = match action {
            Default | Desktop | Decode | Load => Change::Changed,
            Validate => return Some(Reply::status(state.valid(&key).into())),
            Encode => {
                let out = store::encode(&state)?;
                return Some(Reply::status(
                    (self.emit)(self.context, std::ptr::null(), View::new(&out)).into(),
                ));
            }
            Save => {
                return Some(Reply::status(
                    store::save(&mut Files(self.context, self.file?), id, &state, &key).into(),
                ));
            }
            Create => state.create(id, arg, self.positioned.then_some(bounds)),
            Remove | DeleteTab => state.delete(id, action == DeleteTab),
            Merge => state.merge(id, arg),
            Detach => state.detach(id, bounds),
            MoveTab => state.move_tab(id, self.index),
            SyncGroups => {
                state.sync_groups();
                Change::Changed
            }
            Custom => {
                state.custom_windows();
                Change::Changed
            }
            Prune => state.prune(),
            MergeDrop => state.merge_drop(id, arg, self.index != 0),
            MoveSlot => state.move_slot(id, self.index, &mut selected),
            DetachDrop => state.detach_drop(id, bounds, self.parameter),
            CloseWindow => state.close_window(id),
            Setting => state.setting(id, self.index, self.parameter, bounds),
            Shown => {
                result.count = state.shown(id).unwrap_or(usize::MAX);
                return Some(result);
            }
            Instance => {
                let (host, tab) = state.instances().nth(self.index)?;
                result.count = host;
                result.dismiss = tab;
                result.activate = state.active(host) != tab;
                return Some(result);
            }
            Snapshot => {
                // SAFETY: the host borrows page inputs synchronously with the metadata.
                let p = unsafe { self.page.as_ref() }?;
                let live: Vec<_> = p
                    .live
                    .slice()
                    .iter()
                    .map(|v| Some((v.id.text()?, v.material, v.transparent)))
                    .collect::<Option<_>>()?;
                let status = state.page(windows::Page {
                    selected: id,
                    error: arg,
                    counts: p.counts.slice(),
                    live: &live,
                    load: p.load,
                    applied: p.applied,
                    saved: p.saved,
                })?;
                return (self.emit)(self.context, std::ptr::null(), bytes(&status))
                    .then_some(result);
            }
            Message => {
                let (op, value) = match windows::message(id) {
                    Ok(None) => return Some(Reply::status(Change::Unchanged)),
                    Err(()) => return None,
                    Ok(Some(command)) => command,
                };
                if op != 0 && state.archived(&state.collections[state.find(&value)?]) {
                    return None;
                }
                result.count = op;
                return (self.emit)(self.context, std::ptr::null(), bytes(&value))
                    .then_some(result);
            }
            Recycled => {
                let removed: HashSet<_> = self.ids.strings()?.into_iter().map(key).collect();
                for c in &mut state.collections {
                    c.items.retain(|item| !removed.contains(&key(&item.path)));
                }
                Change::Changed
            }
            Runtime => {
                if self.plan.is_null() || state.collections.len() > MAX_STORED {
                    return None;
                }
                let enabled = state
                    .find(DEFAULT)
                    .is_some_and(|i| state.collections[i].enabled)
                    && state.has_visible();
                let mut plan = WindowPlan {
                    enabled,
                    steps: [WindowStep::Retire; MAX_STORED],
                };
                for (step, c) in plan.steps.iter_mut().zip(&state.collections) {
                    if c.parent.is_empty() {
                        *step = if enabled && !state.archived(c) && c.visible() {
                            WindowStep::Show
                        } else {
                            WindowStep::Stop
                        };
                    }
                }
                // SAFETY: the host provides a separate writable descriptor for runtime planning.
                unsafe {
                    self.plan.write(plan);
                }
                return Some(result);
            }
            Edit => state.edit_window(self.operation, id, arg, bounds, &mut selected),
            Add => state.collections.first_mut()?.add(
                self.batch
                    .slice()
                    .iter()
                    .map(Row::item)
                    .collect::<Option<_>>()?,
                &key,
            ),
            RemoveItem | RemoveFrom | Dismiss => return None,
            MoveItems => state.move_items(id, arg, &self.ids.strings()?, &key),
            Rename => state.collections.first_mut()?.rename(id),
            Reset => state.collections.first_mut()?.reset(),
            Ensure | Restore => state.ensure_desktop(action == Restore).into(),
            Scan => {
                let entries = self
                    .batch
                    .slice()
                    .iter()
                    .filter_map(|r| {
                        Some(desktop::Entry {
                            item: r.item()?,
                            application: r.application,
                        })
                    })
                    .collect();
                let scan = state.sync_desktop(self.complete, entries, &key, id);
                result.limited = scan.limited;
                scan.changed.into()
            }
            FirstWindow | HasVisible | WindowCount | CategoryCount => {
                result.count = match action {
                    FirstWindow => state.first_window().unwrap_or(usize::MAX),
                    HasVisible => usize::from(state.has_visible()),
                    WindowCount => state.window_count(),
                    _ => state.category_count(),
                };
                return Some(result);
            }
        };
        if result.status == Change::Changed && !self.send(&state, &selected) {
            return None;
        }
        Some(result)
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_organizer_run(action: Action, request: &Request) -> Reply {
    request
        .run(action)
        .unwrap_or_else(|| Reply::status(Change::Invalid))
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_id(id: Text) -> bool {
    id.text().is_some_and(valid_id)
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_bounds(p: Position) -> bool {
    Bounds::from(p).valid()
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_text(
    op: i32,
    input: Text,
    kind: i32,
    ctx: *mut c_void,
    write: extern "C" fn(*mut c_void, Text) -> bool,
) -> bool {
    let Some(s) = input.text() else {
        return false;
    };
    match op {
        0 => normalize(s).is_some_and(|v| write(ctx, bytes(&v))),
        1 => title(s).is_some_and(|v| write(ctx, bytes(&v))),
        2 => write(
            ctx,
            bytes(display(s, Kind::from_int(kind).unwrap_or(Kind::File))),
        ),
        _ => false,
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_activate(
    host: Text,
    parent: Text,
    active: Text,
    tab: Text,
    owner: Text,
    next: &mut Text,
) -> Change {
    let (Some(host), Some(parent), Some(active), Some(tab), Some(owner)) = (
        host.text(),
        parent.text(),
        active.text(),
        tab.text(),
        owner.text(),
    ) else {
        return Change::Invalid;
    };
    match groups::activation(host, parent, active, tab, owner) {
        Ok(value) => {
            *next = bytes(value);
            Change::Changed
        }
        Err(status) => status,
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_visible(id: Text, parent: Text, hidden: bool, enabled: bool) -> bool {
    groups::visible(
        id.text().unwrap_or(""),
        parent.text().unwrap_or(""),
        hidden,
        enabled,
    )
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_archived(manual: bool, inbox: Text, id: Text, role: i32) -> bool {
    groups::archived(
        manual,
        inbox.text().unwrap_or(""),
        id.text().unwrap_or(""),
        Role::from_int(role).unwrap_or(Role::None),
    )
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_terms(query: Text) -> bool {
    query.len <= MAX_TEXT && query.text().is_some_and(|s| terms(s).next().is_some())
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_search(
    query: Text,
    names: View<Text>,
    ctx: *mut c_void,
    key: Normalize,
    out: *mut usize,
) -> usize {
    let Some(query) = query.text().filter(|s| s.len() <= MAX_TEXT) else {
        return 0;
    };
    let words: Vec<_> = terms(query).collect();
    if words.is_empty() {
        // Every name matches. Avoid a normalization roundtrip per entry.
        for i in 0..names.len {
            // SAFETY: the host reserves one result slot per name.
            unsafe { out.add(i).write(i) };
        }
        return names.len;
    }
    let mut count = 0;
    for (i, &name) in names.slice().iter().enumerate() {
        let value = key(ctx, name);
        if value
            .text()
            .is_some_and(|s| words.iter().all(|word| s.contains(word)))
        {
            // SAFETY: host allocated one output index per name.
            unsafe {
                out.add(count).write(i);
            }
            count += 1;
        }
    }
    count
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_reorder(
    items: View<Text>,
    order: View<Text>,
    out: *mut usize,
) -> Change {
    if items.len != order.len {
        return Change::Invalid;
    }
    let (Some(ids), Some(order)) = (items.strings(), order.strings()) else {
        return Change::Invalid;
    };
    let Some(slots) = permutation(ids.iter().copied(), &order) else {
        return Change::Invalid;
    };
    if ids == order {
        return Change::Unchanged;
    }
    // SAFETY: host allocated one output index per item; a changed order is nonempty.
    unsafe {
        std::ptr::copy_nonoverlapping(slots.as_ptr(), out, slots.len());
    }
    Change::Changed
}

#[cfg(test)]
#[test]
fn synthetic_search_skips_empty_terms_and_normalizes_each_name_once() {
    extern "C" fn identity(ctx: *mut c_void, name: Text) -> Text {
        // SAFETY: the counter is a live local through the synchronous call.
        unsafe { *ctx.cast::<usize>() += 1 };
        name
    }
    let names: Vec<_> = (0..4096)
        .map(|i| format!("{} report {i}", if i % 4 == 0 { "blue" } else { "red" }))
        .collect();
    let names_view = texts(&names);
    let mut slots = vec![usize::MAX; names.len()];
    for (query, expected, calls) in [("  ", 4096, 0), ("blue report", 1024, 4096)] {
        let mut samples = vec![];
        for i in 0..72 {
            let mut actual = 0usize;
            let start = std::time::Instant::now();
            let count = lens_organizer_search(
                bytes(query),
                View::new(&names_view),
                std::ptr::from_mut(&mut actual).cast(),
                identity,
                slots.as_mut_ptr(),
            );
            let elapsed = start.elapsed();
            if i >= 8 {
                samples.push(elapsed.as_nanos());
            }
            assert_eq!((count, actual), (expected, calls));
            assert_eq!(slots[count - 1], if calls == 0 { 4095 } else { 4092 });
        }
        samples.sort_unstable();
        eprintln!(
            "4096 synthetic pre-normalized names, {calls} key calls, {expected} hits, 64 samples after 8 warmups, median {} ns, p95 {} ns",
            samples[31], samples[60]
        );
    }
}

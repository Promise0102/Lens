//! UI-thread notes session. The document and file adapter work without a window host.
//! No UI callback runs while a mutable borrow of the model or saves is live.
mod model;
mod protocol;

use super::*;
use crate::widgets::{
    paint::Wide,
    settings::{Limits, Window},
    wire::Ptr,
};
use model::{Item, Model};
use protocol::{Command, Part, Saves, ascii};
use serde_json::json;
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
};

#[repr(i32)]
enum Operation {
    Open,
    RequestClose,
    Close,
}
#[repr(C)]
#[derive(Default)]
struct Status {
    running: bool,
    page: bool,
}
// Only the preview and the fake-window fixture supply this static table.
// The per-session context belongs to Host and is never stored in Views.
#[repr(C)]
struct Views {
    cursor: extern "C" fn(&mut i32, &mut i32),
    status: extern "C" fn(Ptr) -> Status,
    window: extern "C" fn(Ptr, Text, Operation, Option<&Window>, bool) -> bool,
    post: extern "C" fn(Ptr, Text, Text),
    material: extern "C" fn(Ptr, Text, bool, bool) -> bool,
}
#[repr(C)]
struct Host {
    ctx: Ptr,
    files: Files,
    now: extern "C" fn(Ptr) -> i64,
    load_widget: extern "C" fn(Ptr, &mut Window),
    save_widget: extern "C" fn(Ptr, &Window) -> bool,
    notify: extern "C" fn(Ptr, Text),
    mirror: extern "C" fn(Ptr),
    views: Option<&'static Views>,
}
#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(std::mem::size_of::<Views>() == 40);
    assert!(std::mem::size_of::<Host>() == 104);
};
struct Session {
    host: Host,
    limits: Limits,
    path: String,
    document: RefCell<Model>,
    prefs: Cell<Window>,
    pending: RefCell<Saves>,
    // A preserved host can close without removing the saved placement.
    desktops: RefCell<BTreeMap<String, bool>>,
    load: Cell<Option<LoadStatus>>,
    restored_ok: Cell<bool>,
    stopped: Cell<bool>,
    applying: Cell<bool>,
    error: Cell<&'static str>,
    counter: Cell<u32>,
}

impl Session {
    fn busy(&self) -> bool {
        self.stopped.get() || self.applying.get()
    }
    fn window(&self, id: &str, op: Operation, config: Option<&Window>, edit: bool) -> bool {
        self.host
            .views
            .is_some_and(|v| (v.window)(self.host.ctx, Text::new(id), op, config, edit))
    }
    fn open(&self) -> bool {
        !self.stopped.get() && self.window("", Operation::Open, None, false)
    }
    fn snapshot(&self) -> String {
        self.state("snapshot", "", false)
    }
    fn notify(&self) {
        if !self.busy() {
            (self.host.notify)(self.host.ctx, Text::new(&self.snapshot()));
        }
    }
    fn ids(&self) -> Vec<String> {
        self.desktops.borrow().keys().cloned().collect()
    }
    fn broadcast(&self, source: &str, changed: Option<&Item>) {
        let Some(views) = self.host.views else {
            self.notify();
            return;
        };
        let snapshot = self.snapshot();
        let update = changed.map(|note| note.message("notes-update"));
        let post = |id: &str, message: &str| {
            (views.post)(self.host.ctx, Text::new(id), Text::new(message))
        };
        if source != "manager" {
            post("", &snapshot);
            if let Some(message) = &update {
                post("", message);
            }
        }
        for id in self.ids() {
            if source == id {
                continue;
            }
            post(&id, &snapshot);
            if let Some(message) = &update
                && changed.is_some_and(|note| note.id == id)
            {
                post(&id, message);
            }
        }
        self.notify();
    }
    fn runtime(&self, prefs: Window, edit: &str) -> bool {
        // Window absence must not change persisted pinning, positions or the
        // enabled flag during restore, even when the old widget was visible.
        if self.host.views.is_none() {
            return true;
        }
        let visible = prefs.enabled;
        for id in self.ids() {
            let placed = self
                .document
                .borrow()
                .desktop
                .iter()
                .any(|(key, _)| key == &id);
            if !placed || !visible {
                self.desktops.borrow_mut().insert(id.clone(), true);
                let deleted = !placed && self.document.borrow().find(&id).is_none();
                self.window(
                    &id,
                    if deleted {
                        Operation::Close
                    } else {
                        Operation::RequestClose
                    },
                    None,
                    false,
                );
            }
        }
        if !visible {
            return true;
        }
        let layout = self.document.borrow().desktop.clone();
        let mut ok = true;
        for (id, window) in layout {
            self.desktops.borrow_mut().insert(id.clone(), false);
            ok &= self.window(&id, Operation::Open, Some(&window), id == edit);
        }
        ok
    }
    fn restore(&self, files: &mut Files) -> bool {
        if self.stopped.get() {
            return false;
        }
        if self.load.get().is_some() {
            return self.restored_ok.get();
        }
        self.load.set(Some(LoadStatus::Fresh));
        let (mut doc, status) = Model::read(files, &self.path, self.limits)
            .unwrap_or_else(|| (Model::default(), LoadStatus::Failed));
        self.load.set(Some(status));
        if status == LoadStatus::Failed {
            self.error.set("load");
        }
        let mut prefs = Window::defaults(self.limits);
        (self.host.load_widget)(self.host.ctx, &mut prefs);
        self.prefs.set(prefs);
        if !doc.known && status != LoadStatus::Failed {
            if prefs.enabled
                && let Some(shown) = doc.shown()
            {
                doc.desktop.push((shown.to_owned(), prefs));
            }
            doc.known = true;
        }
        self.replace(doc);
        self.applying.set(true);
        let ok = self.runtime(prefs, "");
        self.applying.set(false);
        if !ok {
            for id in self.ids() {
                self.window(&id, Operation::Close, None, false);
            }
            if self.error.get().is_empty() {
                self.error.set("runtime");
            }
        }
        self.restored_ok.set(status != LoadStatus::Failed && ok);
        self.restored_ok.get()
    }
    fn apply(&self, enabled: bool, edit: &str) -> bool {
        if self.busy() || self.load.get().is_none() {
            return false;
        }
        self.applying.set(true);
        let previous = self.prefs.get();
        let next = Window {
            enabled,
            ..previous
        };
        let mut ok = next.valid(self.limits) && self.runtime(next, edit);
        if ok && !(self.host.save_widget)(self.host.ctx, &next) {
            self.error.set("save");
            ok = false;
        }
        if ok {
            self.prefs.set(next);
            if matches!(self.error.get(), "runtime" | "save") {
                self.error.set("");
            }
        } else {
            self.runtime(previous, edit);
            if self.error.get().is_empty() {
                self.error.set("runtime");
            }
        }
        self.applying.set(false);
        ok
    }
    fn replace(&self, doc: Model) {
        self.document.replace(doc);
        (self.host.mirror)(self.host.ctx);
    }
    fn commit(&self, mut doc: Model) -> bool {
        if self.load.get() == Some(LoadStatus::Failed) {
            self.error.set("load");
            return false;
        }
        doc.notes
            .sort_by_key(|note| std::cmp::Reverse(note.updated));
        if !doc.encode(self.limits).is_some_and(|s| {
            s.len() <= MAX_BYTES && self.host.files.replace(&self.path, &s).is_ok()
        }) {
            self.error.set("save");
            return false;
        }
        self.replace(doc);
        if matches!(
            self.error.get(),
            "save" | "limit" | "not-found" | "conflict" | "invalid"
        ) {
            self.error.set("");
        }
        true
    }
    fn now(&self) -> i64 {
        (self.host.now)(self.host.ctx)
    }
    fn failed(&self, error: &'static str, id: &str) -> String {
        self.error.set(error);
        self.state(
            if error == "conflict" {
                "saved"
            } else {
                "applied"
            },
            id,
            false,
        )
    }
    fn create(&self, desktop: bool, reply: &impl Fn(&str)) -> String {
        let mut doc = self.document.borrow().clone();
        if doc.notes.len() >= MAX_NOTES {
            return self.failed("limit", "");
        }
        let id = loop {
            self.counter.set(self.counter.get().wrapping_add(1));
            let id = format!("n-{:x}-{:x}", self.now() as u64, self.counter.get());
            if doc.find(&id).is_none() {
                break id;
            }
        };
        let now = self.now();
        let note = Rc::new(Item {
            id: id.clone(),
            title: String::new(),
            body: String::new(),
            created: now,
            updated: now,
            summary: Default::default(),
        });
        doc.notes.push(note.clone());
        if desktop {
            let (mut x, mut y) = (0, 0);
            if let Some(views) = self.host.views {
                (views.cursor)(&mut x, &mut y);
            }
            doc.pin(
                &id,
                Some(Window {
                    placed: true,
                    x: x.wrapping_add(24),
                    y: y.wrapping_add(24),
                    ..Window::defaults(self.limits)
                }),
            );
        }
        let ok = self.commit(doc);
        if ok {
            if desktop {
                self.apply(true, &id);
            }
        }
        let result = self.state("applied", if ok { &id } else { "" }, ok);
        if ok {
            reply(&note.message("notes-note"));
        }
        result
    }
    fn enable(&self, enabled: bool, reply: &impl Fn(&str)) -> String {
        if enabled && self.document.borrow().desktop.is_empty() {
            let mut doc = self.document.borrow().clone();
            let Some(id) = doc.shown().map(str::to_owned) else {
                return self.create(true, reply);
            };
            doc.pin(&id, Some(self.prefs.get()));
            if !self.commit(doc) {
                return self.state("applied", "", false);
            }
        }
        if !enabled {
            self.window("", Operation::RequestClose, None, false);
        }
        self.state("applied", "", self.apply(enabled, ""))
    }
    fn save(&self, source: &str, part: Part, changed: &mut Option<Rc<Item>>) -> String {
        let id = part.id.clone();
        let index = part.index;
        if self.document.borrow().find(&id).is_none() {
            return self.failed("not-found", &id);
        }
        let pending = self.pending.borrow_mut().push(source, part);
        let save = match pending {
            Ok(Some(save)) => save,
            Ok(None) => {
                return ascii(json!({"version":1,"type":"notes-chunk","id":id,"index":index}));
            }
            Err(error) => return self.failed(error, &id),
        };
        let mut doc = self.document.borrow().clone();
        let Some(old) = doc.notes.iter_mut().find(|note| note.id == id) else {
            return self.failed("not-found", &id);
        };
        if save.base.is_some_and(|base| base != old.updated) {
            return self.failed("conflict", &id);
        }
        let mut next = Item {
            id: id.clone(),
            title: save.title,
            body: save.body,
            created: old.created,
            updated: old.updated,
            summary: Default::default(),
        };
        if !lens_note_valid(&next.row()) {
            return self.failed(
                if next.title.len() > MAX_TITLE {
                    "limit"
                } else {
                    "invalid"
                },
                &id,
            );
        }
        if matches!(self.error.get(), "conflict" | "invalid") {
            self.error.set("");
        }
        let mut ok = true;
        if old.title != next.title || old.body != next.body {
            next.updated = self.now().max(old.updated.saturating_add(1));
            *old = Rc::new(next);
            ok = self.commit(doc);
        }
        if ok {
            *changed = self.document.borrow().find(&id).cloned();
        }
        self.state("saved", &id, ok)
    }
    fn handle(&self, source: &str, command: Command, reply: impl Fn(&str)) {
        let mut changed = None;
        let result = if self.stopped.get() || self.load.get().is_none() {
            self.snapshot()
        } else {
            match command {
                Command::Snapshot => self.snapshot(),
                Command::Open(id) => match self.document.borrow().find(&id) {
                    Some(note) => note.message("notes-note"),
                    None => self.failed("not-found", ""),
                },
                Command::Create(desktop) => self.create(desktop, &reply),
                Command::OpenWindow => self.state("applied", "", self.open()),
                Command::Enable(enabled) => self.enable(enabled, &reply),
                Command::Save(part) => self.save(source, part, &mut changed),
                Command::Delete(id) => {
                    let mut doc = self.document.borrow().clone();
                    let count = doc.notes.len();
                    doc.notes.retain(|note| note.id != id);
                    doc.desktop.retain(|(key, _)| key != &id);
                    if doc.pin == id {
                        doc.pin.clear();
                    }
                    let ok = count != doc.notes.len() && self.commit(doc);
                    if ok {
                        self.runtime(self.prefs.get(), "");
                    }
                    self.state("applied", "", ok)
                }
                Command::Pin(id, value) => {
                    let mut doc = self.document.borrow().clone();
                    if doc.find(&id).is_none() {
                        self.failed("not-found", "")
                    } else {
                        doc.pin(&id, value.then_some(self.prefs.get()));
                        let enabled = !doc.desktop.is_empty();
                        let ok = self.commit(doc);
                        if ok {
                            self.apply(enabled, "");
                        }
                        self.state("applied", "", ok)
                    }
                }
            }
        };
        reply(&result);
        self.broadcast(source, changed.as_deref());
    }
    fn update(&self, id: &str, prefs: Window) {
        if self.busy() || !prefs.valid(self.limits) {
            return;
        }
        let mut doc = self.document.borrow().clone();
        let Some((_, item)) = doc.desktop.iter_mut().find(|(key, _)| key == id) else {
            return;
        };
        *item = prefs;
        if self.commit(doc) {
            self.runtime(self.prefs.get(), "");
        }
        self.broadcast("", None);
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_notes_session_new(
    mut host: Host,
    path: Text,
    limits: Limits,
    verification: bool,
) -> *mut Session {
    if verification {
        host.views = None;
    }
    Box::into_raw(Box::new(Session {
        host,
        path: path.read().unwrap_or_default().into(),
        limits,
        document: RefCell::default(),
        prefs: Cell::new(Window::defaults(limits)),
        pending: RefCell::default(),
        desktops: RefCell::default(),
        load: Cell::new(None),
        restored_ok: Cell::new(false),
        stopped: Cell::new(false),
        applying: Cell::new(false),
        error: Cell::new(""),
        counter: Cell::new(0),
    }))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_notes_session_drop(state: *mut Session) {
    // SAFETY: only the owner of the handle returned by session_new calls this,
    // once, after detaching all page callbacks.
    unsafe {
        drop(Box::from_raw(state));
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_notes_restore(s: &Session, files: &mut Files) -> bool {
    s.restore(files)
}
#[unsafe(no_mangle)]
extern "C" fn lens_notes_state(s: &Session, ctx: Ptr, send: Output) {
    send(ctx, Text::new(&s.snapshot()));
}
#[unsafe(no_mangle)]
extern "C" fn lens_notes_open(s: &Session) -> bool {
    s.open()
}
#[unsafe(no_mangle)]
extern "C" fn lens_notes_dispatch(
    s: &Session,
    source: Text,
    input: Wide,
    ctx: Ptr,
    send: Output,
) -> bool {
    let Some(command) = Command::parse(input.units()) else {
        return false;
    };
    s.handle(source.prefix(), command, |message| {
        send(ctx, Text::new(message));
    });
    true
}
#[unsafe(no_mangle)]
extern "C" fn lens_notes_closed(s: &Session, key: Text) {
    if s.busy() {
        return;
    }
    let id = key.prefix();
    if id.is_empty() {
        s.notify();
        return;
    }
    let Some(preserve) = s.desktops.borrow().get(id).copied() else {
        return;
    };
    if !preserve {
        let mut doc = s.document.borrow().clone();
        doc.pin(id, None);
        s.commit(doc);
        if s.document.borrow().desktop.is_empty() {
            s.apply(false, "");
        }
    }
    s.broadcast("", None);
}
#[unsafe(no_mangle)]
extern "C" fn lens_notes_bounds(s: &Session, key: Text, prefs: &Window) {
    s.update(key.prefix(), *prefs);
}
#[unsafe(no_mangle)]
extern "C" fn lens_notes_menu(s: &Session, key: Text, command: u32, bounds: &Window) {
    let id = key.prefix();
    if s.busy() || !s.desktops.borrow().contains_key(id) {
        return;
    }
    let mut prefs = *bounds;
    match command {
        1 => {
            s.window(id, Operation::RequestClose, None, false);
            return;
        }
        11 => {
            s.open();
            return;
        }
        3 => {
            if s.load.get().is_some() {
                s.create(true, &|_| {});
            }
            s.broadcast("", None);
            return;
        }
        8 | 9 | 1461 => {
            prefs.frosted = command == 9;
            prefs.acrylic = command == 1461;
            if s.host
                .views
                .is_some_and(|v| (v.material)(s.host.ctx, key, prefs.frosted, prefs.acrylic))
            {
                return;
            }
        }
        12 => prefs.locked = !prefs.locked,
        10 => {
            prefs = Window {
                enabled: true,
                placed: true,
                x: prefs.x,
                y: prefs.y,
                ..Window::defaults(s.limits)
            }
        }
        _ => return,
    }
    s.update(id, prefs);
}
#[unsafe(no_mangle)]
extern "C" fn lens_notes_material(s: &Session, key: Text, frosted: bool, acrylic: bool) -> bool {
    if s.busy() || s.load.get().is_none() {
        return false;
    }
    let id = key.prefix();
    // Consent can outlive a move or lock change. Replay the material only.
    let Some((_, prefs)) = s
        .document
        .borrow()
        .desktop
        .iter()
        .find(|(k, _)| k == id)
        .cloned()
    else {
        return false;
    };
    s.update(
        id,
        Window {
            frosted,
            acrylic,
            ..prefs
        },
    );
    true
}
#[unsafe(no_mangle)]
extern "C" fn lens_notes_shutdown(s: &Session) {
    if s.stopped.replace(true) {
        return;
    }
    s.window("", Operation::Close, None, false);
    for id in s.ids() {
        s.window(&id, Operation::Close, None, false);
    }
}

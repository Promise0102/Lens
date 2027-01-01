use super::*;
use crate::widgets::settings::WindowFile;

pub(super) struct Item {
    pub id: String,
    pub title: String,
    pub body: String,
    pub created: i64,
    pub updated: i64,
    pub summary: std::cell::OnceCell<Value>,
}
impl Item {
    pub fn row(&self) -> Note {
        Note {
            id: Text::new(&self.id),
            title: Text::new(&self.title),
            body: Text::new(&self.body),
            created: self.created,
            updated: self.updated,
        }
    }
}

// Candidates share unedited bodies. WebView creation can re-enter the session,
// so no document borrow survives a window call.
#[derive(Clone, Default)]
pub(super) struct Model {
    pub notes: Vec<Rc<Item>>,
    pub pin: String,
    pub desktop: Vec<(String, Window)>,
    pub known: bool,
}
impl Model {
    pub fn find(&self, id: &str) -> Option<&Rc<Item>> {
        self.notes.iter().find(|n| n.id == id)
    }
    pub fn shown(&self) -> Option<&str> {
        self.find(&self.pin)
            .or_else(|| self.notes.first())
            .map(|n| n.id.as_str())
    }
    pub fn pin(&mut self, id: &str, window: Option<Window>) {
        self.known = true;
        self.desktop.retain(|(key, _)| key != id);
        if let Some(window) = window {
            self.desktop.push((
                id.to_owned(),
                Window {
                    enabled: true,
                    ..window
                },
            ));
        }
        self.pin = self
            .desktop
            .last()
            .map(|(key, _)| key.clone())
            .unwrap_or_default();
    }
    pub fn read(files: &mut Files, path: &str, limits: Limits) -> Option<(Self, LoadStatus)> {
        if path.is_empty() {
            return None;
        }
        if !files.exists(path)? {
            return Some((Self::default(), LoadStatus::Fresh));
        }
        let bytes = files.read(path, MAX_BYTES)?;
        let root = Text {
            data: bytes.as_ptr(),
            len: bytes.len(),
        }
        .json()?;
        let mut model = Self::default();
        model.known = load(
            &root,
            |note, pinned| {
                let id = note.id.prefix().to_owned();
                if pinned {
                    model.pin = id.clone();
                }
                model.notes.push(Rc::new(Item {
                    id,
                    title: note.title.prefix().to_owned(),
                    body: note.body.prefix().to_owned(),
                    created: note.created,
                    updated: note.updated,
                    summary: Default::default(),
                }));
                true
            },
            |id, value| {
                let Some(window) = serde_json::from_value::<WindowFile>(value.clone())
                    .ok()
                    .and_then(WindowFile::unpack)
                    .filter(|w| w.valid(limits))
                else {
                    return false;
                };
                model.desktop.push((id.into(), window));
                true
            },
        )?;
        Some((model, LoadStatus::Loaded))
    }
    pub fn encode(&self, limits: Limits) -> Option<String> {
        let mut desktop = Vec::with_capacity(self.desktop.len());
        for (id, window) in &self.desktop {
            if !window.valid(limits) {
                return None;
            }
            desktop.push(Placement {
                id,
                preferences: serde_json::to_value(WindowFile::from(window)).ok()?,
            });
        }
        let notes = self
            .notes
            .iter()
            .map(|item| Entry {
                id: &item.id,
                title: &item.title,
                body: &item.body,
                created_at: item.created,
                updated_at: item.updated,
            })
            .collect();
        serde_json::to_string(&Document {
            notes,
            desktop_notes: self.known.then_some(desktop),
            pinned_id: &self.pin,
            version: 1,
        })
        .ok()
    }
}

#[repr(C)]
struct Position {
    id: Text,
    window: Window,
}
type Snapshot = extern "C" fn(Ptr, Slice<Note>, Text, Slice<Position>, bool);

#[unsafe(no_mangle)]
extern "C" fn lens_notes_snapshot(s: &Session, ctx: Ptr, copy: Snapshot) {
    let model = s.document.borrow();
    let rows = model
        .notes
        .iter()
        .map(|item| item.row())
        .collect::<Vec<_>>();
    let positions = model
        .desktop
        .iter()
        .map(|(id, window)| Position {
            id: Text::new(id),
            window: *window,
        })
        .collect::<Vec<_>>();
    copy(
        ctx,
        Slice::new(&rows),
        Text::new(&model.pin),
        Slice::new(&positions),
        model.known,
    );
}

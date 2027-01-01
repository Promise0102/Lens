//! Typed business controller for the almanac and performance panels. Keep the
//! original transactional apply and rollback rules without the C++ round trip.
use super::*;
use crate::widgets::performance as perf;
use std::cell::Cell;

#[repr(transparent)]
pub struct Store(Files);
#[repr(transparent)]
pub struct PathArg(Str);
#[repr(transparent)]
pub struct Reply(Writer);
impl Reply {
    pub fn send(self, text: &[u16]) {
        self.0.send_units(text);
    }
}
pub use crate::widgets::paint::Look;
const DEFAULT: Look = Look {
    style: 1,
    color: 0xffffff,
    alpha: 255,
};
pub trait Surface {
    fn run(&self, w: Window) -> bool;
    fn preferred(&self) -> Window;
    fn failed(&self) -> bool;
    fn repaint(&self);
}
pub struct Model {
    path: String,
    store: Store,
    prefs: Cell<Window>,
    load: Cell<i32>,
    limits: Limits,
    error: Cell<&'static str>,
    page: Page,
    look: Cell<Look>,
    look_path: Option<String>,
}
struct Change<'a, S> {
    model: &'a Model,
    ui: &'a S,
}
impl<S: Surface> Transaction for Change<'_, S> {
    fn run(&self, p: &Window, _: bool) -> bool {
        self.ui.run(*p)
    }
    fn save(&self, p: &Window) -> bool {
        lens_widget_save(
            &self.model.store.0,
            Str::new(&self.model.path),
            p,
            self.model.limits,
        )
    }
    fn bounds(&self, p: &mut Window) {
        *p = self.ui.preferred();
    }
    fn layer(&self) -> bool {
        self.ui.failed()
    }
}
impl Model {
    pub fn new(performance: bool, path: PathArg, store: Store, limits: Limits) -> Self {
        let mut prefs = Window::defaults(limits);
        let load = lens_widget_load(&store.0, path.0, &mut prefs, limits);
        let path = path.0.owned().unwrap_or_default();
        let mut look = DEFAULT;
        let look_path = performance.then(|| {
            perf::unify(&mut prefs);
            let name = if path.is_empty() {
                String::new()
            } else {
                format!("{path}.look")
            };
            perf::load(&store.0, Str::new(&name), &mut look);
            name
        });
        let kind = if performance {
            "performance"
        } else {
            "almanac"
        };
        Self {
            path,
            store,
            prefs: Cell::new(prefs),
            load: Cell::new(load),
            limits,
            error: Cell::new(""),
            page: Page::new(kind).expect("built-in panel"),
            look: Cell::new(look),
            look_path,
        }
    }
    pub fn window(&self) -> Window {
        self.prefs.get()
    }
    pub fn look(&self) -> Look {
        self.look.get()
    }
    pub fn error(&self, layer: bool) {
        self.error.set(if layer { "layer" } else { "runtime" });
    }
    pub fn material(&self, id: i32) -> i32 {
        self.page.material(id)
    }
    pub fn state(&self, running: bool, status: i32, result: Option<bool>) -> Vec<u16> {
        let p = self.window();
        let performance = self.look_path.is_some();
        let mut extra = Vec::new();
        if performance {
            extra = Writer::receive(|out| {
                perf::extra(&self.look(), out);
                true
            })
            .unwrap_or_default();
        }
        wide(self.error.get(), |error| {
            let f = Fields {
                kind: Str::new(if performance {
                    "performance"
                } else {
                    "almanac"
                }),
                enabled: p.enabled,
                running,
                locked: p.locked,
                material: Str::new(p.material()),
                status,
                load: self.load.get(),
                error,
                width: p.width,
                height: p.height,
                applied: result.is_some(),
                saved: result.unwrap_or_default(),
            };
            Writer::receive(|out| {
                lens_widget_state(
                    &f,
                    Wide {
                        data: extra.as_ptr(),
                        len: extra.len(),
                    },
                    out,
                );
                true
            })
            .unwrap_or_default()
        })
    }
    fn apply(&self, ui: &impl Surface, mut next: Window) -> bool {
        let policy = if self.look_path.is_some() {
            FailurePolicy::Runtime
        } else {
            FailurePolicy::LayerFirst
        };
        let change = Change { model: self, ui };
        match change.transact(&self.window(), &mut next, self.limits, policy) {
            Ok(()) => {
                self.prefs.set(next);
                self.load.set(1);
                self.error.set("");
                true
            }
            Err(e) => {
                self.error.set(e);
                false
            }
        }
    }
    fn save_look(&self, ui: &impl Surface, next: Look) -> bool {
        let Some(path) = &self.look_path else {
            return false;
        };
        if !perf::save(&self.store.0, Str::new(path), &next) {
            self.error.set("save");
            return false;
        }
        self.look.set(next);
        self.error.set("");
        ui.repaint();
        true
    }
    // Switching between strip and square changes two files. Do not leave
    // the new look attached to the old geometry if the second write fails.
    fn apply_appearance(&self, ui: &impl Surface, next: Window, look: Look) -> bool {
        let Some(path) = &self.look_path else {
            return false;
        };
        let write = |value: &Look| perf::save(&self.store.0, Str::new(path), value);
        if !write(&look) {
            self.error.set("save");
            return false;
        }
        let previous = self.look.replace(look);
        let saved = self.apply(ui, next);
        if !saved {
            self.look.set(previous);
            if !write(&previous) {
                self.error.set("rollback");
            }
        }
        ui.repaint();
        saved
    }
    fn style(&self, ui: &impl Surface, style: i32) -> bool {
        let old = self.look();
        if style == old.style {
            return true;
        }
        let look = Look { style, ..old };
        if (style == 3) == (old.style == 3) {
            return self.save_look(ui, look);
        }
        let mut p = self.window();
        lens_widget_fit(&mut p, self.limits, style == 3);
        self.apply_appearance(ui, p, look)
    }
    pub fn color(&self, ui: &impl Surface, rgb: u32, alpha: u8) -> bool {
        self.save_look(
            ui,
            Look {
                color: rgb & 0xffffff,
                alpha: i32::from(alpha),
                ..self.look()
            },
        )
    }
    pub fn menu(&self, ui: &impl Surface, id: u32) -> Option<bool> {
        (self.look_path.is_some() && (1450..1453).contains(&id))
            .then(|| self.style(ui, (id - 1450 + 1) as i32))
    }
    pub fn page(&self, ui: &impl Surface, id: i32) -> Option<bool> {
        let performance = self.look_path.is_some();
        let style = perf::style(id);
        if performance && style != 0 {
            return Some(self.style(ui, style));
        }
        let mut next = self.window();
        let code = self
            .page
            .apply(&mut next, id, self.limits, self.look().style == 3);
        if code == 0 {
            return None;
        }
        if performance && code == 2 {
            let look = Look {
                style: self.look().style,
                ..DEFAULT
            };
            return Some(self.apply_appearance(ui, next, look));
        }
        Some(self.apply(ui, next))
    }
    pub fn native(&self, ui: &impl Surface, id: i32, bounds: &Window) -> Option<bool> {
        let mut next = self.window();
        if !lens_widget_action(id, &mut next, bounds, self.limits, false) {
            return None;
        }
        if self.look_path.is_some() && id == 2 {
            lens_widget_fit(&mut next, self.limits, self.look().style == 3);
        }
        Some(self.apply(ui, next))
    }
}
pub fn midnight(h: u16, m: u16, s: u16, ms: u16) -> u32 {
    lens_widget_midnight(h.into(), m.into(), s.into(), ms.into())
}
pub fn scroll(msg: u32, key: u32, wheel: i32) -> Option<(f32, bool)> {
    let mut delta = 0.;
    let mode = lens_widget_scroll_input(true, msg, key, wheel, 0., &mut delta);
    (mode != 0).then_some((delta, mode == 2))
}

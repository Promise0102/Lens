//! Taskbar ownership and crash recovery. Each call stays on the caller's
//! worker thread. Only the supplied host can read/write settings or Explorer.

use std::ffi::c_void;

mod appearance;
pub mod backing;
mod center;
mod glass;
mod journal;
mod middle;
mod recovery;
mod studio;
pub use studio::acrylic::{Atlas as AcrylicPreview, Settings as AcrylicSettings};
pub mod tray;

const MAX: usize = 32;
const NONE: i32 = 0;
const LOAD: i32 = 1;
const SAVE: i32 = 2;
const RECOVERY: i32 = 17;
const LOADED: i32 = 1;
const FAILED: i32 = 2;
const CLASSIC: i32 = 1;
const FULLY_HIDDEN: i32 = 1;
type Outcome = Result<(), i32>;

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Preferences {
    pub(crate) enabled: bool,
    pub(crate) transparent: bool,
    pub(crate) auto_hide: bool,
    pub(crate) hide_behavior: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Appearance {
    #[serde(rename = "window")]
    hwnd: u64,
    #[serde(rename = "process")]
    pid: u32,
    #[serde(rename = "processCreated")]
    created: u64,
    accent: u32,
    flags: u32,
    color: u32,
    animation: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Visibility {
    original: Appearance,
    extended_style: u32,
    color_key: u32,
    layered_flags: u32,
    alpha: u8,
    visible: bool,
}

trait Target: Copy {
    fn identity(&self) -> (u64, u32, u64);
}
impl Target for Appearance {
    fn identity(&self) -> (u64, u32, u64) {
        (self.hwnd, self.pid, self.created)
    }
}
impl Target for Visibility {
    fn identity(&self) -> (u64, u32, u64) {
        self.original.identity()
    }
}

// The persistent format and both Windows enumeration paths cap each list at 32.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Items<T> {
    count: usize,
    items: [T; MAX],
}

impl<T: Target> Items<T> {
    fn remove(&mut self, index: usize) {
        self.items.copy_within(index + 1..self.count, index);
        self.count -= 1;
    }

    // Preserve the original captured properties, never a later modified view.
    fn reconcile(&mut self, current: &Self) -> bool {
        let mut changed = false;
        let mut i = 0;
        while i < self.count {
            if current.items[..current.count]
                .iter()
                .any(|t| t.identity() == self.items[i].identity())
            {
                i += 1;
            } else {
                self.remove(i);
                changed = true;
            }
        }
        for target in &current.items[..current.count] {
            if !self.items[..self.count]
                .iter()
                .any(|t| t.identity() == target.identity())
            {
                self.items[self.count] = *target;
                self.count += 1;
                changed = true;
            }
        }
        changed
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Journal {
    preferences: Preferences,
    owns_hide: bool,
    original_hide: bool,
    owns_core: bool,
    appearances: Items<Appearance>,
    hidden: Items<Visibility>,
}
impl Journal {
    fn recovery(&self) -> bool {
        self.owns_hide || self.owns_core || self.appearances.count != 0 || self.hidden.count != 0
    }
}

#[repr(C)]
#[derive(Default)]
pub struct State {
    loaded: i32,
    mode: i32,
    error: i32,
    acquired: bool,
    transparency_acquired: bool,
    running: bool,
    initial_recovery: bool,
    started_core: bool,
    initial_core_recovery: bool,
    hide_applied: bool,
    observing: bool,
    yielded: bool,
    demand: bool,
    reveal: bool,
    repaired: bool,
}

#[repr(C)]
pub struct Status {
    pub(crate) preferences: Preferences,
    pub(crate) mode: i32,
    pub(crate) error: i32,
    pub(crate) running: bool,
    pub(crate) recovery: bool,
    pub(crate) taskbars: usize,
    pub(crate) active: bool,
    pub(crate) hide_applied: bool,
    pub(crate) effective_hide: bool,
    pub(crate) fully_hidden: bool,
    pub(crate) demand: bool,
}

type Context = *mut c_void;
#[repr(C)]
pub struct Host {
    context: Context,
    load: extern "C" fn(Context, &mut Journal) -> i32,
    save: extern "C" fn(Context, &Journal) -> bool,
    acquire: extern "C" fn(Context, bool, &mut i32) -> i32,
    release: extern "C" fn(Context),
    read_hide: extern "C" fn(Context, &mut bool) -> i32,
    set_hide: extern "C" fn(Context, bool) -> i32,
    read_visibility: extern "C" fn(Context, &mut Items<Visibility>) -> i32,
    hide: extern "C" fn(Context, &Visibility) -> i32,
    restore_visibility: extern "C" fn(Context, &Visibility) -> bool,
    repair: extern "C" fn(Context),
    read_classic: extern "C" fn(Context, &mut Items<Appearance>) -> i32,
    transparent: extern "C" fn(Context, &Appearance) -> i32,
    restore_appearance: extern "C" fn(Context, &Appearance) -> bool,
    start: extern "C" fn(Context) -> i32,
    reset: extern "C" fn(Context),
    alive: extern "C" fn(Context) -> bool,
    stop: extern "C" fn(Context, bool) -> i32,
}

const _: () = {
    assert!(size_of::<State>() == 24 && size_of::<Preferences>() == 8);
    assert!(size_of::<Appearance>() == 40 && size_of::<Visibility>() == 56);
    #[cfg(target_pointer_width = "64")]
    assert!(size_of::<Journal>() == 3104 && size_of::<Status>() == 40);
};

impl State {
    fn effective(&self, mut p: Preferences) -> Preferences {
        if self.demand || self.reveal {
            if !p.enabled {
                p.enabled = true;
                p.transparent = false;
            }
            p.auto_hide = !self.reveal;
        }
        p
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_taskbar_status(
    s: &State,
    p: Preferences,
    recovery: bool,
    taskbars: usize,
) -> Status {
    let effective = s.effective(p);
    let hide = effective.enabled && effective.auto_hide && !s.yielded;
    Status {
        preferences: p,
        mode: s.mode,
        error: s.error,
        running: s.running,
        recovery: !s.running && recovery,
        taskbars,
        active: effective.enabled,
        hide_applied: s.hide_applied,
        effective_hide: hide,
        fully_hidden: hide && effective.hide_behavior == FULLY_HIDDEN,
        demand: s.demand,
    }
}

struct Controller<'a> {
    state: &'a mut State,
    record: Journal,
    host: &'a Host,
}

impl Controller<'_> {
    fn release(&mut self) {
        (self.host.release)(self.host.context);
        self.state.acquired = false;
        self.state.transparency_acquired = false;
    }
    fn fail(&mut self, error: i32) -> Outcome {
        self.state.error = error;
        self.state.running = false;
        if self.state.acquired && !self.record.recovery() {
            self.release();
        }
        Err(error)
    }
    fn check(&mut self, error: i32) -> Outcome {
        if error == NONE {
            Ok(())
        } else {
            self.fail(error)
        }
    }
    fn acquire(&mut self, transparency: bool) -> Outcome {
        let first = !self.state.acquired;
        let result = (self.host.acquire)(self.host.context, transparency, &mut self.state.mode);
        self.check(result)?;
        self.state.acquired = true;
        self.state.transparency_acquired |= transparency;
        if first {
            // Re-read after winning the process lock. Never overwrite a newer owner's record.
            self.state.loaded = (self.host.load)(self.host.context, &mut self.record);
            if self.state.loaded == FAILED {
                self.release();
                return self.fail(LOAD);
            }
            self.state.initial_recovery = self.record.recovery();
        }
        Ok(())
    }
    fn save(&mut self, next: Journal) -> Outcome {
        if !(self.host.save)(self.host.context, &next) {
            return self.fail(SAVE);
        }
        self.record = next;
        self.state.loaded = LOADED;
        Ok(())
    }
    fn preferences(&mut self, p: Preferences) -> Outcome {
        if self.record.preferences == p {
            return Ok(());
        }
        if !self.state.acquired {
            self.acquire(false)?;
        }
        self.save(Journal {
            preferences: p,
            ..self.record
        })
    }
    fn apply(&mut self, p: Preferences) -> Outcome {
        let old = self.record.preferences;
        if p.enabled != old.enabled
            || p.auto_hide != old.auto_hide
            || p.hide_behavior != old.hide_behavior
        {
            self.state.observing = false;
            self.state.yielded = false;
        }
        if p.enabled && p.transparent && (!old.enabled || !old.transparent || p == old) {
            (self.host.reset)(self.host.context);
        }
        self.preferences(p)?;
        self.tick()
    }
    fn repair_once(&mut self) {
        if !self.state.repaired && self.record.hidden.count == 0 {
            (self.host.repair)(self.host.context);
            self.state.repaired = true;
        }
    }
    fn visibility(&mut self, fully_hidden: bool) -> Outcome {
        let h = self.host;
        if !fully_hidden {
            let mut i = 0;
            while i < self.record.hidden.count {
                if !(h.restore_visibility)(h.context, &self.record.hidden.items[i]) {
                    i += 1;
                    continue;
                }
                let mut next = self.record;
                next.hidden.remove(i);
                self.save(next)?;
            }
            if i != 0 {
                return self.fail(RECOVERY);
            }
            self.repair_once();
            return Ok(());
        }
        let mut windows = Items::default();
        self.check((h.read_visibility)(h.context, &mut windows))?;
        let mut next = self.record;
        if next.hidden.reconcile(&windows) {
            self.save(next)?;
        }
        self.state.repaired = false;
        for i in 0..self.record.hidden.count {
            self.check((h.hide)(h.context, &self.record.hidden.items[i]))?;
        }
        Ok(())
    }

    fn restore_hiding(&mut self) -> Outcome {
        let h = self.host;
        self.state.hide_applied = false;
        self.state.observing = false;
        self.state.yielded = false;
        // Always release global auto-hide even when a secondary display cannot be restored.
        let mut result = self.visibility(false);
        if self.record.owns_hide {
            let mut current = false;
            let mut error = (h.read_hide)(h.context, &mut current);
            if error == NONE && current != self.record.original_hide {
                error = (h.set_hide)(h.context, self.record.original_hide);
            }
            let restored = if error == NONE {
                self.save(Journal {
                    owns_hide: false,
                    ..self.record
                })
            } else {
                Err(error)
            };
            result = result.and(restored);
        }
        result.or_else(|e| self.fail(e))
    }

    fn hiding(&mut self, p: Preferences) -> Outcome {
        self.state.hide_applied = false;
        if !p.auto_hide {
            self.restore_hiding()?;
            self.state.hide_applied = true;
            return Ok(());
        }
        if self.state.yielded {
            return Ok(());
        }
        let h = self.host;
        let mut current = false;
        self.check((h.read_hide)(h.context, &mut current))?;
        if !current && self.state.observing {
            // The user or OS changed a confirmed setting. Hand ownership back.
            if self.record.owns_hide {
                self.save(Journal {
                    owns_hide: false,
                    ..self.record
                })?;
            }
            self.restore_hiding()?;
            self.state.yielded = true;
            return Ok(());
        }
        if !current {
            if !self.record.owns_hide {
                self.save(Journal {
                    owns_hide: true,
                    original_hide: current,
                    ..self.record
                })?;
            }
            self.check((h.set_hide)(h.context, true))?;
        }
        self.state.observing = true;
        self.visibility(p.hide_behavior == FULLY_HIDDEN)?;
        self.state.hide_applied = true;
        Ok(())
    }

    fn restore_owned(&mut self) -> Outcome {
        self.state.running = false;
        self.state.hide_applied = false;
        if !self.record.recovery() {
            if self.state.acquired {
                self.release();
            }
            return Ok(());
        }
        if !self.state.acquired {
            self.acquire(false)?;
        }
        let h = self.host;
        let mut result = Ok(());
        let mut i = 0;
        while i < self.record.appearances.count {
            if !(h.restore_appearance)(h.context, &self.record.appearances.items[i]) {
                result = result.and(Err(RECOVERY));
                i += 1;
                continue;
            }
            let mut next = self.record;
            next.appearances.remove(i);
            if let Err(error) = self.save(next) {
                result = result.and(Err(error));
                i += 1;
            }
        }
        // Restore the desktop before touching a potentially slow core.
        result = result.and(self.restore_hiding());
        if self.record.owns_core {
            let error = (h.stop)(h.context, !self.state.started_core);
            if error != NONE {
                result = result.and(Err(error));
            } else {
                self.state.started_core = false;
                self.state.initial_core_recovery = false;
                result = result.and(self.save(Journal {
                    owns_core: false,
                    ..self.record
                }));
            }
        }
        if let Err(error) = result {
            return self.fail(error);
        }
        self.release();
        Ok(())
    }

    fn maintain(&mut self) -> Outcome {
        let old_error = self.state.error;
        let running = self.state.running;
        let needs_owner = self.state.effective(self.record.preferences).enabled
            || self.record.owns_hide
            || self.record.hidden.count != 0;
        let result = (|| {
            if needs_owner && !self.state.acquired {
                self.acquire(false)?;
            }
            let p = self.state.effective(self.record.preferences);
            if p.enabled {
                self.hiding(p)
            } else {
                self.restore_hiding()
            }
        })();
        if old_error != NONE {
            self.state.error = old_error;
        }
        if result.is_ok() {
            self.state.running = running;
        }
        result
    }

    fn transparency(&mut self, enabled: bool) -> Outcome {
        let h = self.host;
        if enabled && !self.state.transparency_acquired {
            self.acquire(true)?;
        }
        if !enabled {
            if self.record.owns_core {
                self.check((h.stop)(h.context, !self.state.started_core))?;
                self.state.started_core = false;
                self.save(Journal {
                    owns_core: false,
                    ..self.record
                })?;
            }
            while self.record.appearances.count > 0 {
                let i = self.record.appearances.count - 1;
                if !(h.restore_appearance)(h.context, &self.record.appearances.items[i]) {
                    return self.fail(RECOVERY);
                }
                let mut next = self.record;
                next.appearances.count = i;
                self.save(next)?;
            }
        } else if self.state.mode == CLASSIC {
            let mut windows = Items::default();
            self.check((h.read_classic)(h.context, &mut windows))?;
            let mut next = self.record;
            if next.appearances.reconcile(&windows) {
                self.save(next)?;
            }
            for i in 0..self.record.appearances.count {
                self.check((h.transparent)(
                    h.context,
                    &self.record.appearances.items[i],
                ))?;
            }
        } else {
            if self.state.started_core && !(h.alive)(h.context) {
                self.state.started_core = false;
                self.check((h.stop)(h.context, true))?;
            }
            if !self.record.owns_core {
                self.save(Journal {
                    owns_core: true,
                    ..self.record
                })?;
            }
            if !self.state.started_core {
                self.check((h.start)(h.context))?;
                self.state.started_core = true;
            }
        }
        Ok(())
    }

    fn tick(&mut self) -> Outcome {
        loop {
            self.state.hide_applied = false;
            let mut previous_error = NONE;
            if self.state.initial_recovery {
                if let Err(error) = self.restore_owned() {
                    if !self.record.owns_core
                        || self.record.owns_hide
                        || self.record.appearances.count != 0
                        || self.record.hidden.count != 0
                    {
                        return Err(error);
                    }
                    // The previous core can block recovery without blocking hiding.
                    previous_error = error;
                    self.state.initial_core_recovery = true;
                }
                self.state.initial_recovery = false;
            }
            let p = self.state.effective(self.record.preferences);
            if !p.enabled {
                self.restore_owned()?;
                self.state.error = NONE;
                return Ok(());
            }
            if !self.state.acquired {
                self.acquire(false)?;
                continue; // Acquisition reloaded the journal and preferences.
            }
            self.hiding(p)?;
            self.check(previous_error)?;
            if self.state.initial_core_recovery {
                self.check((self.host.stop)(self.host.context, true))?;
                self.state.initial_core_recovery = false;
                self.save(Journal {
                    owns_core: false,
                    ..self.record
                })?;
            }
            self.transparency(p.transparent)?;
            self.state.error = NONE;
            self.state.running = true;
            return Ok(());
        }
    }

    fn shutdown(&mut self, pending: Option<Preferences>) -> Outcome {
        let saved = if let Some(next) = pending {
            self.preferences(next)
        } else {
            Ok(())
        };
        self.restore_owned()?;
        saved.or_else(|e| self.fail(e))?;
        self.state.initial_recovery = false;
        self.state.error = NONE;
        Ok(())
    }
}

#[repr(i32)]
pub enum Request {
    Apply,
    Tick,
    Maintain,
    Repair,
    Shutdown,
    ShutdownPending,
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_taskbar_step(
    state: &mut State,
    record: &Journal,
    host: &Host,
    request: Request,
    p: Preferences,
) -> bool {
    let mut c = Controller {
        state,
        record: *record,
        host,
    };
    if matches!(request, Request::Repair) {
        let effective = c.state.effective(c.record.preferences);
        if !(effective.enabled && effective.auto_hide && effective.hide_behavior == FULLY_HIDDEN) {
            c.repair_once();
        }
        return true;
    }
    if c.state.loaded == FAILED {
        if !matches!(request, Request::Maintain) {
            let _ = c.fail(LOAD);
        }
        return false;
    }
    match request {
        Request::Apply => c.apply(p),
        Request::Tick => c.tick(),
        Request::Maintain => c.maintain(),
        Request::Shutdown => c.shutdown(None),
        Request::ShutdownPending => c.shutdown(Some(p)),
        Request::Repair => Ok(()),
    }
    .is_ok()
}

/// Relative to PageCommand::TaskbarEnable. A reset keeps the module switch.
#[unsafe(no_mangle)]
pub extern "C" fn lens_taskbar_edit(p: &mut Preferences, command: i32) -> bool {
    match command {
        0 | 1 => p.enabled = command == 0,
        2 | 3 => p.transparent = command == 2,
        4 | 5 => p.auto_hide = command == 4,
        6 | 7 => p.hide_behavior = if command == 6 { FULLY_HIDDEN } else { 0 },
        8 => {
            p.transparent = true;
            p.auto_hide = false;
            p.hide_behavior = 0;
        }
        _ => return false,
    }
    true
}

#[test]
fn visibility_edits_are_independent_of_the_module_switch() {
    let mut p = Preferences {
        enabled: true,
        ..Preferences::default()
    };
    for cmd in [4, 6, 3] {
        assert!(lens_taskbar_edit(&mut p, cmd));
    }
    assert!(p.enabled && p.auto_hide && !p.transparent && p.hide_behavior == FULLY_HIDDEN);
    assert!(!lens_taskbar_edit(&mut p, -1));
    assert!(lens_taskbar_edit(&mut p, 8));
    assert!(p.enabled && p.transparent && !p.auto_hide && p.hide_behavior == 0);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn temporary_demand_and_tray_reveal_leave_preferences_alone() {
        let p = Preferences {
            transparent: true,
            ..Preferences::default()
        };
        let mut state = State {
            demand: true,
            ..State::default()
        };
        assert!(!state.effective(p).transparent);
        let status = lens_taskbar_status(&state, p, false, 0);
        assert!(status.active && status.effective_hide && !status.preferences.enabled);
        state.reveal = true;
        assert!(!lens_taskbar_status(&state, p, false, 0).effective_hide);
    }
    #[test]
    fn reconcile_keeps_originals_until_the_process_generation_changes() {
        let mut rows = Items::<Appearance>::default();
        let mut observed = Items {
            count: 2,
            ..Items::<Appearance>::default()
        };
        observed.items[0].hwnd = 1;
        observed.items[1].hwnd = 2;
        assert!(rows.reconcile(&observed));
        observed.items[0].color = 42;
        assert!(!rows.reconcile(&observed));
        assert_eq!(rows.items[0].color, 0);
        observed.items[0].created = u64::MAX;
        assert!(rows.reconcile(&observed));
        assert_eq!(rows.items[0].hwnd, 2);
        assert_eq!(rows.items[1].color, 42);
        assert_eq!(rows.items[1].created, u64::MAX);
    }
}

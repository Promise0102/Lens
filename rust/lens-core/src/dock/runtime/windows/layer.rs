//! Resident Dock pairs live above the desktop and below ordinary applications.
//! A temporary summon is the only exception. Hooks and timers belong to the
//! window thread. Never borrow its registry across a synchronous Win32 call.
use super::Hwnd;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::atomic::{AtomicUsize, Ordering},
};
#[cfg(not(test))]
mod system;
#[cfg(test)]
#[path = "layer/simulation.rs"]
mod system;

const TOP: Hwnd = 0;
const BOTTOM: Hwnd = 1;
const TOPMOST: Hwnd = usize::MAX;
const NO_ORDER: u32 = 0x4;
const SHOW: u32 = 0x40;
const HIDE: u32 = 0x80;
const FLAGS: u32 = 1 | 2 | 0x10 | 0x200; // no size, move, activation, or owner reordering

// Only shared window-layer operations cross this boundary. Each adapter is a
// process-lifetime function with no captured host object.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Api {
    idle: extern "C" fn() -> bool,
    protected: extern "C" fn(Hwnd) -> bool,
    wants: extern "C" fn(Hwnd) -> bool,
    apply: extern "C" fn(Hwnd),
    restore: extern "C" fn(Hwnd),
    suppressed: extern "C" fn(Hwnd) -> bool,
    bypass: extern "C" fn(Hwnd, bool) -> bool,
    host: extern "C" fn() -> Hwnd,
    foreground: extern "C" fn(Hwnd) -> bool,
    overlay: extern "C" fn(Hwnd) -> bool,
    owner: extern "C" fn(Hwnd) -> Hwnd,
    sink: extern "C" fn(Hwnd) -> bool,
    desktop: extern "C" fn(Hwnd) -> bool,
    above: extern "C" fn(Hwnd, Hwnd) -> bool,
    sibling: extern "C" fn(Hwnd) -> Hwnd,
    glass: extern "C" fn(Hwnd),
    position: extern "C" fn(Hwnd, Hwnd, u32, Hwnd, bool) -> bool,
}
impl Api {
    fn own_overlay(&self, mut w: Hwnd) -> bool {
        for _ in 0..16 {
            if w == 0 || !system::same_process(w) {
                return false;
            }
            if (self.overlay)(w) {
                return true;
            }
            let owner = (self.owner)(w);
            w = if owner != 0 { owner } else { system::owner(w) };
        }
        false
    }
    fn ceiling(&self, host: Hwnd) -> Hwnd {
        let desktop = (self.foreground)(host);
        let shell = system::shell_pid();
        let mut ceiling = 0;
        system::enumerate(|w| {
            if desktop && host == w {
                return false;
            }
            if w != host
                && system::visible(w)
                && !system::minimized(w)
                && !system::topmost(w)
                && !self.own_overlay(w)
                && !system::shell_desktop(w, shell)
                && !(self.sink)(w)
                && system::drawn(w)
            {
                ceiling = w;
            }
            true
        });
        ceiling
    }
    fn accepts(&self, event: u32, w: Hwnd, object: i32, child: i32) -> bool {
        if event >= 0x8000 {
            if object != 0 || child != 0 {
                return false;
            }
            if system::valid(w) && w != system::desktop() && system::root(w) != w {
                return false;
            }
            !self.own_overlay(w)
        } else {
            // Opening the launchpad must not enumerate every window mid-frame.
            event != 3 || w == 0 || !self.own_overlay(w)
        }
    }
}

#[derive(Default)]
struct State {
    hooks: Cell<[usize; 4]>,
    watching: Cell<bool>,
    pending: Cell<bool>,
    timer: Cell<u32>,
    covered: Cell<bool>,
    summoned: Cell<bool>,
    bypass: Cell<bool>,
    placing: Cell<bool>,
    retiring: Cell<bool>,
    dead: Cell<bool>,
}
struct Layer {
    api: Api,
    token: usize,
    icons: Hwnd,
    bar: Hwnd,
    message: u32,
    timer_id: usize,
    state: State,
}
thread_local! {static LAYERS:RefCell<Vec<Rc<Layer>>>=const { RefCell::new(Vec::new()) };}
fn lookup(token: usize) -> Option<Rc<Layer>> {
    LAYERS
        .try_with(|all| all.borrow().iter().find(|l| l.token == token).cloned())
        .ok()
        .flatten()
}
extern "system" fn event(
    hook: usize,
    event: u32,
    w: Hwnd,
    object: i32,
    child: i32,
    _thread: u32,
    _time: u32,
) {
    if hook == 0 {
        return;
    }
    let owner = LAYERS
        .try_with(|all| {
            all.borrow()
                .iter()
                .find(|l| l.state.hooks.get().contains(&hook))
                .cloned()
        })
        .ok()
        .flatten();
    if let Some(layer) = owner
        && layer.api.accepts(event, w, object, child)
    {
        layer.request()
    }
}

impl Layer {
    fn live(&self) -> bool {
        !self.state.dead.get() && system::local(self.icons) && system::local(self.bar)
    }
    fn request(&self) {
        let s = &self.state;
        if s.pending.get() || s.retiring.get() || !self.live() {
            return;
        }
        if s.covered.get()
            || system::visible(self.icons)
            || system::visible(self.bar)
            || (self.api.wants)(self.icons)
        {
            s.pending
                .set(system::post(self.icons, self.message, self.token));
        }
    }
    fn timer(&self) {
        let s = &self.state;
        let ms = if !s.watching.get() || s.summoned.get() || s.retiring.get() {
            0
        } else if s.covered.get() {
            700
        } else if s.hooks.get().contains(&0) {
            1500
        } else {
            0
        };
        if s.timer.get() != ms
            && system::local(self.icons)
            && system::timer(self.icons, self.timer_id, ms)
        {
            s.timer.set(ms)
        }
    }
    fn watch(&self, enable: bool) {
        let s = &self.state;
        let enable = enable && !s.retiring.get();
        if s.watching.replace(enable) == enable {
            return;
        }
        if !enable {
            for hook in s.hooks.take() {
                if hook != 0 {
                    system::remove(hook)
                }
            }
        } else {
            // Foreground, minimize, destroy through reorder, cloak/uncloak.
            let hooks = [(3, 3), (22, 23), (0x8001, 0x8004), (0x8017, 0x8018)]
                .map(|(first, last)| system::install(first, last));
            if s.watching.get() {
                s.hooks.set(hooks);
            } else {
                for hook in hooks {
                    if hook != 0 {
                        system::remove(hook)
                    }
                }
            }
        }
        self.timer();
    }
    fn position(&self, w: Hwnd, after: Hwnd, flags: u32) -> bool {
        self.live() && (self.api.position)(w, after, FLAGS | flags, 0, false)
    }
    fn glass(&self) {
        if self.live() {
            (self.api.glass)(self.bar)
        }
    }
    fn raise(&self) -> bool {
        self.state.covered.set(false);
        self.timer();
        let bar = self.position(self.bar, TOPMOST, SHOW);
        let icons = self.position(self.icons, TOPMOST, SHOW);
        if bar && icons {
            self.glass()
        }
        bar && icons && self.live()
    }
    fn next_visible(mut w: Hwnd) -> Hwnd {
        loop {
            w = system::next(w);
            if w == 0 || system::visible(w) {
                return w;
            }
        }
    }
    fn in_place(&self, host: Hwnd, ceiling: Hwnd) -> bool {
        let api = &self.api;
        if host == 0
            || [self.icons, self.bar]
                .into_iter()
                .any(|w| !system::visible(w) || system::minimized(w) || system::topmost(w))
            || Self::next_visible(self.icons) != self.bar
            || !(api.above)(self.bar, host)
            || (ceiling != 0 && !(api.above)(ceiling, self.icons))
        {
            return false;
        }
        let mut above = system::previous(self.icons);
        while above != 0 {
            if system::visible(above) && !system::topmost(above) && api.own_overlay(above) {
                return false;
            }
            above = system::previous(above);
        }
        true
    }
    fn anchor(&self, host: Hwnd, ceiling: Hwnd) -> Hwnd {
        if ceiling != 0 {
            return ceiling;
        }
        if host == 0 {
            return BOTTOM;
        }
        if !(self.api.foreground)(host) {
            return TOP;
        }
        // Windows may ignore HWND_TOP on Win+D. Never insert behind a topmost
        // window as that can promote one half of the pair into its band.
        let mut w = system::previous(host);
        while w != 0 && (w == self.icons || w == self.bar || (self.api.desktop)(w)) {
            w = system::previous(w);
        }
        if w != 0 && !system::topmost(w) {
            w
        } else {
            (self.api.sibling)(host)
        }
    }
    fn restack(&self, host: Hwnd, ceiling: Hwnd) {
        let api = &self.api;
        for w in [self.icons, self.bar] {
            if system::topmost(w) {
                self.position(w, BOTTOM, 0);
            }
        }
        let anchor = self.anchor(host, ceiling);
        // Lower the bar and its glass before the icons. In the opposite
        // direction raise the icons first so the glass never covers them.
        if !matches!(anchor, TOP | BOTTOM)
            && (api.above)(self.icons, anchor)
            && self.position(self.bar, anchor, SHOW)
        {
            self.glass();
        }
        let prev = system::previous(self.icons);
        let ordered = ceiling != 0
            && (api.above)(ceiling, self.icons)
            && (host == 0 || (api.above)(self.icons, host))
            || anchor == TOP && (prev == 0 || system::topmost(prev));
        if self.live() {
            (api.position)(
                self.icons,
                anchor,
                FLAGS | SHOW | if ordered { NO_ORDER } else { 0 },
                host,
                true,
            );
        }
        self.position(self.bar, self.icons, SHOW);
        self.glass();
    }
    fn place(&self) {
        let s = &self.state;
        if !self.live() {
            return;
        }
        if s.placing.replace(true) {
            self.request();
            return;
        }
        self.reconcile();
        s.placing.set(false);
    }
    fn reconcile(&self) {
        let api = &self.api;
        let s = &self.state;
        let idle = (api.idle)();
        self.watch(!idle);
        if s.summoned.get() && !s.bypass.get() && (api.protected)(self.bar) {
            s.summoned.set(false)
        }
        if s.summoned.get() {
            self.raise();
            return;
        }
        if idle {
            s.covered.set(true);
            (api.apply)(self.icons);
            if self.live() {
                (api.apply)(self.bar)
            }
            return;
        }
        (api.restore)(self.icons);
        if !self.live() {
            return;
        }
        if (api.foreground)((api.host)())
            && !(api.suppressed)(self.icons)
            && system::minimized(self.bar)
        {
            system::restore_bar(self.bar);
        }
        if !self.live() {
            return;
        }
        let covered = (api.protected)(self.bar);
        s.covered.set(covered);
        self.timer();
        if !covered {
            let host = (api.host)();
            let ceiling = api.ceiling(host);
            if self.in_place(host, ceiling) {
                let below = Self::next_visible(self.bar);
                if below == 0 || (api.owner)(below) != self.bar {
                    self.glass()
                }
                return;
            }
            self.visibility(true);
            if self.live() {
                self.restack(host, ceiling)
            }
        } else {
            self.visibility(false);
        }
    }
    fn visibility(&self, shown: bool) {
        for w in [self.icons, self.bar] {
            if system::visible(w) != shown {
                self.position(w, TOP, NO_ORDER | if shown { SHOW } else { HIDE });
            }
        }
    }
    fn summon(&self, bypass: bool) -> bool {
        if !self.live() {
            return false;
        }
        let api = &self.api;
        if bypass {
            self.state.bypass.set(true);
            if !(api.bypass)(self.icons, true)
                || !self.live()
                || !(api.bypass)(self.bar, true)
                || !self.live()
            {
                self.revoke();
                return false;
            }
        } else {
            self.revoke();
            if !self.live() || (api.protected)(self.bar) {
                return false;
            }
        }
        self.state.summoned.set(true);
        if self.raise() {
            true
        } else {
            self.restore();
            false
        }
    }
    fn revoke(&self) {
        if self.state.bypass.replace(false) {
            for w in [self.bar, self.icons] {
                if system::local(w) {
                    (self.api.bypass)(w, false);
                }
            }
        }
    }
    fn restore(&self) {
        self.state.summoned.set(false);
        self.revoke();
        self.place();
    }
    fn stop(&self) {
        let s = &self.state;
        s.retiring.set(true);
        self.watch(false);
        if s.summoned.get() || s.bypass.get() {
            self.restore()
        }
        s.dead.set(true);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_layer_start(
    api: &Api,
    icons: Hwnd,
    bar: Hwnd,
    message: u32,
    timer_id: usize,
) -> usize {
    if !system::local(icons) || !system::local(bar) {
        return 0;
    }
    static NEXT: AtomicUsize = AtomicUsize::new(1);
    let token = NEXT.fetch_add(1, Ordering::Relaxed);
    let layer = Rc::new(Layer {
        api: *api,
        token,
        icons,
        bar,
        message,
        timer_id,
        state: State::default(),
    });
    LAYERS.with(|all| all.borrow_mut().push(layer.clone()));
    layer.watch(!(api.idle)());
    token
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_layer_stop(token: usize) {
    let removed = LAYERS.try_with(|all| {
        let mut all = all.borrow_mut();
        let i = all.iter().position(|l| l.token == token)?;
        Some(all.swap_remove(i))
    });
    if let Ok(Some(layer)) = removed {
        layer.stop()
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_layer_place(token: usize) {
    if let Some(l) = lookup(token) {
        l.place()
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_layer_summon(token: usize, bypass: bool) -> bool {
    lookup(token).is_some_and(|l| l.summon(bypass))
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_layer_restore(token: usize) {
    if let Some(l) = lookup(token) {
        l.restore()
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_layer_consume(token: usize, posted: usize, timer: bool) -> bool {
    let Some(layer) = lookup(token) else {
        return false;
    };
    let s = &layer.state;
    if timer {
        return s.timer.get() != 0;
    }
    if posted != 0 && posted != token {
        return false;
    }
    s.pending.set(false);
    true
}
#[repr(C)]
#[derive(Default)]
pub struct Status {
    summoned: bool,
    bypass: bool,
    covered: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_layer_status(token: usize) -> Status {
    let Some(layer) = lookup(token) else {
        return Status::default();
    };
    let s = &layer.state;
    Status {
        summoned: s.summoned.get(),
        bypass: s.summoned.get() && s.bypass.get(),
        covered: s.covered.get(),
    }
}

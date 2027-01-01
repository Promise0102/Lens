//! The session retains its primary window for previews. Rust owns mirrors and
//! stages additions until every selected screen is ready. A callback may stop
//! or reconfigure the session, so never hold a RefCell borrow across the ABI.
use super::{Bytes, Inventory, Selection, Step, Text, c_void, commit};
use std::{
    cell::{Cell, RefCell},
    ptr::null_mut,
    rc::Rc,
};

type Window = *mut c_void;
type Destroy = extern "C" fn(Window);
struct Mirror {
    ticket: u64,
    window: Window,
    destroy: Destroy,
}
impl Drop for Mirror {
    fn drop(&mut self) {
        (self.destroy)(self.window)
    }
}

#[derive(Default)]
struct Projection {
    mirrors: RefCell<Vec<Rc<Mirror>>>,
    epoch: Cell<u64>,
    serial: Cell<u64>,
    transaction: Cell<u64>,
}
impl Projection {
    fn reset(&self) {
        self.transaction.set(self.transaction.get().wrapping_add(1));
        self.clear();
    }
    fn clear(&self) {
        self.epoch.set(self.epoch.get().wrapping_add(1));
        let removed = self.mirrors.take();
        drop(removed);
    }
    fn commit(&self, mode: u32, enabled: bool, mut run: impl FnMut(Step) -> bool) -> &'static str {
        let token = self.transaction.get().wrapping_add(1);
        self.transaction.set(token);
        // A nested close or a newer display change owns the session now.
        // In particular do not re-open a stopped window in the restore step.
        let current = || self.transaction.get() == token;
        let result = commit(mode, enabled, |step| current() && run(step) && current());
        if current() { result } else { "runtime" }
    }
    fn apply(&self, mut perform: impl FnMut(Phase) -> bool) -> bool {
        let token = (self.transaction.get(), self.epoch.get());
        [Phase::Monitor, Phase::Display, Phase::Start]
            .into_iter()
            .all(|phase| perform(phase) && token == (self.transaction.get(), self.epoch.get()))
    }
    fn find(&self, ticket: u64) -> Window {
        self.mirrors
            .borrow()
            .iter()
            .find(|m| m.ticket == ticket)
            .map_or(null_mut(), |m| m.window)
    }
    fn project(
        &self,
        selection: Selection,
        primary: Window,
        mut create: impl FnMut(u64) -> Window,
        destroy: Destroy,
        mut apply: impl FnMut(Window, usize) -> bool,
    ) -> bool {
        let Some(needed) = selection.count.checked_sub(1) else {
            return false;
        };
        let epoch = self.epoch.get();
        let token = self.transaction.get();
        let current = || self.epoch.get() == epoch && self.transaction.get() == token;
        let mut next: Vec<_> = self.mirrors.borrow().iter().take(needed).cloned().collect();
        while next.len() < needed {
            let id = self.serial.get().wrapping_add(1).max(1);
            self.serial.set(id);
            let window = create(id);
            if window.is_null() {
                return false;
            }
            next.push(Rc::new(Mirror {
                ticket: id,
                window,
                destroy,
            }));
            if !current() {
                return false;
            }
        }
        let windows = std::iter::once(primary).chain(next.iter().map(|m| m.window));
        for (index, window) in windows.enumerate() {
            if !apply(window, selection.first + index) || !current() {
                return false;
            }
        }
        let revision = epoch.wrapping_add(1);
        self.epoch.set(revision);
        let removed = self.mirrors.replace(next);
        drop(removed);
        revision == self.epoch.get() && token == self.transaction.get()
    }
    fn visit(&self, primary: Window, mut apply: impl FnMut(Window) -> bool) {
        let epoch = self.epoch.get();
        if !primary.is_null() && !apply(primary) {
            return;
        }
        let snapshot = self.mirrors.borrow().clone();
        for mirror in snapshot {
            if self.epoch.get() != epoch || !apply(mirror.window) {
                break;
            }
        }
    }
}

// A synchronous C++ action may release its owning session before it returns.
// Retain the projection only during calls that can cross back to that owner.
unsafe fn lease(handle: *const Projection) -> Rc<Projection> {
    unsafe {
        Rc::increment_strong_count(handle);
        Rc::from_raw(handle)
    }
}
#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Monitor,
    Display,
    Start,
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_island_display_commit(
    handle: *const Projection,
    mode: u32,
    enabled: bool,
    ctx: *mut c_void,
    run: extern "C" fn(*mut c_void, Step) -> bool,
) -> Bytes {
    Bytes::new(unsafe { lease(handle) }.commit(mode, enabled, |step| run(ctx, step)))
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_views_new() -> *const Projection {
    Rc::into_raw(Rc::default())
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_island_views_drop(handle: *const Projection) {
    unsafe { Rc::from_raw(handle) }.reset();
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_island_views_stop(handle: *const Projection, cancel: bool) {
    let state = unsafe { lease(handle) };
    if cancel { state.reset() } else { state.clear() }
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_views_find(projection: &Projection, ticket: u64) -> Window {
    projection.find(ticket)
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_island_views_visit(
    handle: *const Projection,
    primary: Window,
    data: *mut c_void,
    visit: extern "C" fn(*mut c_void, Window) -> bool,
) {
    unsafe { lease(handle) }.visit(primary, |w| visit(data, w))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_island_views_project(
    handle: *const Projection,
    primary: Window,
    list: Inventory,
    screen: i32,
    identity: Text,
    data: *mut c_void,
    create: extern "C" fn(*mut c_void, u64) -> Window,
    destroy: Destroy,
    apply: extern "C" fn(*mut c_void, Window, usize, Phase) -> bool,
) -> bool {
    let state = unsafe { lease(handle) };
    state.project(
        list.select(screen, identity),
        primary,
        |id| create(data, id),
        destroy,
        |w, i| state.apply(|stage| apply(data, w, i, stage)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    thread_local! {static REMOVED:RefCell<Vec<usize>>=const {RefCell::new(Vec::new())};}
    extern "C" fn destroy(view: Window) {
        REMOVED.with_borrow_mut(|v| v.push(view as usize));
    }
    fn removed() -> Vec<usize> {
        REMOVED.with(RefCell::take)
    }
    fn selection(count: usize) -> Selection {
        Selection {
            first: 0,
            count,
            shown: 0,
            bind: false,
        }
    }
    fn make(id: u64) -> Window {
        (id + 10) as Window
    }
    #[test]
    fn partial_monitor_changes_restore_the_previous_live_state_in_order() {
        use Phase::*;
        use Step::*;
        for (failed_screen, failed_phase) in [(1, Monitor), (1, Display), (2, Start), (3, Display)]
        {
            let state = Projection::default();
            let primary = 1usize as Window;
            assert!(state.project(selection(3), primary, make, destroy, |_, _| true));
            let old = [[1, 2, 3]; 3];
            let mut devices = [[1, 2, 3]; 4];
            let mut order = Vec::new();
            let result = state.commit(0, true, |step| {
                assert_ne!(step, Save);
                let next = step == Project;
                state.project(
                    selection(if next { 4 } else { 3 }),
                    primary,
                    make,
                    destroy,
                    |_, index| {
                        state.apply(|phase| {
                            order.push((step, index, phase));
                            devices[index][phase as usize] =
                                if next { 9 } else { old[index][phase as usize] };
                            !(next && index == failed_screen && phase == failed_phase)
                        })
                    },
                )
            });
            assert_eq!(result, "runtime");
            assert_eq!(devices[..3], old);
            let mut expected = Vec::new();
            'outer: for i in 0..4 {
                for phase in [Monitor, Display, Start] {
                    expected.push((Project, i, phase));
                    if (i, phase) == (failed_screen, failed_phase) {
                        break 'outer;
                    }
                }
            }
            for i in 0..3 {
                for phase in [Monitor, Display, Start] {
                    expected.push((Restore, i, phase));
                }
            }
            assert_eq!(order, expected);
            assert_eq!(removed(), [13]);
            assert_eq!(state.find(2) as usize, 12);
            state.reset();
            assert_eq!(removed(), [11, 12]);
        }
    }
    #[test]
    fn shutdown_inside_any_phase_cancels_followups_save_and_restore() {
        for stage in [Phase::Monitor, Phase::Display, Phase::Start] {
            let state = Projection::default();
            let mut phases = Vec::new();
            let mut steps = Vec::new();
            let result = state.commit(1, true, |step| {
                steps.push(step);
                state.project(selection(2), 1usize as _, make, destroy, |_, _| {
                    state.apply(|phase| {
                        phases.push(phase);
                        if phase == stage {
                            state.reset()
                        }
                        true
                    })
                })
            });
            assert_eq!(result, "runtime");
            assert_eq!(steps, [Step::Project]);
            assert_eq!(phases.len(), stage as usize + 1);
            assert_eq!(removed(), [11]);
        }
    }
    #[test]
    fn disable_can_be_undone_but_shutdown_and_newer_transactions_are_final() {
        let state = Projection::default();
        let mut seen = Vec::new();
        assert_eq!(
            state.commit(1, true, |step| {
                seen.push(step);
                if step == Step::Project {
                    state.clear()
                }
                step != Step::Save
            }),
            "save"
        );
        assert_eq!(seen, [Step::Project, Step::Save, Step::Restore]);
        seen.clear();
        assert_eq!(
            state.commit(4, true, |step| {
                seen.push(step);
                step == Step::Restore
            }),
            "runtime"
        );
        assert_eq!(seen, [Step::Project, Step::Restore]);
        seen.clear();
        assert_eq!(
            state.commit(0, true, |step| {
                seen.push(step);
                assert_eq!(state.commit(3, false, |_| unreachable!()), "");
                true
            }),
            "runtime"
        );
        assert_eq!(seen, [Step::Project]);
        assert!(!state.project(
            selection(2),
            1usize as Window,
            |id| {
                assert_eq!(state.commit(3, false, |_| unreachable!()), "");
                make(id)
            },
            destroy,
            |_, _| unreachable!("a newer transaction canceled creation")
        ));
        assert_eq!(removed(), [11]);
    }
    #[test]
    fn unplug_replug_and_failure_preserve_existing_mirrors() {
        let p = Projection::default();
        let primary = 1usize as Window;
        assert!(!p.project(selection(0), primary, make, destroy, |_, _| true));
        let mut order = Vec::new();
        assert!(p.project(selection(3), primary, make, destroy, |w, i| {
            order.push((w as usize, i));
            true
        }));
        assert_eq!(order, [(1, 0), (11, 1), (12, 2)]);
        assert!(!p.project(selection(4), primary, make, destroy, |_, i| i != 2));
        assert_eq!(removed(), [13]);
        assert_eq!(p.find(2) as usize, 12);
        assert!(p.project(selection(2), primary, make, destroy, |_, _| true));
        assert_eq!(removed(), [12]);
        assert!(p.project(selection(3), primary, make, destroy, |_, _| true));
        assert!(p.find(2).is_null());
        assert_eq!(p.find(4) as usize, 14);
        p.reset();
        assert_eq!(removed(), [11, 14]);
    }
    #[test]
    fn nested_stop_cancels_pending_projection_and_mirror_iteration() {
        let p = Projection::default();
        let primary = 1usize as Window;
        assert!(p.project(selection(2), primary, make, destroy, |_, _| true));
        assert!(!p.project(selection(3), primary, make, destroy, |_, i| {
            assert_eq!(i, 0);
            p.reset();
            assert!(p.find(1).is_null());
            true
        }));
        assert_eq!(removed(), [11, 12]);
        assert!(!p.project(
            selection(3),
            primary,
            |id| if id == 4 { null_mut() } else { make(id) },
            destroy,
            |_, _| unreachable!()
        ));
        assert_eq!(removed(), [13]);
        assert!(p.project(selection(3), primary, make, destroy, |_, _| true));
        let mut seen = Vec::new();
        p.visit(primary, |w| {
            seen.push(w as usize);
            if w != primary {
                p.reset();
                assert!(
                    removed().is_empty(),
                    "active lease released inside dispatch"
                );
            }
            true
        });
        assert_eq!(seen, [1, 15]);
        assert_eq!(removed(), [15, 16]);
    }
}

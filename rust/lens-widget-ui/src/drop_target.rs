//! STA organizer drop targets. Registration, OLE leases and each drag are
//! independent: a callback can dispose the window while COM still holds the
//! interface. No Rust borrow of the registry or binding crosses a callback.
mod source;
use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    ptr::null_mut,
    rc::Rc,
    sync::atomic::{AtomicUsize, Ordering},
};
use windows::{
    Win32::{
        Foundation::{E_POINTER, HWND, POINT, POINTL},
        System::{
            Com::IDataObject,
            Ole::{DROPEFFECT, IDropTarget, IDropTarget_Impl},
            SystemServices::MODIFIERKEYS_FLAGS,
        },
    },
    core::{ComObject, IUnknownImpl, Interface, Ref, Result, implement},
};

type Raw = *mut c_void;
#[repr(C)]
pub struct Payload {
    paths: Raw,
    count: usize,
    valid: bool,
    shell: bool,
}
#[repr(i32)]
#[derive(Clone, Copy, PartialEq)]
pub enum Phase {
    Enter,
    Over,
    Leave,
    Drop,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Api {
    initialize: extern "C" fn() -> bool,
    uninitialize: extern "C" fn(),
    register: extern "C" fn(HWND, Raw) -> bool,
    revoke: extern "C" fn(HWND),
    valid: extern "C" fn(HWND) -> bool,
    destroy: extern "C" fn(Raw),
    client: extern "C" fn(HWND, POINTL, &mut POINT) -> bool,
    read: extern "C" fn(Raw, Raw, bool) -> Payload,
    free_paths: extern "C" fn(Raw),
    effect: extern "C" fn(u32) -> u32,
    notify: extern "C" fn(Raw, Phase, POINT, usize, bool, bool) -> bool,
    accept: extern "C" fn(Raw, *const c_void, POINT) -> bool,
    create_helper: extern "C" fn(Raw) -> bool,
    image: extern "C" fn(Raw, Phase, HWND, Raw, POINTL, u32),
}

struct Binding {
    api: Api,
    context: Raw,
    hwnd: HWND,
    helper: Cell<Option<bool>>,
}
impl Drop for Binding {
    fn drop(&mut self) {
        // Release drag-image interfaces and the application callbacks before
        // balancing OleInitialize, including a successful S_FALSE initialization.
        (self.api.destroy)(self.context);
        (self.api.uninitialize)();
    }
}
impl Binding {
    fn helper(&self) -> bool {
        if let Some(available) = self.helper.get() {
            return available;
        }
        self.helper.set(Some(false));
        let available = (self.api.create_helper)(self.context);
        self.helper.set(Some(available));
        available
    }
    fn image(&self, phase: Phase, data: Raw, screen: POINTL, effect: u32) {
        (self.api.image)(self.context, phase, self.hwnd, data, screen, effect)
    }
    fn notify(&self, phase: Phase, drag: Drag, supported: bool) -> bool {
        (self.api.notify)(
            self.context,
            phase,
            drag.point,
            drag.count,
            supported,
            drag.shell,
        )
    }
    fn client(&self, screen: POINTL, point: &mut POINT) -> bool {
        (self.api.valid)(self.hwnd) && (self.api.client)(self.hwnd, screen, point)
    }
}

#[derive(Clone, Copy, Default)]
struct Drag {
    hovering: bool,
    valid: bool,
    image: bool,
    shell: bool,
    count: usize,
    point: POINT,
}

// Never advertise IAgileObject: the HWND, callbacks, OLE initialization and
// auxiliary interfaces all belong to the thread that registered the target.
#[implement(IDropTarget, Agile = false)]
struct Target {
    binding: RefCell<Option<Rc<Binding>>>,
    drag: Cell<Drag>,
    generation: Cell<u64>,
}
impl Target {
    fn pin(&self) -> Option<Rc<Binding>> {
        self.binding.borrow().clone()
    }
    fn live(&self, b: &Binding, g: u64) -> bool {
        self.generation.get() == g && self.binding.borrow().is_some() && (b.api.valid)(b.hwnd)
    }
    fn end(&self, b: &Binding) {
        self.generation.set(self.generation.get().wrapping_add(1));
        let prev = self.drag.take();
        if prev.image {
            b.image(Phase::Leave, null_mut(), POINTL::default(), 0)
        }
        if prev.hovering && (b.api.valid)(b.hwnd) {
            b.notify(
                Phase::Leave,
                Drag {
                    point: prev.point,
                    ..Drag::default()
                },
                false,
            );
        }
    }
    fn detach(&self) {
        let Some(b) = self.binding.take() else { return };
        (b.api.revoke)(b.hwnd);
        self.end(&b);
    }
    fn enter(&self, b: &Binding, data: Raw, screen: POINTL, allowed: u32) -> u32 {
        self.end(b);
        let g = self.generation.get();
        if !self.live(b, g) || self.drag.get().hovering {
            return 0;
        }
        let mut drag = Drag {
            hovering: true,
            ..Drag::default()
        };
        self.drag.set(drag);
        if b.client(screen, &mut drag.point) && !data.is_null() {
            let payload = (b.api.read)(b.context, data, false);
            drag.valid = payload.valid;
            drag.shell = payload.shell;
            drag.count = payload.count;
        }
        if !self.live(b, g) {
            return 0;
        }
        self.drag.set(drag);
        let mut effect = if drag.valid {
            (b.api.effect)(allowed)
        } else {
            0
        };
        if !b.notify(Phase::Enter, drag, effect != 0) && self.live(b, g) {
            drag.valid = false;
            self.drag.set(drag);
            effect = 0;
        }
        if !self.live(b, g) {
            return 0;
        }
        if !data.is_null() && b.helper() && self.live(b, g) {
            drag.image = true;
            self.drag.set(drag);
            b.image(Phase::Enter, data, screen, effect);
        }
        if self.live(b, g) { effect } else { 0 }
    }
    fn over(&self, b: &Binding, screen: POINTL, allowed: u32) -> u32 {
        let g = self.generation.get();
        let mut drag = self.drag.get();
        if !drag.hovering || !self.live(b, g) {
            return 0;
        }
        drag.valid &= b.client(screen, &mut drag.point);
        self.drag.set(drag);
        let mut effect = if drag.valid {
            (b.api.effect)(allowed)
        } else {
            0
        };
        if !b.notify(Phase::Over, drag, effect != 0) && self.live(b, g) {
            drag.valid = false;
            self.drag.set(drag);
            effect = 0;
        }
        if !self.live(b, g) {
            return 0;
        }
        if drag.image {
            b.image(Phase::Over, null_mut(), screen, effect)
        }
        if self.live(b, g) { effect } else { 0 }
    }
    fn receive(&self, b: &Binding, data: Raw, screen: POINTL, allowed: u32) -> u32 {
        let g = self.generation.get();
        let candidate = (b.api.effect)(allowed);
        let mut effect = 0;
        let mut drag = self.drag.get();
        if candidate != 0 && !data.is_null() && b.client(screen, &mut drag.point) && self.live(b, g)
        {
            self.drag.set(drag);
            let payload = (b.api.read)(b.context, data, true);
            if payload.valid
                && !payload.paths.is_null()
                && self.live(b, g)
                && (b.api.accept)(b.context, payload.paths, drag.point)
            {
                // Successful import may itself have destroyed the adapter.
                effect = candidate;
            }
            if !payload.paths.is_null() {
                (b.api.free_paths)(payload.paths)
            }
        }
        if self.live(b, g) && self.drag.get().image {
            self.drag.set(Drag {
                image: false,
                ..self.drag.get()
            });
            b.image(Phase::Drop, data, screen, effect);
        }
        if self.generation.get() == g {
            self.end(b)
        }
        effect
    }
}

impl Target_Impl {
    fn request(
        &self,
        effect: *mut DROPEFFECT,
        dispatch: impl FnOnce(&Binding, u32) -> u32,
    ) -> Result<()> {
        if effect.is_null() {
            return Err(E_POINTER.into());
        }
        // COM owns this in/out DWORD. Clear it before invoking the application,
        // and never hold a mutable Rust reference to it across reentrant calls.
        let allowed = unsafe { effect.replace(DROPEFFECT(0)) }.0;
        if let Some(binding) = self.pin() {
            let _guard = self.to_object();
            let chosen = dispatch(&binding, allowed);
            unsafe {
                effect.write(DROPEFFECT(chosen));
            }
        }
        Ok(())
    }
}
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<'_, IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        screen: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let data = data.as_ref().map_or(null_mut(), Interface::as_raw);
        self.request(effect, |b, allowed| self.enter(b, data, *screen, allowed))
    }
    fn DragOver(
        &self,
        _: MODIFIERKEYS_FLAGS,
        screen: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        self.request(effect, |b, allowed| self.over(b, *screen, allowed))
    }
    fn DragLeave(&self) -> Result<()> {
        if let Some(b) = self.pin() {
            let _guard = self.to_object();
            self.end(&b);
        }
        Ok(())
    }
    fn Drop(
        &self,
        data: Ref<'_, IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        screen: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        if effect.is_null() {
            self.DragLeave()?;
        }
        let data = data.as_ref().map_or(null_mut(), Interface::as_raw);
        self.request(effect, |b, allowed| self.receive(b, data, *screen, allowed))
    }
}

type Registration = (usize, HWND, ComObject<Target>);
thread_local! {static TARGETS:RefCell<Vec<Registration>>=const {RefCell::new(Vec::new())};}
#[unsafe(no_mangle)]
pub extern "C" fn lens_organizer_target_attach(api: &Api, hwnd: HWND, context: Raw) -> usize {
    // Context ownership transfers even if the apartment or registration fails.
    if !(api.valid)(hwnd) || !(api.initialize)() {
        (api.destroy)(context);
        return 0;
    }
    let b = Rc::new(Binding {
        api: *api,
        context,
        hwnd,
        helper: Cell::new(None),
    });
    let target = ComObject::new(Target {
        binding: RefCell::new(Some(b.clone())),
        drag: Cell::default(),
        generation: Cell::new(0),
    });
    let interface = target.to_interface::<IDropTarget>();
    if !(api.register)(hwnd, interface.as_raw()) {
        return 0;
    }
    static NEXT: AtomicUsize = AtomicUsize::new(1);
    let token = NEXT.fetch_add(1, Ordering::Relaxed);
    TARGETS.with(|entries| entries.borrow_mut().push((token, hwnd, target)));
    token
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_organizer_target_detach(token: usize) {
    let entry = TARGETS.with(|entries| {
        let mut entries = entries.borrow_mut();
        let i = entries.iter().position(|r| r.0 == token)?;
        Some(entries.swap_remove(i))
    });
    if let Some((_, _, target)) = entry {
        target.detach()
    }
}
fn shelf(hwnd: HWND) -> Option<ComObject<Target>> {
    TARGETS.with(|entries| {
        entries
            .borrow()
            .iter()
            .find(|r| r.1 == hwnd)
            .map(|r| r.2.clone())
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_organizer_target_registered(hwnd: HWND) -> bool {
    shelf(hwnd).is_some()
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_organizer_target_shelf(
    hwnd: HWND,
    paths: *const c_void,
    point: POINT,
) -> bool {
    let Some(target) = shelf(hwnd) else {
        return false;
    };
    let Some(b) = target.pin() else { return false };
    !paths.is_null() && (b.api.valid)(hwnd) && (b.api.accept)(b.context, paths, point)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::dangling_mut;
    #[derive(Default)]
    struct Log {
        token: usize,
        balance: i32,
        releases: usize,
        revokes: usize,
        init_fail: bool,
        registration_fail: bool,
        gone: bool,
        detach_on_accept: bool,
        detach_on_helper: bool,
        feedback: Vec<Phase>,
        images: Vec<Phase>,
        reads: usize,
        freed: usize,
    }
    thread_local! {static LOG:RefCell<Log>=RefCell::new(Log::default());}
    fn log<R>(f: impl FnOnce(&mut Log) -> R) -> R {
        LOG.with(|s| f(&mut s.borrow_mut()))
    }
    extern "C" fn initialize() -> bool {
        log(|s| {
            if s.init_fail {
                return false;
            }
            s.balance += 1;
            true
        })
    }
    extern "C" fn uninitialize() {
        log(|s| s.balance -= 1)
    }
    extern "C" fn register(_: HWND, _: Raw) -> bool {
        log(|s| !s.registration_fail)
    }
    extern "C" fn revoke(_: HWND) {
        log(|s| s.revokes += 1)
    }
    extern "C" fn valid(_: HWND) -> bool {
        log(|s| !s.gone)
    }
    extern "C" fn destroy(_: Raw) {
        log(|s| s.releases += 1)
    }
    extern "C" fn client(_: HWND, screen: POINTL, point: &mut POINT) -> bool {
        point.x = screen.x;
        point.y = screen.y;
        true
    }
    extern "C" fn read(_: Raw, _: Raw, materialize: bool) -> Payload {
        log(|s| s.reads += 1);
        Payload {
            paths: if materialize {
                dangling_mut()
            } else {
                null_mut()
            },
            count: 2,
            valid: true,
            shell: false,
        }
    }
    extern "C" fn free_paths(_: Raw) {
        log(|s| s.freed += 1)
    }
    extern "C" fn effect(mask: u32) -> u32 {
        mask & 1
    }
    extern "C" fn notify(_: Raw, phase: Phase, _: POINT, _: usize, _: bool, _: bool) -> bool {
        log(|s| s.feedback.push(phase));
        true
    }
    extern "C" fn accept(_: Raw, _: *const c_void, _: POINT) -> bool {
        if let Some(token) = log(|s| s.detach_on_accept.then_some(s.token)) {
            lens_organizer_target_detach(token)
        }
        true
    }
    extern "C" fn create_helper(_: Raw) -> bool {
        if let Some(token) = log(|s| s.detach_on_helper.then_some(s.token)) {
            lens_organizer_target_detach(token)
        }
        true
    }
    extern "C" fn image(_: Raw, phase: Phase, _: HWND, _: Raw, _: POINTL, _: u32) {
        log(|s| s.images.push(phase))
    }
    const API: Api = Api {
        initialize,
        uninitialize,
        register,
        revoke,
        valid,
        destroy,
        client,
        read,
        free_paths,
        effect,
        notify,
        accept,
        create_helper,
        image,
    };
    fn attach(config: Log) -> usize {
        log(|s| *s = config);
        let token = lens_organizer_target_attach(&API, HWND::default(), null_mut());
        log(|s| s.token = token);
        token
    }
    fn target() -> ComObject<Target> {
        shelf(HWND::default()).unwrap()
    }
    #[test]
    fn apartment_failure_and_registration_rollback_release_only_owned_resources() {
        for init_fail in [true, false] {
            assert_eq!(
                attach(Log {
                    init_fail,
                    registration_fail: true,
                    ..Log::default()
                }),
                0
            );
            log(|s| assert_eq!((s.balance, s.releases, s.revokes), (0, 1, 0)));
            assert!(!lens_organizer_target_registered(HWND::default()));
        }
    }
    #[test]
    fn target_retained_after_detach_does_not_keep_ole_or_revive_images() {
        let id = attach(Log {
            detach_on_helper: true,
            ..Log::default()
        });
        let t = target();
        assert_eq!(
            t.enter(&t.pin().unwrap(), dangling_mut(), POINTL::default(), 1),
            0
        );
        assert!(t.pin().is_none());
        lens_organizer_target_detach(id);
        log(|s| {
            assert_eq!((s.balance, s.releases, s.revokes), (0, 1, 1));
            assert!(s.images.is_empty() && s.feedback == [Phase::Enter, Phase::Leave]);
        });
    }
    #[test]
    fn import_can_destroy_owner_and_still_return_success() {
        attach(Log {
            detach_on_accept: true,
            ..Log::default()
        });
        let t = target();
        assert_eq!(
            t.enter(&t.pin().unwrap(), dangling_mut(), POINTL::default(), 1),
            1
        );
        assert_eq!(t.over(&t.pin().unwrap(), POINTL::default(), 1), 1);
        assert_eq!(
            t.receive(&t.pin().unwrap(), dangling_mut(), POINTL::default(), 1),
            1
        );
        log(|s| {
            assert_eq!(
                (s.balance, s.releases, s.revokes, s.freed, s.reads),
                (0, 1, 1, 1, 2)
            );
            assert!(s.images == [Phase::Enter, Phase::Over, Phase::Leave]);
        });
    }
    #[test]
    fn lost_window_rejects_late_data_and_does_not_notify_stale_owner() {
        let id = attach(Log::default());
        let t = target();
        assert_eq!(
            t.enter(&t.pin().unwrap(), dangling_mut(), POINTL::default(), 1),
            1
        );
        log(|s| s.gone = true);
        assert_eq!(t.over(&t.pin().unwrap(), POINTL::default(), 1), 0);
        assert_eq!(
            t.receive(&t.pin().unwrap(), dangling_mut(), POINTL::default(), 1),
            0
        );
        lens_organizer_target_detach(id);
        log(|s| {
            assert_eq!((s.balance, s.reads), (0, 1));
            assert!(s.feedback == [Phase::Enter]);
        });
    }
}

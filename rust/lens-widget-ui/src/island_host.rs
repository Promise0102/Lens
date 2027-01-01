//! Dynamic island windows belong to the shell UI thread. The registry owns
//! window identities, not C++ objects. A snapshot may survive a nested dispatch,
//! but retiring it revokes all later calls into the owner, even after HWND reuse.
mod voice;
use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    ptr::null_mut,
    rc::Rc,
};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::DataExchange::{AddClipboardFormatListener, RemoveClipboardFormatListener},
        UI::{
            Accessibility::*,
            Input::KeyboardAndMouse::{GetCapture, ReleaseCapture},
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

const FOREGROUND: u32 = WM_APP + 0x6e2;
const OUTSIDE: u32 = WM_APP + 0x6e3;
const TICK: usize = 1;
type Dispatch = extern "C" fn(*mut c_void, HWND, u32, usize, isize) -> isize;
type Visit = extern "C" fn(*mut c_void, *mut c_void);

#[derive(Clone, Copy)]
struct Binding {
    owner: *mut c_void,
    dispatch: Dispatch,
    instance: HINSTANCE,
    topmost: bool,
}
struct Window {
    hwnd: HWND,
    binding: Binding,
    generation: usize,
    online: Cell<bool>,
    retired: Cell<bool>,
    watching: Cell<usize>,
    menu: Cell<bool>,
    clipboard: Cell<bool>,
    foreground: Cell<HWINEVENTHOOK>,
}
thread_local! {
    static CREATING:Cell<Option<Binding>> = const {Cell::new(None)};
    static WINDOWS:RefCell<Vec<Rc<Window>>> = const { RefCell::new(Vec::new()) };
    static MOUSE:Cell<HHOOK> = const {Cell::new(null_mut())};
    static NEXT:Cell<usize> = const { Cell::new(1) };
}
fn ticket() -> usize {
    let value = NEXT.get();
    NEXT.set(value.wrapping_add(1).max(1));
    value
}
fn window(hwnd: HWND) -> Option<Rc<Window>> {
    WINDOWS.with_borrow(|all| all.iter().find(|w| w.hwnd == hwnd).cloned())
}
fn visit(mut call: impl FnMut(&Window)) {
    let snapshot = WINDOWS.with_borrow(Clone::clone);
    for w in snapshot {
        if w.online.get() {
            call(&w)
        }
    }
}
impl Window {
    fn attach(hwnd: HWND, binding: Binding) -> Rc<Self> {
        let entry = Rc::new(Self {
            hwnd,
            binding,
            generation: ticket(),
            online: Cell::new(false),
            retired: Cell::new(false),
            watching: Cell::new(0),
            menu: Cell::new(false),
            clipboard: Cell::new(false),
            foreground: Cell::new(null_mut()),
        });
        WINDOWS.with_borrow_mut(|all| all.push(entry.clone()));
        entry
    }
    fn valid(&self, owner: *mut c_void) -> bool {
        !self.retired.get() && self.binding.owner == owner
    }
    fn accepts(&self, message: u32, stamp: usize) -> bool {
        if self.retired.get() {
            return false;
        }
        match message {
            FOREGROUND => self.online.get() && stamp == self.generation,
            OUTSIDE => {
                self.online.get() && !self.menu.get() && stamp != 0 && stamp == self.watching.get()
            }
            _ => true,
        }
    }
    fn watch(&self, on: bool) {
        self.watching.set(if on { ticket() } else { 0 });
    }
    fn set_menu(&self, open: bool) {
        self.menu.set(open);
        // A click posted during a previous expansion must not collapse the
        // surface after the menu's nested loop has returned.
        if self.watching.get() != 0 {
            self.watch(true);
        }
    }
    fn retire(&self) -> bool {
        if self.retired.replace(true) {
            return false;
        }
        self.online.set(false);
        self.watch(false);
        true
    }
    fn deactivate(&self) {
        if !self.retire() {
            return;
        }
        unsafe {
            let hook = self.foreground.replace(null_mut());
            if !hook.is_null() {
                UnhookWinEvent(hook);
            }
            if self.clipboard.replace(false) {
                RemoveClipboardFormatListener(self.hwnd);
            }
            KillTimer(self.hwnd, TICK);
        }
        reconcile_mouse();
    }
    fn forget(&self) {
        WINDOWS.with_borrow_mut(|all| all.retain(|other| other.generation != self.generation));
    }
}
unsafe extern "system" fn foreground(
    hook: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    visit(|w| {
        if w.foreground.get() == hook {
            unsafe {
                PostMessageW(w.hwnd, FOREGROUND, w.generation, 0);
            }
        }
    })
}
fn outside(rect: RECT, point: POINT) -> bool {
    point.x < rect.left || point.x >= rect.right || point.y < rect.top || point.y >= rect.bottom
}
unsafe extern "system" fn click(code: i32, message: usize, data: isize) -> isize {
    if code == HC_ACTION as i32
        && data != 0
        && matches!(
            message as u32,
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN
        )
    {
        let point = unsafe { (*(data as *const MSLLHOOKSTRUCT)).pt };
        visit(|w| {
            let id = w.watching.get();
            if !w.accepts(OUTSIDE, id) {
                return;
            }
            let mut rect = RECT::default();
            if unsafe { GetWindowRect(w.hwnd, &mut rect) } != 0
                && outside(rect, point)
                && w.accepts(OUTSIDE, id)
            {
                unsafe {
                    PostMessageW(w.hwnd, OUTSIDE, id, 0);
                }
            }
        });
    }
    unsafe { CallNextHookEx(null_mut(), code, message, data) }
}
// The shared low-level mouse hook exists only while an island is expanded.
// Never retain a registry borrow over a Win32 call or an owner callback.
fn observer() -> Option<HINSTANCE> {
    WINDOWS.with_borrow(|all| {
        all.iter()
            .find(|w| w.online.get() && w.watching.get() != 0)
            .map(|w| w.binding.instance)
    })
}
fn reconcile_mouse() {
    match observer() {
        Some(instance) if MOUSE.get().is_null() => unsafe {
            let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(click), instance, 0);
            if !hook.is_null() {
                if MOUSE.get().is_null() && observer().is_some() {
                    MOUSE.set(hook);
                } else {
                    UnhookWindowsHookEx(hook);
                }
            }
        },
        None => {
            let hook = MOUSE.replace(null_mut());
            if !hook.is_null() {
                unsafe {
                    UnhookWindowsHookEx(hook);
                }
            }
        }
        _ => {}
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    let w = if msg == WM_NCCREATE {
        if lp == 0 || window(hwnd).is_some() {
            return 0;
        }
        // Claim only the synchronous create initiated on this UI thread.
        // Never read a callback pointer from another window's lpCreateParams.
        let Some(binding) = CREATING.get() else {
            return 0;
        };
        if unsafe { (*(lp as *const CREATESTRUCTW)).lpCreateParams } != binding.owner {
            return 0;
        }
        CREATING.set(None);
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, binding.owner as isize);
        }
        Window::attach(hwnd, binding)
    } else if let Some(w) = window(hwnd) {
        w
    } else {
        return unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
    };
    let Binding {
        dispatch, owner, ..
    } = w.binding;
    if msg == WM_NCDESTROY {
        w.deactivate();
        w.forget();
        unsafe {
            RemovePropW(hwnd, w!("LumeDesktopWidget"));
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        }
        return dispatch(owner, hwnd, msg, wp, lp);
    }
    if !w.accepts(msg, wp) {
        return unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
    }
    let result = dispatch(owner, hwnd, msg, wp, lp);
    if msg == WM_NCCREATE && result == 0 {
        w.retire();
        w.forget();
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        }
    }
    result
}

#[unsafe(no_mangle)]
extern "C" fn lens_island_host_create(
    instance: HINSTANCE,
    owner: *mut c_void,
    dispatch: Dispatch,
    work: RECT,
    topmost: bool,
) -> HWND {
    unsafe {
        let name = w!("LumeWindowsDynamicIsland");
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            hInstance: instance,
            lpfnWndProc: Some(procedure),
            hCursor: LoadCursorW(null_mut(), IDC_HAND),
            lpszClassName: name,
            ..Default::default()
        };
        if RegisterClassExW(&wc) == 0 {
            if GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return null_mut();
            }
            let mut existing = WNDCLASSEXW {
                cbSize: wc.cbSize,
                ..Default::default()
            };
            if GetClassInfoExW(instance, name, &mut existing) == 0
                || !existing.lpfnWndProc.is_some_and(|f| {
                    std::ptr::fn_addr_eq(f, procedure as unsafe extern "system" fn(_, _, _, _) -> _)
                })
            {
                return null_mut();
            }
        }
        let init = Binding {
            owner,
            dispatch,
            instance,
            topmost,
        };
        let style = WS_EX_LAYERED
            | WS_EX_TOOLWINDOW
            | WS_EX_NOACTIVATE
            | if topmost { WS_EX_TOPMOST } else { 0 };
        let previous = CREATING.replace(Some(init));
        let created = CreateWindowExW(
            style,
            name,
            w!("Lens"),
            WS_POPUP,
            work.left + (work.right - work.left) / 2,
            work.top,
            1,
            1,
            null_mut(),
            null_mut(),
            instance,
            owner.cast_const(),
        );
        CREATING.set(previous);
        created
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_host_online(hwnd: HWND, owner: *mut c_void) -> bool {
    let Some(w) = window(hwnd).filter(|w| w.valid(owner)) else {
        return false;
    };
    if w.online.get() {
        return true;
    }
    unsafe {
        if !w.binding.topmost {
            SetPropW(hwnd, w!("LumeDesktopWidget"), 1usize as HANDLE);
        }
        if SetTimer(hwnd, TICK, 1000, None) == 0 {
            return false;
        }
        let hook = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            null_mut(),
            Some(foreground),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        if w.retired.get() {
            if !hook.is_null() {
                UnhookWinEvent(hook);
            }
            return false;
        }
        w.foreground.set(hook);
    }
    w.online.set(true);
    if w.watching.get() != 0 {
        reconcile_mouse();
    }
    true
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_host_watch(hwnd: HWND, owner: *mut c_void, watch: bool) {
    if let Some(w) = window(hwnd).filter(|w| w.valid(owner)) {
        w.watch(watch);
        reconcile_mouse();
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_host_menu(hwnd: HWND, owner: *mut c_void, open: bool) {
    if let Some(w) = window(hwnd).filter(|w| w.valid(owner)) {
        w.set_menu(open);
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_host_clipboard(hwnd: HWND, owner: *mut c_void, enabled: bool) -> bool {
    let Some(w) = window(hwnd).filter(|w| w.valid(owner)) else {
        return false;
    };
    if w.clipboard.get() != enabled {
        if enabled {
            let active = unsafe { AddClipboardFormatListener(hwnd) } != 0;
            w.clipboard.set(active && !w.retired.get());
        } else {
            w.clipboard.set(false);
            unsafe {
                RemoveClipboardFormatListener(hwnd);
            }
        }
    }
    w.clipboard.get()
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_host_visit(context: *mut c_void, action: Visit) {
    visit(|w| action(context, w.binding.owner));
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_host_destroy(hwnd: HWND, owner: *mut c_void) {
    let Some(w) = window(hwnd).filter(|w| w.valid(owner)) else {
        return;
    };
    w.deactivate();
    unsafe {
        if GetCapture() == hwnd {
            ReleaseCapture();
        }
        // WM_CAPTURECHANGED can destroy or replace this window.
        if window(hwnd).is_some_and(|current| Rc::ptr_eq(&current, &w)) && DestroyWindow(hwnd) == 0
        {
            w.forget();
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    extern "C" fn callback(_: *mut c_void, _: HWND, _: u32, wp: usize, _: isize) -> isize {
        wp as isize
    }
    fn mock(id: usize) -> Rc<Window> {
        let w = Window::attach(
            id as HWND,
            Binding {
                owner: (id + 10) as _,
                instance: 1usize as _,
                dispatch: callback,
                topmost: false,
            },
        );
        w.online.set(true);
        w
    }
    fn detach(w: &Window) {
        w.retire();
        w.forget();
    }
    #[test]
    fn mirror_iteration_survives_nested_destruction_and_replacement() {
        let first = mock(1);
        let second = mock(2);
        first.watch(true);
        second.watch(true);
        let old = second.generation;
        let mut visited = Vec::new();
        visit(|w| {
            visited.push(w.generation);
            detach(&second);
            let replacement = mock(2);
            assert!(!replacement.accepts(FOREGROUND, old));
            assert!(replacement.accepts(FOREGROUND, replacement.generation));
            let mut active = Vec::new();
            visit(|current| active.push(current.generation));
            assert_eq!(active, vec![first.generation, replacement.generation]);
            detach(&replacement);
            detach(w);
        });
        assert_eq!(visited, vec![first.generation]);
        assert!(window(first.hwnd).is_none() && window(second.hwnd).is_none());
        assert!(observer().is_none());
    }
    #[test]
    fn submenu_and_reopened_view_ignore_old_outside_click() {
        let first = mock(3);
        let second = mock(4);
        assert_eq!(observer(), None);
        first.watch(true);
        let previous = first.watching.get();
        assert!(first.accepts(OUTSIDE, previous));
        first.set_menu(true);
        assert!(!first.accepts(OUTSIDE, first.watching.get()));
        first.set_menu(false);
        assert!(!first.accepts(OUTSIDE, previous));
        first.watch(false);
        assert!(observer().is_none());
        first.watch(true);
        assert!(!first.accepts(OUTSIDE, previous));
        second.watch(true);
        detach(&first);
        assert_eq!(observer(), Some(second.binding.instance));
        assert!(!first.valid(first.binding.owner));
        let rect = RECT {
            left: -1920,
            top: -10,
            right: -1800,
            bottom: 30,
        };
        for (x, y, result) in [
            (-1920, -10, false),
            (-1801, 29, false),
            (-1800, 29, true),
            (-1919, 30, true),
            (-1921, -10, true),
        ] {
            assert_eq!(outside(rect, POINT { x, y }), result);
        }
        detach(&second);
        assert_eq!(observer(), None);
    }
    #[test]
    fn failed_attach_and_cross_owner_calls_do_not_reach_the_host() {
        let first = mock(5);
        let stale = 6usize as *mut c_void;
        lens_island_host_watch(first.hwnd, stale, true);
        lens_island_host_menu(first.hwnd, stale, true);
        lens_island_host_destroy(first.hwnd, stale);
        assert!(!lens_island_host_online(first.hwnd, stale));
        assert!(!lens_island_host_clipboard(first.hwnd, stale, true));
        assert!(!first.retired.get() && first.watching.get() == 0 && !first.menu.get());
        let mut init = CREATESTRUCTW {
            lpCreateParams: stale,
            ..Default::default()
        };
        let foreign = &mut init as *mut _ as isize;
        let result = unsafe { procedure(9usize as _, WM_NCCREATE, 0, foreign) };
        assert_eq!(result, 0);
        assert!(window(9usize as _).is_none());
        detach(&first);
    }
}

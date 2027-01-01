//! Modeless calendar editor. Windows owns raw edit/IME behavior, while the
//! model, draft, focus, picker, validation and save lifecycle live in Rust.
use super::{
    modal::{self, Form},
    picker, *,
};
use lens_core::productivity::desktop_calendar::{Draft, EditorLayout, Local, Rect as Dip};
use std::rc::Weak;
use windows_sys::Win32::System::{
    SystemInformation::GetTickCount64, Threading::GetCurrentThreadId,
};

const OUTSIDE: u32 = WM_APP + 532;
const TITLE: i32 = 101;
const START: i32 = 102;
const END: i32 = 103;
const LEAD: i32 = 104;
const NOTES: i32 = 105;
const SAVE: i32 = 106;
const CANCEL: i32 = 107;
const CLOSE: i32 = 108;
const REPEAT: i32 = 109;
const COLORS: [(&str, u32); 6] = [
    ("无颜色", CLR_INVALID),
    ("红色", 0x6169ff),
    ("橙色", 0x48a3ff),
    ("黄色", 0x5cd6f5),
    ("绿色", 0x9bd86b),
    ("蓝色", 0xffb465),
];
fn trigger(id: i32) -> bool {
    matches!(id, START | END | LEAD | REPEAT)
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Config {
    panel: modal::Panel,
    context: *mut c_void,
    free: extern "C" fn(*mut c_void),
    closed: extern "C" fn(*mut c_void),
    save: extern "C" fn(*mut c_void, *const c_void) -> bool,
    now: extern "C" fn(*mut c_void, *mut i64) -> bool,
    instance: HINSTANCE,
    owner: HWND,
    host: RECT,
    dpi: u32,
    editing: bool,
}
struct Lease(Config);
impl Drop for Lease {
    fn drop(&mut self) {
        (self.0.free)(self.0.context)
    }
}

struct Editor {
    me: Weak<Self>,
    lease: RefCell<Option<Rc<Lease>>>,
    window: Cell<HWND>,
    viewport: Cell<HWND>,
    form: Cell<HWND>,
    focus: HWND,
    enable: Cell<bool>,
    busy: Cell<bool>,
    scroll: Cell<f32>,
    error: Cell<&'static str>,
    layout: EditorLayout,
    tabs: RefCell<Vec<HWND>>,
    pending: Cell<Option<(i32, HWND)>>,
    picker: picker::ChildPicker,
    trigger: Cell<HWND>,
    suppress: Cell<(HWND, u64)>,
    hooks: Cell<(HHOOK, HHOOK)>,
    draft: RefCell<Box<Draft>>,
}
// Both hooks are bound to this UI thread. Only editor-local bounds are tested.
thread_local! {static WATCH:RefCell<Vec<Weak<Editor>>>=const{RefCell::new(Vec::new())};}
fn mouse_down(msg: u32) -> bool {
    matches!(
        msg,
        WM_LBUTTONDOWN
            | WM_RBUTTONDOWN
            | WM_MBUTTONDOWN
            | WM_NCLBUTTONDOWN
            | WM_NCRBUTTONDOWN
            | WM_NCMBUTTONDOWN
    )
}
fn outside(point: POINT) {
    let active = WATCH.with_borrow(Clone::clone);
    for owner in active {
        let Some(editor) = owner.upgrade() else {
            continue;
        };
        let Some(lease) = editor.lease() else {
            continue;
        };
        let w = editor.window.get();
        if w.is_null() || editor.busy.get() {
            continue;
        }
        unsafe {
            let inside = |hwnd: HWND| {
                let mut bounds = RECT::default();
                !hwnd.is_null()
                    && GetWindowRect(hwnd, &mut bounds) != 0
                    && PtInRect(&bounds, point) != 0
            };
            if PtInRect(&lease.0.host, point) != 0 && !inside(w) && !inside(editor.picker.window())
            {
                PostMessageW(w, OUTSIDE, 0, 0);
            }
        }
    }
}
unsafe extern "system" fn mouse_hook(code: i32, wp: usize, lp: isize) -> isize {
    unsafe {
        if code == HC_ACTION as i32 && mouse_down(wp as u32) && lp != 0 {
            outside((*(lp as *const MOUSEHOOKSTRUCT)).pt);
        }
        CallNextHookEx(null_mut(), code, wp, lp)
    }
}
unsafe extern "system" fn message_hook(code: i32, wp: usize, lp: isize) -> isize {
    unsafe {
        if code == HC_ACTION as i32 && wp == PM_REMOVE as usize && lp != 0 {
            let msg = &*(lp as *const MSG);
            if mouse_down(msg.message) {
                let mut point = POINT {
                    x: msg.lParam as i16 as i32,
                    y: (msg.lParam >> 16) as i16 as i32,
                };
                if matches!(
                    msg.message,
                    WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN
                ) {
                    ClientToScreen(msg.hwnd, &mut point);
                }
                outside(point);
            }
        }
        CallNextHookEx(null_mut(), code, wp, lp)
    }
}

impl Editor {
    fn lease(&self) -> Option<Rc<Lease>> {
        self.lease.borrow().clone()
    }
    fn watch(&self) -> bool {
        unsafe {
            let thread = GetCurrentThreadId();
            let mouse = SetWindowsHookExW(WH_MOUSE, Some(mouse_hook), null_mut(), thread);
            let messages = SetWindowsHookExW(WH_GETMESSAGE, Some(message_hook), null_mut(), thread);
            self.hooks.set((mouse, messages));
            if mouse.is_null() || messages.is_null() {
                return false;
            }
        }
        WATCH.with_borrow_mut(|set| set.push(self.me.clone()));
        true
    }
    fn unwatch(&self) {
        WATCH.with_borrow_mut(|set| set.retain(|e| e.strong_count() != 0 && !e.ptr_eq(&self.me)));
        let (a, b) = self.hooks.take();
        for hook in [a, b] {
            if !hook.is_null() {
                unsafe {
                    UnhookWindowsHookEx(hook);
                }
            }
        }
    }
    fn close(&self, restore: bool, notify: bool) {
        let Some(lease) = self.lease.take() else {
            return;
        };
        let p = &lease.0;
        self.unwatch();
        self.picker.close(false);
        modal::clear_child(self.form.take());
        modal::clear_child(self.viewport.take());
        self.destroy();
        self.pending.take();
        self.tabs.borrow_mut().clear();
        unsafe {
            if self.enable.replace(false) && IsWindow(p.owner) != 0 {
                EnableWindow(p.owner, 1);
            }
            if restore && IsWindow(p.owner) != 0 && IsWindowEnabled(p.owner) != 0 {
                SetActiveWindow(p.owner);
                SetFocus(if IsWindow(self.focus) != 0 {
                    self.focus
                } else {
                    p.owner
                });
            }
        }
        if notify {
            (p.closed)(p.context);
        }
    }
    fn open(self: &Rc<Self>) -> bool {
        let Some(lease) = self.lease() else {
            return false;
        };
        let p = &lease.0;
        let surface = &p.panel.surface;
        let panel = self.layout.panel();
        let px = |v| modal::px(v, p.dpi);
        let left = p.host.left + px(panel.x);
        let top = p.host.top + px(panel.y);
        let anchor = RECT {
            left,
            top,
            right: left + px(panel.w),
            bottom: top + px(panel.h),
        };
        let title = if p.editing {
            w!("编辑日程")
        } else {
            w!("新建日程")
        };
        let w = modal::create::<_, false>(
            self,
            p.instance,
            w!("LumeCalendarTodoEditor"),
            title,
            p.owner,
            anchor,
            WS_POPUP | WS_CLIPCHILDREN,
            WS_EX_TOOLWINDOW | WS_EX_CONTROLPARENT,
        );
        if w.is_null() || self.window.get() != w {
            return false;
        }
        (p.panel.register)(w, p.owner);
        let child = |parent, label, style| {
            modal::create::<_, true>(
                self,
                p.instance,
                w!("LumeCalendarTodoForm"),
                label,
                parent,
                RECT::default(),
                WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN | style,
                WS_EX_CONTROLPARENT,
            )
        };
        let viewport = child(w, w!("日程可滚动表单"), WS_CLIPSIBLINGS);
        self.viewport.set(viewport);
        if viewport.is_null() {
            return false;
        }
        let form = child(viewport, w!("日程字段"), 0);
        self.form.set(form);
        if form.is_null() {
            return false;
        }
        let (title, notes) = {
            let d = self.draft.borrow();
            (d.title.clone(), d.notes.clone())
        };
        let button = |parent, id, label: &str| {
            !surface
                .add(parent, w, w!("BUTTON"), label, id, BS_OWNERDRAW as u32)
                .is_null()
        };
        let edit = |id, label: &str, style, limit| {
            let h = surface.add(form, w, w!("EDIT"), label, id, style);
            if h.is_null() {
                return false;
            }
            unsafe {
                SendMessageW(h, EM_SETLIMITTEXT, limit, 0);
            }
            true
        };
        if !edit(TITLE, &title, ES_AUTOHSCROLL as u32, 500) {
            return false;
        }
        for (id, label) in [
            (START, "开始时间"),
            (END, "结束时间"),
            (LEAD, "提前提醒"),
            (REPEAT, "重复"),
        ] {
            if !button(form, id, label) {
                return false;
            }
        }
        for (i, (name, _)) in COLORS.iter().enumerate() {
            if !button(form, 120 + i as i32, name) {
                return false;
            }
        }
        if !edit(
            NOTES,
            &notes,
            (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32,
            10000,
        ) || !button(w, SAVE, if p.editing { "保存" } else { "添加" })
            || !button(w, CANCEL, "取消编辑")
            || !button(w, CLOSE, "×")
        {
            return false;
        }
        unsafe {
            ShowWindow(
                self.get(CANCEL),
                if p.editing { SW_SHOWNA } else { SW_HIDE },
            );
        }
        (surface.round)(w, 8. * p.dpi as f32 / 96.);
        self.tabs.replace(
            [
                TITLE, START, END, LEAD, REPEAT, 120, 121, 122, 123, 124, 125, NOTES, CANCEL, SAVE,
                CLOSE,
            ]
            .into_iter()
            .map(|id| self.get(id))
            .collect(),
        );
        self.layout.place(0., |id, r| {
            modal::move_to(
                match id {
                    -1 => viewport,
                    -2 => form,
                    _ => self.get(id),
                },
                r,
                p.dpi,
            )
        });
        self.refresh();
        if self.window.get() != w {
            return false;
        }
        surface.attach(w, false, 8., false);
        if !self.watch() {
            return false;
        }
        unsafe {
            self.enable.set(IsWindowEnabled(p.owner) != 0);
            if self.enable.get() {
                EnableWindow(p.owner, 0);
            }
        }
        if self.window.get() == w {
            surface.show(self.get(TITLE));
        }
        true
    }
    fn refresh(&self) {
        let labels = self.draft.borrow().labels();
        for (id, text) in [START, END, LEAD, REPEAT].into_iter().zip(labels) {
            if self.window.get().is_null() {
                return;
            }
            modal::set_text(self.get(id), &text);
        }
        if !self.window.get().is_null() {
            unsafe {
                InvalidateRect(self.form.get(), null(), 1);
                InvalidateRect(self.window.get(), null(), 0);
            }
        }
    }
    fn scroll(&self, amount: f32) {
        let Some(lease) = self.lease() else { return };
        let (scroll, rect) = self.layout.viewport(amount);
        self.scroll.set(scroll);
        modal::move_to(self.form.get(), rect, lease.0.dpi);
        if !self.viewport.get().is_null() {
            unsafe {
                InvalidateRect(self.viewport.get(), null(), 1);
            }
            lease.0.panel.surface.refresh();
        }
    }
    fn focus(&self, ctrl: HWND, dpi: u32) {
        unsafe {
            let picker = self.picker.window();
            if !picker.is_null() && IsChild(picker, ctrl) == 0 {
                self.picker.close(false)
            }
            let form = self.form.get();
            if form.is_null() || IsChild(form, ctrl) == 0 {
                return;
            }
            let mut r = RECT::default();
            GetWindowRect(ctrl, &mut r);
            let mut pt = POINT {
                x: r.left,
                y: r.top,
            };
            ScreenToClient(form, &mut pt);
            let s = 96. / dpi as f32;
            let bounds = Dip {
                x: pt.x as f32 * s,
                y: pt.y as f32 * s,
                w: (r.right - r.left) as f32 * s,
                h: (r.bottom - r.top) as f32 * s,
            };
            self.scroll(self.layout.reveal(self.scroll.get(), bounds));
        }
    }
    fn feedback(&self, error: &'static str) {
        self.error.set(error);
        if !self.window.get().is_null() {
            unsafe {
                InvalidateRect(self.window.get(), null(), 0);
            }
        }
    }
    fn submit(&self) {
        if self.busy.get() {
            return;
        }
        let Some(lease) = self.lease() else { return };
        let title = modal::control_text(self.get(TITLE));
        let notes = modal::control_text(self.get(NOTES));
        let ready = self.draft.borrow().prepare(&title, &notes);
        let patch = match ready {
            Ok(v) => v,
            Err(e) => {
                self.feedback(e);
                return;
            }
        };
        self.busy.set(true);
        self.picker.close(false);
        let tabs = self.tabs.borrow().clone();
        for &w in &tabs {
            unsafe {
                EnableWindow(w, 0);
            }
        }
        if self.window.get().is_null() {
            return;
        }
        let ok = patch.dispatch(|edit| (lease.0.save)(lease.0.context, edit));
        if self.window.get().is_null() {
            return;
        }
        self.busy.set(false);
        if ok {
            self.close(false, true);
            return;
        }
        for w in tabs {
            unsafe {
                EnableWindow(w, 1);
            }
        }
        self.feedback("保存失败，请重试；填写内容已保留");
        modal::restore(self.get(SAVE));
    }

    fn now(&self) -> Option<Local> {
        let lease = self.lease()?;
        let mut timestamp = 0;
        if !(lease.0.now)(lease.0.context, &mut timestamp) || self.window.get().is_null() {
            return None;
        }
        self.draft.borrow().local(timestamp)
    }
    fn pick(&self, id: i32) {
        let Some(lease) = self.lease() else { return };
        let p = &lease.0;
        let trigger = self.get(id);
        let (suppressed, deadline) = self.suppress.take();
        if suppressed == trigger && unsafe { GetTickCount64() } <= deadline {
            return;
        }
        if !self.picker.window().is_null() {
            let same = self.trigger.get() == trigger;
            self.picker.close(same);
            if same {
                return;
            }
        }
        self.trigger.set(trigger);
        let mode = match id {
            REPEAT => picker::Mode::Repeat(self.draft.borrow().recurrence()),
            LEAD => {
                let (kind, ms) = self.draft.borrow().reminder();
                picker::Mode::Reminder(kind, ms)
            }
            _ => {
                let Some(today) = self.now() else { return };
                let d = self.draft.borrow();
                let value = if id == START { d.start } else { d.end };
                picker::Mode::Date(value.unwrap_or(today), today)
            }
        };
        let w = self.window.get();
        if w.is_null() {
            return;
        }
        let panel = &p.panel;
        let surface = (panel.make)(p.context, p.dpi);
        let handler = PickerEvents {
            owner: self.me.clone(),
            id,
            context: surface.context,
            free: panel.dispose,
        };
        self.picker.open(
            p.instance,
            w,
            trigger,
            p.host,
            p.dpi,
            false,
            mode,
            surface,
            Box::new(handler),
        );
    }
    fn mouse(&self, source: HWND) {
        if self.picker.window().is_null() || !trigger(unsafe { GetDlgCtrlID(source) }) {
            return;
        }
        let same = self.trigger.get() == source;
        self.picker.close(false);
        if same {
            self.suppress
                .set((source, unsafe { GetTickCount64() }.saturating_add(500)))
        } else {
            self.suppress.take();
        }
    }
    fn action(&self, id: i32) {
        if self.busy.get() {
            return;
        }
        match id {
            SAVE => self.submit(),
            CLOSE | CANCEL => self.close(true, true),
            120..=125 => {
                self.draft.borrow_mut().color = id - 120;
                self.refresh();
            }
            _ if trigger(id) => self.pick(id),
            _ => {}
        }
    }
    fn key(&self, key: u32, source: HWND) -> isize {
        let id = unsafe { GetDlgCtrlID(source) };
        let ctrl = unsafe { GetKeyState(VK_CONTROL as i32) } < 0;
        match EditorLayout::key(key, id, ctrl, false, false) {
            1 => {
                if !self.picker.window().is_null() {
                    self.picker.close(true)
                } else if !self.busy.get() {
                    self.close(true, true)
                }
            }
            2 => modal::focus(&self.tabs, source),
            4 => self.submit(),
            5 => self.action(id),
            _ => return 0,
        }
        1
    }
    fn draw(&self, p: &Config, w: HWND, dc: HDC) {
        let fields = w == self.form.get();
        let surface = &p.panel.surface;
        p.panel.clear(w, dc);
        if !fields && w != self.window.get() {
            return;
        }
        if !fields {
            surface.background(w, dc);
        }
        let day = self.draft.borrow().start.unwrap_or_default().date;
        self.layout.draw(
            fields,
            p.editing,
            p.panel.capturing(),
            day,
            surface.foreground.swap_bytes() >> 8,
            self.error.get(),
            |cmd| modal::draw(dc, p.dpi, cmd),
        );
    }
    fn button(&self, s: &modal::Surface, item: &DRAWITEMSTRUCT) {
        let id = item.CtlID as i32;
        let color = COLORS.get((id - 120) as usize);
        let style = if color.is_some() {
            3
        } else if id == SAVE {
            1
        } else if trigger(id) {
            2
        } else {
            0
        };
        let selected = color.is_some() && self.draft.borrow().color == id - 120;
        (s.button)(
            s.context,
            item,
            selected,
            color.map_or(CLR_INVALID, |v| v.1),
            style,
            false,
            false,
            if id == CLOSE { 24 } else { 13 },
        );
    }
}
struct PickerEvents {
    owner: Weak<Editor>,
    id: i32,
    context: *mut c_void,
    free: extern "C" fn(*mut c_void),
}
impl Drop for PickerEvents {
    fn drop(&mut self) {
        (self.free)(self.context)
    }
}
impl PickerEvents {
    fn owner(&self) -> Option<Rc<Editor>> {
        self.owner.upgrade().filter(|e| !e.window.get().is_null())
    }
}
impl picker::Events for PickerEvents {
    fn date(&self, v: Local) -> bool {
        let Some(owner) = self.owner() else {
            return false;
        };
        let ok = owner.draft.borrow_mut().set_date(self.id == START, v);
        owner.refresh();
        owner.feedback(if ok {
            ""
        } else {
            "该本地时间无效，请重新选择"
        });
        ok
    }
    fn now(&self, v: &mut Local) -> bool {
        if let Some(value) = self.owner().and_then(|owner| owner.now()) {
            *v = value;
            true
        } else {
            false
        }
    }
    fn reminder(&self, none: bool, ms: i64) {
        if let Some(owner) = self.owner() {
            owner.draft.borrow_mut().set_reminder(none, ms);
            owner.refresh();
        }
    }
    fn choice(&self, index: i32) {
        if let Some(owner) = self.owner() {
            owner.draft.borrow_mut().set_recurrence(index);
            owner.refresh();
        }
    }
}

impl Form for Editor {
    fn window(&self) -> &Cell<HWND> {
        &self.window
    }
    fn get(&self, id: i32) -> HWND {
        let parent = if matches!(id, SAVE | CANCEL | CLOSE) {
            self.window.get()
        } else {
            self.form.get()
        };
        unsafe { GetDlgItem(parent, id) }
    }
    fn event(&self, w: HWND, msg: u32, wp: usize, lp: isize) -> Option<isize> {
        let lease = self.lease()?;
        let p = &lease.0;
        let surface = &p.panel.surface;
        let id = (wp & 0xffff) as i32;
        let source = lp as HWND;
        let child = w == self.form.get() || w == self.viewport.get();
        unsafe {
            match msg {
                WM_ERASEBKGND => return Some(1),
                WM_PAINT => {
                    let mut ps = PAINTSTRUCT::default();
                    let dc = BeginPaint(w, &mut ps);
                    self.draw(p, w, dc);
                    EndPaint(w, &ps);
                    if !self.window.get().is_null() {
                        surface.refresh();
                    }
                }
                WM_PRINTCLIENT => self.draw(p, w, wp as HDC),
                WM_MOUSEWHEEL => self.scroll(self.scroll.get() + modal::wheel(wp)),
                WM_LBUTTONDOWN => self.picker.close(false),
                WM_COMMAND | WM_DRAWITEM | WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC if child => {
                    return Some(SendMessageW(self.window.get(), msg, wp, lp));
                }
                _ if child => return None,
                WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => {
                    return Some(surface.color(wp as HDC, source));
                }
                WM_DRAWITEM if lp != 0 => {
                    self.button(surface, &*(lp as *const DRAWITEMSTRUCT));
                    return Some(1);
                }
                WM_COMMAND => {
                    if (wp >> 16) as u16 == BN_CLICKED as u16
                        && self.pending.get().is_none()
                        && !source.is_null()
                        && self.get(id) == source
                    {
                        self.pending.set(Some((id, source)));
                        if PostMessageW(w, modal::ACTION, wp, lp) == 0 {
                            self.pending.take();
                        }
                    }
                }
                modal::ACTION => {
                    if self.pending.take() == Some((id, source)) && self.get(id) == source {
                        self.action(id)
                    }
                }
                controls::MOUSE => self.mouse(source),
                controls::FOCUS => self.focus(source, p.dpi),
                controls::KEY => return Some(self.key(wp as u32, source)),
                WM_ACTIVATEAPP => {
                    if wp == 0 {
                        self.picker.close(false)
                    }
                }
                OUTSIDE | WM_CLOSE => {
                    if !self.busy.get() {
                        self.close(true, true)
                    }
                }
                WM_NCDESTROY => {
                    self.close(false, true);
                    return None;
                }
                _ => return None,
            }
        }
        Some(0)
    }
}

const _: () = assert!(size_of::<Config>() == 216);
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_editor_new(cfg: &Config, draft: *mut Draft) -> *const Editor {
    let lease = Rc::new(Lease(*cfg));
    if draft.is_null() {
        return null();
    }
    let draft = unsafe { Box::from_raw(draft) };
    let p = cfg;
    let s = 96. / p.dpi as f32;
    let layout = EditorLayout::new(
        (p.host.right - p.host.left) as f32 * s,
        (p.host.bottom - p.host.top) as f32 * s,
    );
    Rc::into_raw(Rc::new_cyclic(|me| Editor {
        me: me.clone(),
        lease: RefCell::new(Some(lease)),
        window: Cell::default(),
        viewport: Cell::default(),
        form: Cell::default(),
        focus: unsafe { GetFocus() },
        enable: Cell::new(false),
        busy: Cell::new(false),
        scroll: Cell::new(0.),
        error: Cell::new(""),
        layout,
        tabs: RefCell::default(),
        pending: Cell::new(None),
        picker: picker::ChildPicker::default(),
        trigger: Cell::default(),
        suppress: Cell::default(),
        hooks: Cell::default(),
        draft: RefCell::new(draft),
    }))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_editor_open(ptr: *const Editor) -> bool {
    if ptr.is_null() {
        return false;
    }
    let editor = unsafe { modal::keep(ptr) };
    if editor.open() {
        true
    } else {
        editor.close(false, false);
        false
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_editor_free(ptr: *const Editor, restore: bool, notify: bool) {
    if !ptr.is_null() {
        unsafe { Rc::from_raw(ptr) }.close(restore, notify)
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_editor_window(ptr: *const Editor) -> HWND {
    if ptr.is_null() {
        null_mut()
    } else {
        unsafe { (*ptr).window.get() }
    }
}

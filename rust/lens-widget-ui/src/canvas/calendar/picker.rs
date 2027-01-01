//! Date/time, reminder and repeat pickers. Callbacks may close the picker
//! or replace it while a control is still processing a Win32 notification.
use super::{
    modal::{self, Form},
    *,
};
use lens_core::productivity::{
    Date,
    desktop_calendar::{Local, Popup, Rect as Dip},
    month_length,
};

const YEAR: i32 = 201;
const MONTH: i32 = 202;
const HOUR: i32 = 205;
const MINUTE: i32 = 206;
const NOW: i32 = 207;
const DONE: i32 = 208;
const CANCEL: i32 = 209;
const NUMBER: i32 = 210;
const NONE: i32 = 211;
const DEC: i32 = 212;
const INC: i32 = 213;
const CHOICE: i32 = 500;
const MAX_MINUTES: i32 = 525600;

#[repr(C)]
#[derive(Clone, Copy)]
struct Binding {
    surface: modal::Surface,
    ctx: *mut c_void,
    free: extern "C" fn(*mut c_void),
    date: extern "C" fn(*mut c_void, Local) -> bool,
    now: extern "C" fn(*mut c_void, *mut Local) -> bool,
    reminder: extern "C" fn(*mut c_void, bool, i64),
    choice: extern "C" fn(*mut c_void, i32),
}
pub(super) trait Events {
    fn date(&self, value: Local) -> bool;
    fn now(&self, output: &mut Local) -> bool;
    fn reminder(&self, none: bool, lead: i64);
    fn choice(&self, index: i32);
}
struct Host {
    surface: modal::Surface,
    events: Box<dyn Events>,
}
struct Foreign(Binding);
impl Events for Foreign {
    fn date(&self, value: Local) -> bool {
        (self.0.date)(self.0.ctx, value)
    }
    fn now(&self, out: &mut Local) -> bool {
        (self.0.now)(self.0.ctx, out)
    }
    fn choice(&self, id: i32) {
        (self.0.choice)(self.0.ctx, id)
    }
    fn reminder(&self, none: bool, ms: i64) {
        (self.0.reminder)(self.0.ctx, none, ms)
    }
}
impl Drop for Foreign {
    fn drop(&mut self) {
        (self.0.free)(self.0.ctx);
    }
}
#[repr(C)]
struct Params {
    binding: Binding,
    input: Request,
}
#[repr(C)]
#[derive(Default)]
struct Request {
    instance: HINSTANCE,
    owner: HWND,
    trigger: HWND,
    host: RECT,
    dpi: u32,
    numeric: bool,
    opaque: bool,
    value: Local,
    today: Local,
    reminder: i32,
    lead: i64,
    labels: *const *const u16,
    count: i32,
    chosen: i32,
}
const _: () = assert!(
    size_of::<modal::Surface>() == 96 && size_of::<Local>() == 28 && size_of::<Params>() == 280
);

struct Picker {
    binding: RefCell<Option<Rc<Host>>>,
    window: Cell<HWND>,
    trigger: HWND,
    dpi: u32,
    host: RECT,
    numeric: bool,
    options: i32,
    chosen: i32,
    value: Cell<Local>,
    today: Cell<Local>,
    model: RefCell<Popup>,
    updating: Cell<bool>,
    tabs: RefCell<Vec<HWND>>,
    pending: Cell<Option<(i32, HWND)>>,
    error: Cell<&'static str>,
}

fn initial_minutes(kind: i32, lead: i64) -> i64 {
    if kind == 1 && (0..=i64::from(MAX_MINUTES) * 60000).contains(&lead) && lead % 60000 == 0 {
        lead / 60000
    } else {
        10
    }
}
impl Picker {
    fn close(&self, restore: bool) {
        let Some(host) = self.binding.borrow_mut().take() else {
            return;
        };
        self.destroy();
        self.pending.take();
        self.tabs.borrow_mut().clear();
        drop(host);
        if restore {
            modal::restore(self.trigger);
        }
    }

    fn binding(&self) -> Option<Rc<Host>> {
        self.binding.borrow().clone()
    }

    fn open(self: &Rc<Self>, p: &Request) -> bool {
        let Some(host) = self.binding() else {
            return false;
        };
        let surface = &host.surface;
        let title = if self.options > 0 {
            w!("重复")
        } else if self.numeric {
            w!("提前提醒分钟数")
        } else {
            w!("选择日期时间")
        };
        let w = modal::create::<_, false>(
            self,
            p.instance,
            w!("LumeCalendarTodoPicker"),
            title,
            p.owner,
            RECT {
                right: p.host.left + 1,
                bottom: p.host.top + 1,
                ..p.host
            },
            WS_POPUP | WS_CLIPCHILDREN,
            WS_EX_TOOLWINDOW | WS_EX_CONTROLPARENT,
        );
        if w.is_null() || self.window.get() != w {
            return false;
        }
        (surface.register)(w, p.owner);
        let add = |kind, label: &str, id, style| {
            if self.window.get() != w {
                return false;
            }
            !surface.add(w, w, kind, label, id, style).is_null()
        };
        let button = |id, label: &str| add(w!("BUTTON"), label, id, BS_OWNERDRAW as u32);
        let edit = |id, limit| {
            if !add(
                w!("EDIT"),
                "",
                id,
                WS_BORDER
                    | (ES_NUMBER | ES_CENTER | if id == NUMBER { ES_AUTOHSCROLL } else { 0 })
                        as u32,
            ) {
                return false;
            }
            unsafe {
                SendMessageW(self.get(id), EM_SETLIMITTEXT, limit, 0);
            }
            true
        };
        let first;
        if self.options > 0 {
            for i in 0..self.options {
                let text =
                    unsafe { PCWSTR(*p.labels.add(i as usize)).to_string() }.unwrap_or_default();
                if !button(CHOICE + i, &text) {
                    return false;
                }
            }
            first = CHOICE + self.chosen.max(0);
        } else if self.numeric {
            if !(button(DEC, "−")
                && edit(NUMBER, 6)
                && button(INC, "+")
                && add(w!("BUTTON"), "不提醒", NONE, BS_AUTOCHECKBOX as u32)
                && button(CANCEL, "取消")
                && button(DONE, "完成"))
            {
                return false;
            }
            modal::set_text(
                self.get(NUMBER),
                &initial_minutes(p.reminder, p.lead).to_string(),
            );
            unsafe {
                SendMessageW(self.get(NONE), BM_SETCHECK, usize::from(p.reminder == 0), 0);
            }
            self.toggle();
            first = if p.reminder == 0 { NONE } else { NUMBER };
        } else {
            if !(button(200, "‹")
                && edit(YEAR, 4)
                && edit(MONTH, 2)
                && button(203, "▦")
                && button(204, "›"))
            {
                return false;
            }
            for i in 0..42 {
                if !button(300 + i, "") {
                    return false;
                }
            }
            for i in 0..12 {
                if !button(400 + i, &format!("{}月", i + 1)) {
                    return false;
                }
            }
            if !(edit(HOUR, 2) && edit(MINUTE, 2) && button(NOW, "此刻") && button(DONE, "完成"))
            {
                return false;
            }
            self.write();
            first = YEAR;
        }
        self.layout();
        if self.window.get() != w {
            return false;
        }
        surface.attach(w, p.opaque, 8., true);
        if self.window.get() == w {
            surface.show(self.get(first));
        }
        true
    }
    fn none(&self) -> bool {
        unsafe { SendMessageW(self.get(NONE), BM_GETCHECK, 0, 0) == BST_CHECKED as isize }
    }
    fn toggle(&self) {
        let enabled = !self.none();
        for id in [NUMBER, DEC, INC] {
            unsafe {
                EnableWindow(self.get(id), enabled as i32);
            }
        }
    }
    fn write(&self) {
        let v = self.value.get();
        let prior = self.updating.replace(true);
        for (id, n) in [
            (YEAR, v.date.year),
            (MONTH, v.date.month),
            (HOUR, v.hour),
            (MINUTE, v.minute),
        ] {
            modal::set_text(self.get(id), &n.to_string());
        }
        self.updating.set(prior);
    }
    fn read(&self) -> bool {
        let n = |id, min, max| modal::number(self.get(id), min, max);
        let (Some(year), Some(month), Some(hour), Some(minute)) = (
            n(YEAR, 1, 9999),
            n(MONTH, 1, 12),
            n(HOUR, 0, 23),
            n(MINUTE, 0, 59),
        ) else {
            self.error("请输入有效年、月、小时和分钟");
            return false;
        };
        let day = self.value.get().date.day.min(month_length(year, month));
        self.value.set(Local {
            date: Date::new(year, month, day),
            hour,
            minute,
            second: 0,
            ms: 0,
        });
        true
    }
    fn error(&self, message: &'static str) {
        self.error.set(message);
        if !self.window.get().is_null() {
            unsafe {
                InvalidateRect(self.window.get(), null(), 0);
            }
        }
    }
    fn layout(&self) {
        let w = self.window.get();
        let Some(host) = self.binding() else { return };
        if w.is_null() {
            return;
        }
        let previous = self.updating.replace(true);
        let mut anchor = RECT::default();
        unsafe {
            GetWindowRect(self.trigger, &mut anchor);
        }
        let scale = 96. / self.dpi as f32;
        let dip = |r: RECT| Dip {
            x: (r.left - self.host.left) as f32 * scale,
            y: (r.top - self.host.top) as f32 * scale,
            w: (r.right - r.left) as f32 * scale,
            h: (r.bottom - r.top) as f32 * scale,
        };
        let (rect, controls) = self.model.borrow_mut().layout(
            dip(self.host),
            dip(anchor),
            self.value.get().date,
            self.today.get().date,
        );
        let px = |v| modal::px(v, self.dpi);
        unsafe {
            SetWindowPos(
                w,
                null_mut(),
                self.host.left + px(rect.x),
                self.host.top + px(rect.y),
                px(rect.w),
                px(rect.h),
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        if self.window.get() != w {
            return;
        }
        let surface = &host.surface;
        (surface.round)(w, 8. * self.dpi as f32 / 96.);
        let mut tabs = Vec::with_capacity(controls.len());
        for (id, box_dip, visible) in controls {
            if self.window.get() != w {
                return;
            }
            let ctrl = self.get(id);
            if (300..500).contains(&id) {
                unsafe {
                    ShowWindow(ctrl, if visible { SW_SHOWNA } else { SW_HIDE });
                }
            }
            if !visible {
                continue;
            }
            let day = self.model.borrow().day(id);
            if let Some((date, selectable, _, _)) = day {
                modal::set_text(ctrl, &date.day.to_string());
                unsafe {
                    EnableWindow(ctrl, selectable as i32);
                }
            }
            modal::move_to(ctrl, box_dip, self.dpi);
            tabs.push(ctrl);
        }
        self.tabs.replace(tabs);
        self.updating.set(previous);
        if self.window.get() == w {
            unsafe {
                InvalidateRect(w, null(), 1);
            }
            surface.refresh();
        }
    }
    fn publish(&self, finish: bool) {
        if !self.read() {
            return;
        }
        let Some(host) = self.binding() else { return };
        let accepted = host.events.date(self.value.get());
        if self.window.get().is_null() {
            return;
        }
        if !accepted {
            self.error("该本地时间无效，请重新选择");
            return;
        }
        self.error("");
        if finish {
            self.close(true)
        } else {
            self.layout()
        }
    }
    fn action(&self, id: i32) {
        let Some(host) = self.binding() else { return };
        let binding = &host.events;
        if self.options > 0 {
            if (CHOICE..CHOICE + self.options).contains(&id) {
                self.close(true);
                binding.choice(id - CHOICE);
            }
            return;
        }
        if self.numeric {
            match id {
                CANCEL => self.close(true),
                NONE => self.toggle(),
                DEC | INC => {
                    let ctrl = self.get(NUMBER);
                    let n = modal::number(ctrl, 0, MAX_MINUTES).unwrap_or(10);
                    modal::set_text(
                        ctrl,
                        &(n + if id == DEC { -1 } else { 1 })
                            .clamp(0, MAX_MINUTES)
                            .to_string(),
                    );
                }
                DONE => {
                    let none = self.none();
                    let minutes = if none {
                        0
                    } else if let Some(n) = modal::number(self.get(NUMBER), 0, MAX_MINUTES) {
                        n
                    } else {
                        self.error("请输入 0～525600 的整数");
                        return;
                    };
                    self.close(true);
                    binding.reminder(none, i64::from(minutes) * 60000);
                }
                _ => {}
            }
            return;
        }
        if id == DONE {
            self.publish(true);
            return;
        }
        if id == NOW {
            let mut now = self.today.get();
            let ok = binding.now(&mut now);
            if self.window.get().is_null() {
                return;
            }
            if !ok {
                self.error("当前时间不可用，请重试");
                return;
            }
            self.today.set(now);
            self.value.set(Local {
                second: 0,
                ms: 0,
                ..now
            });
            self.model.borrow_mut().show_days();
            self.write();
            self.publish(false);
            return;
        }
        if !self.read() {
            return;
        }
        let mut v = self.value.get();
        let result = self.model.borrow_mut().action(id, &mut v.date);
        self.value.set(v);
        if result == 0 {
            return;
        }
        if result != 1 {
            self.write();
        }
        if result == 4 {
            self.publish(false)
        } else {
            self.layout();
            if result == 3 {
                modal::restore(self.get(300));
            }
        }
    }
    fn key(&self, key: u16, source: HWND) -> isize {
        let id = unsafe { GetDlgCtrlID(source) };
        match key {
            VK_ESCAPE => self.close(true),
            VK_TAB => modal::focus(&self.tabs, source),
            VK_RETURN => self.action(if matches!(id, NUMBER | YEAR | MONTH | HOUR | MINUTE) {
                DONE
            } else {
                id
            }),
            _ => {
                let next = self
                    .model
                    .borrow()
                    .next(self.value.get().date, id, key as u32);
                if next == 0 {
                    return 0;
                }
                modal::restore(self.get(next));
            }
        }
        1
    }
    fn draw(&self, dc: HDC, surface: &modal::Surface) {
        surface.background(self.window.get(), dc);
        let rgb = surface.foreground.swap_bytes() >> 8;
        self.model
            .borrow()
            .draw(rgb, self.error.get(), |cmd| modal::draw(dc, self.dpi, cmd));
    }
}

impl Form for Picker {
    fn window(&self) -> &Cell<HWND> {
        &self.window
    }
    fn event(&self, w: HWND, msg: u32, wp: usize, lp: isize) -> Option<isize> {
        let host = self.binding()?;
        let surface = &host.surface;
        let id = (wp & 0xffff) as i32;
        let notice = ((wp >> 16) & 0xffff) as u32;
        let source = lp as HWND;
        unsafe {
            match msg {
                WM_ERASEBKGND => return Some(1),
                WM_PAINT => {
                    let mut ps = PAINTSTRUCT::default();
                    let dc = BeginPaint(w, &mut ps);
                    self.draw(dc, surface);
                    EndPaint(w, &ps);
                    if self.window.get() == w {
                        surface.refresh();
                    }
                }
                WM_PRINTCLIENT => self.draw(wp as HDC, surface),
                WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORBTN => {
                    return Some(surface.color(wp as HDC, source));
                }
                WM_DRAWITEM if lp != 0 => {
                    let item = &*(lp as *const DRAWITEMSTRUCT);
                    let id = item.CtlID as i32;
                    let date = self.value.get().date;
                    let day = self.model.borrow().day(id);
                    let (selected, today, muted) = if let Some((cell, _, today, current)) = day {
                        (date == cell, today, !current)
                    } else {
                        let selected = if (400..412).contains(&id) {
                            date.month == id - 399
                        } else {
                            self.options > 0 && id - CHOICE == self.chosen
                        };
                        (selected, false, false)
                    };
                    surface.button(item, selected, today, muted);
                    return Some(1);
                }
                WM_COMMAND => {
                    // Do not destroy or relayout a BUTTON from inside its click.
                    if notice == BN_CLICKED
                        && self.pending.get().is_none()
                        && !source.is_null()
                        && self.get(id) == source
                    {
                        self.pending.set(Some((id, source)));
                        if PostMessageW(w, modal::ACTION, wp, lp) == 0 {
                            self.pending.set(None);
                        }
                    } else if notice == EN_KILLFOCUS
                        && !self.numeric
                        && self.options == 0
                        && !self.updating.get()
                        && self.read()
                    {
                        if matches!(id, HOUR | MINUTE) {
                            self.publish(false)
                        } else {
                            self.layout()
                        }
                    }
                }
                modal::ACTION => {
                    if self.pending.take() == Some((id, source)) && self.get(id) == source {
                        self.action(id);
                    }
                }
                controls::KEY => return Some(self.key(wp as u16, source)),
                controls::FOCUS => {
                    let mut r = RECT::default();
                    GetWindowRect(source, &mut r);
                    let mut origin = POINT {
                        x: r.left,
                        y: r.top,
                    };
                    ScreenToClient(w, &mut origin);
                    let top = origin.y as f32 * 96. / self.dpi as f32;
                    let bottom = top + (r.bottom - r.top) as f32 * 96. / self.dpi as f32;
                    let moved = self.model.borrow_mut().reveal(top, bottom);
                    if moved {
                        self.layout();
                    }
                }
                WM_MOUSEWHEEL => {
                    self.model
                        .borrow_mut()
                        .scroll(-(notice as i16 as f32) / 120. * 48.);
                    self.layout();
                }
                WM_ACTIVATEAPP => {
                    if wp == 0 {
                        self.close(false)
                    }
                }
                WM_ACTIVATE => {
                    if id == WA_INACTIVE as i32 && source != w {
                        self.close(false)
                    }
                }
                WM_CLOSE => self.close(true),
                WM_NCDESTROY => {
                    self.close(false);
                    return None;
                }
                _ => return None,
            }
        }
        Some(0)
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_picker_new(p: &Params) -> *const Picker {
    let host = Host {
        surface: p.binding.surface,
        events: Box::new(Foreign(p.binding)),
    };
    new(&p.input, host).map_or(null(), Rc::into_raw)
}
fn new(p: &Request, host: Host) -> Option<Rc<Picker>> {
    if p.dpi == 0
        || p.count < 0
        || p.count > u16::MAX as i32 - CHOICE + 1
        || p.count != 0 && p.labels.is_null()
    {
        return None;
    }
    Some(Rc::new(Picker {
        binding: RefCell::new(Some(Rc::new(host))),
        window: Cell::new(null_mut()),
        trigger: p.trigger,
        dpi: p.dpi,
        host: p.host,
        numeric: p.numeric,
        options: p.count,
        chosen: p.chosen,
        value: Cell::new(p.value),
        today: Cell::new(p.today),
        model: RefCell::new(Popup::new(p.numeric, p.count)),
        updating: Cell::new(false),
        tabs: RefCell::new(Vec::new()),
        pending: Cell::new(None),
        error: Cell::new(""),
    }))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_picker_open(ptr: *const Picker, p: &Params) -> bool {
    if ptr.is_null() {
        return false;
    }
    let instance = unsafe { modal::keep(ptr) };
    if instance.open(&p.input) {
        true
    } else {
        instance.close(false);
        false
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_picker_free(ptr: *const Picker, restore: bool) {
    if !ptr.is_null() {
        unsafe { Rc::from_raw(ptr) }.close(restore)
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_picker_window(ptr: *const Picker) -> HWND {
    if ptr.is_null() {
        null_mut()
    } else {
        unsafe { (*ptr).window.get() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reminder_minutes_accept_only_exact_in_range_relative_values() {
        assert_eq!(initial_minutes(1, 0), 0);
        assert_eq!(initial_minutes(1, 60_000), 1);
        assert_eq!(initial_minutes(1, 525600 * 60_000), 525600);
        for (kind, n) in [
            (0, 0),
            (1, -1),
            (1, 61000),
            (2, 120000),
            (1, 525601 * 60_000),
        ] {
            assert_eq!(initial_minutes(kind, n), 10);
        }
    }
}

// Editors own native pickers without routing through the C++ picker adapter.
#[derive(Default)]
pub(super) struct ChildPicker(RefCell<Option<Rc<Picker>>>);
pub(super) enum Mode {
    Date(Local, Local),
    Reminder(i32, i64),
    Repeat(i32),
    Choice(Vec<String>, i32),
}
impl ChildPicker {
    pub fn window(&self) -> HWND {
        self.0
            .borrow()
            .as_ref()
            .map_or(null_mut(), |p| p.window.get())
    }
    pub fn close(&self, restore: bool) {
        let old = self.0.take();
        if let Some(p) = old {
            p.close(restore)
        }
    }
    pub fn open(
        &self,
        instance: HINSTANCE,
        owner: HWND,
        trigger: HWND,
        host: RECT,
        dpi: u32,
        opaque: bool,
        mode: Mode,
        surface: modal::Surface,
        events: Box<dyn Events>,
    ) -> bool {
        let (labels, addresses);
        let names = [w!("不重复").0, w!("每天").0, w!("每周").0, w!("每月").0];
        let mut input = Request {
            instance,
            owner,
            trigger,
            host,
            dpi,
            opaque,
            ..Default::default()
        };
        match mode {
            Mode::Date(value, today) => {
                input.value = value;
                input.today = today;
            }
            Mode::Reminder(kind, lead) => {
                input.numeric = true;
                input.reminder = kind;
                input.lead = lead;
            }
            Mode::Choice(values, index) => {
                labels = values.iter().map(|s| modal::wide(s)).collect::<Vec<_>>();
                addresses = labels.iter().map(|s| s.as_ptr()).collect::<Vec<_>>();
                input.chosen = index;
                input.count = addresses.len() as i32;
                input.labels = addresses.as_ptr();
            }
            Mode::Repeat(index) => {
                input.chosen = index;
                input.count = 4;
                input.labels = names.as_ptr();
            }
        }
        let Some(p) = new(&input, Host { surface, events }) else {
            return false;
        };
        self.close(false);
        self.0.replace(Some(p.clone()));
        if p.open(&input) {
            true
        } else {
            p.close(false);
            false
        }
    }
}
impl Drop for ChildPicker {
    fn drop(&mut self) {
        self.close(false)
    }
}

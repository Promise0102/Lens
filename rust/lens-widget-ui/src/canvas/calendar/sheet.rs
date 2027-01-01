//! Native task and countdown sheet. Both controls and the message API use the
//! same validated session. Saving can synchronously close the owner or sheet.
use super::{
    modal::{self, Form},
    picker, *,
};
use crate::tooltip::{def_subclass, remove_subclass, set_subclass};
use lens_core::productivity::{
    Date,
    desktop_calendar::{
        EditorLayout, Hint, Local, Metrics, REMINDERS, Rect as Dip, Sheet, SheetCommand,
        SheetError, SheetFields, SheetModel, StepField,
    },
};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use windows_sys::Win32::{
    Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute},
    System::SystemInformation::GetTickCount64,
};

const TITLE: i32 = 101;
const NOTES: i32 = 105;
const SAVE: i32 = 106;
const CANCEL: i32 = 107;
const CLOSE: i32 = 108;
const PENDING: i32 = 110;
const COMPLETE: i32 = 111;
const ALL_DAY: i32 = 112;
const TIMED: i32 = 113;
const DATE: i32 = 114;
const DAYS: i32 = 115;
const LESS: i32 = 116;
const MORE_DAYS: i32 = 117;
const REMINDER: i32 = 118;
const REPEAT: i32 = 119;
const MORE: i32 = 120;
const INPUT: i32 = 121;
const ADD: i32 = 122;
const DELETE: i32 = 123;
const START: i32 = 124;
const END: i32 = 125;
const FOREGROUND: i32 = 160;
const BACKGROUND: i32 = 180;
const UP: i32 = 182;
const DOWN: i32 = 183;
const STEP: i32 = 1000;

static ENGLISH: AtomicBool = AtomicBool::new(false);
static NEXT: AtomicU64 = AtomicU64::new(0);
thread_local! {
  // Receive(HWND) only accepts live sheets on the current UI thread.
  static ACTIVE:RefCell<HashMap<HWND,Weak<Window>>>=RefCell::new(HashMap::new());
}
#[repr(C)]
#[derive(Clone, Copy, PartialEq)]
struct Colors {
    single: bool,
    text: u32,
    background: u32,
    text_alpha: u32,
    background_alpha: u32,
    up: bool,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Config {
    panel: modal::Panel,
    host: *mut c_void,
    free: extern "C" fn(*mut c_void),
    closed: extern "C" fn(*mut c_void),
    now: extern "C" fn(*mut c_void, *mut i64) -> bool,
    send: extern "C" fn(*mut c_void, i32, *const c_void) -> i32,
    pick: extern "C" fn(HWND, *mut u32, *mut u32, u32) -> bool,
    scale: extern "C" fn(*mut c_void, u32),
    instance: HINSTANCE,
    owner: HWND,
    bounds: RECT,
    dpi: u32,
    countdown: bool,
    colors: Colors,
}
const _: () = assert!(size_of::<Config>() == 256 && size_of::<Colors>() == 24);
struct Lease(Config);
impl Drop for Lease {
    fn drop(&mut self) {
        (self.0.free)(self.0.host)
    }
}
struct Row {
    id: String,
    done: bool,
    controls: [HWND; 3],
}
struct Window {
    me: Weak<Self>,
    lease: RefCell<Option<Rc<Lease>>>,
    model: Box<SheetModel>,
    window: Cell<HWND>,
    viewport: Cell<HWND>,
    form: Cell<HWND>,
    focus: HWND,
    dpi: Cell<u32>,
    enable: Cell<bool>,
    busy: Cell<bool>,
    initializing: Cell<bool>,
    feedback: Cell<&'static str>,
    title_font: Cell<HFONT>,
    body_font: Cell<HFONT>,
    state: Cell<Sheet>,
    metrics: Cell<Metrics>,
    colors: Cell<Colors>,
    tabs: RefCell<Vec<HWND>>,
    rows: RefCell<Vec<Row>>,
    picker: picker::ChildPicker,
    active: Cell<i32>,
    dates: [Cell<Local>; 3],
    choices: [Vec<String>; 2],
    selected: [Cell<usize>; 2],
    initial: SheetFields,
}
fn date_index(id: i32) -> Option<usize> {
    match id {
        DATE => Some(0),
        START => Some(1),
        END => Some(2),
        _ => None,
    }
}
fn choice_index(id: i32) -> Option<usize> {
    match id {
        REMINDER => Some(0),
        REPEAT => Some(1),
        _ => None,
    }
}
fn footer(id: i32) -> bool {
    matches!(id, SAVE | CANCEL | CLOSE | DELETE)
}
fn labels(s: Sheet, lead: i32) -> ([Vec<String>; 2], usize) {
    let mut reminders: Vec<_> = [
        ("不提醒", "None"),
        ("开始时", "At start"),
        ("提前 5 分钟", "5 minutes before"),
        ("提前 10 分钟", "10 minutes before"),
        ("提前 15 分钟", "15 minutes before"),
        ("提前 30 分钟", "30 minutes before"),
        ("提前 1 小时", "1 hour before"),
        ("提前 1 天", "1 day before"),
        ("保留原提醒", "Keep reminder"),
    ]
    .iter()
    .map(|(zh, en)| s.tr(zh, en).to_owned())
    .collect();
    let selected = REMINDERS
        .iter()
        .position(|&n| n == lead)
        .unwrap_or_else(|| {
            reminders.push(if s.en {
                format!("{lead} minutes before")
            } else {
                format!("提前 {lead} 分钟")
            });
            reminders.len() - 1
        });
    let repeats = [
        ("不重复", "Never"),
        ("每天", "Every day"),
        ("工作日", "Weekdays"),
        ("每周", "Every week"),
        ("每月", "Every month"),
    ]
    .iter()
    .map(|(zh, en)| s.tr(zh, en).to_owned())
    .collect();
    ([reminders, repeats], selected)
}
fn native(v: Local) -> SYSTEMTIME {
    SYSTEMTIME {
        wYear: v.date.year as _,
        wMonth: v.date.month as _,
        wDay: v.date.day as _,
        wHour: v.hour as _,
        wMinute: v.minute as _,
        ..Default::default()
    }
}
fn work_area(m: HMONITOR) -> Option<RECT> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    (unsafe { GetMonitorInfoW(m, &mut info) } != 0).then_some(info.rcWork)
}
fn bounds(s: Sheet, host: RECT, area: RECT, dpi: u32) -> Option<RECT> {
    let px = |n| modal::px(n, dpi);
    let width = px(if s.countdown { 380. } else { 560. }).min(area.right - area.left);
    let height = px(if !s.countdown {
        820.
    } else if s.single {
        428.
    } else {
        484.
    })
    .min(area.bottom - area.top - px(32.));
    if width <= 0 || height <= 0 {
        return None;
    }
    let left = (((host.left as i64 + host.right as i64) / 2) as i32 - width / 2)
        .clamp(area.left, area.right - width);
    let top = area.top + (area.bottom - area.top - height) / 2;
    Some(RECT {
        left,
        top,
        right: left + width,
        bottom: top + height,
    })
}
impl Window {
    fn lease(&self) -> Option<Rc<Lease>> {
        self.lease.borrow().clone()
    }
    fn live(&self) -> bool {
        !self.window.get().is_null()
    }
    fn state(&self, f: impl FnOnce(&mut Sheet)) {
        let mut s = self.state.get();
        f(&mut s);
        self.state.set(s)
    }
    fn current(&self) -> Option<i64> {
        let lease = self.lease()?;
        let p = &lease.0;
        let mut n = 0;
        ((p.now)(p.host, &mut n) && self.live()).then_some(n)
    }
    fn today(&self) -> Option<Local> {
        self.model.today(self.current()?)
    }
    fn add(&self, id: i32, value: &str, edit: Option<(u32, usize)>) -> Option<HWND> {
        let lease = self.lease()?;
        let root = self.window.get();
        let parent = if footer(id) { root } else { self.form.get() };
        let (class, style) = match edit {
            Some((style, _)) => (w!("EDIT"), style),
            None => (w!("BUTTON"), BS_OWNERDRAW as u32),
        };
        let control = lease
            .0
            .panel
            .surface
            .add(parent, root, class, value, id, style);
        if control.is_null() || !self.live() {
            return None;
        }
        self.tabs.borrow_mut().push(control);
        unsafe {
            if let Some((_, n)) = edit {
                SendMessageW(control, EM_SETLIMITTEXT, n, 0);
            }
            let font = self.body_font.get();
            if !font.is_null() {
                SendMessageW(control, WM_SETFONT, font as _, 1);
            }
        }
        Some(control)
    }
    fn row(&self, t: &StepField) -> bool {
        let id = STEP + self.rows.borrow().len() as i32 * 3;
        let Some(check) = self.add(id, if t.completed { "✓" } else { "○" }, None) else {
            return false;
        };
        let title = self.add(id + 1, &t.title, Some((ES_AUTOHSCROLL as _, 500)));
        let remove = self.add(id + 2, "×", None);
        let (Some(title), Some(remove)) = (title, remove) else {
            self.remove_controls(
                &[Some(check), title, remove]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>(),
            );
            return false;
        };
        self.rows.borrow_mut().push(Row {
            id: t.id.clone(),
            done: t.completed,
            controls: [check, title, remove],
        });
        self.state(|s| s.steps += 1);
        true
    }
    fn remove_controls(&self, controls: &[HWND]) {
        self.tabs.borrow_mut().retain(|c| !controls.contains(c));
        for &w in controls {
            unsafe {
                DestroyWindow(w);
            }
        }
    }
    fn selector(&self, id: i32) -> Option<()> {
        let h = self.add(id, "", None)?;
        if unsafe { set_subclass(h, Some(selector_proc), 2, self as *const _ as usize) } == 0 {
            return None;
        }
        self.selector_text(id);
        Some(())
    }
    fn selector_text(&self, id: i32) {
        let text = if let Some(i) = date_index(id) {
            let v = self.dates[i].get();
            if id == DATE {
                format!("{:04}/{:02}/{:02}", v.date.year, v.date.month, v.date.day)
            } else {
                format!("{:02}:{:02}", v.hour, v.minute)
            }
        } else if let Some(i) = choice_index(id) {
            self.choices[i][self.selected[i].get()].clone()
        } else {
            return;
        };
        modal::set_text(self.get(id), &text)
    }
    fn select(&self, id: i32, n: usize) -> bool {
        let Some(i) = choice_index(id) else {
            return false;
        };
        if n >= self.choices[i].len() {
            return false;
        }
        self.selected[i].set(n);
        self.selector_text(id);
        true
    }
    fn controls(&self) -> Option<()> {
        let s = self.state.get();
        let button = |id, zh: &str, en: &str| self.add(id, s.tr(zh, en), None);
        let cue = |h, text: &str, focused: usize| unsafe {
            SendMessageW(
                h,
                EM_SETCUEBANNER,
                focused,
                modal::wide(text).as_ptr() as isize,
            );
        };
        let f = &self.initial;
        let title = self.add(TITLE, &f.title, Some((ES_AUTOHSCROLL as _, 500)))?;
        cue(
            title,
            if s.countdown {
                s.tr("输入事件名称", "Event name")
            } else {
                s.tr("输入任务名称", "Task name")
            },
            1,
        );
        self.fonts(false);
        self.selector(DATE)?;
        if s.countdown {
            button(UP, "正数日", "Count up")?;
            button(DOWN, "倒数日", "Countdown")?;
            button(REMINDER, "提醒", "Reminder")?;
            if s.single {
                button(BACKGROUND, "颜色", "Color")?;
            } else {
                button(FOREGROUND, "字体颜色", "Text color")?;
                button(BACKGROUND, "背景颜色", "Background color")?;
            }
        } else {
            button(PENDING, "待办", "To do")?;
            button(COMPLETE, "已完成", "Done")?;
            for id in 140..146 {
                button(id, "颜色标签", "Colour")?;
            }
            button(ALL_DAY, "全天", "All day")?;
            button(TIMED, "指定时间", "At a time")?;
            self.selector(START)?;
            self.selector(END)?;
            self.add(
                DAYS,
                &f.days.to_string(),
                Some(((ES_NUMBER | ES_CENTER) as _, 3)),
            )?;
            for (id, zh, en) in [
                (LESS, "−", "−"),
                (MORE_DAYS, "+", "+"),
                (126, "今天", "Today"),
                (127, "明天", "Tomorrow"),
                (128, "本周末", "Weekend"),
                (129, "下周一", "Monday"),
            ] {
                button(id, zh, en)?;
            }
            self.selector(REMINDER)?;
            self.selector(REPEAT)?;
            button(
                MORE,
                "更多选项 · 子任务与备注",
                "More options · sub-steps and notes",
            )?;
            for t in &f.steps {
                if !self.row(t) {
                    return None;
                }
            }
            let input = self.add(INPUT, "", Some((ES_AUTOHSCROLL as _, 500)))?;
            cue(
                input,
                s.tr("添加子任务，按回车确认", "Add a sub-step, then press Enter"),
                0,
            );
            button(ADD, "添加", "Add")?;
            self.add(
                NOTES,
                &f.notes,
                Some((
                    (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32 | WS_VSCROLL,
                    10000,
                )),
            )?;
        }
        if s.existing {
            button(SAVE, "保存", "Save")?;
        } else {
            button(SAVE, "添加任务", "Add task")?;
        }
        button(CANCEL, "取消", "Cancel")?;
        button(CLOSE, "×", "×")?;
        if !s.countdown {
            button(DELETE, "删除", "Delete")?;
        }
        Some(())
    }
    fn fonts(&self, resize: bool) {
        let dpi = self.dpi.get();
        let family = crate::text::family(&[0x5f85, 0x529e]);
        unsafe {
            let make = |size| {
                CreateFontW(
                    -modal::px(size, dpi),
                    0,
                    0,
                    0,
                    FW_NORMAL as _,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET as _,
                    OUT_DEFAULT_PRECIS as _,
                    CLIP_DEFAULT_PRECIS as _,
                    ANTIALIASED_QUALITY as _,
                    DEFAULT_PITCH as _,
                    family.0,
                )
            };
            if resize {
                let body = make(13.);
                let old = self.body_font.replace(body);
                let tabs = self.tabs.borrow().clone();
                for w in tabs {
                    SendMessageW(w, WM_SETFONT, body as _, 1);
                }
                if !old.is_null() {
                    DeleteObject(old);
                }
            }
            let title = make(16.);
            let old = self.title_font.replace(title);
            SendMessageW(self.get(TITLE), WM_SETFONT, title as _, 1);
            if !old.is_null() {
                DeleteObject(old);
            }
        }
    }
    fn open(self: &Rc<Self>) -> Option<()> {
        let lease = self.lease()?;
        let p = &lease.0;
        let area = work_area(unsafe { MonitorFromRect(&p.bounds, MONITOR_DEFAULTTOPRIMARY) })?;
        let s = self.state.get();
        let bounds = bounds(s, p.bounds, area, p.dpi)?;
        let mut caption = if s.countdown {
            s.tr("倒数日", "Countdown")
        } else {
            s.tr("Lens 待办", "Lens task")
        }
        .to_owned();
        if s.existing {
            caption.push_str(" · ");
            caption.push_str(&self.initial.title);
        }
        let root = modal::create::<_, false>(
            self,
            p.instance,
            w!("LumeTodoSheetWindow"),
            PCWSTR(modal::wide(&caption).as_ptr()),
            p.owner,
            bounds,
            WS_POPUP | WS_CLIPCHILDREN,
            WS_EX_TOOLWINDOW | WS_EX_CONTROLPARENT,
        );
        if root.is_null() || self.window.get() != root {
            return None;
        }
        (p.panel.register)(root, p.owner);
        (p.panel.surface.round)(root, 24. * p.dpi as f32 / 96.);
        unsafe {
            let dark = 1i32;
            DwmSetWindowAttribute(
                root,
                DWMWA_USE_IMMERSIVE_DARK_MODE as _,
                (&raw const dark).cast(),
                4,
            );
            let controls = INITCOMMONCONTROLSEX {
                dwSize: size_of::<INITCOMMONCONTROLSEX>() as _,
                dwICC: ICC_DATE_CLASSES,
            };
            if InitCommonControlsEx(&controls) == 0 {
                return None;
            }
        }
        let child = |parent| {
            modal::create::<_, true>(
                self,
                p.instance,
                w!("LumeTodoSheetBody"),
                w!(""),
                parent,
                RECT::default(),
                WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN,
                WS_EX_CONTROLPARENT,
            )
        };
        self.viewport.set(child(root));
        if self.viewport.get().is_null() {
            return None;
        }
        self.form.set(child(self.viewport.get()));
        if self.form.get().is_null() {
            return None;
        }
        self.controls()?;
        self.layout();
        self.initializing.set(false);
        ACTIVE.with_borrow_mut(|m| m.insert(root, self.me.clone()));
        unsafe {
            if IsWindowEnabled(p.owner) != 0 {
                self.enable.set(true);
                EnableWindow(p.owner, 0);
            }
        }
        if !self.live() {
            return None;
        }
        p.panel.surface.attach(root, true, 24., false);
        p.panel.surface.show(self.get(TITLE));
        if !self.live() {
            return None;
        }
        unsafe {
            SetForegroundWindow(root);
            SetFocus(self.get(TITLE));
        }
        self.live().then_some(())
    }
    fn close(&self, restore: bool, notify: bool) {
        let Some(lease) = self.lease.take() else {
            return;
        };
        let p = &lease.0;
        ACTIVE.with_borrow_mut(|m| m.retain(|_, entry| !entry.ptr_eq(&self.me)));
        self.picker.close(false);
        modal::clear_child(self.form.take());
        modal::clear_child(self.viewport.take());
        self.destroy();
        self.tabs.borrow_mut().clear();
        self.rows.borrow_mut().clear();
        unsafe {
            for font in [self.title_font.take(), self.body_font.take()] {
                if !font.is_null() {
                    DeleteObject(font);
                }
            }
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
            (p.closed)(p.host);
        }
    }
    fn layout(&self) {
        let w = self.window.get();
        if w.is_null() || self.form.get().is_null() {
            return;
        }
        let mut client = RECT::default();
        unsafe {
            GetClientRect(w, &mut client);
        }
        let dpi = self.dpi.get();
        let scale = 96. / dpi as f32;
        self.state(|s| {
            s.w = client.right as f32 * scale;
            s.h = client.bottom as f32 * scale;
        });
        let m = self.state.get().place(|id, r, visible| {
            if !self.live() {
                return;
            }
            let h = match id {
                -1 => self.viewport.get(),
                -2 => self.form.get(),
                _ => self.get(id),
            };
            if h.is_null() {
                return;
            }
            if id != -2 {
                unsafe {
                    ShowWindow(h, if visible { SW_SHOWNA } else { SW_HIDE });
                }
            }
            modal::move_to(h, r, dpi)
        });
        self.state(|s| s.scroll = m.scroll);
        self.metrics.set(m);
        if self.live() {
            unsafe {
                InvalidateRect(w, null(), 0);
                InvalidateRect(self.form.get(), null(), 0);
            }
            self.update_save();
        }
    }
    fn scroll(&self, y: f32) {
        let Some(lease) = self.lease() else { return };
        let m = self.metrics.get();
        let y = y.clamp(0., (m.content - m.viewport).max(0.));
        self.state(|s| s.scroll = y);
        modal::move_to(
            self.form.get(),
            Dip {
                x: 0.,
                y: -y,
                w: self.state.get().w - 48.,
                h: m.content,
            },
            self.dpi.get(),
        );
        if self.live() {
            unsafe {
                InvalidateRect(self.viewport.get(), null(), 0);
            }
            lease.0.panel.surface.refresh();
        }
    }
    fn reveal(&self, control: HWND) {
        let mut r = RECT::default();
        let form = self.form.get();
        unsafe {
            if form.is_null() || IsChild(form, control) == 0 || GetWindowRect(control, &mut r) == 0
            {
                return;
            }
            MapWindowPoints(null_mut(), form, (&raw mut r).cast(), 2);
        }
        let scale = 96. / self.dpi.get() as f32;
        let (top, bottom) = (r.top as f32 * scale, r.bottom as f32 * scale);
        let y = self.state.get().scroll;
        let h = self.metrics.get().viewport;
        if top < y {
            self.scroll(top)
        } else if bottom > y + h {
            self.scroll(bottom - h)
        }
    }
    fn update_save(&self) {
        let save = self.get(SAVE);
        if !save.is_null() {
            let valid = self.state.get().countdown
                || !SheetModel::clean(&modal::control_text(self.get(TITLE))).is_empty();
            unsafe {
                EnableWindow(save, (!self.busy.get() && valid) as i32);
            }
        }
    }
    fn fail(&self, code: i32) {
        self.busy.set(false);
        let s = self.state.get();
        self.feedback.set(match code {
            10 => s.tr(
                "请检查日期和时间，结束时间需晚于开始。",
                "Check the dates and times.",
            ),
            17 => s.tr(
                "待办或子任务数量已达上限。",
                "The task or sub-step limit was reached.",
            ),
            9 => s.tr(
                "请填写任务名称和有效的子任务。",
                "Enter a task name and valid sub-steps.",
            ),
            _ => s.tr(
                "待办暂时无法保存，请稍后再试。",
                "The task could not be saved. Try again.",
            ),
        });
        self.update_save();
        if self.live() {
            unsafe {
                InvalidateRect(self.window.get(), null(), 0);
            }
        }
    }
    fn apply(&self, plan: Result<Vec<SheetCommand>, SheetError>) {
        let Some(lease) = self.lease() else { return };
        let p = &lease.0;
        let commands = match plan {
            Ok(v) => v,
            Err(SheetError::Time) => return self.fail(10),
            Err(SheetError::Invalid) => return self.fail(9),
        };
        self.busy.set(true);
        for command in commands {
            let code = command.dispatch(|kind, edit| (p.send)(p.host, kind, edit));
            if !self.live() {
                return;
            }
            if code != 0 {
                return self.fail(code);
            }
        }
        self.busy.set(false);
        self.close(true, true)
    }
    fn receive(&self, data: &[u8]) {
        if !self.live() || self.busy.get() {
            return;
        }
        let Some(now) = self.current() else { return };
        if let Some(plan) = self.model.receive(data, now) {
            self.apply(plan);
        }
    }
    fn submit(&self) {
        if self.busy.get() || !self.live() {
            return;
        }
        let s = self.state.get();
        if !s.countdown && !self.new_step() {
            return;
        }
        let Some(lease) = self.lease() else { return };
        let text = |id| modal::control_text(self.get(id));
        let days = if s.countdown {
            1
        } else if let Some(n) = modal::number(self.get(DAYS), 1, 366) {
            n
        } else {
            return self.fail(10);
        };
        // Snapshot each HWND before dispatch. A callback may tear down the form.
        let steps = self
            .rows
            .borrow()
            .iter()
            .map(|row| StepField {
                id: row.id.clone(),
                completed: row.done,
                title: modal::control_text(row.controls[1]),
            })
            .collect();
        let fields = SheetFields {
            title: text(TITLE),
            notes: if s.countdown {
                String::new()
            } else {
                text(NOTES)
            },
            days,
            steps,
            day: self.dates[0].get(),
            start: self.dates[1].get(),
            end: self.dates[2].get(),
            reminder: REMINDERS
                .get(self.selected[0].get())
                .copied()
                .unwrap_or(self.initial.reminder),
            repeat: self.selected[1].get() as i32,
        };
        let changed = s.countdown && lease.0.colors != self.colors.get();
        let Some(now) = self.current() else { return };
        self.apply(self.model.submit(s, &fields, changed, now))
    }
    fn new_step(&self) -> bool {
        let h = self.get(INPUT);
        let value = modal::control_text(h);
        let title = SheetModel::clean(&value);
        if title.is_empty() {
            return true;
        }
        if self.rows.borrow().len() >= 100 {
            self.fail(17);
            return false;
        }
        let id = format!(
            "s{}-{}",
            unsafe { GetTickCount64() },
            NEXT.fetch_add(1, Ordering::Relaxed) + 1
        );
        if !self.row(&StepField {
            id,
            title: title.to_owned(),
            completed: false,
        }) {
            self.fail(-1);
            return false;
        }
        modal::set_text(h, "");
        self.layout();
        self.reveal(h);
        modal::restore(h);
        true
    }
    fn step(&self, id: i32) {
        let index = ((id - STEP) / 3) as usize;
        if index >= self.rows.borrow().len() {
            return;
        }
        match (id - STEP) % 3 {
            0 => {
                let (check, done) = {
                    let mut rows = self.rows.borrow_mut();
                    let row = &mut rows[index];
                    row.done = !row.done;
                    (row.controls[0], row.done)
                };
                modal::set_text(check, if done { "✓" } else { "○" })
            }
            2 => {
                let row = self.rows.borrow_mut().remove(index);
                self.state(|s| s.steps -= 1);
                self.remove_controls(&row.controls);
                for (n, row) in self.rows.borrow().iter().enumerate().skip(index) {
                    for (i, &h) in row.controls.iter().enumerate() {
                        unsafe {
                            SetWindowLongPtrW(h, GWLP_ID, (STEP as usize + n * 3 + i) as _);
                        }
                    }
                }
                self.layout();
                modal::restore(self.get(INPUT))
            }
            _ => {}
        }
    }
    fn choose_color(&self, id: i32) {
        let Some(lease) = self.lease() else { return };
        self.picker.close(false);
        let mut colors = self.colors.get();
        let (rgb, alpha, fallback) = if id == FOREGROUND {
            (&mut colors.text, &mut colors.text_alpha, 0x262626)
        } else {
            (
                &mut colors.background,
                &mut colors.background_alpha,
                if colors.single { 0xa56482 } else { 0xc08321 },
            )
        };
        if (lease.0.pick)(self.window.get(), rgb, alpha, fallback) && self.live() {
            self.colors.set(colors);
            unsafe {
                InvalidateRect(self.get(id), null(), 0);
            }
        }
    }
    fn pick(&self, id: i32) {
        let Some(lease) = self.lease() else { return };
        let p = &lease.0;
        let same = !self.picker.window().is_null() && self.active.get() == id;
        self.picker.close(false);
        if same || !self.live() {
            return;
        }
        let owner = self.window.get();
        self.active.set(id);
        let Some(area) = work_area(unsafe { MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST) })
        else {
            return;
        };
        let mode = if let Some(i) = date_index(id) {
            let value = self.dates[i].get();
            picker::Mode::Date(value, self.today().unwrap_or(value))
        } else if let Some(i) = choice_index(id) {
            picker::Mode::Choice(self.choices[i].clone(), self.selected[i].get() as i32)
        } else {
            return;
        };
        if !self.live() {
            return;
        }
        let surface = (p.panel.make)(p.host, self.dpi.get());
        let events = PickerEvents {
            owner: self.me.clone(),
            id,
            context: surface.context,
            free: p.panel.dispose,
        };
        self.picker.open(
            p.instance,
            owner,
            self.get(id),
            area,
            self.dpi.get(),
            true,
            mode,
            surface,
            Box::new(events),
        );
    }
    fn action(&self, id: i32) {
        if self.busy.get() || !self.live() {
            return;
        }
        let countdown = self.state.get().countdown;
        match id {
            SAVE => return self.submit(),
            CANCEL | CLOSE => return self.close(true, true),
            DELETE if !countdown => {
                if let Some(commands) = self.model.delete() {
                    self.apply(Ok(commands));
                }
                return;
            }
            UP | DOWN if countdown => {
                let mut colors = self.colors.get();
                colors.up = id == UP;
                self.colors.set(colors);
                self.state(|s| s.count_up = colors.up);
                self.layout();
            }
            REMINDER if countdown => self.state(|s| s.reminder = !s.reminder),
            FOREGROUND | BACKGROUND if countdown => return self.choose_color(id),
            DATE | START | END | REMINDER | REPEAT => return self.pick(id),
            PENDING | COMPLETE => self.state(|s| s.completed = id == COMPLETE),
            ALL_DAY | TIMED => {
                self.state(|s| s.all_day = id == ALL_DAY);
                self.layout();
            }
            140..=145 => {
                self.state(|s| s.color = id - 140);
                self.layout();
            }
            MORE => {
                self.state(|s| s.expanded = !s.expanded);
                self.layout();
                if self.state.get().expanded {
                    let h = self.get(INPUT);
                    modal::restore(h);
                    self.reveal(h);
                }
            }
            ADD => {
                self.new_step();
                return;
            }
            LESS | MORE_DAYS => {
                let h = self.get(DAYS);
                let n =
                    modal::number(h, 1, 366).unwrap_or(1) + if id == MORE_DAYS { 1 } else { -1 };
                modal::set_text(h, &n.clamp(1, 366).to_string());
            }
            126..=129 => {
                if let Some(v) = self.today().and_then(|t| SheetModel::quick(t.date, id)) {
                    self.dates[0].set(v);
                    self.selector_text(DATE);
                }
            }
            STEP.. => self.step(id),
            _ => {}
        }
        if !self.form.get().is_null() {
            unsafe {
                RedrawWindow(
                    self.form.get(),
                    null(),
                    null_mut(),
                    RDW_INVALIDATE | RDW_ALLCHILDREN,
                );
            }
        }
    }
    fn key(&self, key: u32, source: HWND) -> isize {
        let id = unsafe { GetDlgCtrlID(source) };
        let ctrl = unsafe { GetKeyState(VK_CONTROL as i32) } < 0;
        match EditorLayout::key(key, id, ctrl, true, !controls::is_edit(source)) {
            1 => {
                if !self.picker.window().is_null() {
                    self.picker.close(true)
                } else if !self.busy.get() {
                    self.close(true, true)
                }
            }
            2 => modal::focus(&self.tabs, source),
            3 => {
                if !self.busy.get() {
                    self.new_step();
                }
            }
            4 => self.submit(),
            5 => self.action(id),
            _ => return 0,
        }
        1
    }
    fn draw(&self, p: &Config, w: HWND, dc: HDC) {
        p.panel.clear(w, dc);
        let fields = w == self.form.get();
        if !fields && w != self.window.get() {
            return;
        }
        let s = self.state.get();
        let mut hint = Hint::default();
        if fields && !s.countdown {
            let minutes = |v: Local| v.hour * 60 + v.minute;
            hint = Hint {
                date: self.dates[0].get().date,
                today: self.today().unwrap_or_default().date,
                days: modal::number(self.get(DAYS), 1, 366).unwrap_or(1),
                start: minutes(self.dates[1].get()),
                end: minutes(self.dates[2].get()),
            };
        }
        if self.live() {
            s.draw(fields, &hint, self.feedback.get(), |cmd| {
                modal::draw(dc, self.dpi.get(), cmd)
            })
        }
    }
    fn button(&self, item: &DRAWITEMSTRUCT) {
        let id = item.CtlID as i32;
        let title = modal::control_text(item.hwndItem);
        let scale = 96. / self.dpi.get() as f32;
        let r = item.rcItem;
        let size = (
            (r.right - r.left) as f32 * scale,
            (r.bottom - r.top) as f32 * scale,
        );
        let c = self.colors.get();
        let (rgb, alpha) = if id == FOREGROUND {
            (c.text, c.text_alpha)
        } else {
            (c.background, c.background_alpha)
        };
        self.state
            .get()
            .button(&title, size, item.itemState, id, rgb, alpha, |cmd| {
                modal::draw(item.hDC, self.dpi.get(), cmd)
            })
    }
}
struct PickerEvents {
    owner: Weak<Window>,
    id: i32,
    context: *mut c_void,
    free: extern "C" fn(*mut c_void),
}
impl Drop for PickerEvents {
    fn drop(&mut self) {
        (self.free)(self.context)
    }
}
impl picker::Events for PickerEvents {
    fn date(&self, v: Local) -> bool {
        let Some(owner) = self.owner.upgrade().filter(|w| w.live()) else {
            return false;
        };
        let Some(i) = date_index(self.id) else {
            return false;
        };
        owner.dates[i].set(v);
        owner.selector_text(self.id);
        if owner.live() {
            unsafe {
                InvalidateRect(owner.form.get(), null(), 0);
            }
        }
        true
    }
    fn now(&self, out: &mut Local) -> bool {
        if let Some(v) = self.owner.upgrade().and_then(|w| w.today()) {
            *out = v;
            true
        } else {
            false
        }
    }
    fn reminder(&self, _: bool, _: i64) {}
    fn choice(&self, index: i32) {
        if let Some(w) = self.owner.upgrade().filter(|w| w.live()) {
            w.select(self.id, index as usize);
        }
    }
}
unsafe extern "system" fn selector_proc(
    w: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    sub: usize,
    data: usize,
) -> isize {
    unsafe {
        if msg == WM_NCDESTROY {
            remove_subclass(w, Some(selector_proc), sub);
        }
        if matches!(
            msg,
            DTM_GETSYSTEMTIME | DTM_SETSYSTEMTIME | CB_GETCURSEL | CB_SETCURSEL
        ) {
            let owner = modal::keep(data as *const Window);
            let id = GetDlgCtrlID(w);
            if let Some(i) = date_index(id) {
                let date = lp as *mut SYSTEMTIME;
                if msg == DTM_GETSYSTEMTIME {
                    if !date.is_null() {
                        *date = native(owner.dates[i].get());
                    }
                    return GDT_VALID as isize;
                }
                if msg == DTM_SETSYSTEMTIME && wp == GDT_VALID as usize && !date.is_null() {
                    let v = *date;
                    owner.dates[i].set(Local {
                        date: Date::new(v.wYear as _, v.wMonth as _, v.wDay as _),
                        hour: v.wHour as _,
                        minute: v.wMinute as _,
                        ..Default::default()
                    });
                    owner.selector_text(id);
                    return 1;
                }
            } else if let Some(i) = choice_index(id) {
                if msg == CB_GETCURSEL {
                    return owner.selected[i].get() as isize;
                }
                if msg == CB_SETCURSEL {
                    return if owner.select(id, wp) {
                        wp as isize
                    } else {
                        CB_ERR as isize
                    };
                }
            }
        }
        def_subclass(w, msg, wp, lp)
    }
}
impl Form for Window {
    fn window(&self) -> &Cell<HWND> {
        &self.window
    }
    fn get(&self, id: i32) -> HWND {
        let parent = if footer(id) {
            self.window.get()
        } else {
            self.form.get()
        };
        if parent.is_null() {
            return null_mut();
        }
        unsafe { GetDlgItem(parent, id) }
    }
    fn event(&self, w: HWND, msg: u32, wp: usize, lp: isize) -> Option<isize> {
        let lease = self.lease()?;
        let p = &lease.0;
        let surface = &p.panel.surface;
        let source = lp as HWND;
        let id = (wp & 0xffff) as i32;
        let root = w == self.window.get();
        unsafe {
            match msg {
                WM_ERASEBKGND => return Some(1),
                WM_PAINT => {
                    let mut ps = PAINTSTRUCT::default();
                    let dc = BeginPaint(w, &mut ps);
                    self.draw(p, w, dc);
                    EndPaint(w, &ps);
                }
                WM_PRINTCLIENT => self.draw(p, w, wp as HDC),
                WM_COMMAND if !root => return Some(SendMessageW(self.window.get(), msg, wp, lp)),
                WM_COMMAND => match (wp >> 16) as u16 {
                    code if code == BN_CLICKED as u16
                        && !source.is_null()
                        && self.get(id) == source =>
                    {
                        PostMessageW(w, modal::ACTION, wp, lp);
                    }
                    code if code == EN_CHANGE as u16 && !self.initializing.get() => {
                        self.update_save()
                    }
                    _ => {}
                },
                modal::ACTION => {
                    if IsWindow(source) != 0
                        && IsChild(w, source) != 0
                        && GetDlgCtrlID(source) == id
                    {
                        self.action(id)
                    }
                }
                WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC | WM_CTLCOLORLISTBOX => {
                    return Some(surface.color(wp as HDC, source));
                }
                WM_DRAWITEM if lp != 0 => {
                    self.button(&*(lp as *const DRAWITEMSTRUCT));
                    return Some(1);
                }
                controls::KEY => return Some(self.key(wp as _, source)),
                controls::FOCUS => self.reveal(source),
                WM_MOUSEWHEEL => self.scroll(self.state.get().scroll + modal::wheel(wp)),
                WM_LBUTTONDOWN => {
                    if root && ((lp >> 16) as i16 as i32) < modal::px(88., self.dpi.get()) {
                        ReleaseCapture();
                        return Some(SendMessageW(w, WM_NCLBUTTONDOWN, HTCAPTION as _, lp));
                    }
                }
                WM_DPICHANGED if root && lp != 0 && (wp >> 16) > 0 => {
                    let dpi = (wp >> 16) as u32;
                    self.dpi.set(dpi);
                    (p.scale)(p.host, dpi);
                    self.fonts(true);
                    let r = *(lp as *const RECT);
                    SetWindowPos(
                        w,
                        null_mut(),
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                    (surface.round)(w, 24. * dpi as f32 / 96.);
                    self.layout();
                    surface.refresh();
                }
                WM_CLOSE if root => {
                    if !self.busy.get() {
                        self.close(true, true);
                    }
                }
                WM_NCDESTROY if self.window.get().is_null() => {
                    self.close(false, true);
                    return None;
                }
                _ => return None,
            }
        }
        Some(0)
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_sheet_language(value: bool) {
    ENGLISH.store(value, Ordering::Relaxed);
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_sheet_new(p: &Config, model: *mut SheetModel) -> *const Window {
    let lease = Rc::new(Lease(*p));
    if model.is_null() {
        return null();
    }
    let model = unsafe { Box::from_raw(model) };
    let (mut s, initial) = model.initial();
    s.en = ENGLISH.load(Ordering::Relaxed);
    s.countdown = p.countdown;
    s.appearance = p.countdown;
    s.single = p.countdown && p.colors.single;
    s.count_up = p.countdown && p.colors.up;
    s.steps = 0;
    let (choices, reminder) = labels(s, initial.reminder);
    Rc::into_raw(Rc::new_cyclic(|me| Window {
        me: me.clone(),
        model,
        lease: RefCell::new(Some(lease)),
        window: Cell::default(),
        form: Cell::default(),
        viewport: Cell::default(),
        focus: unsafe { GetFocus() },
        dpi: Cell::new(p.dpi),
        enable: Cell::new(false),
        busy: Cell::new(false),
        initializing: Cell::new(true),
        feedback: Cell::new(""),
        title_font: Cell::default(),
        body_font: Cell::default(),
        state: Cell::new(s),
        metrics: Cell::default(),
        colors: Cell::new(p.colors),
        tabs: RefCell::default(),
        rows: RefCell::default(),
        picker: picker::ChildPicker::default(),
        active: Cell::new(0),
        dates: [initial.day, initial.start, initial.end].map(Cell::new),
        choices,
        selected: [reminder, initial.repeat as usize].map(Cell::new),
        initial,
    }))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_sheet_open(ptr: *const Window) -> bool {
    if ptr.is_null() {
        return false;
    }
    let window = unsafe { modal::keep(ptr) };
    if window.open().is_some() {
        true
    } else {
        window.close(false, false);
        false
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_sheet_free(ptr: *const Window, restore: bool, notify: bool) {
    if !ptr.is_null() {
        unsafe { Rc::from_raw(ptr) }.close(restore, notify);
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_sheet_handle(ptr: *const Window) -> HWND {
    unsafe { ptr.as_ref() }.map_or(null_mut(), |w| w.window.get())
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_sheet_appearance(ptr: *const Window, out: &mut Colors) -> bool {
    let Some(w) = unsafe { ptr.as_ref() }.filter(|w| w.state.get().countdown) else {
        return false;
    };
    *out = w.colors.get();
    true
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_sheet_receive(w: HWND, input: *const u8, n: usize) -> bool {
    let Some(sheet) = ACTIVE.with_borrow(|m| m.get(&w).and_then(Weak::upgrade)) else {
        return false;
    };
    if sheet.window.get() != w {
        return false;
    }
    if !input.is_null() && n > 0 {
        let data = unsafe { std::slice::from_raw_parts(input, n) }.to_vec();
        sheet.receive(&data);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn custom_lead_and_weekdays_keep_selector_indices() {
        for en in [true, false] {
            let s = Sheet {
                en,
                ..Default::default()
            };
            let (list, index) = labels(s, 37);
            assert_eq!(index, 9);
            assert!(list[0][index].contains("37"));
            assert_eq!(list[1][2], s.tr("工作日", "Weekdays"));
            for (i, &n) in REMINDERS.iter().enumerate() {
                assert_eq!(labels(s, n).1, i);
            }
        }
    }
    #[test]
    fn sheet_stays_in_work_area_across_dpi_and_compact_countdown_modes() {
        let area = RECT {
            left: -1280,
            right: 0,
            top: 40,
            bottom: 800,
        };
        let host = RECT {
            left: -1500,
            right: -1200,
            top: 100,
            bottom: 150,
        };
        for dpi in [96, 120, 144, 192] {
            for (countdown, single, height) in [
                (false, false, 820.),
                (true, false, 484.),
                (true, true, 428.),
            ] {
                let s = Sheet {
                    countdown,
                    single,
                    ..Default::default()
                };
                let b = bounds(s, host, area, dpi).unwrap();
                assert_eq!(b.left, area.left);
                assert!(b.right <= area.right && b.bottom <= area.bottom);
                assert_eq!(
                    b.bottom - b.top,
                    modal::px(height, dpi).min(760 - modal::px(32., dpi))
                );
            }
        }
    }
}

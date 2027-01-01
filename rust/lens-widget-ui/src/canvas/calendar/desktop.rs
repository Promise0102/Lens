//! Desktop calendar lifetime. One UI-thread owner, one HWND reference per
//! message. A service callback can destroy the owner, so no native field borrow
//! may survive a callback. Only the owning thread may call this interface.
use super::{
    modal::{self, Form},
    *,
};
use lens_core::productivity::{
    Date,
    desktop_calendar::{
        AgendaView, CalendarAction, CalendarView, GridLayout, Navigation, Preferences, Profile,
        Rect as Dip,
    },
};
use windows_sys::Win32::{
    System::SystemInformation::{GetLocalTime, GetTickCount64},
    UI::HiDpi::GetDpiForWindow,
};

mod events;
mod placement;
use placement::Interaction;
const INITIAL: u32 = WM_APP + 0x581;
const DPI_REFRESH: u32 = WM_APP + 0x582;
const OPEN_TASK: u32 = WM_APP + 0x583;
const MIDNIGHT: usize = 1;
const HIGHLIGHT: usize = 2;
const REMOTE: usize = 3;
const AGENDA: usize = 4;
const REMAINING: usize = 5;
const TODO: i32 = 2;
const ISLAND: i32 = 3;
const ACRYLIC: i32 = 4;
use crate::canvas::placement::{CAPABILITY, EDGES, WIDGET};
#[repr(C)]
struct Fields {
    window: Cell<HWND>,
    dpi: Cell<u32>,
    scope: Cell<u32>,
    stopping: Cell<bool>,
    initial_pending: Cell<bool>,
    dpi_pending: Cell<bool>,
}
#[repr(C)]
#[derive(Default)]
struct Frame {
    data: *mut u32,
    n: usize,
    w: u32,
    h: u32,
}
impl Frame {
    fn valid(&self) -> bool {
        !self.data.is_null()
            && self.n > 0
            && self.w as u64 * self.h as u64 == self.n as u64
            && self.n <= isize::MAX as usize / 4
    }
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Panel {
    rect: Dip,
    radius: f32,
}
#[repr(C)]
#[derive(Default)]
struct Glass {
    frosted: u32,
    light: u32,
    pressed: u32,
    reduced: u32,
    x: f32,
    y: f32,
    corner: f32,
    count: u32,
    panels: [Panel; 3],
}
impl Glass {
    fn push(&mut self, rect: Dip, radius: f32) {
        self.panels[self.count as usize] = Panel { rect, radius };
        self.count += 1;
    }
}

type Context = *mut c_void;
type Service = extern "C" fn(Context);
#[repr(C)]
#[derive(Clone, Copy)]
struct Host {
    ctx: Context,
    instance: HINSTANCE,
    fields: *const Fields,
    prefs: *mut Preferences,
    model: *mut CalendarView,
    layout: *const GridLayout,
    nav: *mut Navigation,

    attach: extern "C" fn(HWND) -> bool,
    place: extern "C" fn(HWND),
    changing: extern "C" fn(isize),
    select: extern "C" fn(HWND),
    forget: extern "C" fn(HWND),
    visible: extern "C" fn(HWND) -> bool,
    defer_render: extern "C" fn(HWND, bool) -> bool,
    wallpaper: extern "C" fn(),
    refresh_time: Service,
    today: extern "C" fn(Context, *mut Date),
    read: Service,
    clock: extern "C" fn(Context) -> bool,
    cancel_edit: Service,
    open_task: Service,
    requested: Service,
    item: extern "C" fn(Context, i32),
    list: extern "C" fn(Context, *mut AgendaView),
    picker: extern "C" fn(Context) -> HWND,
    hide_picker: extern "C" fn(Context, bool),
    show_picker: extern "C" fn(Context, Dip, bool),
    tips: extern "C" fn(Context, i32),
    dispose: Service,
    initialize: extern "C" fn(Context) -> bool,
    render: extern "C" fn(Context, *const Preferences, u32, bool, bool) -> bool,
    bitmap: extern "C" fn(Context, *mut Frame),
    background: extern "C" fn(Context, f32) -> *const u32,
    ready: extern "C" fn(Context) -> bool,
    glass: extern "C" fn(Context, *const Glass),
    changed: Service,
    dispatch: extern "C" fn(Context, *const CalendarAction),
    settings: Service,
    menu: extern "C" fn(HWND, POINT, i32, bool, i32) -> u32,
    color: extern "C" fn(HWND, *mut [i32; 2], u32) -> bool,
    visibility: u32,
}
const _: () = assert!(
    size_of::<Host>() == 328
        && size_of::<Fields>() == 24
        && size_of::<Frame>() == 24
        && size_of::<Glass>() == 92
        && size_of::<Profile>() == 20
        && size_of::<Preferences>() == 400
        && size_of::<CalendarAction>() == 24
);

struct Desktop {
    h: Host,
    window: Cell<HWND>,
    alive: Cell<bool>,
    applying: Cell<bool>,
    menu: Cell<bool>,
    interacted: Cell<Option<Profile>>,
    confirmed: Cell<Option<Profile>>,
    initial: Cell<u8>,
    suggested: Cell<RECT>,
    press: Cell<Option<POINT>>,
    suppress: Cell<bool>,
    closed_until: Cell<u64>,
    wheel: Cell<i32>,
    remote_edges: Cell<u32>,
    remote_source: Cell<HWND>,
    scroll_month: Cell<Option<Date>>,
    moving: Interaction,
}
impl Desktop {
    fn live(&self) -> bool {
        self.alive.get() && !self.window.get().is_null()
    }
    fn fields(&self) -> &Fields {
        unsafe { &*self.h.fields }
    }
    fn dpi(&self) -> u32 {
        self.fields().dpi.get().max(1)
    }
    fn prefs(&self) -> Preferences {
        unsafe { *self.h.prefs }
    }
    fn layout(&self) -> &GridLayout {
        unsafe { &*self.h.layout }
    }
    fn model(&self) -> &CalendarView {
        unsafe { &*self.h.model }
    }
    fn change<T>(&self, edit: impl FnOnce(&mut CalendarView) -> T) -> T {
        unsafe { edit(&mut *self.h.model) }
    }
    fn nav(&self) -> Navigation {
        unsafe { *self.h.nav }
    }
    fn update<T>(&self, edit: impl FnOnce(&mut Navigation) -> T) -> T {
        unsafe { edit(&mut *self.h.nav) }
    }
    fn agenda(&self) -> AgendaView {
        let mut a = AgendaView::default();
        (self.h.list)(self.h.ctx, &mut a);
        a
    }
    fn bitmap(&self) -> Frame {
        let mut f = Frame::default();
        (self.h.bitmap)(self.h.ctx, &mut f);
        f
    }
    fn picker(&self) -> HWND {
        (self.h.picker)(self.h.ctx)
    }
    fn close_picker(&self, restore: bool) {
        (self.h.hide_picker)(self.h.ctx, restore);
    }
    fn hide_tip(&self) {
        (self.h.tips)(self.h.ctx, 1);
    }
    fn dispatch(&self, action: CalendarAction) {
        (self.h.dispatch)(self.h.ctx, &action)
    }
    fn schedules(&self) -> bool {
        self.nav().agenda || self.prefs().theme == TODO
    }
    fn configure(&self, p: Preferences, preserve: bool, explicit: bool) -> bool {
        if !p.valid() {
            return false;
        }
        let old = self.prefs();
        let prior = self.confirmed.get();
        let changed = old.theme != p.theme;
        unsafe {
            *self.h.prefs = p;
        }
        self.change(|m| m.theme(p.theme));
        if changed {
            self.wheel.set(0);
            self.update(|v| {
                v.focus = -1;
                v.hover = -1;
            })
        }
        if p.theme >= TODO {
            self.update(|v| {
                v.agenda = false;
                v.agenda_focus = -1;
            })
        }
        if !self.live() {
            return true;
        }
        self.applying.set(true);
        self.close_picker(false);
        if !self.live() {
            return false;
        }
        (self.h.cancel_edit)(self.h.ctx);
        let geometry = if !changed && !explicit && !preserve {
            prior
        } else {
            None
        };
        let fit = (changed && !preserve) || (geometry.is_none() && !p.profile().positioned);
        let ok = self.live() && self.apply(fit, geometry) && self.paint();
        self.applying.set(false);
        if !self.live() {
            return false;
        }
        if !ok {
            unsafe {
                *self.h.prefs = old;
            }
            self.change(|m| m.theme(old.theme));
            self.apply(false, prior);
            self.paint();
            return false;
        }
        if explicit || preserve {
            self.clear_dpi();
        }
        self.confirmed.set(Some(self.current()));
        self.queue_initial();
        self.arm_agenda();
        self.live()
    }
    fn queue_initial(&self) {
        let p = self.prefs();
        let b = 1 << p.index();
        if !p.profile().positioned
            && self.initial.get() & b == 0
            && !self.fields().initial_pending.replace(true)
        {
            unsafe {
                PostMessageW(self.window.get(), INITIAL, 0, 0);
            }
        }
    }
    fn refresh_date(&self) -> bool {
        let mut day = Date::default();
        (self.h.today)(self.h.ctx, &mut day);
        if !self.alive.get() {
            return false;
        }
        self.change(|m| m.update(day));
        true
    }
    fn start(self: &Rc<Self>, preserve: bool) -> bool {
        let h = &self.h;
        (h.refresh_time)(h.ctx);
        if !self.alive.get() {
            return false;
        }
        (h.read)(h.ctx);
        if !self.alive.get() {
            return false;
        }
        if self.live() {
            return true;
        }
        if !self.refresh_date() {
            return false;
        }
        if !(h.initialize)(h.ctx) {
            (h.dispose)(h.ctx);
            return false;
        }
        let p = self.prefs().profile();
        let bounds = RECT {
            left: p.x,
            top: p.y,
            right: p.x + 1,
            bottom: p.y + 1,
        };
        let w = modal::create::<_, false>(
            self,
            h.instance,
            w!("LumeNativeDesktopCalendar"),
            w!("Lens Calendar"),
            null_mut(),
            bounds,
            WS_POPUP,
            WS_EX_LAYERED | WS_EX_TOOLWINDOW,
        );
        if !self.alive.get() {
            return false;
        }
        if w.is_null() || w != self.window.get() {
            (h.dispose)(h.ctx);
            return false;
        }
        if !(h.attach)(w) {
            self.stop();
            return false;
        }
        unsafe {
            SetPropW(w, WIDGET.0, 1usize as _);
            SetPropW(w, CAPABILITY.0, 1usize as _);
            let dpi = GetDpiForWindow(w);
            self.fields().dpi.set(if dpi == 0 { 96 } else { dpi });
        }
        if !self.apply(!preserve, None) || !self.paint() {
            self.stop();
            return false;
        }
        if !self.live() {
            return false;
        }
        self.confirmed.set(Some(self.current()));
        (h.place)(w);
        if !self.live() {
            return false;
        }
        self.arm_midnight();
        self.initial.set(0);
        self.queue_initial();
        true
    }
    fn stop(&self) {
        if !self.alive.get() || self.fields().stopping.replace(true) {
            return;
        }
        let h = &self.h;
        self.clear_snap(false);
        self.close_picker(false);
        if !self.alive.get() {
            return;
        }
        (h.cancel_edit)(h.ctx);
        (h.tips)(h.ctx, 0);
        (h.glass)(h.ctx, null());
        let w = self.window.get();
        if !w.is_null() {
            self.moving.dragging.set(false);
            self.moving.sizing.set(false);
            unsafe {
                if GetCapture() == w {
                    ReleaseCapture();
                }
                DestroyWindow(w);
            }
        } else {
            (h.dispose)(h.ctx);
        }
        if self.alive.get() {
            self.fields().stopping.set(false);
        }
    }
    fn destroyed(&self, w: HWND) {
        let h = &self.h;
        (h.forget)(w);
        (h.tips)(h.ctx, 0);
        (h.glass)(h.ctx, null());
        unsafe {
            for timer in [MIDNIGHT, HIGHLIGHT, REMOTE, AGENDA, REMAINING] {
                KillTimer(w, timer);
            }
            for prop in [WIDGET, CAPABILITY, EDGES] {
                RemovePropW(w, prop.0);
            }
        }
        self.notify_clear(w, false);
        self.fields().window.set(null_mut());
        (h.cancel_edit)(h.ctx);
        self.close_picker(false);
        (h.dispose)(h.ctx);
        self.fields().initial_pending.set(false);
        self.fields().dpi_pending.set(false);
        self.press.set(None);
        self.suppress.set(false);
        self.closed_until.set(0);
        self.applying.set(false);
        self.moving.reset();
        self.confirmed.set(None);
        self.interacted.set(None);
        self.scroll_month.set(None);
        self.wheel.set(0);
        self.remote_edges.set(0);
        self.remote_source.set(null_mut());
    }
    fn paint(&self) -> bool {
        if !self.live() || self.fields().stopping.get() {
            return false;
        }
        let h = &self.h;
        let w = self.window.get();
        if (h.defer_render)(w, self.applying.get() || !self.bitmap().valid()) {
            return true;
        }
        let mut prefs = self.prefs();
        let theme = prefs.theme;
        let anchor = self.model().anchor();
        self.update(|v| {
            if theme != TODO
                && v.agenda_focus < 0
                && v.focus >= 45
                && !(theme == ISLAND && v.focus == 47)
            {
                v.focus = 1
            }
            if self.scroll_month.replace(Some(anchor)) != Some(anchor) {
                v.cells = [0.; 42];
            }
        });
        let b = self.current();
        let index = prefs.index();
        prefs.profiles[index].width = b.width.clamp(prefs.minimum().0, 1440);
        prefs.profiles[index].height = b.height.clamp(152, 720);
        let material = prefs.look().material;
        let ready = matches!(material, 0 | 1) && (h.ready)(h.ctx);
        let edges = self.nav().aligned | self.remote_edges.get();
        unsafe {
            if edges != 0 {
                SetPropW(w, EDGES.0, edges as usize as _);
            } else {
                RemovePropW(w, EDGES.0);
            }
        }
        if !(h.render)(h.ctx, &prefs, edges, ready, !self.picker().is_null()) || !self.live() {
            return false;
        }
        let radius = if material == ACRYLIC {
            self.layout().corner()
        } else {
            -1.
        };
        let background = (h.background)(h.ctx, radius);
        if !self.live() {
            return false;
        }
        let a = self.agenda();
        self.update(|v| {
            v.scroll = v.scroll.min(a.maximum);
            if v.agenda_focus >= a.count as i32 * 3 {
                v.agenda_focus = a.count as i32 * 3 - 1;
                if a.count == 0 {
                    v.focus = 46;
                }
            }
        });
        let frame = self.bitmap();
        if !frame.valid() {
            return false;
        }
        // The backing vector belongs to the C++ renderer until the next
        // repaint. Copy into our DIB before UpdateLayeredWindow can reenter.
        let data = unsafe { std::slice::from_raw_parts_mut(frame.data, frame.n) };
        if !background.is_null() {
            month::blend(data, unsafe {
                std::slice::from_raw_parts(background, frame.n)
            });
        }
        if !present::frame(w, frame.w, frame.h, data) {
            return false;
        }
        if self.live() {
            self.material();
        }
        if self.live() {
            (h.tips)(h.ctx, 2);
        }
        self.live()
    }
    fn material(&self) {
        if !self.live() || self.fields().stopping.get() {
            return;
        }
        let p = self.prefs();
        let style = p.look();
        let h = &self.h;
        if (h.defer_render)(self.window.get(), true) {
            return;
        }
        if !matches!(style.material, 0 | 1) {
            (h.glass)(h.ctx, null());
            return;
        }
        let w = self.window.get();
        let rgb = style.text[0];
        let l = self.layout();
        let island = p.theme == ISLAND;
        let mut g = Glass {
            frosted: u32::from(style.material == 1),
            light: u32::from(
                299 * ((rgb >> 16) & 255) + 587 * ((rgb >> 8) & 255) + 114 * (rgb & 255) >= 128000,
            ),
            corner: if p.theme >= ISLAND { l.corner() } else { 0. },
            x: -0.62,
            y: -0.85,
            ..Default::default()
        };
        let mut mouse = POINT::default();
        let mut client = RECT::default();
        let mut animate = 1i32;
        unsafe {
            SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut animate).cast(), 0);
            g.reduced = u32::from(animate == 0);
            GetCursorPos(&mut mouse);
            ScreenToClient(w, &mut mouse);
            GetClientRect(w, &mut client);
            if PtInRect(&client, mouse) != 0 {
                let norm =
                    |v: i32, size: i32| (v as f32 / size.max(1) as f32 * 2. - 1.).clamp(-1., 1.);
                g.x = norm(mouse.x, client.right);
                g.y = norm(mouse.y, client.bottom);
                g.pressed =
                    u32::from(GetAsyncKeyState(VK_LBUTTON as _) < 0 && GetForegroundWindow() == w);
            }
        }
        let picker = !self.picker().is_null();
        if !island {
            for area in l.nav() {
                if area.visible() && (!picker || !area.clipped(l.picker()).visible()) {
                    g.push(area, -1.);
                }
            }
        }
        if picker {
            g.push(l.picker(), 8.);
        }
        (h.glass)(h.ctx, &g)
    }
    fn arm_midnight(&self) {
        if !self.live() {
            return;
        }
        unsafe {
            let mut t = SYSTEMTIME::default();
            GetLocalTime(&mut t);
            let delay = ((23 - t.wHour as u32) * 3600 + (59 - t.wMinute as u32) * 60 + 60
                - t.wSecond as u32)
                * 1000
                - t.wMilliseconds as u32;
            let w = self.window.get();
            KillTimer(w, MIDNIGHT);
            SetTimer(w, MIDNIGHT, delay.max(1), None);
            SetTimer(w, REMAINING, 60000, None);
        }
    }
    fn arm_agenda(&self) {
        if !self.live() {
            return;
        }
        let w = self.window.get();
        unsafe {
            KillTimer(w, AGENDA);
        }
        if self.schedules()
            && unsafe { IsWindowVisible(w) } != 0
            && (self.h.clock)(self.h.ctx)
            && self.live()
        {
            unsafe {
                SetTimer(w, AGENDA, 15000, None);
            }
        }
    }
    fn refresh(&self) {
        (self.h.refresh_time)(self.h.ctx);
        if !self.live() || !self.refresh_date() {
            return;
        }
        (self.h.read)(self.h.ctx);
        self.paint();
        self.arm_midnight();
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_desktop_calendar_new(h: &Host) -> *const Desktop {
    Rc::into_raw(Rc::new(Desktop {
        h: *h,
        window: Cell::default(),
        alive: Cell::new(true),
        applying: Cell::default(),
        menu: Cell::default(),
        interacted: Cell::default(),
        confirmed: Cell::default(),
        initial: Cell::default(),
        suggested: Cell::default(),
        press: Cell::default(),
        suppress: Cell::default(),
        closed_until: Cell::default(),
        wheel: Cell::default(),
        remote_edges: Cell::default(),
        remote_source: Cell::default(),
        scroll_month: Cell::default(),
        moving: Interaction::default(),
    }))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_desktop_calendar_free(ptr: *const Desktop) {
    let owner = unsafe { Rc::from_raw(ptr) };
    owner.stop();
    owner.alive.set(false);
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_desktop_calendar_start(ptr: *const Desktop, preserve: bool) -> bool {
    unsafe { modal::keep(ptr) }.start(preserve)
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_desktop_calendar_stop(ptr: *const Desktop) {
    unsafe { modal::keep(ptr) }.stop()
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_desktop_calendar_configure(
    ptr: *const Desktop,
    p: &Preferences,
    preserve: bool,
    explicit: bool,
) -> bool {
    unsafe { modal::keep(ptr) }.configure(*p, preserve, explicit)
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_desktop_calendar_paint(ptr: *const Desktop) -> bool {
    unsafe { modal::keep(ptr) }.paint()
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_desktop_calendar_arm(ptr: *const Desktop) {
    unsafe { modal::keep(ptr) }.arm_agenda()
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_desktop_calendar_bounds(
    ptr: *const Desktop,
    confirmed: bool,
    out: &mut Profile,
) -> bool {
    let owner = unsafe { modal::keep(ptr) };
    if !confirmed {
        *out = owner.current();
        return true;
    }
    let Some(p) = owner.interacted.get().or_else(|| owner.confirmed.get()) else {
        return false;
    };
    *out = p;
    true
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_desktop_calendar_selected(ptr: *const Desktop, y: i32, m: i32) {
    unsafe { modal::keep(ptr) }.month_selected(y, m)
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_desktop_calendar_closed(ptr: *const Desktop, restore: bool) {
    unsafe { modal::keep(ptr) }.month_closed(restore)
}

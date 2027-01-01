//! Shared widget menu. Each nested message loop owns its controller and
//! borrows the same immutable tree until all of its children have returned.
use super::{
    motion, placement,
    window::{self, Form},
    *,
};
use lens_core::widgets::{
    Motion,
    popup::{Bounds, Event, EventKind, Menu, Point, Session},
};
use windows_sys::Win32::{
    Graphics::{
        Dwm::{
            DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
            DwmSetWindowAttribute,
        },
        GdiPlus::{GdiplusShutdown, GdiplusStartup, GdiplusStartupInput},
    },
    System::LibraryLoader::GetModuleHandleW,
    UI::HiDpi::GetDpiForWindow,
};
const OPEN: usize = 1;
const CLOSE: usize = 2;
const PARENT: usize = 3;
type Register = extern "C" fn(HWND, HWND, bool);
type Paint = extern "C" fn(HWND, HDC, &Menu, &Motion, f32);
#[derive(Clone, Copy)]
struct Host {
    application: bool,
    register: Register,
    paint: Paint,
}
struct Popup {
    window: Cell<HWND>,
    owner: HWND,
    parent: Option<Rc<Self>>,
    host: Host,
    session: Cell<Session>,
    motion: Cell<Motion>,
}
fn point(p: POINT) -> Point {
    Point { x: p.x, y: p.y }
}
fn native(p: Point) -> POINT {
    POINT { x: p.x, y: p.y }
}
fn rect(r: RECT) -> Bounds {
    Bounds {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}
fn client(w: HWND) -> Bounds {
    let mut r = RECT::default();
    unsafe {
        GetClientRect(w, &mut r);
    }
    rect(r)
}
fn update_timer(w: HWND, id: usize, delay: i32) {
    unsafe {
        if delay < 0 {
            KillTimer(w, id);
        }
        if delay > 0 {
            SetTimer(w, id, delay as u32, None);
        }
    }
}
impl Popup {
    fn dispatch(&self, w: HWND, mut event: Event, map_parent: bool) -> bool {
        // A submenu owns capture. Sample parent geometry before borrowing the
        // menu state, and publish every state change before calling User32.
        let parent = self
            .parent
            .as_ref()
            .filter(|p| map_parent && p.window.get() == self.owner)
            .map(|p| {
                let mut pos = native(event.point);
                unsafe {
                    MapWindowPoints(w, self.owner, &mut pos, 1);
                }
                event.parent_point = point(pos);
                event.parent_rect = client(self.owner);
                p.session.get()
            });
        let pos = event.parent_point;
        let mut s = self.session.get();
        let fx = s.dispatch(event, parent.as_ref());
        self.session.set(s);
        update_timer(w, OPEN, fx.open_ms);
        update_timer(w, CLOSE, fx.close_ms);
        update_timer(w, PARENT, fx.parent_ms);
        if fx.repaint {
            motion::animate(w, &self.motion, s.hover_item(), false);
            unsafe {
                InvalidateRect(w, null(), 0);
            }
        }
        unsafe {
            if fx.parent_move {
                let lp = (pos.x as u16 as isize) | ((pos.y as u16 as isize) << 16);
                PostMessageW(self.owner, WM_MOUSEMOVE, 0, lp);
            }
            if fx.close_parent {
                PostMessageW(self.owner, WM_CLOSE, 0, 0);
            }
            if !fx.child().is_null() {
                let mut origin = native(fx.origin);
                ClientToScreen(w, &mut origin);
                // The current window procedure holds a strong reference.
                let result = self
                    .host
                    .show(w, origin, fx.child(), Some(window::keep(self)));
                let mut closed = Event::new(EventKind::ChildDone);
                closed.param = result as i32;
                let mut state = self.session.get();
                state.dispatch(closed, None);
                self.session.set(state);
                if self.window.get() == w && IsWindow(w) != 0 {
                    SetCapture(w);
                    SetForegroundWindow(w);
                }
            }
        }
        !fx.unhandled
    }
    fn send(&self, w: HWND, kind: EventKind) {
        self.dispatch(w, Event::new(kind), false);
    }
    fn repaint(&self, w: HWND, dc: HDC) {
        (self.host.paint)(
            w,
            dc,
            self.session.get().view(),
            &self.motion.get(),
            self.session.get().scale() as f32,
        )
    }
    fn timer(&self, w: HWND, id: usize) {
        unsafe {
            match id {
                motion::MOTION_TIMER => {
                    motion::tick(w, &self.motion);
                    InvalidateRect(w, null(), 0);
                }
                PARENT => {
                    let mut e = Event::new(EventKind::ParentTimer);
                    let mut pt = POINT::default();
                    let valid = GetCursorPos(&mut pt) != 0;
                    if valid {
                        ScreenToClient(w, &mut pt);
                        e.point = point(pt);
                        e.client = client(w);
                    }
                    self.dispatch(w, e, valid);
                }
                OPEN => self.send(w, EventKind::OpenTimer),
                CLOSE => {
                    let mut pt = POINT::default();
                    GetCursorPos(&mut pt);
                    let mut e = Event::new(EventKind::CloseTimer);
                    e.point = point(pt);
                    e.client = rect(placement::bounds(w).unwrap_or_default());
                    e.parent_rect = rect(placement::bounds(self.owner).unwrap_or_default());
                    self.dispatch(w, e, false);
                }
                _ => {}
            }
        }
    }
}
impl Form for Popup {
    const CLASS_STYLE: u32 = CS_DROPSHADOW;
    const BACKGROUND: HBRUSH = (COLOR_WINDOW as usize + 1) as HBRUSH;
    fn window(&self) -> &Cell<HWND> {
        &self.window
    }
    fn event(&self, w: HWND, msg: u32, wp: usize, lp: isize) -> Option<isize> {
        use EventKind::*;
        unsafe {
            match msg {
                WM_MOUSEACTIVATE if self.session.get().keep_focus => {
                    return Some(MA_NOACTIVATE as isize);
                }
                WM_CAPTURECHANGED if lp as HWND != w => {
                    self.send(w, CaptureLost);
                    return None;
                }
                WM_ACTIVATEAPP if wp == 0 => {
                    self.send(w, Cancel);
                    return None;
                }
                WM_CANCELMODE | WM_CLOSE | WM_DESTROY => self.send(w, Cancel),
                WM_ERASEBKGND => return Some(1),
                WM_PRINTCLIENT => self.repaint(w, wp as HDC),
                WM_PAINT => {
                    let mut paint = PAINTSTRUCT::default();
                    let dc = BeginPaint(w, &mut paint);
                    self.repaint(w, dc);
                    EndPaint(w, &paint);
                }
                WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_LBUTTONUP => {
                    let kind = match msg {
                        WM_MOUSEMOVE => {
                            let mut track = TRACKMOUSEEVENT {
                                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                                dwFlags: TME_LEAVE,
                                hwndTrack: w,
                                dwHoverTime: 0,
                            };
                            TrackMouseEvent(&mut track);
                            Move
                        }
                        WM_LBUTTONDOWN => LeftDown,
                        WM_RBUTTONDOWN => RightDown,
                        _ => Release,
                    };
                    let mut e = Event::new(kind);
                    e.point = Point {
                        x: lp as i16 as i32,
                        y: (lp >> 16) as i16 as i32,
                    };
                    if matches!(kind, LeftDown | RightDown) {
                        e.client = client(w);
                    }
                    self.dispatch(w, e, kind != Release);
                }
                WM_MOUSELEAVE => self.send(w, Leave),
                WM_SETTINGCHANGE if wp == SPI_SETCLIENTAREAANIMATION as usize => {
                    motion::finish_animation(w, &self.motion);
                    InvalidateRect(w, null(), 0);
                }
                WM_TIMER => self.timer(w, wp),
                WM_MOUSEWHEEL => {
                    let mut e = Event::new(Wheel);
                    e.param = (wp >> 16) as i16 as i32;
                    self.dispatch(w, e, false);
                }
                WM_KEYDOWN => {
                    let mut e = Event::new(Key);
                    e.param = wp as i32;
                    if !self.dispatch(w, e, false) {
                        return None;
                    }
                }
                _ => return None,
            }
        }
        Some(0)
    }
}

fn is_edit(owner: HWND) -> bool {
    let mut name = [0u16; 32];
    let n = unsafe { GetClassNameW(owner, name.as_mut_ptr(), name.len() as i32) };
    n == 4
        && name
            .iter()
            .zip(b"edit")
            .all(|(&c, &ascii)| c | 32 == ascii as u16)
}
fn owner_dpi(owner: HWND) -> u32 {
    unsafe {
        if !owner.is_null() {
            let dpi = GetDpiForWindow(owner);
            if dpi != 0 {
                return dpi;
            }
        }
        let dc = GetDC(owner);
        if dc.is_null() {
            return 96;
        }
        let dpi = GetDeviceCaps(dc, LOGPIXELSX as i32);
        ReleaseDC(owner, dc);
        dpi as u32
    }
}
impl Host {
    unsafe fn show(
        self,
        owner: HWND,
        anchor: POINT,
        node: *const c_void,
        parent: Option<Rc<Popup>>,
    ) -> u32 {
        unsafe {
            let work = placement::monitor_info(MonitorFromPoint(anchor, MONITOR_DEFAULTTONEAREST))
                .map(|m| m.rcWork)
                .unwrap_or_default();
            let left = parent
                .as_ref()
                .and_then(|_| placement::bounds(owner))
                .map_or(0, |r| r.left);
            let s = Session::start(
                node,
                owner_dpi(owner),
                point(anchor),
                rect(work),
                left,
                is_edit(owner),
            );
            let window = Rc::new(Popup {
                window: Cell::new(null_mut()),
                owner,
                parent,
                host: self,
                session: Cell::new(s),
                motion: Cell::default(),
            });
            let x = s.origin.x;
            let y = s.origin.y;
            let area = RECT {
                left: x,
                top: y,
                right: x + s.width(),
                bottom: y + s.height,
            };
            let ex =
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST | if s.keep_focus { WS_EX_NOACTIVATE } else { 0 };
            let w = window::create::<_, false>(
                &window,
                GetModuleHandleW(null()),
                w!("LumeWidgetMenuWindow"),
                w!(""),
                owner,
                area,
                WS_POPUP,
                ex,
            );
            if w.is_null() {
                return 0;
            }
            (self.register)(w, owner, self.application);
            if window.window.get() != w {
                return 0;
            }
            for (attribute, value) in [
                (DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND),
                (DWMWA_SYSTEMBACKDROP_TYPE, 3),
            ] {
                DwmSetWindowAttribute(
                    w,
                    attribute as _,
                    (&raw const value).cast(),
                    size_of::<i32>() as _,
                );
            }
            let arc = (10. * s.scale()).round() as i32;
            let region = CreateRoundRectRgn(0, 0, s.width() + 1, s.height + 1, arc, arc);
            if !region.is_null() && SetWindowRgn(w, region, 1) == 0 {
                DeleteObject(region);
            }
            motion::animate(w, &window.motion, -1, true);
            ShowWindow(
                w,
                if s.keep_focus {
                    SW_SHOWNOACTIVATE
                } else {
                    SW_SHOWNORMAL
                },
            );
            if !s.keep_focus {
                SetForegroundWindow(w);
            }
            if window.window.get() == w {
                SetCapture(w);
            }
            // A child EDIT may disappear while the popup's top-level owner
            // survives. Always check the original owner after dispatch.
            let mut msg = MSG::default();
            let mut quit = None;
            while !window.session.get().done && IsWindow(owner) != 0 && window.window.get() == w {
                let got = GetMessageW(&mut msg, null_mut(), 0, 0);
                if got <= 0 {
                    if got == 0 {
                        quit = Some(msg.wParam as i32);
                    }
                    break;
                }
                if s.keep_focus && (WM_KEYFIRST..=WM_KEYLAST).contains(&msg.message) {
                    msg.hwnd = w;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if window.window.get() == w && GetCapture() == w {
                ReleaseCapture();
            }
            window.destroy();
            if let Some(code) = quit {
                PostQuitMessage(code);
            }
            window.session.get().result
        }
    }
}
pub(super) struct Graphics(usize);
impl Graphics {
    pub(super) fn begin() -> Option<Self> {
        let input = GdiplusStartupInput {
            GdiplusVersion: 1,
            ..Default::default()
        };
        let mut token = 0;
        if unsafe { GdiplusStartup(&mut token, &input, null_mut()) } != 0 {
            return None;
        }
        Some(Self(token))
    }
}
impl Drop for Graphics {
    fn drop(&mut self) {
        unsafe {
            GdiplusShutdown(self.0);
        }
    }
}
/// # Safety
/// The caller owns a menu tree, callbacks and HWNDs on this UI thread. The
/// tree and both callbacks remain live until the last child has closed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_menu_show(
    owner: HWND,
    anchor: POINT,
    node: *const c_void,
    application: bool,
    register: Register,
    paint: Paint,
) -> u32 {
    if node.is_null() {
        return 0;
    }
    // DirectWrite callers can enter with no GDI+ session. Share this token
    // across the complete nested menu stack.
    let Some(_graphics) = Graphics::begin() else {
        return 0;
    };
    unsafe {
        Host {
            application,
            register,
            paint,
        }
        .show(owner, anchor, node, None)
    }
}

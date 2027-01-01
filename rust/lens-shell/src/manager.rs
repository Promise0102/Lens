//! Native manager. The Rust host owns the HWND lifecycle, input, timing,
//! action queue and renderer. Verification has a separate WebView host.
mod draw;
mod host;
mod session;

use crate::ui::{Action, Event, Ui};
use draw::Renderer;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::ptr::null;
use std::time::Instant;
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT, SYSTEMTIME},
    Graphics::Gdi::*,
    System::SystemInformation::GetLocalTime,
    UI::{HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

// Never post a pointer to the Win32 queue: the window
// may close while an action is in the thread queue.
const ACTION: u32 = WM_APP + 31;
const ANIMATE: usize = 20;
const CLOCK: usize = 21;
const MOUSE_LEAVE: u32 = 0x02a3;
const MIN_WIDTH: f32 = 660.;
const MIN_HEIGHT: f32 = 480.;

fn scale_for(bounds: RECT, dpi: u32, percent: i32) -> f32 {
    (dpi as f32 / 96. * percent as f32 / 75.)
        .min(bounds.right as f32 / MIN_WIDTH)
        .min(bounds.bottom as f32 / MIN_HEIGHT)
        .max(0.1)
}

fn point(lp: isize) -> POINT {
    POINT {
        x: lp as i16 as i32,
        y: (lp >> 16) as i16 as i32,
    }
}

// A zero-alpha pixel in a layered HWND passes mouse input through to the
// desktop. Give only the rounded body a 1/255 hit surface at 100% opacity of
// the glass. Keep the visible backdrop and offscreen preview unmodified.
fn prepare_layer(commands: &mut [crate::ui::Draw]) {
    if let Some(crate::ui::Draw::Rect { fill, .. }) = commands.first_mut()
        && *fill >> 24 == 0
    {
        *fill = 0x01000000;
    }
}

fn layer_style(hwnd: HWND, enabled: bool) -> bool {
    unsafe {
        let current = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let flag = WS_EX_LAYERED as isize;
        let desired = if enabled {
            current | flag
        } else {
            current & !flag
        };
        if current != desired {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, desired);
        }
        (GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & flag != 0) == enabled
    }
}

fn edge(pt: POINT, rect: RECT, scale: f32) -> u32 {
    let inset = (5. * scale).ceil() as i32;
    let x = pt.x.min(rect.right - 1 - pt.x) as f32 + 0.5;
    let y = pt.y.min(rect.bottom - 1 - pt.y) as f32 + 0.5;
    let radius = (crate::ui::WINDOW_RADIUS * scale).min(rect.right.min(rect.bottom) as f32 * 0.5);
    if x < 0. || y < 0. {
        return HTTRANSPARENT as u32;
    }
    if x < radius && y < radius {
        let distance = (radius - x).hypot(radius - y);
        if distance > radius + 0.5 {
            return HTTRANSPARENT as u32;
        }
        if distance >= radius - (inset as f32 + 2. * scale) {
            return match (pt.x < rect.right / 2, pt.y < rect.bottom / 2) {
                (true, true) => HTTOPLEFT,
                (false, true) => HTTOPRIGHT,
                (true, false) => HTBOTTOMLEFT,
                (false, false) => HTBOTTOMRIGHT,
            };
        }
    }
    let column = if pt.x < inset {
        0
    } else if pt.x >= rect.right - inset {
        2
    } else {
        1
    };
    let row = if pt.y < inset {
        0
    } else if pt.y >= rect.bottom - inset {
        2
    } else {
        1
    };
    [
        [HTTOPLEFT, HTTOP, HTTOPRIGHT],
        [HTLEFT, HTCLIENT, HTRIGHT],
        [HTBOTTOMLEFT, HTBOTTOM, HTBOTTOMRIGHT],
    ][row][column]
}

// Only a confirmed numeric LAN address can reach the system clipboard.
// Prepare the complete buffer before changing the existing contents.
fn copy_address(hwnd: HWND, ip: std::net::Ipv4Addr) -> bool {
    use windows_sys::Win32::{
        Foundation::GlobalFree,
        System::{DataExchange::*, Memory::*, Ole::CF_UNICODETEXT},
    };
    let text: Vec<_> = ip.to_string().encode_utf16().chain([0]).collect();
    unsafe {
        let data = GlobalAlloc(GMEM_MOVEABLE, text.len() * 2);
        if data.is_null() {
            return false;
        }
        let bytes = GlobalLock(data);
        if bytes.is_null() {
            GlobalFree(data);
            return false;
        }
        std::ptr::copy_nonoverlapping(text.as_ptr(), bytes.cast(), text.len());
        GlobalUnlock(data);
        if OpenClipboard(hwnd) == 0 {
            GlobalFree(data);
            return false;
        }
        let sent =
            EmptyClipboard() != 0 && !SetClipboardData(CF_UNICODETEXT.into(), data).is_null();
        CloseClipboard();
        if !sent {
            GlobalFree(data);
        }
        sent
    }
}

#[derive(Debug, PartialEq)]
enum Pending {
    Post(Vec<u16>),
    Preview(Vec<u16>),
    Minimize,
    Maximize,
    Close,
    Drag,
}

struct Manager {
    ui: RefCell<Ui>,
    renderer: RefCell<Renderer>,
    pending: RefCell<VecDeque<Pending>>,
    started: Instant,
    visible: Cell<bool>,
    captured: Cell<bool>,
    recording: Cell<Option<&'static str>>,
    animating: Cell<bool>,
    render_failed: Cell<bool>,
    layered: bool,
    scale_preview: Cell<Option<i32>>,
    drag_scale: Cell<Option<f32>>,
    surrogate: Cell<Option<u16>>,
    composing: Cell<bool>,
}

impl Manager {
    fn new(assets: PathBuf) -> Option<Self> {
        Some(Self {
            ui: RefCell::new(Ui::new()),
            renderer: RefCell::new(Renderer::new(assets)?),
            pending: RefCell::new(VecDeque::new()),
            started: Instant::now(),
            visible: Cell::new(false),
            captured: Cell::new(false),
            recording: Cell::new(None),
            animating: Cell::new(false),
            render_failed: Cell::new(false),
            layered: false,
            scale_preview: Cell::new(None),
            drag_scale: Cell::new(None),
            surrogate: Cell::new(None),
            composing: Cell::new(false),
        })
    }

    fn time(&self) {
        let mut now = SYSTEMTIME::default();
        unsafe {
            GetLocalTime(&mut now);
        }
        self.ui
            .borrow_mut()
            .set_time(now.wHour as u8, now.wMinute as u8, now.wSecond as u8);
    }

    fn motion(&self) {
        let mut enabled = 1i32;
        unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                (&mut enabled as *mut i32).cast(),
                0,
            );
        }
        self.ui.borrow_mut().set_motion(enabled != 0);
    }

    fn animate(&self, hwnd: HWND, enabled: bool) {
        if self.animating.replace(enabled) == enabled {
            return;
        }
        unsafe {
            if enabled {
                SetTimer(hwnd, ANIMATE, 16, None);
            } else {
                KillTimer(hwnd, ANIMATE);
            }
        }
    }

    fn queue(&self, hwnd: HWND, action: Action) {
        let board = matches!(&action, Action::Post(value) if value["scope"] == "todo-board");
        let limit = if board {
            crate::ui::BOARD_MAX_UNITS
        } else {
            8192
        };
        let item = match action {
            Action::Post(value) => Pending::Post(value.to_string().encode_utf16().collect()),
            Action::CopyAddress(ip) => {
                let result = copy_address(hwnd, ip);
                self.ui.borrow_mut().address_result(result);
                return;
            }
            // The private prefix cannot be emitted by get_WebMessageAsJson.
            Action::ClipPreview {
                id,
                revision,
                request,
            } => Pending::Preview(
                format!(
                    "@{}",
                    json!({
                        "version":1,"scope":"island-tools","action":"preview","id":id.to_string(),
                        "revision":revision,"requestId":request
                    })
                )
                .encode_utf16()
                .collect(),
            ),
            Action::GlassGroup(commands) => {
                // All messages target the same HWND on this thread. Stage the whole
                // group before publishing any edits so the final commit cannot be lost
                // to a full queue after non-final preview commands have been accepted.
                let mut pending = self.pending.borrow_mut();
                if commands.len() + pending.len() > 32 {
                    return;
                }
                let mut batch = Vec::with_capacity(commands.len());
                for command in commands {
                    let data: Vec<u16> = command.to_string().encode_utf16().collect();
                    if data.len() > 512 {
                        return;
                    }
                    batch.push(Pending::Post(data));
                }
                if batch
                    .iter()
                    .all(|_| unsafe { PostMessageW(hwnd, ACTION, 0, 0) } != 0)
                {
                    pending.extend(batch);
                }
                return;
            }
            Action::Minimize => Pending::Minimize,
            Action::Maximize => Pending::Maximize,
            Action::Close => Pending::Close,
            Action::Drag => Pending::Drag,
        };
        let mut pending = self.pending.borrow_mut();
        if !matches!(&item, Pending::Post(data) | Pending::Preview(data) if data.len() > limit)
            && pending.len() < 32
            && unsafe { PostMessageW(hwnd, ACTION, 0, 0) } != 0
        {
            pending.push_back(item);
        } else if board {
            self.ui.borrow_mut().board_queue_failed();
        }
    }

    fn next(&self) -> Option<Pending> {
        let item = self.pending.borrow_mut().pop_front()?;
        if matches!(item, Pending::Preview(_)) && !self.ui.borrow().awaiting_clip() {
            return None;
        }
        Some(item)
    }

    // Release the old global trigger before saving a new binding or changing views.
    fn sync_recorder(&self, hwnd: HWND) {
        let mut active = self.ui.borrow().capture_command();
        // Leave room for capture-end and the new shortcut on a busy HWND queue.
        if active.is_some() && self.recording.get() != active && self.pending.borrow().len() > 28 {
            self.ui.borrow_mut().input(Event::Blur);
            active = None;
        }
        let before = self.recording.replace(active);
        if before != active {
            if let Some(scope) = before {
                self.queue(hwnd, Action::Post(json!(format!("v1|{scope}|false"))));
            }
            if let Some(scope) = active {
                self.queue(hwnd, Action::Post(json!(format!("v1|{scope}|true"))));
            }
        }
    }

    // A drag preview resizes the HWND itself. Keep the original physical
    // track until release, and roll back uncommitted changes on cancellation.
    fn sync_scale(&self, hwnd: HWND, committed: bool) {
        let draft = self.ui.borrow().scale_draft();
        if draft.is_none() {
            self.drag_scale.set(None);
        }
        if committed {
            self.scale_preview.set(None);
            return;
        }
        if self.scale_preview.get() == draft {
            return;
        }
        if draft.is_some() && self.pending.borrow().len() >= 28 {
            return;
        }
        let value = draft.unwrap_or_else(|| self.ui.borrow().confirmed_scale());
        self.scale_preview.set(draft);
        self.queue(hwnd,Action::Post(json!({"version":1,"scope":"app-settings","action":"previewInterfaceScale","value":value})));
    }
    fn input(&self, hwnd: HWND, event: Event) {
        let actions = self.ui.borrow_mut().input(event);
        self.sync_recorder(hwnd);
        self.sync_scale(
            hwnd,
            actions.iter().any(
                |item| matches!(item,Action::Post(command) if command["action"]=="interfaceScale"),
            ),
        );
        for action in actions {
            self.queue(hwnd, action);
        }
        unsafe {
            InvalidateRect(hwnd, null(), 0);
        }
    }

    fn text(&self, ch: u16) -> Option<char> {
        let first = self.surrogate.take();
        if (0xd800..=0xdbff).contains(&ch) {
            self.surrogate.set(Some(ch));
            return None;
        }
        if (0xdc00..=0xdfff).contains(&ch) {
            return char::decode_utf16([first?, ch]).next()?.ok();
        }
        char::from_u32(ch as u32).filter(|c| !c.is_control())
    }

    fn paint(&self, hwnd: HWND, bounds: RECT, scale: f32) {
        let (w, h) = (bounds.right, bounds.bottom);
        let mut paint = PAINTSTRUCT::default();
        let target = unsafe { BeginPaint(hwnd, &mut paint) };
        if !target.is_null() && w > 0 && h > 0 {
            let width = w as f32 / scale;
            let height = h as f32 / scale;
            let now = self.started.elapsed().as_millis() as u64;
            let mut frame = self.ui.borrow_mut().frame(width, height, now);
            let ok = if self.render_failed.get() {
                false
            } else if self.layered {
                prepare_layer(&mut frame.commands);
                let layer = {
                    let mut draw = self.renderer.borrow_mut();
                    if draw.paint(w, h, scale, &frame.commands) {
                        draw.layer()
                    } else {
                        None
                    }
                };
                // No outstanding RefCell borrows while USER32 sends messages.
                layer.is_some_and(|image| layer_style(hwnd, true) && image.submit(hwnd))
            } else {
                // Non-layered test hosts continue to exercise GDI clipping.
                let mut draw = self.renderer.borrow_mut();
                draw.paint(w, h, scale, &frame.commands) && draw.present(target)
            };
            self.animate(hwnd, ok && self.visible.get() && frame.animate);
            if !ok {
                if !self.render_failed.replace(true) {
                    self.ui.borrow_mut().input(Event::Blur);
                    self.sync_recorder(hwnd);
                    self.sync_scale(hwnd, false);
                    self.renderer.borrow_mut().discard_surface();
                    if self.layered {
                        // A layered window without pixels cannot show the GDI
                        // recovery prompt. Return to ordinary painting until F5.
                        layer_style(hwnd, false);
                        unsafe {
                            InvalidateRect(hwnd, null(), 0);
                        }
                    }
                    unsafe {
                        KillTimer(hwnd, CLOCK);
                    }
                }
                // Plain GDI remains usable when GDI+ cannot allocate the surface.
                // No paint loop, stale controls or automatic switch to another UI.
                let mut text: Vec<u16> = self.ui.borrow().render_error().encode_utf16().collect();
                let mut area = bounds;
                unsafe {
                    FillRect(target, &area, GetSysColorBrush(COLOR_WINDOW));
                    SetTextColor(target, GetSysColor(COLOR_WINDOWTEXT));
                    SetBkMode(target, TRANSPARENT as i32);
                    DrawTextW(
                        target,
                        text.as_mut_ptr(),
                        text.len() as i32,
                        &mut area,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                    );
                }
            }
        }
        unsafe {
            EndPaint(hwnd, &paint);
        }
    }
}

fn set_visible(manager: &Manager, hwnd: HWND, show: bool) -> bool {
    if manager.visible.replace(show) == show {
        return false;
    }
    manager
        .ui
        .borrow_mut()
        .apply_snapshot(&json!({"version":1,"type":"visibility","visible":show}));
    manager.sync_recorder(hwnd);
    manager.sync_scale(hwnd, false);
    unsafe {
        if show {
            let request = manager.ui.borrow().current_request();
            if let Some(action) = request {
                manager.queue(hwnd, action);
            }
            manager.render_failed.set(false);
            manager.motion();
            manager.time();
            SetTimer(hwnd, CLOCK, 1000, None);
            InvalidateRect(hwnd, null(), 0);
        } else {
            manager.animate(hwnd, false);
            manager.renderer.borrow_mut().discard_surface();
            KillTimer(hwnd, CLOCK);
            manager.surrogate.set(None);
            manager.composing.set(false);
            manager.ui.borrow_mut().input(Event::Leave);
        }
    }
    true
}

fn snapshot(manager: &Manager, hwnd: HWND, data: &[u16]) {
    let text = String::from_utf16_lossy(data);
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return;
    };
    let rejected = manager.ui.borrow_mut().apply_snapshot(&value).is_some();
    manager.sync_recorder(hwnd);
    manager.sync_scale(hwnd, false);
    if !rejected
        && value["version"] == 1
        && value["type"] == "navigate"
        && value["page"].is_string()
    {
        let request = manager.ui.borrow().current_request();
        if let Some(action) = request {
            manager.queue(hwnd, action);
        }
    }
    if manager.visible.get() {
        unsafe {
            InvalidateRect(hwnd, null(), 0);
        }
    }
}

unsafe fn input_message(
    manager: &Manager,
    hwnd: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    percent: i32,
    fullscreen: bool,
    result: &mut isize,
) -> bool {
    *result = 0;
    if !matches!(
        msg,
        WM_PAINT
            | WM_TIMER
            | WM_NCHITTEST
            | WM_GETMINMAXINFO
            | WM_MOUSEMOVE
            | WM_LBUTTONDOWN
            | WM_LBUTTONUP
            | WM_MOUSEWHEEL
            | MOUSE_LEAVE
            | WM_CAPTURECHANGED
            | WM_CHAR
            | WM_KEYDOWN
            | WM_KEYUP
            | WM_SYSKEYDOWN
            | WM_SYSKEYUP
            | WM_IME_STARTCOMPOSITION
            | WM_IME_ENDCOMPOSITION
            | WM_SETTINGCHANGE
            | WM_KILLFOCUS
    ) {
        return false;
    }
    unsafe {
        let mut bounds = RECT::default();
        GetClientRect(hwnd, &mut bounds);
        let dpi = GetDpiForWindow(hwnd);
        let scale = scale_for(bounds, dpi, percent);
        if manager.render_failed.get() {
            match msg {
                WM_KEYDOWN if wp == VK_F5 as usize && lp & (1 << 30) == 0 => {
                    manager.render_failed.set(false);
                    SetTimer(hwnd, CLOCK, 1000, None);
                    manager.time();
                    InvalidateRect(hwnd, null(), 0);
                    return true;
                }
                WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEWHEEL | WM_CHAR
                | WM_KEYDOWN | WM_KEYUP => {
                    if msg == WM_LBUTTONUP && GetCapture() == hwnd {
                        ReleaseCapture();
                    }
                    return true;
                }
                WM_TIMER if wp == ANIMATE || wp == CLOCK => return true,
                _ => {}
            }
        }
        match msg {
            WM_PAINT => manager.paint(hwnd, bounds, scale),
            WM_TIMER if wp == ANIMATE || wp == CLOCK => {
                if manager.visible.get() {
                    if wp == CLOCK {
                        manager.time();
                    }
                    InvalidateRect(hwnd, null(), 0);
                }
            }
            WM_SETTINGCHANGE => {
                manager.motion();
                InvalidateRect(hwnd, null(), 0);
                return false;
            }
            WM_NCHITTEST => {
                let mut pt = point(lp);
                ScreenToClient(hwnd, &mut pt);
                *result = if fullscreen {
                    HTCLIENT
                } else {
                    edge(pt, bounds, scale)
                } as i32 as isize;
            }
            WM_GETMINMAXINFO if !fullscreen => {
                let info = &mut *(lp as *mut MINMAXINFO);
                let factor = dpi as f32 / 96. * percent as f32 / 75.;
                info.ptMinTrackSize = POINT {
                    x: (MIN_WIDTH * factor).ceil() as i32,
                    y: (MIN_HEIGHT * factor).ceil() as i32,
                };
            }
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEWHEEL => {
                let mut pt = point(lp);
                if msg == WM_MOUSEWHEEL {
                    ScreenToClient(hwnd, &mut pt);
                }
                let original = manager.drag_scale.get().unwrap_or(scale);
                let (x, y) = (pt.x as f32 / original, pt.y as f32 / original);
                let event = match msg {
                    WM_MOUSEMOVE => {
                        let mut track = TRACKMOUSEEVENT {
                            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: hwnd,
                            dwHoverTime: 0,
                        };
                        TrackMouseEvent(&mut track);
                        Event::Move(x, y)
                    }
                    WM_LBUTTONDOWN => {
                        SetFocus(hwnd);
                        SetCapture(hwnd);
                        manager.captured.set(GetCapture() == hwnd);
                        Event::Down(x, y)
                    }
                    WM_LBUTTONUP => Event::Up(x, y),
                    _ => Event::Wheel(x, y, (wp >> 16) as i16 as f32),
                };
                manager.input(hwnd, event);
                if msg == WM_LBUTTONDOWN && manager.ui.borrow().scale_draft().is_some() {
                    manager.drag_scale.set(Some(scale));
                }
                if msg == WM_LBUTTONUP && GetCapture() == hwnd {
                    manager.captured.set(false);
                    ReleaseCapture();
                }
            }
            MOUSE_LEAVE if !manager.captured.get() => manager.input(hwnd, Event::Leave),
            WM_CAPTURECHANGED if manager.captured.replace(false) => {
                manager.input(hwnd, Event::Leave)
            }
            WM_IME_ENDCOMPOSITION => {
                manager.composing.set(false);
                return false;
            }
            WM_KILLFOCUS | WM_IME_STARTCOMPOSITION => {
                manager.composing.set(msg == WM_IME_STARTCOMPOSITION);
                manager.surrogate.set(None);
                manager.input(hwnd, Event::Blur);
                return false;
            }
            WM_CHAR => {
                if let Some(ch) = manager.text(wp as u16) {
                    manager.input(hwnd, Event::Text(ch));
                }
            }
            WM_KEYUP | WM_SYSKEYUP if manager.recording.get().is_some() => {
                manager.input(hwnd, Event::KeyUp(wp as u32));
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                // Enter confirms the IME candidate, never submit an unfinished title.
                if manager.composing.get() {
                    return false;
                }
                let recording = manager.recording.get().is_some();
                if msg == WM_SYSKEYDOWN && !recording {
                    return false;
                }
                if recording && lp & (1 << 30) != 0 {
                    return true;
                }
                let down = |vk: u16| GetKeyState(vk as i32) < 0;
                let mut key =
                    wp as u32 | ((down(VK_SHIFT) as u32) << 16) | ((down(VK_CONTROL) as u32) << 17);
                if recording {
                    key |= ((down(VK_MENU) as u32) << 18)
                        | (((down(VK_LWIN) || down(VK_RWIN)) as u32) << 19);
                }
                manager.input(hwnd, Event::Key(key));
            }
            _ => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests;

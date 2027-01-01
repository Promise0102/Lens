//! Keyboard, pointer, agenda, timer and window dispatch. The callbacks may
//! synchronously close the window; never keep a borrowed row across one.
use super::*;
use windows_sys::Win32::{System::SystemServices::MK_CONTROL, UI::HiDpi::GetSystemMetricsForDpi};
const MATERIAL_CHANGED: u32 = crate::messages::MATERIAL;
const ACRYLIC_CHANGED: u32 = crate::messages::ACRYLIC;
fn point(lp: isize) -> POINT {
    POINT {
        x: lp as i16 as i32,
        y: (lp >> 16) as i16 as i32,
    }
}
fn cursor() -> POINT {
    let mut p = POINT::default();
    unsafe {
        GetCursorPos(&mut p);
    }
    p
}
fn client(w: HWND, mut p: POINT) -> POINT {
    unsafe {
        ScreenToClient(w, &mut p);
    }
    p
}
fn screen(w: HWND, mut p: POINT) -> POINT {
    unsafe {
        ClientToScreen(w, &mut p);
    }
    p
}
fn action(kind: i32, value: i32) -> CalendarAction {
    CalendarAction {
        kind,
        value,
        ..Default::default()
    }
}
fn menu_action(command: u32, locked: bool) -> Option<CalendarAction> {
    Some(match command {
        1460 => action(10, 0),
        1 => action(0, 0),
        7 => action(2, 3),
        8 => action(2, 0),
        9 => action(2, 1),
        10 => action(7, 0),
        12 => action(5, i32::from(!locked)),
        13..=16 => action(1, command as i32 - 13),
        1470..=1473 => action(1, command as i32 - 1470 + 4),
        20 => action(2, 2),
        1461 => action(2, 4),
        _ => return None,
    })
}
impl Desktop {
    fn dip(&self, pt: POINT) -> (f32, f32) {
        let s = 96. / self.dpi() as f32;
        (pt.x as f32 * s, pt.y as f32 * s)
    }
    fn title(&self) -> bool {
        let (x, y) = self.dip(client(self.window.get(), cursor()));
        self.layout().title().contains(x, y)
    }
    fn show_menu(&self, mut pt: POINT) {
        if self.menu.get() || !self.live() {
            return;
        }
        if pt.x == -1 && pt.y == -1 {
            pt = cursor();
        }
        self.hide_tip();
        self.close_picker(false);
        if !self.live() {
            return;
        }
        let w = self.window.get();
        let p = self.prefs();
        self.menu.set(true);
        let command = (self.h.menu)(w, pt, p.look().material, p.locked, p.theme);
        self.menu.set(false);
        if self.window.get() != w || !self.live() {
            return;
        }
        let p = self.prefs();
        if let Some(a) = menu_action(command, p.locked) {
            self.dispatch(a);
            return;
        }
        let look = p.look();
        let (kind, mut rgba, fallback) = match command {
            11 => {
                (self.h.settings)(self.h.ctx);
                return;
            }
            21 => (9, look.panel, 0x2e2c2c),
            22 => (4, look.highlight, 0xff840a),
            23 => (3, look.text, 0xffffff),
            _ => return,
        };
        if (self.h.color)(w, &mut rgba, fallback) && self.window.get() == w && self.live() {
            self.dispatch(CalendarAction {
                kind,
                value: rgba[0],
                second: rgba[1],
                ..Default::default()
            });
        }
    }
    pub(super) fn month_selected(&self, y: i32, m: i32) {
        if !self.live() {
            return;
        }
        let p = self.prefs();
        if self.change(|c| c.month(y, m, p.theme == TODO && matches!(p.board, 1 | 2))) {
            self.update(|v| v.board = -1.);
        }
        self.paint();
    }
    pub(super) fn month_closed(&self, restore: bool) {
        if !self.live() {
            return;
        }
        self.update(|v| {
            v.focus = 1;
            v.keyboard = restore;
        });
        let mouse = !restore && unsafe { GetAsyncKeyState(VK_LBUTTON as _) } < 0;
        self.closed_until.set(if mouse {
            unsafe { GetTickCount64() }.saturating_add(250)
        } else {
            0
        });
        self.suppress.set(mouse && self.title());
        self.paint();
    }
    fn toggle_picker(&self) {
        self.hide_tip();
        if self.suppress.replace(false) {
            return;
        }
        if !self.picker().is_null() {
            self.close_picker(false);
            return;
        }
        self.update(|v| {
            v.focus = 1;
            v.keyboard = false;
        });
        let w = self.window.get();
        let mut r = RECT::default();
        unsafe {
            SetFocus(w);
            if !self.live() || GetWindowRect(w, &mut r) == 0 {
                return;
            }
        }
        let dpi = self.dpi() as f32;
        let mut popup = self.layout().picker();
        let opaque = popup.bottom() > (r.bottom - r.top) as f32 * 96. / dpi;
        popup.x = r.left as f32 + popup.x * dpi / 96.;
        popup.y = r.top as f32 + popup.y * dpi / 96.;
        (self.h.show_picker)(self.h.ctx, popup, opaque);
        self.paint();
    }
    fn toggle_agenda(&self) {
        if !self.nav().available
            || self.prefs().theme >= TODO
            || !(self.h.clock)(self.h.ctx)
            || !self.live()
        {
            return;
        }
        self.close_picker(false);
        self.update(|v| {
            v.agenda = !v.agenda;
            v.scroll = 0.;
            v.agenda_focus = -1;
        });
        self.paint();
        self.arm_agenda();
    }
    fn agenda_click(&self, x: f32, y: f32) -> bool {
        if !self.schedules() {
            return false;
        }
        let a = self.agenda();
        let board = self.prefs().theme == TODO;
        let Some(item) = (unsafe { a.click(board, x, y) }) else {
            return false;
        };
        if item >= -1 {
            unsafe {
                SetFocus(self.window.get());
            }
            if self.live() {
                self.update(|v| {
                    v.keyboard = false;
                    if item >= 0 {
                        v.agenda_focus = item
                    }
                });
                if item >= 0 {
                    (self.h.item)(self.h.ctx, item);
                }
            }
        }
        true
    }
    fn activate(&self, kind: i32, index: i32) {
        if kind == 2 {
            self.update(|v| v.agenda_focus = -1);
            self.toggle_picker();
            return;
        }
        if !matches!(kind, 4 | 5) {
            self.close_picker(false);
        }
        if !self.live() {
            return;
        }
        let p = self.prefs();
        self.update(|nav| {
            nav.mode = p.board;
            self.change(|model| model.activate(nav, kind, index));
        });
        match kind {
            4 => {
                if self.layout().create() {
                    (self.h.open_task)(self.h.ctx);
                }
            }
            5 => {
                if self.layout().list() {
                    self.toggle_agenda();
                }
            }
            8 => {
                if p.board != index {
                    self.dispatch(action(8, index));
                }
            }
            _ => {
                self.update(|v| v.keyboard = false);
                unsafe {
                    SetFocus(self.window.get());
                }
                self.paint();
            }
        }
    }
    fn key(&self, key: u32) {
        if key == VK_ESCAPE as u32 {
            if !self.picker().is_null() {
                self.close_picker(true)
            } else if self.nav().agenda {
                self.toggle_agenda()
            }
            return;
        }
        let p = self.prefs();
        let a = self.agenda();
        let count = if self.schedules() { a.count as i32 } else { 0 };
        let back = unsafe { GetKeyState(VK_SHIFT as _) } < 0;
        let result = self.update(|nav| {
            nav.mode = p.board;
            nav.count = count;
            nav.keyboard = true;
            self.change(|m| m.key(self.layout(), nav, key, back))
        });
        match result {
            1 => {
                self.paint();
            }
            2 => {
                self.update(|v| unsafe { a.reveal(v, false) });
                self.paint();
            }
            3 => {
                let focus = self.nav().agenda_focus;
                if focus >= 0
                    && (if p.theme == TODO {
                        self.update(|v| unsafe { a.reveal(v, true) })
                    } else {
                        self.nav().agenda && p.theme < TODO && a.count > 0
                    })
                {
                    (self.h.item)(self.h.ctx, focus);
                }
            }
            4 => self.toggle_picker(),
            5 => (self.h.open_task)(self.h.ctx),
            6 => self.toggle_agenda(),
            7 | 8 | 10 => {
                self.activate(if result == 7 { 7 } else { result - 7 }, -1);
                if self.live() {
                    self.update(|v| {
                        v.keyboard = true;
                        if result == 7 {
                            v.focus = 1;
                        }
                    });
                    self.paint();
                }
            }
            _ => {}
        }
    }
    fn mouse_down(&self, pt: POINT) {
        self.hide_tip();
        self.material();
        if self.menu.get() || !self.live() {
            return;
        }
        let (x, y) = self.dip(pt);
        if self.agenda_click(x, y) {
            return;
        }
        let (mut kind, index) = self.model().hit(self.layout(), x, y);
        self.update(|v| {
            v.pressed = match kind {
                1 => 0,
                3 => 2,
                _ => -1,
            }
        });
        if kind == 6
            && (!self.picker().is_null() || unsafe { GetTickCount64() } < self.closed_until.get())
            && self.layout().covered(index)
        {
            kind = 0;
        }
        self.closed_until.set(0);
        let w = self.window.get();
        let p = self.prefs();
        if p.theme == ISLAND && kind == 2 {
            self.press.set(Some(screen(w, pt)));
            unsafe {
                SetCapture(w);
            }
            return;
        }
        if kind != 0 {
            self.activate(kind, index);
            return;
        }
        self.close_picker(false);
        if p.theme == ISLAND {
            self.suppress.set(false);
        }
        if !p.locked && self.live() {
            self.begin_move(Some(cursor()));
        }
    }
    fn move_mouse(&self, pt: POINT) {
        self.material();
        if !self.live() {
            return;
        }
        let w = self.window.get();
        let p = self.prefs();
        if let Some(start) = self.press.get().filter(|_| unsafe { GetCapture() } == w) {
            let here = screen(w, pt);
            let metric = |id| unsafe { GetSystemMetricsForDpi(id, self.dpi()) };
            if (here.x - start.x).abs() <= metric(SM_CXDRAG)
                && (here.y - start.y).abs() <= metric(SM_CYDRAG)
            {
                return;
            }
            self.press.set(None);
            self.suppress.set(false);
            if !p.locked {
                self.close_picker(false);
                self.begin_move(Some(start));
            } else {
                unsafe {
                    ReleaseCapture();
                }
            }
        }
        if self.moving.dragging.get() && unsafe { GetCapture() } == w && !p.locked {
            self.drag();
        } else if self.live() {
            let (x, y) = self.dip(pt);
            let (kind, index) = self.model().hit(self.layout(), x, y);
            let hover = match kind {
                1..=3 => kind - 1,
                7 if p.theme == ISLAND => 47,
                6 if p.theme == ISLAND => index + 3,
                _ => -1,
            };
            if hover != self.nav().hover {
                self.update(|v| v.hover = hover);
                self.paint();
            }
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as _,
                dwFlags: TME_LEAVE,
                hwndTrack: w,
                dwHoverTime: 0,
            };
            unsafe {
                TrackMouseEvent(&mut track);
            }
        }
    }
    fn mouse_up(&self, pt: POINT) {
        self.update(|v| v.pressed = -1);
        self.material();
        let w = self.window.get();
        let captured = unsafe { GetCapture() } == w;
        if self.press.take().is_some() {
            if !captured {
                return;
            }
            unsafe {
                ReleaseCapture();
            }
            if !self.live() {
                return;
            }
            let (x, y) = self.dip(pt);
            let (kind, index) = self.model().hit(self.layout(), x, y);
            if kind == 2 {
                self.activate(kind, index);
            } else {
                self.suppress.set(false);
            }
        } else if self.moving.dragging.get() {
            self.finish(!captured);
        } else {
            self.paint();
        }
    }
    fn wheel(&self, wp: usize, lp: isize) -> bool {
        let p = self.prefs();
        let w = self.window.get();
        let pt = client(w, point(lp));
        let delta = (wp >> 16) as i16 as i32;
        if p.theme == ISLAND {
            let mut rect = RECT::default();
            unsafe {
                GetClientRect(w, &mut rect);
            }
            if self.menu.get()
                || self.moving.sizing.get()
                || unsafe { GetCapture() } == w
                || unsafe { PtInRect(&rect, pt) } == 0
            {
                return true;
            }
            let d = self.wheel.get() + delta;
            let months = -d / 120;
            self.wheel.set(d % 120);
            if months != 0 {
                self.close_picker(false);
                self.change(|m| m.step(months));
                self.update(|v| {
                    v.focus = -1;
                    v.hover = -1;
                });
                self.paint();
            }
            return true;
        }
        let a = self.agenda();
        if p.theme == TODO {
            let (x, y) = self.dip(pt);
            if self.update(|nav| {
                nav.mode = p.board;
                self.layout().wheel(
                    nav,
                    &a,
                    x,
                    y,
                    -delta as f32 / 120.,
                    (wp as u32 & MK_CONTROL) != 0,
                )
            }) {
                self.paint();
            }
            return true;
        }
        if self.nav().agenda {
            self.update(|v| v.scroll = (v.scroll + modal::wheel(wp)).clamp(0., a.maximum));
            self.paint();
            return true;
        }
        false
    }
    fn timer(&self, w: HWND, id: usize) {
        unsafe {
            match id {
                MIDNIGHT => {
                    KillTimer(w, MIDNIGHT);
                    self.refresh();
                }
                REMAINING if self.prefs().theme == 7 && IsWindowVisible(w) != 0 => {
                    self.paint();
                }
                HIGHLIGHT => {
                    KillTimer(w, HIGHLIGHT);
                    self.update(|v| v.aligned = 0);
                    self.clear_snap(false);
                    self.paint();
                }
                REMOTE => {
                    KillTimer(w, REMOTE);
                    self.remote_edges.set(0);
                    self.remote_source.set(null_mut());
                    self.paint();
                }
                AGENDA => {
                    if self.schedules() && IsWindowVisible(w) != 0 {
                        if (self.h.clock)(self.h.ctx) {
                            self.paint();
                        }
                    } else {
                        KillTimer(w, AGENDA);
                    }
                }
                _ => {}
            }
        }
    }
    fn print(&self, dc: HDC) {
        let f = self.bitmap();
        if !f.valid() {
            return;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as _,
                biWidth: f.w as _,
                biHeight: -(f.h as i32),
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            SetDIBitsToDevice(
                dc,
                0,
                0,
                f.w,
                f.h,
                0,
                0,
                0,
                f.h,
                f.data.cast(),
                &info,
                DIB_RGB_COLORS,
            );
        }
    }
}
impl Form for Desktop {
    fn window(&self) -> &Cell<HWND> {
        &self.window
    }
    fn event(&self, w: HWND, msg: u32, wp: usize, lp: isize) -> Option<isize> {
        if !self.alive.get() {
            return None;
        }
        let h = &self.h;
        unsafe {
            match msg {
                WM_NCCREATE => {
                    self.fields().window.set(w);
                    return None;
                }
                WM_WINDOWPOSCHANGING => {
                    (h.changing)(lp);
                    return None;
                }
                WM_NCDESTROY => {
                    self.destroyed(w);
                    return None;
                }
                _ if msg == h.visibility => {
                    if (h.visible)(w) {
                        self.paint();
                    }
                }
                MATERIAL_CHANGED => {
                    self.paint();
                    if self.live() {
                        (h.changed)(h.ctx);
                    }
                }
                ACRYLIC_CHANGED => {
                    if self.prefs().look().material == ACRYLIC {
                        self.paint();
                    }
                }
                WM_MOVE => {
                    if self.moving.dragging.get()
                        && self.prefs().look().material == ACRYLIC
                        && IsWindowVisible(w) != 0
                    {
                        self.paint();
                    }
                    return None;
                }
                placement::CANCEL => self.cancel_snap(),
                placement::SNAP => self.remote_snap(wp, lp as HWND),
                WM_MOUSEACTIVATE => {
                    (h.select)(w);
                    if !self.picker().is_null() && (lp >> 16) as u16 == WM_LBUTTONDOWN as u16 {
                        let title = self.title();
                        self.close_picker(false);
                        self.closed_until.set(GetTickCount64().saturating_add(250));
                        self.suppress.set(title);
                    }
                    return Some(MA_ACTIVATE as _);
                }
                WM_ERASEBKGND => return Some(1),
                WM_PAINT => {
                    let mut ps = PAINTSTRUCT::default();
                    BeginPaint(w, &mut ps);
                    EndPaint(w, &ps);
                }
                WM_PRINTCLIENT | WM_PRINT => self.print(wp as HDC),
                INITIAL => {
                    self.fields().initial_pending.set(false);
                    let p = self.prefs();
                    let bit = 1 << p.index();
                    if !p.profile().positioned && self.initial.get() & bit == 0 {
                        self.initial.set(self.initial.get() | bit);
                        self.commit(true);
                    }
                }
                OPEN_TASK => (h.requested)(h.ctx),
                WM_TIMER => self.timer(w, wp),
                WM_SHOWWINDOW => {
                    if wp != 0 {
                        self.arm_agenda()
                    } else {
                        KillTimer(w, AGENDA);
                    }
                    return None;
                }
                WM_TIMECHANGE => self.refresh(),
                WM_POWERBROADCAST => {
                    if matches!(wp as u32, PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND) {
                        self.refresh();
                    }
                    return Some(1);
                }
                WM_SETTINGCHANGE | WM_DISPLAYCHANGE => {
                    if msg == WM_SETTINGCHANGE
                        && wp as u32 == SPI_SETDESKWALLPAPER
                        && self.prefs().look().material == ACRYLIC
                    {
                        (h.wallpaper)();
                    }
                    if (msg == WM_DISPLAYCHANGE || wp as u32 == SPI_SETWORKAREA)
                        && self.apply(true, self.confirmed.get())
                    {
                        self.confirmed.set(Some(self.current()));
                    }
                    if msg == WM_SETTINGCHANGE {
                        return None;
                    }
                    if self.live() {
                        self.refresh();
                    }
                }
                WM_DPICHANGED => {
                    let dpi = (wp >> 16) as u16;
                    if dpi != 0 {
                        self.fields().dpi.set(dpi as u32);
                    }
                    if lp != 0 {
                        self.suggested.set(*(lp as *const RECT));
                        self.fields().dpi_pending.set(true);
                    }
                    PostMessageW(w, DPI_REFRESH, 0, 0);
                }
                DPI_REFRESH => self.dpi_refresh(),
                WM_GETMINMAXINFO if lp != 0 => self.track_limits(&mut *(lp as *mut MINMAXINFO)),
                WM_NCHITTEST => {
                    if self.prefs().locked {
                        return Some(HTCLIENT as _);
                    }
                    let mut bounds = RECT::default();
                    GetWindowRect(w, &mut bounds);
                    let p = point(lp);
                    return Some(placement::hit(bounds, p.x, p.y, self.dpi()));
                }
                WM_ENTERSIZEMOVE => {
                    if !self.prefs().locked {
                        self.hide_tip();
                        self.close_picker(false);
                        self.begin_move(None);
                    }
                }
                WM_MOVING | WM_SIZING if lp != 0 => {
                    return self
                        .resizing(&mut *(lp as *mut RECT), msg == WM_SIZING, wp as _)
                        .then_some(1);
                }
                WM_SIZE => {
                    if self.moving.sizing.get() && !self.applying.get() {
                        self.paint();
                    }
                }
                WM_EXITSIZEMOVE => self.finish(GetAsyncKeyState(VK_ESCAPE as _) < 0),
                WM_LBUTTONDOWN => self.mouse_down(point(lp)),
                WM_MOUSEMOVE => self.move_mouse(point(lp)),
                WM_MOUSELEAVE => {
                    self.update(|v| {
                        v.hover = -1;
                        v.pressed = -1;
                    });
                    self.paint();
                }
                WM_LBUTTONUP => self.mouse_up(point(lp)),
                WM_CANCELMODE => {
                    self.moving.cancelled.set(true);
                    self.press.set(None);
                    self.update(|v| v.pressed = -1);
                    self.paint();
                    return None;
                }
                WM_CAPTURECHANGED => self.capture_lost(lp != 0),
                WM_KEYDOWN => {
                    if wp == VK_ESCAPE as usize
                        && (self.moving.dragging.get() || self.moving.sizing.get())
                    {
                        SendMessageW(w, WM_CANCELMODE, 0, 0);
                    } else {
                        self.key(wp as _)
                    }
                }
                WM_MOUSEWHEEL => {
                    if !self.wheel(wp, lp) {
                        return None;
                    }
                }
                WM_KILLFOCUS => {
                    self.update(|v| {
                        v.pressed = -1;
                        v.keyboard = false;
                    });
                    if wp as HWND != self.picker() {
                        self.close_picker(false);
                    }
                    self.paint();
                }
                WM_CONTEXTMENU => self.show_menu(point(lp)),
                WM_CLOSE => self.dispatch(action(0, 0)),
                _ => return None,
            }
        }
        Some(0)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn menu_theme_and_material_indices_are_not_interchangeable() {
        for (id, kind, value) in [
            (13, 1, 0),
            (16, 1, 3),
            (1470, 1, 4),
            (1473, 1, 7),
            (7, 2, 3),
            (20, 2, 2),
            (1461, 2, 4),
            (12, 5, 1),
        ] {
            let a = menu_action(id, false).unwrap();
            assert_eq!((a.kind, a.value), (kind, value));
        }
        assert_eq!(menu_action(12, true).unwrap().value, 0);
        assert!(menu_action(0, false).is_none());
    }
    #[test]
    fn physical_edges_respect_negative_origins_and_dpi() {
        let r = RECT {
            left: -1280,
            top: -200,
            right: -320,
            bottom: 600,
        };
        assert_eq!(placement::hit(r, -1260, -180, 192), HTTOPLEFT as isize);
        assert_eq!(placement::hit(r, -1260, -180, 96), HTCLIENT as isize);
        assert_eq!(placement::hit(r, -324, 120, 96), HTRIGHT as isize);
    }
}

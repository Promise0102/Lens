use super::*;
use crate::canvas::menu::Graphics;

fn client(lp: isize) -> POINT {
    POINT {
        x: lp as i16 as i32,
        y: (lp >> 16) as i16 as i32,
    }
}
impl Controller {
    fn popup(&self, w: HWND, position: POINT) {
        if !self.current(w) || self.menu.get() {
            return;
        }
        let Some(_graphics) = Graphics::begin() else {
            return;
        };
        self.menu.set(true);
        let look = self.profile.get();
        let command = (self.host.menu)(
            w,
            position,
            &look,
            self.style.get(),
            look.percent(self.card()),
        );
        if !self.current(w) {
            self.menu.set(false);
            return;
        }
        let look = self.profile.get();
        let mut action = Action::default();
        let accepted = match command {
            4111 => {
                action.kind = 3;
                action.value = look.x;
                action.second = look.y;
                (self.host.position)(w, &mut action.value, &mut action.second)
            }
            4108 => {
                let [_, r, g, b] = look.color.to_be_bytes();
                let mut rgba = [r, g, b, look.alpha as u8];
                let selected = (self.host.color)(w, &mut rgba);
                let [r, g, b, a] = rgba;
                action.kind = 4;
                action.value = i32::from_be_bytes([0, r, g, b]);
                action.second = a as i32;
                selected
            }
            4110 | 4112 => {
                self.menu.set(false);
                self.center(command == 4112);
                return;
            }
            _ => clock_core::menu(command as i32, look.locked, &mut action),
        };
        self.menu.set(false);
        if accepted && self.current(w) {
            self.dispatch(action);
        }
    }
    fn receive(&self, w: HWND, wp: usize, source: HWND) {
        let mask = (wp & 15) as u32;
        let (old, edges) = self.remote.get();
        if mask == 0 && old != source {
            return;
        }
        self.remote
            .set((if mask != 0 { source } else { null_mut() }, mask));
        unsafe {
            KillTimer(w, REMOTE);
            if wp & LINGER != 0 {
                SetTimer(w, REMOTE, 260, None);
            }
        }
        if mask != edges {
            self.paint(false);
        }
    }
    fn tick(&self, w: HWND, id: usize) {
        if !matches!(id, TIMER | REMOTE | LOCAL) {
            return;
        }
        unsafe {
            KillTimer(w, id);
        }
        match id {
            LOCAL => self.guides.clear(w, false),
            REMOTE => self.remote.set((null_mut(), 0)),
            _ => {}
        }
        self.paint(false);
        if id == TIMER {
            self.arm();
        }
    }
}
impl Form for Controller {
    fn window(&self) -> &Cell<HWND> {
        &self.window
    }
    fn event(&self, w: HWND, msg: u32, wp: usize, lp: isize) -> Option<isize> {
        let h = self.host;
        if msg == WM_NCDESTROY {
            (h.clear_acrylic)(w);
            self.resize.set(None);
            self.moving.set(None);
            (h.forget)(w);
            self.clear(w);
            unsafe {
                KillTimer(w, TIMER);
                RemovePropW(w, CAPABILITY.0);
                RemovePropW(w, EDGES.0);
            }
            return None;
        }
        if !self.current(w) {
            return None;
        }
        unsafe {
            match msg {
                WM_WINDOWPOSCHANGING => {
                    (h.changing)(lp);
                    return None;
                }
                v if v == h.visibility => {
                    KillTimer(w, TIMER);
                    if !self.paused.get() && (h.visible)(w) {
                        self.paint(false);
                        self.arm();
                    }
                }
                v if v == h.corner || v == h.layer => {
                    if !self.paused.get() && IsWindowVisible(w) != 0 {
                        if v == h.corner {
                            self.paint(false);
                        } else {
                            (h.place)(w, false);
                        }
                    }
                }
                CANCEL => {
                    let edges = self.guides.edges() | self.remote.get().1;
                    self.clear(w);
                    if edges != 0 {
                        self.paint(false);
                    }
                }
                SNAP => self.receive(w, wp, lp as HWND),
                WM_MOUSEACTIVATE => {
                    (h.select)(w);
                    return Some(MA_ACTIVATE as isize);
                }
                WM_ERASEBKGND => return Some(1),
                WM_TIMER => self.tick(w, wp),
                WM_TIMECHANGE => {
                    self.paint(false);
                    self.arm();
                }
                WM_DISPLAYCHANGE | REFRESH_DPI => {
                    self.paint(false);
                }
                v if v == crate::messages::MATERIAL => {
                    self.paint(false);
                }
                v if v == crate::messages::ACRYLIC => {
                    if self.profile.get().material == ACRYLIC {
                        self.paint(false);
                    }
                }
                WM_SETTINGCHANGE => {
                    if wp == SPI_SETDESKWALLPAPER as usize && self.profile.get().material == ACRYLIC
                    {
                        (h.wallpaper)();
                    }
                    return None;
                }
                WM_DPICHANGED => {
                    self.dpi.set((wp >> 16) as u16 as u32);
                    if self.resize.take().is_some() {
                        self.guides.clear(w, false);
                        if GetCapture() == w {
                            ReleaseCapture();
                        }
                    }
                    PostMessageW(w, REFRESH_DPI, 0, 0);
                }
                WM_SETCURSOR => {
                    let mut pt = POINT::default();
                    if lp as u16 == HTCLIENT as u16
                        && GetCursorPos(&mut pt) != 0
                        && ScreenToClient(w, &mut pt) != 0
                    {
                        let mask = self
                            .resize
                            .get()
                            .map_or_else(|| self.edges(pt), |r| r.edges);
                        if mask != 0 {
                            SetCursor(resize::resize_cursor(mask));
                            return Some(1);
                        }
                    }
                    return None;
                }
                WM_LBUTTONDOWN => self.down(w, client(lp)),
                WM_LBUTTONUP => self.up(w, client(lp)),
                WM_MOUSEMOVE => self.motion(w, client(lp)),
                WM_MOVING if lp != 0 && !self.profile.get().locked && !self.paused.get() => {
                    self.moving(w, &mut *(lp as *mut RECT));
                    return Some(1);
                }
                WM_CAPTURECHANGED => {
                    self.cancel(w, false);
                }
                WM_KEYDOWN if wp != VK_ESCAPE as usize => return None,
                WM_KEYDOWN | WM_CANCELMODE => {
                    if !self.cancel(w, true) {
                        return None;
                    }
                }
                WM_CONTEXTMENU => {
                    let mut at = client(lp);
                    if at.x == -1 && at.y == -1 {
                        GetCursorPos(&mut at);
                    }
                    self.popup(w, at);
                }
                WM_CLOSE => self.dispatch(Action::default()),
                _ => return None,
            }
        }
        Some(0)
    }
}

use super::*;
use crate::canvas::menu::Graphics;

fn point(lp: isize) -> POINT {
    POINT {
        x: lp as i16 as i32,
        y: (lp >> 16) as i16 as i32,
    }
}
fn edge(x: f32, y: f32, w: f32, h: f32) -> isize {
    let (left, right, top, bottom) = (x < 8., x >= w - 8., y < 8., y >= h - 8.);
    let code = match (left, right, top, bottom) {
        (true, _, true, _) => HTTOPLEFT,
        (_, true, true, _) => HTTOPRIGHT,
        (true, _, _, true) => HTBOTTOMLEFT,
        (_, true, _, true) => HTBOTTOMRIGHT,
        (true, _, _, _) => HTLEFT,
        (_, true, _, _) => HTRIGHT,
        (_, _, true, _) => HTTOP,
        (_, _, _, true) => HTBOTTOM,
        _ => HTCLIENT,
    };
    code as isize
}
fn feature_event(msg: u32) -> bool {
    matches!(
        msg,
        WM_TIMER
            | WM_TIMECHANGE
            | WM_SETTINGCHANGE
            | WM_POWERBROADCAST
            | WM_MOUSEWHEEL
            | WM_MOUSEHWHEEL
            | WM_KEYDOWN
            | WM_SYSKEYDOWN
            | WM_LBUTTONDOWN
            | WM_LBUTTONDBLCLK
            | WM_SETFOCUS
            | WM_KILLFOCUS
            | WM_MOUSEMOVE
            | WM_MOUSEHOVER
            | WM_MOUSELEAVE
            | WM_LBUTTONUP
            | WM_CAPTURECHANGED
            | WM_SETCURSOR
            | WM_DROPFILES
            | WM_COMMAND
            | WM_CONTEXTMENU
            | WM_GETMINMAXINFO
            | WM_CTLCOLOREDIT
    )
}
fn menu_action(code: u32) -> Option<Action> {
    Some(match code {
        1 => Action::Close,
        2 => Action::Refresh,
        7 => Action::Transparent,
        8 => Action::Liquid,
        9 => Action::Frosted,
        10 => Action::Reset,
        11 => Action::Settings,
        12 => Action::Lock,
        1460 => Action::Create,
        1461 => Action::Acrylic,
        _ => return None,
    })
}

impl Widget {
    fn hover(&self, inside: bool, over: bool) {
        if self.hover.get() == inside && self.close_hover.get() == over {
            self.update_material();
            return;
        }
        self.hover.set(inside);
        self.close_hover.set(over);
        if self.h.close || (!self.h.glass && self.h.hover) {
            self.animate(if inside { i32::from(over) } else { -1 }, false)
        }
        self.paint();
    }
    fn xy(&self, p: POINT) -> (f32, f32) {
        let dpi = self.dpi.get() as f32;
        (p.x as f32 * 96. / dpi, p.y as f32 * 96. / dpi)
    }
    fn close_at(&self, p: POINT) -> bool {
        if !self.h.close {
            return false;
        }
        let (x, y) = self.xy(p);
        let (w, _) = self.size();
        (w - 26. ..w - 6.).contains(&x) && (4. ..24.).contains(&y)
    }
    fn hit(&self, w: HWND, mut p: POINT) -> isize {
        unsafe {
            ScreenToClient(w, &mut p);
        }
        let (x, y) = self.xy(p);
        if self.close_at(p)
            || self
                .h
                .interactive
                .is_some_and(|test| test(self.h.data, x, y))
            || self.prefs.get().locked
            || !self.current(w)
        {
            return HTCLIENT as _;
        }
        let (width, height) = self.size();
        edge(x, y, width, height)
    }
    fn feature(&self, w: HWND, msg: u32, wp: usize, lp: isize) -> Option<isize> {
        if !self.current(w) {
            return None;
        }
        let result = self.panel.route(
            |panel| panel.event(w, msg, wp, lp),
            || {
                let mut value = 0;
                self.h.event?(self.h.data, w, msg, wp, lp, &mut value).then_some(value)
            },
        );
        // A handler may close the window while processing the event.
        result.or_else(|| (!self.current(w)).then_some(0))
    }
    fn show_menu(&self, w: HWND, p: POINT) {
        if !self.live() || self.menu.get() {
            return;
        }
        let Some(graphics) = Graphics::begin() else {
            return;
        };
        self.menu.set(true);
        let prefs = if self.h.custom_menu {
            self.current_bounds()
        } else {
            self.prefs.get()
        };
        let code = (self.h.menu)(self.h.data, w, p, &prefs);
        self.menu.set(false);
        drop(graphics);
        if !self.current(w) {
            return;
        }
        if let Some(action) = menu_action(code) {
            self.action(action)
        } else if code != 0 && self.h.custom_menu {
            self.panel.route(
                |panel| panel.menu(code),
                || {
                    if let Some(call) = self.h.command {
                        call(self.h.data, code, &self.current_bounds())
                    }
                },
            );
        }
    }
}

impl Form for Widget {
    const CLASS_STYLE: u32 = CS_DBLCLKS;
    fn window(&self) -> &Cell<HWND> {
        &self.window
    }
    fn event(&self, w: HWND, msg: u32, wp: usize, lp: isize) -> Option<isize> {
        let h = &self.h;
        unsafe {
            if msg == WM_NCDESTROY {
                (h.acrylic_clear)(w);
                (h.forget)(w);
                self.drag.clear(w, false);
                for prop in [WIDGET, BOTTOM_PROP, SHELF, DROP, CAPABILITY, EDGES] {
                    RemovePropW(w, prop.0);
                }
                return None;
            }
            if !self.current(w) {
                return None;
            }
            if msg == WM_TIMER {
                match wp {
                    MOTION_TIMER => {
                        self.tick();
                        return Some(0);
                    }
                    SNAP_TIMER | REMOTE_TIMER => {
                        self.expire_guides(w, wp);
                        return Some(0);
                    }
                    _ => (),
                }
            }
            if (msg == WM_ENTERSIZEMOVE
                || msg == WM_SETTINGCHANGE && wp == SPI_SETCLIENTAREAANIMATION as usize)
                && self.animating()
            {
                self.finish_animation();
                self.paint();
            }
            if !self.current(w) {
                return Some(0);
            }
            match msg {
                CANCEL => {
                    let edges = self.drag.edges();
                    self.clear_guides();
                    if edges != 0 {
                        self.paint();
                    }
                    return Some(0);
                }
                SNAP => {
                    self.remote(w, wp, lp as HWND);
                    return Some(0);
                }
                WM_WINDOWPOSCHANGING => (h.changing)(lp),
                WM_MOUSEACTIVATE if h.bottom => return Some(MA_NOACTIVATE as _),
                WM_MOUSEACTIVATE => (h.select)(w),
                _ => (),
            }
            if matches!(msg, WM_WINDOWPOSCHANGED | WM_ACTIVATE | WM_EXITSIZEMOVE)
                && h.bottom
                && !(h.placing)(w)
                && IsWindowVisible(w) != 0
            {
                PostMessageW(w, h.layer_message, 0, 0);
            }
            if msg == WM_WINDOWPOSCHANGED {
                self.sync_display();
                if !self.configuring.get() {
                    self.publish(false)
                }
            }
            if !self.current(w) {
                return Some(0);
            }
            if msg == h.visibility_message {
                self.publish(false);
                return Some(0);
            }
            if msg == ACRYLIC || msg == h.corner_message {
                if (msg != ACRYLIC || self.prefs.get().acrylic) && IsWindowVisible(w) != 0 {
                    self.paint();
                }
                return Some(0);
            }
            if msg == h.layer_message {
                if IsWindowVisible(w) != 0 {
                    (h.place)(w, false)
                }
                return Some(0);
            }
            if msg == WM_SETTINGCHANGE {
                if wp == SPI_SETDESKWALLPAPER as usize && self.prefs.get().acrylic {
                    (h.wallpaper)()
                }
                if wp == SPI_SETWORKAREA as usize {
                    self.work_area_changed();
                }
            }
            if !self.current(w) {
                return Some(0);
            }
            if (feature_event(msg) || self.shell_image != 0 && msg == self.shell_image)
                && let Some(value) = self.feature(w, msg, wp, lp)
            {
                return Some(value);
            }
            match msg {
                WM_ERASEBKGND => return Some(1),
                WM_PAINT => {
                    let mut ps = PAINTSTRUCT::default();
                    BeginPaint(w, &mut ps);
                    EndPaint(w, &ps);
                }
                WM_PRINTCLIENT => self.print(wp as HDC),
                WM_NCHITTEST => return Some(self.hit(w, point(lp))),
                WM_GETMINMAXINFO if lp != 0 => {
                    let mm = &mut *(lp as *mut MINMAXINFO);
                    let lim = h.limits;
                    let px = |n| geometry::lens_logical_to_physical(n, self.dpi.get());
                    mm.ptMinTrackSize = POINT {
                        x: px(lim.min_w),
                        y: px(lim.min_h),
                    };
                    mm.ptMaxTrackSize = POINT {
                        x: px(lim.max_w),
                        y: px(lim.max_h),
                    };
                }
                WM_MOUSEMOVE => {
                    let over = self.close_at(point(lp));
                    if !self.hover.get() {
                        let mut tracking = TRACKMOUSEEVENT {
                            cbSize: size_of::<TRACKMOUSEEVENT>() as _,
                            dwFlags: TME_LEAVE,
                            hwndTrack: w,
                            dwHoverTime: 0,
                        };
                        TrackMouseEvent(&mut tracking);
                    }
                    self.hover(true, over)
                }
                WM_MOUSELEAVE => self.hover(false, false),
                WM_LBUTTONDOWN => {
                    let mut p = point(lp);
                    if self.close_at(p) {
                        self.pressed.set(true);
                        SetCapture(w);
                        self.paint();
                    } else if !self.prefs.get().locked && ClientToScreen(w, &mut p) != 0 {
                        ReleaseCapture();
                        if self.current(w) {
                            SendMessageW(
                                w,
                                WM_NCLBUTTONDOWN,
                                HTCAPTION as _,
                                ((p.x as u16 as u32) | ((p.y as u16 as u32) << 16)) as isize,
                            );
                        }
                    }
                }
                WM_LBUTTONUP => {
                    let close = self.pressed.replace(false) && self.close_at(point(lp));
                    if GetCapture() == w {
                        ReleaseCapture();
                    }
                    if close {
                        self.action(Action::Close)
                    } else {
                        self.paint();
                    }
                }
                WM_CAPTURECHANGED => {
                    self.drag.move_anchor.set(None);
                    if self.pressed.replace(false) {
                        self.paint();
                    }
                }
                WM_CANCELMODE => {
                    self.drag.cancel();
                    self.clear_guides();
                    self.paint();
                    return None;
                }
                WM_CONTEXTMENU => {
                    let mut p = point(lp);
                    if p.x == -1 && p.y == -1 {
                        GetCursorPos(&mut p);
                    }
                    self.show_menu(w, p)
                }
                WM_SIZE | WM_MOVE => {
                    if msg == WM_SIZE {
                        self.hit_dirty.set(true)
                    }
                    if !self.configuring.get() && (msg == WM_SIZE || self.prefs.get().acrylic) {
                        self.paint();
                    }
                    self.feature(w, msg, wp, lp);
                }
                WM_ENTERSIZEMOVE => self.begin_move(w),
                WM_MOVING | WM_SIZING if !self.prefs.get().locked && lp != 0 => {
                    let mut r = *(lp as *const RECT);
                    self.moving(w, &mut r, if msg == WM_SIZING { wp as u32 } else { 0 });
                    *(lp as *mut RECT) = r;
                    return Some(1);
                }
                WM_EXITSIZEMOVE => self.finish_move(w),
                WM_DPICHANGED if lp != 0 => {
                    self.change_dpi(w, (wp >> 16) as u16 as u32, *(lp as *const RECT));
                    self.feature(w, msg, wp, lp);
                }
                WM_DISPLAYCHANGE => self.work_area_changed(),
                MATERIAL => {
                    self.paint();
                    if self.current(w) {
                        self.panel.route(panels::Session::changed, || {
                            if let Some(call) = h.changed {
                                call(h.data)
                            }
                        });
                    }
                }
                UPDATE => self.panel.route(panels::Session::update, || {
                    if let Some(call) = h.update {
                        call(h.data)
                    }
                }),
                WM_CLOSE => self.action(Action::Close),
                WM_DROPFILES => DragFinish(wp as _),
                _ => return None,
            }
            Some(0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resize_edges_respect_logical_corners() {
        assert_eq!(edge(7., 7., 400., 152.), HTTOPLEFT as isize);
        assert_eq!(edge(392., 7., 400., 152.), HTTOPRIGHT as isize);
        assert_eq!(edge(392., 144., 400., 152.), HTBOTTOMRIGHT as isize);
        assert_eq!(edge(8., 8., 400., 152.), HTCLIENT as isize);
        let p = point(0xfffe_fffc);
        assert_eq!((p.x, p.y), (-4, -2));
    }
    #[test]
    fn features_cannot_intercept_the_common_lifecycle() {
        for msg in [
            WM_TIMER,
            WM_GETMINMAXINFO,
            WM_CONTEXTMENU,
            WM_DROPFILES,
            WM_CTLCOLOREDIT,
        ] {
            assert!(feature_event(msg))
        }
        for msg in [
            WM_NCDESTROY,
            WM_PAINT,
            WM_DPICHANGED,
            WM_SIZE,
            WM_MOVE,
            WM_CLOSE,
            SNAP,
            MATERIAL,
            UPDATE,
        ] {
            assert!(!feature_event(msg))
        }
        assert!(matches!(menu_action(1461), Some(Action::Acrylic)));
        assert!(matches!(menu_action(2), Some(Action::Refresh)));
        assert!(menu_action(0).is_none() && menu_action(3000).is_none());
    }
}

//! Physical-coordinate drag and resize interactions. Keep the initial edge
//! fixed when rounding a fractional-DPI preview to the final saved profile.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Move {
    pub cursor: POINT,
    pub origin: POINT,
}
#[derive(Clone, Copy)]
pub(super) struct Resize {
    pub edges: u32,
    start: RECT,
    cursor: POINT,
    pub preview: Clock,
    aligned: RECT,
    mask: u32,
    moved: bool,
}
fn quad(r: RECT) -> [i32; 4] {
    [r.left, r.top, r.right, r.bottom]
}
fn xy(p: POINT) -> [i32; 2] {
    [p.x, p.y]
}
fn point([x, y]: [i32; 2]) -> POINT {
    POINT { x, y }
}
fn checked(n: i32) -> i32 {
    n.clamp(i16::MIN as i32, i16::MAX as i32)
}
fn rect([x, y]: [i32; 2], [w, h]: [i32; 2]) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
fn cursor() -> POINT {
    let mut p = POINT::default();
    unsafe {
        GetCursorPos(&mut p);
    }
    p
}
pub(super) fn resize_cursor(edges: u32) -> HCURSOR {
    let cursor = match edges {
        5 | 10 => IDC_SIZENWSE,
        6 | 9 => IDC_SIZENESW,
        _ if edges & (TOP | BOTTOM) != 0 => IDC_SIZENS,
        _ => IDC_SIZEWE,
    };
    unsafe { LoadCursorW(null_mut(), cursor) }
}
impl Resize {
    pub fn position(self, size: [i32; 2]) -> [i32; 2] {
        let mut pos = [0, 0];
        geom::position(
            &quad(self.start),
            self.edges,
            &size,
            &quad(self.aligned),
            self.mask,
            &mut pos,
        );
        pos
    }
}
#[derive(Default)]
struct Visibility {
    bounds: [i32; 4],
    grip: [i32; 2],
    reachable: bool,
}
unsafe extern "system" fn check_monitor(m: HMONITOR, _: HDC, _: *mut RECT, lp: isize) -> i32 {
    let v = unsafe { &mut *(lp as *mut Visibility) };
    v.reachable = monitor_info(m)
        .is_some_and(|info| geom::lens_clock_reachable(&v.bounds, &quad(info.rcWork), &v.grip));
    i32::from(!v.reachable)
}
impl Controller {
    pub(super) fn constrain(&self, position: [i32; 2], size: [i32; 2]) -> POINT {
        let mut at = position.map(checked);
        let r = rect(at, size);
        let mut visible = Visibility {
            bounds: quad(r),
            grip: size,
            reachable: false,
        };
        geom::lens_clock_grip(&mut visible.grip, self.dpi.get());
        unsafe {
            EnumDisplayMonitors(
                null_mut(),
                null(),
                Some(check_monitor),
                (&raw mut visible) as isize,
            );
            if !visible.reachable
                && let Some(info) = monitor_info(MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST))
            {
                geom::lens_clock_recover(&mut at, &size, &quad(info.rcWork), &visible.grip);
            }
        }
        point(at.map(checked))
    }
    pub(super) fn center(&self, horizontal: bool) {
        let look = self.profile.get();
        let w = self.window.get();
        let m = unsafe {
            if w.is_null() {
                MonitorFromPoint(
                    POINT {
                        x: look.x,
                        y: look.y,
                    },
                    MONITOR_DEFAULTTONEAREST,
                )
            } else {
                MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST)
            }
        };
        let Some(info) = monitor_info(m) else {
            return;
        };
        let size = self.size.get();
        let mut pos = [0, 0];
        geom::center(&quad(info.rcWork), &size, &mut pos);
        let at = if horizontal {
            POINT {
                x: pos[0],
                y: look.y,
            }
        } else {
            self.constrain(pos, size)
        };
        self.dispatch(Action {
            kind: 3,
            value: checked(at.x),
            second: checked(at.y),
            ..Action::default()
        });
    }
    pub(super) fn release_drag(&self, w: HWND) {
        self.moving.set(None);
        self.resize.set(None);
        unsafe {
            if GetCapture() == w {
                ReleaseCapture();
            }
        }
        self.clear(w);
    }
    pub(super) fn clear(&self, w: HWND) {
        self.guides.clear(w, false);
        self.remote.set((null_mut(), 0));
        unsafe {
            KillTimer(w, REMOTE);
            KillTimer(w, LOCAL);
        }
    }
    fn reset(&self, w: HWND) {
        self.guides.clear(w, false);
        self.paint(false);
    }
    fn linger(&self, w: HWND) {
        self.guides.clear(w, true);
        if self.guides.edges() != 0 {
            unsafe {
                SetTimer(w, LOCAL, 260, None);
            }
        }
    }
    pub(super) fn edges(&self, pt: POINT) -> u32 {
        if self.profile.get().locked || self.paused.get() || self.menu.get() {
            return 0;
        }
        geom::edges(&xy(pt), &self.size.get(), self.radius.get(), self.dpi.get())
    }
    pub(super) fn down(&self, w: HWND, mut pt: POINT) {
        if self.profile.get().locked || self.menu.get() {
            return;
        }
        begin(w);
        if !self.current(w) {
            return;
        }
        let Some(start) = bounds(w) else {
            return;
        };
        let edges = self.edges(pt);
        unsafe {
            if edges != 0 {
                if ClientToScreen(w, &mut pt) == 0 {
                    return;
                }
                self.resize.set(Some(Resize {
                    edges,
                    start,
                    cursor: pt,
                    preview: self.profile.get(),
                    aligned: RECT::default(),
                    mask: 0,
                    moved: false,
                }));
                SetCapture(w);
                if GetCapture() == w {
                    SetCursor(resize_cursor(edges));
                } else {
                    self.resize.set(None);
                }
            } else {
                self.moving.set(Some(Move {
                    cursor: cursor(),
                    origin: POINT {
                        x: start.left,
                        y: start.top,
                    },
                }));
                SetCapture(w);
                if GetCapture() != w {
                    self.moving.set(None);
                }
            }
        }
    }
    pub(super) fn motion(&self, w: HWND, client: POINT) {
        if unsafe { GetCapture() } != w {
            return;
        }
        if self.resize.get().is_some() {
            self.preview(w, client);
            return;
        }
        let Some(drag) = self.moving.get() else {
            return;
        };
        if self.profile.get().locked || self.paused.get() {
            return;
        }
        let at = cursor();
        let size = self.size.get();
        let pos = self.constrain(
            [
                drag.origin.x + at.x - drag.cursor.x,
                drag.origin.y + at.y - drag.cursor.y,
            ],
            size,
        );
        let mut moving = rect(xy(pos), size);
        unsafe {
            SendMessageW(w, WM_MOVING, 0, (&raw mut moving) as isize);
            if !self.current(w) {
                return;
            }
            SetWindowPos(
                w,
                null_mut(),
                moving.left,
                moving.top,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
            );
        }
        if self.profile.get().material == ACRYLIC {
            self.paint(false);
        }
    }
    pub(super) fn moving(&self, w: HWND, b: &mut RECT) {
        let old = self.guides.edges();
        if self
            .moving
            .get()
            .is_some_and(|s| s.origin.x == b.left && s.origin.y == b.top)
        {
            self.guides.clear(w, false);
        } else {
            self.guides.align(w, b, 0, snap::Limits::default(), false);
        }
        if old != self.guides.edges() {
            self.paint(false);
        }
    }
    pub(super) fn up(&self, w: HWND, client: POINT) {
        if self.resize.get().is_some() {
            self.preview(w, client);
            self.end_resize(w, true);
            return;
        }
        let Some(m) = self.moving.take() else {
            return;
        };
        let active =
            unsafe { GetCapture() } == w && !self.profile.get().locked && !self.paused.get();
        let current = bounds(w);
        unsafe {
            if GetCapture() == w {
                ReleaseCapture();
            }
        }
        let Some(mut b) =
            current.filter(|r| active && (r.left != m.origin.x || r.top != m.origin.y))
        else {
            self.reset(w);
            return;
        };
        if self
            .guides
            .align(w, &mut b, 0, snap::Limits::default(), true)
        {
            let pos = self.constrain([b.left, b.top], self.size.get());
            unsafe {
                SetWindowPos(
                    w,
                    null_mut(),
                    pos.x,
                    pos.y,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
                );
            }
            let Some(next) = bounds(w) else {
                self.reset(w);
                return;
            };
            b = next;
        }
        self.linger(w);
        self.dispatch(Action {
            kind: 3,
            value: checked(b.left),
            second: checked(b.top),
            ..Action::default()
        });
    }
    pub(super) fn cancel(&self, w: HWND, release: bool) -> bool {
        if self.resize.get().is_some() {
            self.end_resize(w, false);
            return true;
        }
        if self.moving.take().is_none() {
            return false;
        }
        unsafe {
            if release && GetCapture() == w {
                ReleaseCapture();
            }
        }
        self.reset(w);
        true
    }
    fn preview(&self, w: HWND, mut pt: POINT) {
        if unsafe { ClientToScreen(w, &mut pt) } == 0 {
            return;
        }
        let Some(mut g) = self.resize.get() else {
            return;
        };
        let mut next = self.profile.get();
        let dpi = self.dpi.get();
        let card = self.card();
        g.moved = geom::resize(
            card,
            &mut next,
            &quad(g.start),
            g.edges,
            &xy(g.cursor),
            &xy(pt),
            dpi,
        );
        self.resize.set(Some(g));
        let size = next.pixels(card, dpi);
        let mut at = [0, 0];
        geom::position(&quad(g.start), g.edges, &size, &[0; 4], 0, &mut at);
        self.align(w, next, rect(at, size), false);
    }
    fn align(&self, w: HWND, mut next: Clock, mut b: RECT, commit: bool) {
        let Some(previous) = self.resize.get() else {
            return;
        };
        let mut g = previous;
        let dpi = self.dpi.get();
        let card = self.card();
        let (mut low, mut high) = ([0; 2], [0; 2]);
        geom::limits(card, &next, dpi, &mut low, &mut high);
        let before = self.guides.edges();
        if !g.moved || self.profile.get().locked || self.paused.get() {
            self.guides.clear(w, false);
        } else {
            let limits = snap::Limits {
                min_w: low[0] as f32,
                min_h: low[1] as f32,
                max_w: high[0] as f32,
                max_h: high[1] as f32,
            };
            self.guides.align(w, &mut b, g.edges, limits, commit);
            if self.guides.edges() != 0 {
                let [(x, dx), (y, dy)] = self.guides.axes();
                let horizontal = geom::snap(card, &mut next, dpi, &quad(b), x, y, dx, dy);
                if !card {
                    self.guides.keep_axis(w, horizontal);
                }
            }
        }
        g.mask = self.guides.edges();
        g.aligned = b;
        g.preview = next;
        self.resize.set(Some(g));
        let old = previous.preview;
        if next.scale == old.scale
            && next.width == old.width
            && next.height == old.height
            && before == g.mask
            && (g.mask == 0 || same(b, previous.aligned))
        {
            return;
        }
        if !self.paint(false) && self.resize.get().is_some() {
            self.resize.set(Some(previous));
            self.guides.clear(w, false);
        }
    }
    fn end_resize(&self, w: HWND, accept: bool) {
        let Some(g) = self.resize.get() else {
            return;
        };
        let commit = accept
            && g.moved
            && !self.profile.get().locked
            && !self.paused.get()
            && self.host.has_handler
            && unsafe { GetCapture() } == w;
        let rect = bounds(w).filter(|_| commit);
        if let Some(b) = rect {
            self.align(w, g.preview, b, true);
        }
        let Some(g) = self.resize.take() else {
            return;
        };
        unsafe {
            if GetCapture() == w {
                ReleaseCapture();
            }
        }
        let Some(mut b) = bounds(w).filter(|r| rect.is_some() && !same(*r, g.start)) else {
            self.reset(w);
            return;
        };
        let look = g.preview;
        let card = self.card();
        let mut saved = look;
        if !card && saved.legacy {
            saved.scale = saved.percent(false);
            saved.legacy = false;
        }
        if g.mask != 0 {
            let size = saved.pixels(card, self.dpi.get());
            let p = self.constrain(g.position(size), size);
            unsafe {
                SetWindowPos(
                    w,
                    null_mut(),
                    p.x,
                    p.y,
                    size[0],
                    size[1],
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
            let Some(next) = bounds(w) else {
                self.reset(w);
                return;
            };
            b = next;
        }
        self.linger(w);
        let mut action = Action {
            kind: if card { 12 } else { 13 },
            value: checked(b.left),
            second: checked(b.top),
            ..Action::default()
        };
        if card {
            action.width = look.width;
            action.height = look.height;
        } else {
            action.scale = look.scale;
        }
        self.dispatch(action);
    }
}

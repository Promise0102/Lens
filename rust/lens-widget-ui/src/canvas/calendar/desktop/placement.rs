//! Window placement, mixed-DPI changes and snap ownership. Only sibling
//! widgets in this process are candidates. Never synchronously notify a
//! different GUI thread.
use super::*;
use crate::canvas::placement::*;
pub(super) use crate::canvas::placement::{CANCEL, SNAP};
use lens_core::{
    geometry::{self, Rect as Area},
    widgets::snap,
};
#[derive(Default)]
pub(super) struct Interaction {
    pub dragging: Cell<bool>,
    pub sizing: Cell<bool>,
    pub cancelled: Cell<bool>,
    resize: Cell<u32>,
    cursor: Cell<POINT>,
    origin: Cell<RECT>,
    snap: Cell<snap::State>,
    targets: RefCell<Vec<(HWND, u32)>>,
}
impl Interaction {
    pub fn reset(&self) {
        self.dragging.set(false);
        self.sizing.set(false);
        self.cancelled.set(false);
        self.resize.set(0);
        self.snap.set(snap::State::default());
        self.targets.borrow_mut().clear();
    }
}
fn limits(dpi: u32, p: Preferences) -> (POINT, POINT) {
    let (w, h) = p.minimum();
    let px = |v| geometry::lens_logical_to_physical(v, dpi);
    (
        POINT { x: px(w), y: px(h) },
        POINT {
            x: px(1440),
            y: px(720),
        },
    )
}
pub(super) fn hit(r: RECT, x: i32, y: i32, dpi: u32) -> isize {
    let edge = geometry::lens_logical_to_physical(8, dpi);
    let corner = geometry::lens_logical_to_physical(14, dpi);
    (if x < r.left + corner && y < r.top + corner {
        HTTOPLEFT
    } else if x >= r.right - corner && y < r.top + corner {
        HTTOPRIGHT
    } else if x < r.left + corner && y >= r.bottom - corner {
        HTBOTTOMLEFT
    } else if x >= r.right - corner && y >= r.bottom - corner {
        HTBOTTOMRIGHT
    } else if x < r.left + edge {
        HTLEFT
    } else if x >= r.right - edge {
        HTRIGHT
    } else if y < r.top + edge {
        HTTOP
    } else if y >= r.bottom - edge {
        HTBOTTOM
    } else {
        HTCLIENT
    }) as isize
}
impl Desktop {
    pub(super) fn current(&self) -> Profile {
        let p = self.prefs().profile();
        if !self.live() {
            return p;
        }
        let Some(r) = bounds(self.window.get()) else {
            return p;
        };
        let dip = |v| geometry::lens_physical_to_logical(v, self.dpi());
        Profile {
            x: r.left,
            y: r.top,
            width: dip(r.right - r.left),
            height: dip(r.bottom - r.top),
            positioned: true,
        }
    }
    pub(super) fn apply(&self, clamp: bool, prior: Option<Profile>) -> bool {
        if !self.live() {
            return false;
        }
        let w = self.window.get();
        let prefs = self.prefs();
        let mut p = prior.unwrap_or_else(|| prefs.profile());
        let m = unsafe {
            if p.positioned {
                MonitorFromPoint(POINT { x: p.x, y: p.y }, MONITOR_DEFAULTTONEAREST)
            } else {
                MonitorFromWindow(w, MONITOR_DEFAULTTOPRIMARY)
            }
        };
        let fit = monitor_info(m).filter(|_| clamp || !p.positioned);
        let (min_w, min_h) = prefs.minimum();
        if let Some(info) = fit.filter(|_| !p.positioned) {
            let factor = scale(m, info.rcMonitor);
            p.width = geometry::lens_fit_length(p.width, factor, min_w);
            p.height = geometry::lens_fit_length(p.height, factor, min_h);
            let px = |v| geometry::lens_logical_to_physical(v, self.dpi());
            let pos = geometry::free_slot(
                to_area(info.rcWork),
                px(p.width),
                px(p.height),
                px(32),
                px(16),
                &occupied(w, m),
            );
            p.x = pos.x;
            p.y = pos.y;
        }
        // A monitor crossing can send WM_DPICHANGED synchronously. Retry with
        // the new scale, then let its queued refresh settle the final bounds.
        for _ in 0..3 {
            let dpi = self.dpi();
            let px = |v| geometry::lens_logical_to_physical(v, dpi);
            let mut area = Area {
                x: p.x,
                y: p.y,
                width: px(p.width),
                height: px(p.height),
            };
            if let Some(info) = fit {
                area = geometry::lens_fit_inside(area, to_area(info.rcWork), px(min_w), px(min_h));
                p.x = area.x;
                p.y = area.y;
            }
            if unsafe {
                SetWindowPos(
                    w,
                    null_mut(),
                    area.x,
                    area.y,
                    area.width,
                    area.height,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                )
            } == 0
                || !self.live()
            {
                return false;
            }
            if self.dpi() == dpi {
                return true;
            }
        }
        true
    }
    pub(super) fn commit(&self, automatic: bool) {
        if !self.live() || self.applying.get() {
            return;
        }
        let p = self.current();
        self.dispatch(CalendarAction {
            kind: 6,
            value: p.x.clamp(-32768, 32767),
            second: p.y.clamp(-32768, 32767),
            width: p.width.clamp(self.prefs().minimum().0, 1440),
            height: p.height.clamp(152, 720),
            automatic,
        });
    }
    pub(super) fn clear_dpi(&self) {
        self.fields().dpi_pending.set(false);
        drain(self.window.get(), DPI_REFRESH);
    }
    pub(super) fn dpi_refresh(&self) {
        self.close_picker(false);
        (self.h.cancel_edit)(self.h.ctx);
        if !self.live() {
            return;
        }
        if self.fields().dpi_pending.replace(false) {
            let p = self.prefs().profile();
            let r = self.suggested.get();
            let px = |v| geometry::lens_logical_to_physical(v, self.dpi());
            unsafe {
                SetWindowPos(
                    self.window.get(),
                    null_mut(),
                    r.left,
                    r.top,
                    px(p.width),
                    px(p.height),
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        } else {
            self.apply(true, self.confirmed.get());
        }
        if self.live() {
            self.confirmed.set(Some(self.current()));
            self.paint();
        }
    }
    pub(super) fn notify_clear(&self, w: HWND, linger: bool) {
        let mut targets = self.moving.targets.borrow_mut();
        for &(s, edges) in targets.iter() {
            notify(s, w, if linger { edges } else { 0 }, linger)
        }
        if !linger {
            targets.clear();
        }
    }
    pub(super) fn clear_snap(&self, linger: bool) {
        self.notify_clear(self.window.get(), linger);
    }
    pub(super) fn cancel_snap(&self) {
        let old = self.nav().aligned | self.remote_edges.replace(0);
        self.remote_source.set(null_mut());
        unsafe {
            for id in [HIGHLIGHT, REMOTE] {
                KillTimer(self.window.get(), id);
            }
        }
        self.reset_snap();
        if old != 0 {
            self.paint();
        }
    }
    pub(super) fn remote_snap(&self, wp: usize, source: HWND) {
        let edges = wp as u32 & 15;
        if edges == 0 && self.remote_source.get() != source {
            return;
        }
        self.remote_source
            .set(if edges == 0 { null_mut() } else { source });
        let w = self.window.get();
        unsafe {
            KillTimer(w, REMOTE);
            if wp & LINGER != 0 {
                SetTimer(w, REMOTE, 260, None);
            }
        }
        if self.remote_edges.replace(edges) != edges {
            self.paint();
        }
    }
    fn reset_snap(&self) {
        self.moving.snap.set(snap::State::default());
        self.clear_snap(false);
        self.update(|v| v.aligned = 0);
    }
    fn align(&self, r: &mut RECT, edges: u32, release: bool) {
        let w = self.window.get();
        let mut targets = Vec::new();
        let mut handles = Vec::new();
        for other in neighbors() {
            if other == w
                || unsafe { IsWindowVisible(other) == 0 || IsIconic(other) != 0 }
                || !(compatible(other) || widget(other))
            {
                continue;
            }
            if let Some(rect) = bounds(other) {
                targets.push(to_snap(rect));
                handles.push(other);
            }
        }
        let area = monitor_info(unsafe { MonitorFromRect(r, MONITOR_DEFAULTTONEAREST) })
            .map(|v| v.rcWork)
            .unwrap_or_default();
        let (min, max) = limits(self.dpi(), self.prefs());
        let limits = snap::Limits {
            min_w: min.x as _,
            min_h: min.y as _,
            max_w: max.x as _,
            max_h: max.y as _,
        };
        let mut state = self.moving.snap.get();
        let value = state.place(
            to_snap(*r),
            edges,
            &targets,
            to_snap(area),
            self.dpi(),
            limits,
            release,
        );
        *r = RECT {
            left: value.x.round() as _,
            top: value.y.round() as _,
            right: (value.x + value.w).round() as _,
            bottom: (value.y + value.h).round() as _,
        };
        let mut next: Vec<(HWND, u32)> = Vec::new();
        for (index, edge) in state.neighbors() {
            if let Some(&target) = handles.get(index) {
                if let Some((_, mask)) = next.iter_mut().find(|pair| pair.0 == target) {
                    *mask |= edge;
                } else {
                    next.push((target, edge));
                }
            }
        }
        let mut old = self.moving.targets.borrow_mut();
        for &(hwnd, _) in old.iter() {
            if !next.iter().any(|v| v.0 == hwnd) {
                notify(hwnd, w, 0, false);
            }
        }
        for &(hwnd, mask) in &next {
            if !old.contains(&(hwnd, mask)) {
                notify(hwnd, w, mask, false)
            }
        }
        *old = next;
        self.moving.snap.set(state);
        self.update(|v| v.aligned = state.edges());
    }
    pub(super) fn begin_move(&self, point: Option<POINT>) {
        let w = self.window.get();
        begin(w);
        if !self.live() {
            return;
        }
        let Some(r) = bounds(w) else { return };
        self.interacted.set(self.confirmed.get());
        let m = &self.moving;
        m.cancelled.set(false);
        m.resize.set(0);
        m.origin.set(r);
        m.snap.set(snap::State::default());
        if let Some(p) = point {
            m.dragging.set(true);
            m.cursor.set(p);
            unsafe {
                SetCapture(w);
                if GetCapture() != w {
                    m.dragging.set(false);
                    self.interacted.set(None);
                }
            }
        } else {
            m.sizing.set(true);
        }
    }
    pub(super) fn track_limits(&self, data: &mut MINMAXINFO) {
        (data.ptMinTrackSize, data.ptMaxTrackSize) = limits(self.dpi(), self.prefs());
    }
    pub(super) fn resizing(&self, r: &mut RECT, resize: bool, edge: u32) -> bool {
        let m = &self.moving;
        if self.prefs().locked || m.sizing.get() && m.cancelled.get() || !resize && !m.sizing.get()
        {
            return false;
        }
        let edges = if resize { from_edge(edge) } else { 0 };
        if resize {
            if edges == 0 {
                return false;
            }
            let (min, max) = limits(self.dpi(), self.prefs());
            let width = (r.right - r.left).clamp(min.x, max.x);
            let height = (r.bottom - r.top).clamp(min.y, max.y);
            if edges & LEFT != 0 {
                r.left = r.right - width
            } else {
                r.right = r.left + width
            }
            if edges & TOP != 0 {
                r.top = r.bottom - height
            } else {
                r.bottom = r.top + height
            }
        }
        m.resize.set(edges);
        if !m.sizing.get() || !same(m.origin.get(), *r) {
            self.align(r, edges, false);
        } else {
            self.reset_snap();
        }
        true
    }
    pub(super) fn drag(&self) {
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) } == 0 {
            return;
        }
        let m = &self.moving;
        let mut r = m.origin.get();
        let p = m.cursor.get();
        unsafe {
            OffsetRect(&mut r, pt.x - p.x, pt.y - p.y);
        }
        let before = self.nav().aligned;
        if same(r, m.origin.get()) {
            self.reset_snap()
        } else {
            self.align(&mut r, 0, false);
        }
        unsafe {
            SetWindowPos(
                self.window.get(),
                null_mut(),
                r.left,
                r.top,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        if self.live() && before != self.nav().aligned {
            self.paint();
        }
    }
    pub(super) fn capture_lost(&self, other: bool) {
        let m = &self.moving;
        if m.sizing.get() && other {
            m.cancelled.set(true)
        }
        self.press.set(None);
        self.update(|v| v.pressed = -1);
        if m.dragging.replace(false) {
            unsafe {
                KillTimer(self.window.get(), HIGHLIGHT);
            }
            self.reset_snap();
            self.apply(
                false,
                self.interacted.get().or_else(|| self.confirmed.get()),
            );
            if !self.live() {
                return;
            }
            self.clear_dpi();
            self.confirmed.set(Some(self.current()));
            self.interacted.set(None);
        }
        self.paint();
    }
    pub(super) fn finish(&self, cancelled: bool) {
        let m = &self.moving;
        let manual = m.dragging.replace(false);
        if !m.sizing.replace(false) && !manual {
            return;
        }
        let w = self.window.get();
        let origin = m.origin.get();
        let changed = bounds(w).filter(|r| {
            !cancelled
                && !m.cancelled.get()
                && !self.fields().stopping.get()
                && !self.prefs().locked
                && !same(*r, origin)
        });
        let resize = m.resize.replace(0);
        if manual && unsafe { GetCapture() } == w {
            unsafe {
                ReleaseCapture();
            }
        }
        if !self.live() {
            return;
        }
        if let Some(mut r) = changed {
            let before = r;
            if resize != 0
                || manual
                || (r.right - r.left == origin.right - origin.left
                    && r.bottom - r.top == origin.bottom - origin.top)
            {
                self.align(&mut r, resize, true);
                if !same(before, r) {
                    let flags =
                        SWP_NOACTIVATE | SWP_NOZORDER | if resize == 0 { SWP_NOSIZE } else { 0 };
                    unsafe {
                        SetWindowPos(
                            w,
                            null_mut(),
                            r.left,
                            r.top,
                            r.right - r.left,
                            r.bottom - r.top,
                            flags,
                        );
                    }
                }
            }
        }
        if !self.live() {
            return;
        }
        if changed.is_some() && self.nav().aligned != 0 {
            self.clear_snap(true);
            unsafe {
                SetTimer(w, HIGHLIGHT, 260, None);
            }
        } else {
            self.update(|v| v.aligned = 0);
            self.clear_snap(false);
        }
        m.snap.set(snap::State::default());
        self.paint();
        if changed.is_some() {
            self.commit(false);
        }
        self.interacted.set(None)
    }
}

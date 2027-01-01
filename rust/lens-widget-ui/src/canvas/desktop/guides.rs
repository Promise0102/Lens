//! Hold the initial unsnapped pointer position across Windows' successive
//! WM_MOVING/WM_SIZING proposals. Never block another widget's UI thread.
use super::*;

#[derive(Default)]
pub(in crate::canvas) struct Drag {
    pub active: Cell<bool>,
    moved: Cell<bool>,
    resize: Cell<u32>,
    origin: Cell<RECT>,
    pub move_anchor: Cell<Option<(RECT, POINT)>>,
    size_anchor: Cell<Option<(RECT, POINT)>>,
    monitor: Cell<HMONITOR>,
    peers: RefCell<Vec<HWND>>,
    targets: RefCell<Vec<(HWND, u32)>>,
    state: Cell<snap::State>,
    own: Cell<u32>,
    remote: Cell<(HWND, u32)>,
}
impl Drag {
    pub fn reset(&self) {
        self.active.set(false);
        self.moved.set(false);
        self.resize.set(0);
        self.move_anchor.set(None);
        self.size_anchor.set(None);
    }
    pub fn cancel(&self) {
        self.moved.set(false);
        self.move_anchor.set(None);
        self.size_anchor.set(None);
    }
    pub fn edges(&self) -> u32 {
        self.own.get() | self.remote.get().1
    }
    pub(in crate::canvas) fn clear(&self, w: HWND, linger: bool) {
        for &(target, edge) in self.targets.borrow().iter() {
            notify(target, w, if linger { edge } else { 0 }, linger)
        }
        self.state.set(Default::default());
        if !linger {
            self.targets.borrow_mut().clear();
            self.peers.borrow_mut().clear();
            self.own.set(0)
        }
    }
    fn publish(&self, w: HWND, state: snap::State, peers: &[HWND]) {
        self.state.set(state);
        self.own.set(state.edges());
        let mut targets: Vec<(HWND, u32)> = Vec::new();
        for (index, edge) in state.neighbors() {
            if let Some(&target) = peers.get(index) {
                if let Some((_, s)) = targets.iter_mut().find(|t| t.0 == target) {
                    *s |= edge
                } else {
                    targets.push((target, edge))
                }
            }
        }
        let mut old = self.targets.borrow_mut();
        for &(other, _) in old.iter() {
            if !targets.iter().any(|p| p.0 == other) {
                notify(other, w, 0, false)
            }
        }
        for &(other, edge) in &targets {
            if !old.contains(&(other, edge)) {
                notify(other, w, edge, false)
            }
        }
        *old = targets;
    }
    pub(in crate::canvas) fn axes(&self) -> [(bool, f32); 2] {
        self.state.get().axes()
    }
    pub(in crate::canvas) fn keep_axis(&self, w: HWND, horizontal: bool) {
        let mut state = self.state.get();
        state.keep_axis(horizontal);
        self.publish(w, state, &self.peers.borrow());
    }
    pub(in crate::canvas) fn align(
        &self,
        w: HWND,
        r: &mut RECT,
        edges: u32,
        limits: snap::Limits,
        commit: bool,
    ) -> bool {
        let selected = unsafe { MonitorFromRect(r, MONITOR_DEFAULTTONEAREST) };
        let Some(info) = monitor_info(selected) else {
            self.clear(w, false);
            return false;
        };
        let mut peers = Vec::new();
        let mut rects = Vec::new();
        for other in neighbors() {
            if other != w
                && compatible(other)
                && unsafe { IsWindowVisible(other) != 0 && IsIconic(other) == 0 }
                && let Some(rect) = bounds(other)
            {
                peers.push(other);
                rects.push(to_snap(rect))
            }
        }
        let mut state =
            if self.monitor.replace(selected) == selected && *self.peers.borrow() == peers {
                self.state.get()
            } else {
                Default::default()
            };
        let old = *r;
        let next = state.place(
            to_snap(old),
            edges,
            &rects,
            to_snap(info.rcWork),
            unsafe { GetDpiForWindow(w) },
            limits,
            commit,
        );
        r.left = next.x.round() as _;
        r.top = next.y.round() as _;
        if edges == 0 {
            r.right = r.left + (old.right - old.left);
            r.bottom = r.top + (old.bottom - old.top);
        } else {
            r.right = (next.x + next.w).round() as _;
            r.bottom = (next.y + next.h).round() as _;
        }
        self.publish(w, state, &peers);
        self.peers.replace(peers);
        !same(old, *r)
    }
}

fn cursor() -> Option<POINT> {
    let mut p = POINT::default();
    (unsafe { GetCursorPos(&mut p) } != 0).then_some(p)
}
fn adjust_size(r: &mut RECT, base: RECT, edges: u32, dx: i32, dy: i32, min: POINT, max: POINT) {
    if edges & LEFT != 0 {
        r.left = (base.left + dx).clamp(r.right - max.x, r.right - min.x)
    }
    if edges & RIGHT != 0 {
        r.right = (base.right + dx).clamp(r.left + min.x, r.left + max.x)
    }
    if edges & TOP != 0 {
        r.top = (base.top + dy).clamp(r.bottom - max.y, r.bottom - min.y)
    }
    if edges & BOTTOM != 0 {
        r.bottom = (base.bottom + dy).clamp(r.top + min.y, r.top + max.y)
    }
}

impl Widget {
    pub(super) fn clear_guides(&self) {
        let w = self.window.get();
        self.drag.clear(w, false);
        self.drag.remote.set(Default::default());
        if !w.is_null() {
            unsafe {
                KillTimer(w, SNAP_TIMER);
                KillTimer(w, REMOTE_TIMER);
            }
        }
    }
    pub(super) fn expire_guides(&self, w: HWND, id: usize) {
        unsafe {
            KillTimer(w, id);
        }
        let before = self.drag.edges();
        if id == SNAP_TIMER {
            self.drag.clear(w, false)
        } else {
            self.drag.remote.set(Default::default())
        }
        if before != self.drag.edges() {
            self.paint();
        }
    }
    pub(super) fn remote(&self, w: HWND, wp: usize, src: HWND) {
        let edges = (wp & 15) as u32;
        let (previous, mask) = self.drag.remote.get();
        if edges == 0 && previous != src {
            return;
        }
        self.drag
            .remote
            .set((if edges != 0 { src } else { null_mut() }, edges));
        unsafe {
            KillTimer(w, REMOTE_TIMER);
            if wp & LINGER != 0 {
                SetTimer(w, REMOTE_TIMER, 260, None);
            }
        }
        if edges != mask {
            self.paint();
        }
    }
    pub(super) fn begin_move(&self, w: HWND) {
        let d = &self.drag;
        d.reset();
        d.active.set(true);
        begin(w);
        if !self.current(w) {
            return;
        }
        let origin = bounds(w);
        d.origin.set(origin.unwrap_or_default());
        d.move_anchor.set(origin.zip(cursor()));
    }
    fn resolve(&self, w: HWND, r: &mut RECT, side: u32, commit: bool) -> bool {
        let d = &self.drag;
        if side == 0 {
            if !commit
                && let Some((base, from)) = d.move_anchor.get()
                && let Some(p) = cursor()
            {
                let width = r.right - r.left;
                let height = r.bottom - r.top;
                r.left = base.left + (p.x - from.x);
                r.top = base.top + (p.y - from.y);
                r.right = r.left + width;
                r.bottom = r.top + height;
            }
            return d.align(
                w,
                r,
                0,
                snap::Limits {
                    min_w: 1.,
                    min_h: 1.,
                    max_w: 32767.,
                    max_h: 32767.,
                },
                commit,
            );
        }
        let edges = from_edge(side);
        if edges == 0 {
            d.clear(w, false);
            return false;
        }
        // Feature hooks can impose a tighter minimum or a locked dimension.
        let mut sizes = MINMAXINFO::default();
        unsafe {
            SendMessageW(w, WM_GETMINMAXINFO, 0, (&raw mut sizes) as isize);
        }
        if !self.current(w) {
            return false;
        }
        let (min, max) = (sizes.ptMinTrackSize, sizes.ptMaxTrackSize);
        if min.x <= 0 || min.y <= 0 || max.x < min.x || max.y < min.y {
            return false;
        }
        if !commit && d.active.get() {
            if unsafe { GetKeyState(VK_LBUTTON as i32) } < 0
                && let Some(now) = cursor()
            {
                if d.resize.get() == side
                    && let Some((base, from)) = d.size_anchor.get()
                {
                    adjust_size(r, base, edges, now.x - from.x, now.y - from.y, min, max)
                } else {
                    d.size_anchor.set(Some((*r, now)))
                }
            } else {
                d.size_anchor.set(None)
            }
        }
        d.align(
            w,
            r,
            edges,
            snap::Limits {
                min_w: min.x as _,
                min_h: min.y as _,
                max_w: max.x as _,
                max_h: max.y as _,
            },
            commit,
        )
    }
    pub(super) fn moving(&self, w: HWND, r: &mut RECT, side: u32) {
        let d = &self.drag;
        d.moved.set(true);
        if side == 0 {
            d.size_anchor.set(None)
        } else {
            d.move_anchor.set(None)
        }
        let before = d.own.get();
        self.resolve(w, r, side, false);
        d.resize.set(side);
        if before != d.own.get() {
            self.paint();
        }
    }
    pub(super) fn finish_move(&self, w: HWND) {
        let d = &self.drag;
        let before = d.own.get();
        let side = d.resize.get();
        if d.active.get()
            && d.moved.get()
            && !self.prefs.get().locked
            && self.live()
            && let Some(mut r) = bounds(w)
            && !same(r, d.origin.get())
            && self.resolve(w, &mut r, side, true)
        {
            let flags = SWP_NOZORDER | SWP_NOACTIVATE | if side == 0 { SWP_NOSIZE } else { 0 };
            if unsafe {
                SetWindowPos(
                    w,
                    null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    flags,
                )
            } == 0
            {
                d.clear(w, false)
            }
        }
        if !self.current(w) {
            return;
        }
        d.reset();
        d.clear(w, true);
        if d.own.get() != 0 {
            unsafe {
                SetTimer(w, SNAP_TIMER, 260, None);
            }
        }
        if d.own.get() != before {
            self.paint();
        }
        self.action(Action::Bounds)
    }
    pub(super) fn change_dpi(&self, w: HWND, dpi: u32, r: RECT) {
        let d = &self.drag;
        self.dpi.set(if dpi == 0 { 96 } else { dpi });
        self.hit_dirty.set(true);
        d.size_anchor.set(None);
        if d.active.get() {
            d.clear(w, false)
        }
        if d.active.get() || self.configuring.get() {
            unsafe {
                SetWindowPos(
                    w,
                    null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        } else {
            self.work_area_changed()
        }
        if !self.current(w) {
            return;
        }
        if d.move_anchor.get().is_some() {
            d.move_anchor.set(bounds(w).zip(cursor()));
            d.clear(w, false)
        }
        if !self.configuring.get() {
            self.paint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn anchored_resize_uses_original_pointer_and_per_axis_limits() {
        let base = RECT {
            left: -500,
            top: 100,
            right: -100,
            bottom: 350,
        };
        let min = POINT { x: 300, y: 152 };
        let max = POINT { x: 600, y: 360 };
        for (side, x, y) in [
            (WMSZ_TOPLEFT, 400, 300),
            (WMSZ_TOPRIGHT, 400, -300),
            (WMSZ_BOTTOMLEFT, -400, -300),
            (WMSZ_BOTTOMRIGHT, -400, 300),
        ] {
            let mut r = base;
            let edges = from_edge(side);
            adjust_size(&mut r, base, edges, x, y, min, max);
            assert_eq!(
                r.right - r.left,
                if (edges & LEFT != 0) == (x > 0) {
                    300
                } else {
                    600
                }
            );
            assert_eq!(
                r.bottom - r.top,
                if (edges & TOP != 0) == (y > 0) {
                    152
                } else {
                    360
                }
            );
            assert_eq!(
                if edges & LEFT != 0 { r.right } else { r.left },
                if edges & LEFT != 0 { -100 } else { -500 }
            );
        }
    }
}

//! Window-session transactions. Native callbacks own the HWNDs, preference
//! snapshot, selection and storage. Rust owns ordering and failure recovery.
use super::{
    Change, MAX_WINDOWS,
    ffi::{Text, View},
    view::{Cell, Point, intersects},
};
use crate::dock::{Rect, rect};
use std::{collections::HashSet, ffi::c_void};
#[repr(u32)]
#[derive(Debug, PartialEq, Copy, Clone)]
enum Effect {
    Edit,
    Runtime,
    Capture,
    Save,
    Revert,
    RestoreSelections,
    Stop,
    Commit,
}
#[repr(u32)]
#[derive(Debug, PartialEq, Copy, Clone)]
enum Status {
    Ok,
    Invalid,
    Limit,
    Runtime,
    Save,
    Rollback,
}
type Execute = extern "C" fn(*mut c_void, Effect) -> i32;

#[unsafe(no_mangle)]
extern "C" fn lens_organizer_apply(ctx: *mut c_void, run: Execute) -> Status {
    use Effect::*;
    let call = |op| run(ctx, op);
    let edit = call(Edit);
    if edit != Change::Changed as i32 {
        call(Revert);
        return if edit == Change::Limit as i32 {
            Status::Limit
        } else {
            Status::Invalid
        };
    }
    let live = call(Runtime) != 0 && call(Capture) != 0;
    if live {
        if call(Save) != 0 {
            call(Commit);
            return Status::Ok;
        }
    }
    // Save and rollback must never run against the same candidate snapshot.
    call(Revert);
    if call(Runtime) == 0 || call(RestoreSelections) == 0 {
        call(Stop);
        return Status::Rollback;
    }
    if live { Status::Save } else { Status::Runtime }
}
#[repr(C)]
#[derive(Copy, Clone)]
struct Slot {
    index: i32,
    eligible: bool,
    inherit: bool,
}
/// # Safety
/// The caller supplies exactly one exclusive slot per collection.
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_organizer_slots(slots: *mut Slot, n: usize) {
    if n == 0 || slots.is_null() {
        return;
    }
    // SAFETY: the host supplies the length of the mutable descriptor vector.
    let slots = unsafe { std::slice::from_raw_parts_mut(slots, n) };
    let mut used = [false; MAX_WINDOWS];
    for item in slots.iter_mut() {
        item.inherit = false;
        let i = item.index as usize;
        if !item.eligible || i == 0 || i >= used.len() || used[i] {
            item.index = 0;
        } else {
            used[i] = true;
        }
    }
    for item in slots.iter_mut().filter(|v| v.eligible && v.index == 0) {
        if let Some(i) = used.iter().position(|v| !*v) {
            item.index = i as i32;
            used[i] = true;
            item.inherit = i != 0;
        }
    }
}
#[derive(Debug, PartialEq, Default, Clone, Copy)]
#[repr(C)]
struct BoxPx {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}
#[derive(Debug, PartialEq, Default, Clone, Copy)]
#[repr(C)]
struct Window {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}
impl Window {
    fn clamp(self) -> Self {
        Self {
            w: self.w.clamp(120, 1200),
            h: self.h.clamp(216, 720),
            ..self
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_stored(previous: Window, live: Window, fixed: bool) -> Window {
    if fixed {
        Window {
            x: live.x,
            y: live.y,
            ..previous.clamp()
        }
    } else {
        live
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_next_window(
    previous: Window,
    inherit: bool,
    work: BoxPx,
    dpi: u32,
    source: bool,
    anchor: BoxPx,
    used: View<BoxPx>,
) -> Window {
    let mut result = if inherit {
        previous.clamp()
    } else {
        Window {
            w: 320,
            h: 360,
            ..Default::default()
        }
    };
    if dpi == 0 {
        return Window {
            x: 32,
            y: 32,
            ..result
        };
    }
    let px = |n: i32| (i64::from(n) * i64::from(dpi) + 48) / 96;
    let (width, height) = (px(result.w), px(result.h));
    let (xstep, ystep) = (px(result.w + 12), px(result.h + 12));
    let left = i64::from(work.left) + px(12);
    let top = i64::from(work.top) + px(12);
    let right = (i64::from(work.right) - xstep).max(left);
    let bottom = (i64::from(work.bottom) - ystep).max(top);
    let used = used.slice();
    let mut best = i128::MAX;
    let coord = |n: i64| n.clamp(i32::MIN as i64, i32::MAX as i64) as i32;
    let mut consider = |x: i64, y: i64| {
        let x = x.clamp(left, right);
        let y = y.clamp(top, bottom);
        let overlap = used
            .iter()
            .map(|r| {
                let w = ((x + width).min(r.right.into()) - x.max(r.left.into())).max(0);
                let h = ((y + height).min(r.bottom.into()) - y.max(r.top.into())).max(0);
                i128::from(w) * i128::from(h)
            })
            .sum::<i128>();
        if overlap < best {
            best = overlap;
            result.x = coord(x);
            result.y = coord(y);
        }
        best == 0
    };
    if source && anchor.right > anchor.left && anchor.bottom > anchor.top {
        let (x, y) = (i64::from(anchor.left), i64::from(anchor.top));
        for (x, y) in [
            (i64::from(anchor.right) + px(12), y),
            (x - xstep, y),
            (x, i64::from(anchor.bottom) + px(12)),
            (x, y - ystep),
        ] {
            if consider(x, y) {
                return result;
            }
        }
    }
    // Real work areas are small. Limit probes for malformed monitor bounds.
    let (mut x, mut y) = (left, top);
    for _ in 0..65536 {
        if consider(x, y) {
            return result;
        }
        if x == right {
            if y == bottom {
                break;
            }
            x = left;
            y = (y + ystep).min(bottom);
        } else {
            x = (x + xstep).min(right);
        }
    }
    if source && best > 0 {
        let shift = ((used.len() % 8 + 1) as i64) * px(30);
        result.x = coord(left + shift % (right - left + 1));
        result.y = coord(top + shift % (bottom - top + 1));
    }
    result
}

#[unsafe(no_mangle)]
extern "C" fn lens_organizer_reveal(
    w: f32,
    h: f32,
    folded: BoxPx,
    x: i32,
    y: i32,
    dpi: u32,
    t: f32,
) -> Rect {
    let dip = |a: i32, b: i32| {
        (i64::from(a) - i64::from(b)) as f32 * 96. / if dpi > 0 { dpi as f32 } else { 96. }
    };
    let width = dip(folded.right, folded.left).min(w);
    let height = dip(folded.bottom, folded.top).min(h);
    let rest = 1. - t.clamp(0., 1.);
    rect(
        rest * dip(folded.left, x).clamp(0., w - width),
        rest * dip(folded.top, y).clamp(0., h - height),
        w - (w - width) * rest,
        h - (h - height) * rest,
    )
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_fold(from: f32, closing: bool, ms: u64) -> f32 {
    let target = if closing { 0. } else { 1. };
    let duration = 300. * (target - from).abs().max(0.01).sqrt();
    let t = ms as f32 / duration;
    if t >= 1. {
        return target;
    }
    let eased = (1. - (1. + 8. * t) * (-8. * t).exp()) / (1. - 9. * (-8_f32).exp());
    from + (target - from) * eased
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_autoscroll(
    view: Rect,
    p: Point,
    scroll: f32,
    max: f32,
    elapsed: f32,
) -> f32 {
    if p.x < view.x || p.x >= view.x + view.w || p.y < view.y - 12. || p.y > view.y + view.h + 12. {
        return scroll;
    }
    let speed = if p.y < view.y + 30. {
        -420. * ((view.y + 30. - p.y) / 30.).clamp(0., 1.)
    } else {
        420. * ((p.y - view.y - view.h + 30.) / 30.).clamp(0., 1.)
    };
    (scroll + speed * elapsed.clamp(0., 0.05)).clamp(0., max.max(0.))
}
#[repr(C)]
struct MotionInput {
    viewport: Rect,
    point: Point,
    scroll: f32,
    max: f32,
    progress: f32,
    pointer: bool,
    collapsed: bool,
    drag: bool,
    external: bool,
    marquee: bool,
    folding: bool,
    active: bool,
    suspended: bool,
}
#[repr(C)]
struct MotionPlan {
    scroll: f32,
    interval: u32,
    preview: bool,
    marquee: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_motion_tick(s: &MotionInput, elapsed: f32) -> MotionPlan {
    // A paint may be deferred indefinitely on a covered desktop. Do not
    // keep the native 16 ms timer or replay a drag when the screen wakes.
    if s.suspended {
        return MotionPlan {
            scroll: s.scroll,
            interval: 0,
            preview: false,
            marquee: false,
        };
    }
    let scroll = if s.pointer && !s.collapsed && (s.drag || s.external || s.marquee) {
        lens_organizer_autoscroll(s.viewport, s.point, s.scroll, s.max, elapsed)
    } else {
        s.scroll
    };
    let changed = s.scroll != scroll;
    MotionPlan {
        scroll,
        interval: if s.folding || s.progress < 1. || s.active || changed {
            16
        } else {
            0
        },
        preview: changed && s.drag,
        marquee: changed && s.marquee,
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_elapsed(now: u64, previous: u64, scroll: bool) -> f32 {
    if previous != 0 {
        (now.wrapping_sub(previous) as f32 / 1000.).min(0.05)
    } else if scroll {
        0.016
    } else {
        0.
    }
}

#[repr(C)]
struct WindowSize {
    w: i32,
    h: i32,
    min_w: i32,
    min_h: i32,
    max_w: i32,
    max_h: i32,
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_window_size(
    w: i32,
    h: i32,
    collapsed: bool,
    folding: bool,
) -> WindowSize {
    let (min_w, min_h, max_w, max_h) = if collapsed && !folding {
        (260, 44, 260, 44)
    } else {
        (120, 216, 1200, 720)
    };
    WindowSize {
        w: w.clamp(min_w, max_w),
        h: h.clamp(min_h, max_h),
        min_w,
        min_h,
        max_w,
        max_h,
    }
}
#[repr(C)]
struct TabChange {
    changed: bool,
    save: bool,
    cancel: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_tab_change(
    previous: Text,
    next: Text,
    drag: bool,
    marquee: bool,
    stale: bool,
) -> TabChange {
    let changed = previous.slice() != next.slice();
    TabChange {
        changed,
        save: changed && !previous.slice().is_empty(),
        cancel: changed && (drag || marquee) || drag && stale,
    }
}
#[repr(C)]
struct Filter {
    scroll: f32,
    clear: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_filter_focus(
    focus: usize,
    count: usize,
    visible: View<usize>,
    filtered: bool,
    collapsed: bool,
    scroll: f32,
    max: f32,
) -> Filter {
    let clear =
        focus != usize::MAX && (focus >= count || filtered && !visible.slice().contains(&focus));
    Filter {
        clear,
        scroll: if collapsed {
            scroll
        } else {
            scroll.clamp(0., max.max(0.))
        },
    }
}
#[repr(C)]
struct DropHover {
    index: usize,
    stop: bool,
    expand: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_drop_hover(
    pending: bool,
    due: u64,
    now: u64,
    external: bool,
    target: Text,
    current: Text,
    tabs: View<Text>,
) -> DropHover {
    let stop = pending && now >= due;
    let expand = stop && external && !target.slice().is_empty();
    let index = if expand && target.slice() != current.slice() {
        tabs.slice()
            .iter()
            .position(|id| id.slice() == target.slice())
            .unwrap_or(usize::MAX)
    } else {
        usize::MAX
    };
    DropHover {
        index,
        stop,
        expand,
    }
}
const _: () = {
    assert!(
        size_of::<MotionInput>() == 44
            && size_of::<MotionPlan>() == 12
            && size_of::<WindowSize>() == 24
    );
    assert!(
        size_of::<TabChange>() == 3 && size_of::<Filter>() == 8 && size_of::<DropHover>() == 16
    );
};

type Indices = extern "C" fn(*mut c_void, View<usize>);
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_selected(
    ids: View<Text>,
    selected: View<Text>,
    fallback: usize,
    ctx: *mut c_void,
    emit: Indices,
) {
    let ids = ids.slice();
    if selected.slice().is_empty() && fallback < ids.len() {
        emit(ctx, View::new(&[fallback]));
        return;
    }
    let chosen: HashSet<_> = selected.slice().iter().map(|s| s.slice()).collect();
    let indices: Vec<_> = ids
        .iter()
        .enumerate()
        .filter_map(|(i, id)| chosen.contains(id.slice()).then_some(i))
        .collect();
    emit(ctx, View::new(&indices));
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_marquee(
    cells: View<Cell>,
    v: Rect,
    start: Point,
    end: Point,
    ctx: *mut c_void,
    emit: Indices,
) -> Rect {
    let x = end.x.clamp(v.x, v.x + v.w.max(0.));
    let y = end.y.clamp(v.y, v.y + v.h.max(0.));
    let area = rect(
        start.x.min(x),
        start.y.min(y),
        (start.x - x).abs(),
        (start.y - y).abs(),
    );
    if area.w > 3. && area.h > 3. {
        let indices: Vec<_> = cells
            .slice()
            .iter()
            .filter(|c| intersects(c.bounds, area))
            .map(|c| c.index)
            .collect();
        emit(ctx, View::new(&indices));
    }
    area
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_preview(
    cells: View<Cell>,
    view: Rect,
    selected: View<usize>,
    p: Point,
    ctx: *mut c_void,
    emit: Indices,
) {
    if !view.inside(p.x, p.y) {
        return;
    }
    let cells = cells.slice();
    let selected = selected.slice();
    if selected.is_empty() {
        return;
    }
    let mut held = vec![false; cells.len()];
    for &index in selected {
        let Some(flag) = held.get_mut(index) else {
            return;
        };
        if *flag {
            return;
        }
        *flag = true;
    }
    let mut order = Vec::with_capacity(cells.len());
    let mut last = None;
    let mut slot = 0;
    let mut distance = f32::INFINITY;
    for cell in cells {
        let r = cell.bounds;
        let Some(&moving) = held.get(cell.index) else {
            return;
        };
        if moving {
            if r.inside(p.x, p.y) {
                return;
            }
            continue;
        }
        let d = (p.x - r.x - r.w / 2.).powi(2) + (p.y - r.y - r.h / 2.).powi(2);
        if d < distance {
            distance = d;
            slot = order.len();
        }
        last = Some(r);
        order.push(cell.index);
    }
    if last.is_some_and(|r| p.y >= r.y + r.h || p.y >= r.y && p.x >= r.x + r.w) {
        slot = order.len();
    }
    order.splice(slot..slot, selected.iter().copied());
    emit(ctx, View::new(&order));
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_scroll_to(
    cells: View<Cell>,
    v: Rect,
    focus: usize,
    scroll: f32,
    max: f32,
) -> f32 {
    let Some(r) = cells
        .slice()
        .iter()
        .find(|c| c.index == focus)
        .map(|c| c.bounds)
    else {
        return scroll;
    };
    let amount = if r.y < v.y {
        r.y - v.y
    } else {
        (r.y + r.h - v.y - v.h).max(0.)
    };
    (scroll + amount).clamp(0., max.max(0.))
}

#[repr(u32)]
#[derive(PartialEq, Debug, Clone, Copy)]
enum Batch {
    Ok,
    Invalid,
    Missing,
    Runtime,
}
#[repr(C)]
struct Intake {
    ctx: *mut c_void,
    key: extern "C" fn(*mut c_void, Text) -> Text,
    collect: extern "C" fn(*mut c_void, Text, bool) -> u32,
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_paths(
    existing: View<Text>,
    input: View<Text>,
    cost: usize,
    ports: &Intake,
) -> Batch {
    // Account for both copies before accepting any path from this batch.
    let mut remaining = super::store::LIMIT;
    for path in input.slice() {
        let Some(rest) = remaining
            .checked_sub(cost)
            .and_then(|n| n.checked_sub(path.slice().len()))
        else {
            return Batch::Invalid;
        };
        remaining = rest;
    }
    let key = |s| (ports.key)(ports.ctx, s).slice().to_owned();
    let mut known: HashSet<_> = existing.slice().iter().map(|&path| key(path)).collect();
    let mut failure = Batch::Ok;
    for raw in input.slice() {
        let result = if let Some(path) = raw.text().and_then(super::normalize) {
            let value = super::ffi::bytes(&path);
            let id = key(value);
            let shortcut = id.rsplit(|&b| b == b'\\').next().is_some_and(|name| {
                name.len() > 4 && name[name.len() - 4..].eq_ignore_ascii_case(b".lnk")
            });
            if id.is_empty() {
                Batch::Invalid
            } else if !known.insert(id) {
                continue;
            } else {
                match (ports.collect)(ports.ctx, value, shortcut) {
                    0 => Batch::Ok,
                    1 => Batch::Invalid,
                    2 => Batch::Missing,
                    _ => Batch::Runtime,
                }
            }
        } else {
            Batch::Invalid
        };
        if result == Batch::Runtime {
            return result;
        }
        if failure == Batch::Ok {
            failure = result;
        }
    }
    failure
}

#[repr(C)]
struct Reference {
    id: Text,
    path: Text,
    desktop: bool,
}
#[repr(C)]
struct Destination {
    dismissed: View<Text>,
    role: i32,
}
#[repr(C)]
struct Removal {
    index: usize,
    dismiss: usize,
}
#[repr(C)]
struct BatchRemove {
    tabs: View<Destination>,
    items: View<Reference>,
    selected: View<Text>,
    ignored: View<Text>,
    source: usize,
    manual: bool,
    enabled: bool,
}
/// Return removals in selection order. A desktop dismissal is recorded at most
/// once and follows the same rules as a single remove from this collection.
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_remove_batch(
    req: &BatchRemove,
    ctx: *mut c_void,
    emit: extern "C" fn(*mut c_void, View<Removal>),
) {
    use super::{Role, desktop};
    let tabs = req.tabs.slice();
    let Some(source) = tabs.get(req.source) else {
        return;
    };
    let items = req.items.slice();
    let mut indices: std::collections::HashMap<_, _> = items
        .iter()
        .enumerate()
        .map(|(i, r)| (r.id.slice(), i))
        .collect();
    let mut paths: Vec<HashSet<&[u8]>> = tabs
        .iter()
        .map(|tab| tab.dismissed.slice().iter().map(|v| v.slice()).collect())
        .collect();
    paths.push(req.ignored.slice().iter().map(|v| v.slice()).collect());
    let mut out = Vec::with_capacity(req.selected.slice().len().min(items.len()));
    for key in req.selected.slice() {
        let Some(index) = indices.remove(key.slice()) else {
            continue;
        };
        let item = &items[index];
        let path = item.path.slice();
        let target = if !item.desktop {
            None
        } else if source.role != Role::None as i32 {
            Some(req.source)
        } else {
            let roles = tabs.iter().enumerate().map(|(i, t)| {
                (
                    Role::from_int(t.role).unwrap_or(Role::None),
                    paths[i].contains(path),
                )
            });
            desktop::dismiss_target(
                req.manual,
                req.enabled,
                paths[tabs.len()].contains(path),
                roles,
            )
        };
        let dismiss = target
            .filter(|&i| paths[i].insert(path))
            .unwrap_or(usize::MAX);
        out.push(Removal { index, dismiss });
    }
    emit(ctx, View::new(&out));
}

#[cfg(test)]
mod tests {
    use super::super::{Role, ffi::bytes};
    use super::*;
    fn ptr<T>(v: &mut T) -> *mut c_void {
        std::ptr::from_mut(v).cast()
    }
    #[test]
    fn apply_reconstructs_previous_runtime_before_selection_and_stops_on_double_failure() {
        struct Trace {
            calls: Vec<Effect>,
            edit: Change,
            fail: Option<Effect>,
        }
        extern "C" fn action(ctx: *mut c_void, e: Effect) -> i32 {
            // SAFETY: a private trace remains live until apply returns.
            let t = unsafe { &mut *ctx.cast::<Trace>() };
            t.calls.push(e);
            if e == Effect::Edit {
                t.edit as i32
            } else {
                i32::from(Some(e) != t.fail)
            }
        }
        use Effect::*;
        let mut trace = Trace {
            calls: vec![],
            edit: Change::Changed,
            fail: None,
        };
        let mut run = |edit, fail| {
            trace.calls.clear();
            trace.edit = edit;
            trace.fail = fail;
            (
                lens_organizer_apply(ptr(&mut trace), action),
                trace.calls.clone(),
            )
        };
        assert_eq!(
            run(Change::Changed, None),
            (Status::Ok, vec![Edit, Runtime, Capture, Save, Commit])
        );
        assert_eq!(
            run(Change::Limit, None),
            (Status::Limit, vec![Edit, Revert])
        );
        assert_eq!(
            run(Change::Changed, Some(Capture)),
            (
                Status::Runtime,
                vec![Edit, Runtime, Capture, Revert, Runtime, RestoreSelections]
            )
        );
        assert_eq!(
            run(Change::Changed, Some(Save)),
            (
                Status::Save,
                vec![
                    Edit,
                    Runtime,
                    Capture,
                    Save,
                    Revert,
                    Runtime,
                    RestoreSelections
                ]
            )
        );
        assert_eq!(
            run(Change::Changed, Some(Runtime)),
            (Status::Rollback, vec![Edit, Runtime, Revert, Runtime, Stop])
        );
    }
    #[test]
    fn occupied_windows_slots_and_hidden_geometry_survive_changes() {
        let mut slots =
            [(0, true), (2, true), (2, true), (15, false), (-1, true)].map(|(index, eligible)| {
                Slot {
                    index,
                    eligible,
                    inherit: false,
                }
            });
        // SAFETY: this fixed-size local array owns every writable slot.
        unsafe {
            lens_organizer_slots(slots.as_mut_ptr(), slots.len());
        }
        assert_eq!(
            slots.map(|s| (s.index, s.inherit)),
            [(0, false), (2, false), (1, true), (0, false), (3, true)]
        );
        let old = Window {
            x: -800,
            y: 30,
            w: 420,
            h: 160,
        };
        let live = Window {
            x: -1300,
            y: 96,
            w: 260,
            h: 44,
        };
        assert_eq!(
            lens_organizer_stored(old, live, true),
            Window {
                x: -1300,
                y: 96,
                w: 420,
                h: 216
            }
        );
        let work = BoxPx {
            left: -1920,
            top: -100,
            right: 0,
            bottom: 980,
        };
        let anchor = BoxPx {
            left: -1500,
            top: 30,
            right: -870,
            bottom: 618,
        };
        let placed =
            lens_organizer_next_window(old, true, work, 144, true, anchor, View::new(&[anchor]));
        assert_eq!(
            placed,
            Window {
                x: -852,
                y: 30,
                w: 420,
                h: 216
            }
        );
        let folded = BoxPx {
            left: -1000,
            top: 60,
            right: -610,
            bottom: 126,
        };
        assert_eq!(
            lens_organizer_reveal(420., 392., folded, -1300, 0, 144, 0.),
            rect(160., 40., 260., 44.)
        );
        assert_eq!(
            lens_organizer_reveal(420., 392., folded, -1300, 0, 144, 1.),
            rect(0., 0., 420., 392.)
        );
        let part = lens_organizer_fold(0., false, 100);
        assert!(part > 0. && part < 1.);
        assert_eq!(lens_organizer_fold(part, true, 0), part);
        assert_eq!(lens_organizer_fold(part, true, 300), 0.);
    }
    #[test]
    fn grouped_preview_does_not_replace_order_over_a_held_cell() {
        extern "C" fn store(ctx: *mut c_void, indices: View<usize>) {
            // SAFETY: synchronous local vector.
            unsafe {
                *ctx.cast::<Vec<usize>>() = indices.slice().to_vec();
            }
        }
        let cells: [Cell; 6] = std::array::from_fn(|index| Cell {
            index,
            bounds: rect(index as f32 * 50., 30., 46., 40.),
        });
        let view = rect(0., 30., 330., 100.);
        let mut out = Vec::<usize>::new();
        for p in [
            Point { x: 4., y: 45. },
            Point { x: 115., y: 50. },
            Point { x: 5., y: 15. },
        ] {
            lens_organizer_preview(
                View::new(&cells),
                view,
                View::new(&[2, 4]),
                p,
                ptr(&mut out),
                store,
            );
            assert_eq!(out, [2, 4, 0, 1, 3, 5]);
        }
        let area = lens_organizer_marquee(
            View::new(&cells),
            view,
            Point { x: 105., y: 33. },
            Point { x: -40., y: 220. },
            ptr(&mut out),
            store,
        );
        assert_eq!(area, rect(0., 33., 105., 97.));
        assert_eq!(out, [0, 1, 2]);
        assert_eq!(
            lens_organizer_autoscroll(view, Point { x: 100., y: 130. }, 0., 200., 2.),
            21.
        );
        let ids = [bytes("foo"), bytes("bar"), bytes("xyz")];
        lens_organizer_selected(
            View::new(&ids),
            View::new(&[ids[2], ids[0], ids[2]]),
            usize::MAX,
            ptr(&mut out),
            store,
        );
        assert_eq!(out, [0, 2]);
    }
    #[test]
    fn motion_timer_and_tab_switch_keep_continuity_and_reject_stale_targets() {
        let input = MotionInput {
            viewport: rect(0., 0., 140., 100.),
            point: Point { x: 30., y: 100. },
            scroll: 1.,
            max: 100.,
            progress: 1.,
            pointer: true,
            collapsed: false,
            drag: true,
            external: false,
            marquee: false,
            folding: false,
            active: false,
            suspended: false,
        };
        let hidden = lens_organizer_motion_tick(
            &MotionInput {
                suspended: true,
                active: true,
                folding: true,
                ..input
            },
            0.05,
        );
        assert_eq!(
            (
                hidden.interval,
                hidden.scroll,
                hidden.preview,
                hidden.marquee
            ),
            (0, 1., false, false)
        );
        let tick = lens_organizer_motion_tick(&input, lens_organizer_elapsed(999, 1, true));
        assert_eq!((tick.scroll, tick.interval, tick.preview), (22., 16, true));
        assert_eq!(
            lens_organizer_motion_tick(
                &MotionInput {
                    collapsed: true,
                    ..input
                },
                0.016
            )
            .interval,
            0
        );
        let size = lens_organizer_window_size(900, 300, true, false);
        assert_eq!((size.w, size.h), (260, 44));
        let switch = lens_organizer_tab_change(bytes("a"), bytes("b"), false, true, false);
        assert!(switch.cancel && switch.changed && switch.save);
        let tabs = [bytes("a"), bytes("b")];
        for now in [149, 150] {
            let plan =
                lens_organizer_drop_hover(true, 150, now, true, tabs[1], tabs[0], View::new(&tabs));
            assert_eq!(
                (plan.stop, plan.expand, plan.index),
                if now == 149 {
                    (false, false, usize::MAX)
                } else {
                    (true, true, 1)
                }
            );
        }
        let result = lens_organizer_filter_focus(1, 2, View::new(&[0]), true, false, 999., 100.);
        assert!(result.clear && result.scroll == 100.);
    }
    #[test]
    fn batch_remove_preserves_shortcut_sources_and_dismisses_desktop_references_once() {
        extern "C" fn emit(ctx: *mut c_void, result: View<Removal>) {
            // SAFETY: private local vector, borrowed only for this callback.
            unsafe {
                *ctx.cast::<Vec<(usize, usize)>>() = result
                    .slice()
                    .iter()
                    .map(|r| (r.index, r.dismiss))
                    .collect();
            }
        }
        let items = [
            ("a", "desktop.txt", true),
            ("b", "manual.lnk", false),
            ("c", "desktop.txt", true),
            ("d", "other", true),
        ]
        .map(|(id, path, desktop)| Reference {
            id: bytes(id),
            path: bytes(path),
            desktop,
        });
        let selected = ["c", "b", "a", "a", "missing", "d"].map(bytes);
        let dismissed = [bytes("other")];
        let tabs = [
            Destination {
                role: Role::None as i32,
                dismissed: View::new(&[]),
            },
            Destination {
                role: Role::Files as i32,
                dismissed: View::new(&dismissed),
            },
            Destination {
                role: Role::Applications as i32,
                dismissed: View::new(&[]),
            },
        ];
        let mut req = BatchRemove {
            tabs: View::new(&tabs),
            source: 0,
            items: View::new(&items),
            selected: View::new(&selected),
            ignored: View::new(&[]),
            manual: false,
            enabled: true,
        };
        let mut out = Vec::<(usize, usize)>::new();
        let none = usize::MAX;
        lens_organizer_remove_batch(&req, ptr(&mut out), emit);
        assert_eq!(out, [(2, 2), (1, none), (0, none), (3, none)]);
        req.source = 1;
        lens_organizer_remove_batch(&req, ptr(&mut out), emit);
        assert_eq!(out[0], (2, 1));
        req.source = 0;
        req.tabs = View::new(&tabs[..1]);
        lens_organizer_remove_batch(&req, ptr(&mut out), emit);
        assert_eq!(out, [(2, 1), (1, none), (0, none), (3, 1)]);
        req.manual = true;
        lens_organizer_remove_batch(&req, ptr(&mut out), emit);
        assert!(out.iter().all(|v| v.1 == none));
    }
    #[test]
    fn intake_deduplicates_normalized_paths_and_keeps_usable_items_after_a_missing_path() {
        #[derive(Default)]
        struct BatchTrace {
            scratch: String,
            accepted: Vec<(String, bool)>,
        }
        extern "C" fn key(ctx: *mut c_void, path: Text) -> Text {
            // SAFETY: scratch remains in the test fixture through the next callback.
            let t = unsafe { &mut *ctx.cast::<BatchTrace>() };
            t.scratch = path.text().unwrap().to_ascii_lowercase();
            bytes(&t.scratch)
        }
        extern "C" fn add(ctx: *mut c_void, path: Text, shortcut: bool) -> u32 {
            let s = path.text().unwrap();
            if s.ends_with("missing") {
                return Batch::Missing as u32;
            }
            // SAFETY: only the current call mutates accepted.
            unsafe {
                (*ctx.cast::<BatchTrace>())
                    .accepted
                    .push((s.into(), shortcut));
            }
            Batch::Ok as u32
        }
        let mut trace = BatchTrace::default();
        let intake = Intake {
            ctx: ptr(&mut trace),
            key,
            collect: add,
        };
        let existing = [bytes(r"D:\fake\old")];
        let incoming = [
            "d:/fake/OLD",
            "D:/fake/missing",
            "D:/fake/dir/../item.LNK",
            "d:/fake/item.lnk",
            "invalid",
            "D:/fake/img.png",
        ]
        .map(bytes);
        assert_eq!(
            lens_organizer_paths(View::new(&existing), View::new(&incoming), 1, &intake),
            Batch::Missing
        );
        assert_eq!(
            trace.accepted,
            [
                (r"D:\fake\item.LNK".into(), true),
                (r"D:\fake\img.png".into(), false)
            ]
        );
        assert_eq!(
            lens_organizer_paths(
                View::new(&existing),
                View::new(&incoming),
                usize::MAX,
                &intake
            ),
            Batch::Invalid
        );
        assert_eq!(trace.accepted.len(), 2);
    }
}

#[cfg(test)]
#[test]
fn synthetic_batch_removal_returns_each_reference_once() {
    use super::{Role, ffi::bytes};
    extern "C" fn accept(ctx: *mut c_void, changes: View<Removal>) {
        // SAFETY: each call lends a local count for its duration.
        unsafe {
            *ctx.cast::<usize>() = std::hint::black_box(changes.slice()).len();
        }
    }
    let keys: Vec<_> = (0..4096).map(|i| format!("id-{i}")).collect();
    let names: Vec<_> = (0..4096).map(|i| format!("desktop item {i}.lnk")).collect();
    let rows: Vec<_> = keys
        .iter()
        .zip(&names)
        .map(|(id, path)| Reference {
            id: bytes(id),
            path: bytes(path),
            desktop: true,
        })
        .collect();
    let selected: Vec<_> = keys.iter().step_by(2).map(|k| bytes(k)).collect();
    let tabs = [Destination {
        role: Role::Applications as i32,
        dismissed: View::new(&[]),
    }];
    let req = BatchRemove {
        tabs: View::new(&tabs),
        items: View::new(&rows),
        selected: View::new(&selected),
        ignored: View::new(&[]),
        source: 0,
        manual: false,
        enabled: true,
    };
    let mut samples = vec![];
    for i in 0..72 {
        let mut count = 0usize;
        let start = std::time::Instant::now();
        lens_organizer_remove_batch(&req, std::ptr::from_mut(&mut count).cast(), accept);
        let elapsed = start.elapsed();
        if i >= 8 {
            samples.push(elapsed.as_nanos());
        }
        assert_eq!(count, 2048);
    }
    samples.sort_unstable();
    eprintln!(
        "4096 synthetic references, 2048 removals and dismissals, 64 samples after 8 warmups, median {} ns, p95 {} ns",
        samples[31], samples[60]
    );
}

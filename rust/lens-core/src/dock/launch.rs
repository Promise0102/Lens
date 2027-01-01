//! Launchpad animation and composition. The same spring state drives the
//! layered window and the V7 material timeline, including mid-flight reversals.
mod trace;
use super::{
    HashMap, Text, View,
    layout::{Grid, Rect, lens_launchpad_cell, rect},
    motion::{Spring, lens_launchpad_tick, lens_launchpad_tile_tick},
};
use crate::taskbar::tray::Bounds;

const STEP_MS: f32 = 2.;
const MAX_SPREAD: f32 = 1.06;
const DROP: f32 = 12.;
const fn fixed(value: f32) -> Spring {
    Spring {
        value,
        velocity: 0.,
    }
}
fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[derive(Clone, Copy)]
struct Pose {
    x: Spring,
    y: Spring,
    fade: Spring,
}
const CLOSED: Pose = Pose {
    x: fixed(0.5),
    y: fixed(0.72),
    fade: fixed(0.),
};
const OPEN: Pose = Pose {
    x: fixed(1.),
    y: fixed(1.),
    fade: fixed(1.),
};
impl Pose {
    fn interpolate(self, b: Self, t: f32) -> Self {
        let blend = |x: Spring, y: Spring| Spring {
            value: mix(x.value, y.value, t),
            velocity: mix(x.velocity, y.velocity, t),
        };
        Self {
            x: blend(self.x, b.x),
            y: blend(self.y, b.y),
            fade: blend(self.fade, b.fade),
        }
    }
    fn advance(&mut self, dt: f32, closing: bool, target: f32, reduced: bool) -> bool {
        lens_launchpad_tick(
            &mut self.x,
            &mut self.y,
            &mut self.fade,
            dt,
            closing,
            target,
            reduced,
        )
    }
    fn spread(self) -> (f32, f32) {
        (
            self.x.value.clamp(0.05, MAX_SPREAD),
            self.y.value.clamp(0.05, MAX_SPREAD),
        )
    }
    fn scale(self) -> f32 {
        let (x, y) = self.spread();
        x.min(y)
    }
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Panel {
    area: Rect,
    radius: f32,
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Keyframe {
    lens: Rect,
    content: Rect,
    opacity: f32,
    radius: f32,
    count: u32,
    panels: [Panel; 8],
    content_opacity: f32,
}
#[derive(Default)]
struct Glass {
    width: f32,
    height: f32,
    radius: f32,
    count: usize,
    panels: [Panel; 8],
}
impl Glass {
    fn add(&mut self, area: Rect, radius: f32) {
        if let Some(slot) = self.panels.get_mut(self.count) {
            *slot = Panel { area, radius };
            self.count += 1;
        }
    }
    fn key(&self, pose: Pose, sink: f32) -> Keyframe {
        let (x, y) = pose.spread();
        let s = x.min(y);
        let w = self.width * x;
        let h = self.height * y;
        let content = rect(
            (w - self.width * s) * 0.5,
            (h - self.height * s) * 0.5,
            self.width * s,
            self.height * s,
        );
        let fade = pose.fade.value;
        let u = ((fade - 0.3) / 0.6).clamp(0., 1.);
        let mut k = Keyframe {
            lens: rect((self.width - w) * 0.5, (self.height - h) * 0.5 + sink, w, h),
            content,
            opacity: (fade * 1.6).clamp(0., 1.),
            content_opacity: u * u * (3. - 2. * u),
            radius: self.radius * s.min(1.),
            count: self.count as u32,
            ..Default::default()
        };
        for (out, p) in k.panels.iter_mut().zip(&self.panels[..self.count]) {
            let r = p.area;
            out.area = rect(content.x + r.x * s, content.y + r.y * s, r.w * s, r.h * s);
            // Negative radii select the material engine's own button shape.
            out.radius = if p.radius < 0. {
                p.radius
            } else {
                p.radius * s
            };
        }
        k
    }
}
struct Rise {
    from: f32,
    to: f32,
    y0: f32,
    y1: f32,
}
impl Rise {
    const INITIAL: Self = Self {
        from: CLOSED.x.value,
        to: 1.,
        y0: DROP,
        y1: 0.,
    };
    fn sink(&self, x: f32) -> f32 {
        let dx = self.to - self.from;
        let t = if dx.abs() < 0.001 {
            1.
        } else {
            ((x - self.from) / dx).clamp(0., 1.)
        };
        mix(self.y0, self.y1, t)
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Clock {
    now: i64,
    frequency: i64,
    ahead_ms: f64,
}
impl Clock {
    fn start(self) -> i64 {
        self.now + (self.ahead_ms * self.frequency as f64 / 1000.) as i64
    }
}
#[derive(Default)]
struct Timeline {
    start: i64,
    keys: Vec<Keyframe>,
    poses: Vec<Pose>,
}
impl Timeline {
    fn clear(&mut self) {
        self.keys.clear();
        self.poses.clear();
    }
    fn sample(&self, clock: Clock) -> Option<Pose> {
        let last = self.poses.len().checked_sub(1)?;
        let elapsed = (clock.now - self.start) as f64 * 1000. / clock.frequency.max(1) as f64
            + clock.ahead_ms;
        let t = (elapsed / STEP_MS as f64).clamp(0., last as f64);
        let i = t as usize;
        Some(self.poses[i].interpolate(self.poses[(i + 1).min(last)], (t - i as f64) as f32))
    }
}

#[derive(PartialEq, Clone, Copy)]
enum Stage {
    Layered,
    Opening,
    PendingClose,
    Closing(u8),
}
pub struct Launch {
    pub(super) catalog: super::interaction::Catalog,
    pub(super) gesture: super::gestures::Gesture,
    trace: trace::Trace,
    pose: Pose,
    rise: Rise,
    glass: Glass,
    timeline: Timeline,
    stage: Stage,
    hit_generation: Option<u32>,
    started: bool,
    opening: bool,
    reduced: bool,
    resume_delay: f64,
    tiles: HashMap<Vec<u8>, Pose>,
}
impl Default for Launch {
    fn default() -> Self {
        Self {
            catalog: Default::default(),
            gesture: Default::default(),
            trace: Default::default(),
            pose: CLOSED,
            rise: Rise::INITIAL,
            glass: Glass::default(),
            timeline: Timeline::default(),
            stage: Stage::Layered,
            hit_generation: None,
            started: false,
            opening: false,
            reduced: false,
            resume_delay: 0.,
            tiles: HashMap::new(),
        }
    }
}
impl Launch {
    fn aim(&mut self, closing: bool) {
        let x = self.pose.x.value;
        let y0 = self.rise.sink(x);
        let to = if closing {
            self.pose.x.velocity = self.pose.x.velocity.min(0.);
            self.pose.y.velocity = self.pose.y.velocity.min(0.);
            0.92f32.min(x.min(self.pose.y.value) - 0.04)
        } else {
            1.
        };
        self.rise = Rise {
            from: x,
            to,
            y0,
            y1: if closing { DROP } else { 0. },
        };
    }
    fn build(&mut self, clock: Clock, closing: bool) {
        self.timeline.clear();
        self.timeline.start = clock.start();
        let mut pose = self.pose;
        for i in 0..=1500 {
            let moving = i == 0 || pose.advance(STEP_MS / 1000., closing, self.rise.to, false);
            self.timeline
                .keys
                .push(self.glass.key(pose, self.rise.sink(pose.x.value)));
            self.timeline.poses.push(pose);
            if !moving || i > 0 && closing && pose.fade.value < 0.02 {
                break;
            }
        }
    }
    pub(super) fn glass(
        &mut self,
        grid: &Grid,
        radius: f32,
        search: Option<Rect>,
        buttons: bool,
        show_max: bool,
    ) {
        self.glass = Glass {
            width: grid.width,
            height: grid.height,
            radius,
            ..Default::default()
        };
        if let Some(q) = search {
            self.glass.add(q, q.h * 0.5);
        }
        if buttons {
            self.glass.add(grid.add, -1.);
            if show_max {
                self.glass.add(grid.maximize, -1.);
            }
        }
    }
    pub(super) fn folder(&mut self, area: Rect) {
        self.glass.add(area, area.w * 0.22);
    }
    pub(super) fn tile(&self, key: &[u8], cell: Rect) -> (f32, f32, f32) {
        self.tiles.get(key).map_or((cell.x, cell.y, 1.), |p| {
            (p.x.value, p.y.value, p.fade.value)
        })
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_new() -> *mut Launch {
    Box::into_raw(Box::new(Launch::default()))
}
/// # Safety
/// The UI thread returns its unique handle exactly once, after the last submission.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_launchpad_free(state: *mut Launch) {
    // SAFETY: the owner is the native window's unique_ptr.
    if !state.is_null() {
        unsafe {
            drop(Box::from_raw(state));
        }
    }
}

#[repr(C)]
pub struct Status {
    presence: f32,
    velocity: f32,
    scale: f32,
    started: bool,
    opening: bool,
    staged: bool,
    closing: bool,
    pending: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_status(a: &Launch) -> Status {
    Status {
        presence: a.pose.fade.value,
        velocity: a.pose.fade.velocity,
        scale: a.pose.scale(),
        started: a.started,
        opening: a.opening,
        staged: a.stage == Stage::Opening,
        closing: matches!(a.stage, Stage::Closing(_) | Stage::PendingClose),
        pending: a.stage == Stage::PendingClose && !a.timeline.keys.is_empty(),
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_detach(a: &mut Launch) {
    a.stage = Stage::Layered;
    a.hit_generation = None;
    a.timeline.clear();
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_open(
    a: &mut Launch,
    clock: Clock,
    closing: bool,
    prepare: bool,
    transparent: bool,
    reduced: bool,
    glass_ready: bool,
) -> bool {
    let resume = glass_ready
        && !prepare
        && !transparent
        && !reduced
        && closing
        && lens_launchpad_status(a).closing;
    if resume {
        a.pose = a.timeline.sample(clock).unwrap_or(a.pose);
        a.resume_delay = clock.ahead_ms;
    }
    lens_launchpad_detach(a);
    if closing {
        a.aim(false);
    } else {
        a.tiles.clear();
        a.pose = CLOSED;
    }
    if a.pose.fade.value <= 0. {
        a.rise = Rise::INITIAL;
    }
    if transparent {
        a.pose = Pose {
            fade: a.pose.fade,
            ..OPEN
        };
    }
    if prepare || reduced {
        a.pose = OPEN;
    }
    a.reduced = reduced;
    a.started = reduced || prepare || transparent || resume;
    a.opening = !a.started || resume;
    if glass_ready && a.opening {
        a.stage = Stage::Opening;
    }
    resume
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_resume(a: &mut Launch, mut clock: Clock) {
    clock.ahead_ms = a.resume_delay;
    if a.stage == Stage::Opening {
        a.build(clock, false);
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_close(a: &mut Launch, ready: bool) {
    if ready && !a.reduced {
        // Defer sampling until the final search raster is ready to present.
        a.stage = Stage::PendingClose;
    } else {
        lens_launchpad_detach(a);
        a.aim(true);
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_settle(a: &mut Launch, closing: bool) {
    a.pose = if closing { CLOSED } else { OPEN };
    a.opening = false;
    a.started = !closing;
    if closing {
        lens_launchpad_detach(a);
    }
}

#[repr(C)]
pub struct Step {
    dt: f32,
    moving: bool,
    tiles: bool,
    collection: bool,
    finish_collection: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_step(
    a: &mut Launch,
    clock: Clock,
    elapsed: f64,
    closing: bool,
    hold: bool,
    glass_ready: bool,
    expand: &mut Spring,
    collection: bool,
    back: bool,
) -> Step {
    let dt = (elapsed as f32).clamp(0.0005, 0.05);
    let mut result = Step {
        dt,
        moving: true,
        tiles: false,
        collection: false,
        finish_collection: false,
    };
    if closing {
        result.moving = a.pose.advance(dt, true, a.rise.to, a.reduced);
        return result;
    }
    if !a.started {
        if hold {
            return result;
        }
        a.started = true;
        if glass_ready {
            a.stage = Stage::Opening;
            a.build(clock, false);
        }
    }
    a.opening = a.pose.advance(dt, false, 1., a.reduced);
    result.collection = expand.step(
        (collection && !back) as i32 as f32,
        dt,
        18.,
        0.8,
        0.002,
        a.reduced,
    );
    result.finish_collection = back && !result.collection;
    result.tiles = true;
    result.moving = a.opening || result.collection;
    result
}

#[repr(i32)]
#[derive(Debug, PartialEq)]
pub enum Draw {
    Keep,
    HitSurface,
    ReleaseHit,
    Resample,
    Original,
}
#[repr(C)]
pub struct Frame {
    key: Keyframe,
    screen: Bounds,
    content: Rect,
    timeline: *const Keyframe,
    start: i64,
    count: u32,
    step_ms: f32,
    width: f32,
    height: f32,
    canvas_w: f32,
    canvas_h: f32,
    action: Draw,
    opacity: u8,
    glass: bool,
}
const _: () = {
    assert!(std::mem::size_of::<Status>() == 20);
    assert!(std::mem::size_of::<Keyframe>() == 208);
    assert!(std::mem::offset_of!(Frame, timeline) == 240);
    assert!(std::mem::size_of::<Frame>() == 288);
};
#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_frame(
    a: &mut Launch,
    clock: Clock,
    bounds: Bounds,
    dpi: u32,
    generation: u32,
    visible: bool,
    closing: bool,
    glass_ready: bool,
    preparing: bool,
) -> Frame {
    if a.stage != Stage::Layered && !glass_ready {
        if a.stage == Stage::PendingClose {
            a.aim(true);
        }
        lens_launchpad_detach(a);
    }
    if a.stage == Stage::PendingClose {
        a.pose = a.timeline.sample(clock).unwrap_or(a.pose);
        a.aim(true);
        a.build(clock, true);
        a.stage = Stage::Closing(0);
    }
    let (sx, sy) = a.pose.spread();
    let sink = a.rise.sink(sx);
    let w = ((bounds.width() as f32 * sx).round() as i32).max(1);
    let h = ((bounds.height() as f32 * sy).round() as i32).max(1);
    let left = bounds.left + (bounds.width() - w) / 2;
    let top = bounds.top + (bounds.height() - h) / 2 + (sink * dpi as f32 / 96.).round() as i32;
    let screen = Bounds {
        left,
        top,
        right: left + w,
        bottom: top + h,
    };
    let current = a.glass.key(a.pose, sink);
    let action = match a.stage {
        Stage::Opening => {
            if !a.opening {
                a.timeline.clear();
            }
            if a.hit_generation == Some(generation) {
                Draw::Keep
            } else {
                Draw::HitSurface
            }
        }
        Stage::Closing(n) => {
            a.stage = Stage::Closing(n.saturating_add(1));
            if n == 1 { Draw::ReleaseHit } else { Draw::Keep }
        }
        _ if (sx - 1.).abs() < 0.0005 && (sy - 1.).abs() < 0.0005 => Draw::Original,
        _ => Draw::Resample,
    };
    let glass = a.stage != Stage::Layered;
    let mut key = a.timeline.keys.first().copied().unwrap_or(current);
    if preparing {
        key.opacity = 0.;
    } else if glass && !a.opening && !closing && a.timeline.keys.is_empty() {
        key.lens = rect(0., 0., a.glass.width, a.glass.height);
        key.content = key.lens;
    }
    Frame {
        key,
        screen,
        content: current.content,
        timeline: a.timeline.keys.as_ptr(),
        start: a.timeline.start,
        count: a.timeline.keys.len() as u32,
        step_ms: STEP_MS,
        width: current.lens.w,
        height: current.lens.h,
        canvas_w: a.glass.width * MAX_SPREAD,
        canvas_h: a.glass.height * MAX_SPREAD,
        action,
        opacity: ((current.opacity * 255.).round() as u8).max(visible as u8),
        glass,
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_hit_presented(a: &mut Launch, generation: u32) {
    a.hit_generation = Some(generation);
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_reset_tiles(a: &mut Launch) {
    a.tiles.clear();
}
#[repr(C)]
pub struct Tile {
    key: Text,
    dragged: bool,
}
#[repr(i32)]
#[derive(PartialEq, Clone, Copy)]
pub enum Move {
    Animate,
    Place,
    Turn,
}
/// # Safety
/// Tile keys are borrowed for this call. Retained motion uses owned copies.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_launchpad_tiles(
    a: &mut Launch,
    grid: &Grid,
    tiles: View<Tile>,
    mode: i32,
    dt: f32,
    hover: i32,
    delta: i32,
) -> bool {
    let mode = match mode {
        0 => Move::Animate,
        1 => Move::Place,
        2 => Move::Turn,
        _ => return false,
    };
    let mut moving = false;
    for (i, t) in tiles.slice().iter().enumerate() {
        if mode == Move::Turn && t.dragged {
            continue;
        }
        let cell = lens_launchpad_cell(grid, i as i32);
        let key = t.key.slice();
        let rest = Pose {
            x: fixed(cell.x),
            y: fixed(cell.y),
            fade: fixed(1.),
        };
        let m = if let Some(m) = a.tiles.get_mut(key) {
            m
        } else {
            a.tiles.entry(key.to_vec()).or_insert(rest)
        };
        match mode {
            Move::Animate => {
                moving |= lens_launchpad_tile_tick(
                    &mut m.x,
                    &mut m.y,
                    &mut m.fade,
                    cell,
                    dt,
                    i as i32 == hover,
                    t.dragged,
                    a.reduced,
                )
            }
            Move::Turn if !a.reduced => {
                *m = Pose {
                    x: fixed(cell.x + delta as f32 * grid.grid.w * 0.35),
                    y: rest.y,
                    fade: fixed(0.9),
                };
            }
            _ => *m = rest,
        }
    }
    moving
}
pub(super) fn lens_launchpad_land(a: &mut Launch, key: Text, x: f32, y: f32) {
    let m = a.tiles.entry(key.slice().to_vec()).or_insert(OPEN);
    m.x = fixed(x);
    m.y = fixed(y);
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_collection(start: Rect, grid: &Grid, progress: f32) -> Rect {
    let t = progress.clamp(0., 1.);
    rect(
        mix(start.x, grid.panel.x, t),
        mix(start.y, grid.panel.y, t),
        mix(start.w, grid.panel.w, t),
        mix(start.h, grid.panel.h, t),
    )
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_icon(cell: Rect, scale: i32) -> Rect {
    let side = (52. * scale as f32 / 100.)
        .min(cell.w - 20.)
        .min(cell.h - 32.)
        .max(1.);
    rect(
        cell.x + (cell.w - side) * 0.5,
        cell.y + (cell.h - side - 24.) * 0.5,
        side,
        side,
    )
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_field(grid: &Grid, title: bool, compact: bool) -> Rect {
    let r = grid.search;
    if compact {
        rect(r.x, r.y + 2., r.w, r.h - 4.)
    } else if title {
        rect(grid.width * 0.5 - 116., grid.height - 44., 232., 30.)
    } else {
        rect(r.x + 40., r.y + 8., r.w - 56., r.h - 16.)
    }
}

#[repr(i32)]
#[derive(Debug, PartialEq)]
pub enum Action {
    Ignore,
    Focus,
    Search,
    Open,
    Previous,
    Next,
    Back,
    Maximize,
    Add,
    Clear,
    Hide,
    CancelDrag,
    AcceptRename,
    CancelRename,
    First,
    DropHere,
    DropDock,
    LeaveCollection,
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_key(
    key: u32,
    edit: bool,
    composing: bool,
    renaming: bool,
    dragging: bool,
    expanded: bool,
    has_query: bool,
    back: bool,
) -> Action {
    use Action::*;
    if edit && composing {
        return Ignore;
    }
    match key {
        27 if edit && renaming => CancelRename,
        13 if edit && renaming => AcceptRename,
        _ if edit && renaming => Ignore,
        27 if !edit && dragging => CancelDrag,
        27 if expanded && has_query => Clear,
        27 if back => Back,
        27 => Hide,
        13 if edit => First,
        33 => Previous,
        34 => Next,
        37 if !edit => Previous,
        39 if !edit => Next,
        _ => Ignore,
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn lens_launchpad_release(
    grid: &Grid,
    kind: i32,
    index: i32,
    page: i32,
    pressed: i32,
    x: f32,
    y: f32,
    expanded: bool,
    back: bool,
    dragging: bool,
    outside: bool,
    remove: bool,
) -> Action {
    use Action::*;
    if dragging {
        return if outside {
            DropDock
        } else if expanded && remove && !grid.grid.inside(x, y) {
            LeaveCollection
        } else {
            DropHere
        };
    }
    if expanded && grid.search.inside(x, y) {
        return Search;
    }
    match kind {
        0 if expanded && back => Back,
        1 => {
            let size = grid.columns.saturating_mul(grid.rows).max(1);
            if index >= 0 && page.saturating_mul(size).saturating_add(index) == pressed {
                Open
            } else {
                Ignore
            }
        }
        2 => Add,
        3 => Previous,
        4 => Next,
        5 if back => Back,
        6 => Maximize,
        _ => Focus,
    }
}

#[cfg(test)]
mod tests {
    use super::super::layout::lens_launchpad_grid;
    use super::*;
    fn clock(ms: i64, ahead_ms: f64) -> Clock {
        Clock {
            now: ms,
            frequency: 1000,
            ahead_ms,
        }
    }
    fn frame(a: &mut Launch, t: i64, closing: bool, glass: bool) -> Frame {
        let bounds = Bounds {
            left: -1450,
            top: 0,
            right: -100,
            bottom: 810,
        };
        lens_launchpad_frame(
            a,
            clock(t, 0.),
            bounds,
            144,
            9,
            !closing,
            closing,
            glass,
            false,
        )
    }
    fn grid() -> Grid {
        lens_launchpad_grid(900., 540., false, 100, false, false, true)
    }
    fn launch() -> Launch {
        let mut a = Launch::default();
        a.glass(&grid(), 32., Some(grid().search), true, true);
        a
    }
    #[test]
    fn glass_hit_mask_and_reversals_keep_the_same_pose() {
        let mut a = launch();
        assert!(!lens_launchpad_open(
            &mut a,
            clock(0, 0.),
            false,
            false,
            false,
            false,
            true
        ));
        let first = frame(&mut a, 0, false, true);
        assert_eq!((first.action, first.opacity), (Draw::HitSurface, 1));
        assert_eq!(
            (
                first.screen.width(),
                first.screen.height(),
                first.screen.top
            ),
            (675, 583, 131)
        );
        lens_launchpad_hit_presented(&mut a, 9);
        let mut collection = fixed(0.);
        let held = lens_launchpad_step(
            &mut a,
            clock(5, 0.),
            0.005,
            false,
            true,
            true,
            &mut collection,
            false,
            false,
        );
        assert!(held.moving && !held.tiles && !a.started);
        lens_launchpad_step(
            &mut a,
            clock(10, 0.),
            0.005,
            false,
            false,
            true,
            &mut collection,
            false,
            false,
        );
        let f = frame(&mut a, 10, false, true);
        assert_eq!((f.action, f.start, f.key.count), (Draw::Keep, 10, 3));
        assert!(f.count > 30 && f.count <= 1501);
        assert_eq!(f.key.panels[1].radius, -1.);
        assert_eq!(a.timeline.keys.last().unwrap().content_opacity, 1.);
        let expected = a.timeline.sample(clock(83, 0.)).unwrap();
        let sink = a.rise.sink(expected.x.value);
        lens_launchpad_close(&mut a, true);
        let cut = frame(&mut a, 83, false, true);
        assert_eq!((cut.action, cut.start), (Draw::Keep, 83));
        assert_eq!(cut.key.lens, a.glass.key(expected, sink).lens);
        assert_eq!(a.pose.x.velocity, 0.);
        let next = frame(&mut a, 95, true, true);
        assert_eq!(next.action, Draw::ReleaseHit);
        assert_eq!(frame(&mut a, 99, true, true).action, Draw::Keep);
        let expected = a.timeline.sample(clock(100, 8.)).unwrap();
        let sink = a.rise.sink(expected.x.value);
        assert!(lens_launchpad_open(
            &mut a,
            clock(100, 8.),
            true,
            false,
            false,
            false,
            true
        ));
        lens_launchpad_resume(&mut a, clock(101, 0.));
        let f = frame(&mut a, 101, false, true);
        assert_eq!(f.key.lens, a.glass.key(expected, sink).lens);
        assert_eq!(f.start, 109);
        assert_eq!(a.pose.y.velocity, expected.y.velocity);
        let fallback = frame(&mut a, 102, false, false);
        assert_eq!(
            (fallback.action, fallback.glass, fallback.count),
            (Draw::Resample, false, 0)
        );
    }
    #[test]
    fn reduced_motion_and_preparation_have_no_stale_timeline() {
        let mut a = launch();
        for n in 0..10 {
            a.folder(rect(12. * n as f32, 5., 12., 12.));
        }
        lens_launchpad_open(&mut a, clock(0, 0.), false, false, false, true, true);
        let f = frame(&mut a, 0, false, true);
        assert_eq!(
            (f.action, f.opacity, f.count, f.key.count),
            (Draw::Original, 255, 0, 8)
        );
        assert_eq!(f.screen.left, -1450);
        let mut collection = fixed(0.);
        let tick = lens_launchpad_step(
            &mut a,
            clock(100, 0.),
            0.1,
            false,
            false,
            true,
            &mut collection,
            true,
            false,
        );
        assert!(!tick.moving && !tick.collection);
        assert_eq!(collection.value, 1.);
        lens_launchpad_close(&mut a, true);
        lens_launchpad_settle(&mut a, true);
        assert_eq!(lens_launchpad_status(&a).presence, 0.);
        lens_launchpad_open(&mut a, clock(101, 0.), false, true, false, false, true);
        assert_eq!(frame(&mut a, 101, false, true).action, Draw::Original);
        lens_launchpad_open(&mut a, clock(102, 0.), false, false, true, false, false);
        let f = frame(&mut a, 102, false, false);
        assert_eq!((f.action, f.opacity), (Draw::Original, 1));
    }
    #[test]
    fn page_turn_drag_and_hover_return_to_rest() {
        let mut a = launch();
        let g = grid();
        let path = b"app";
        let key = Text {
            data: path.as_ptr(),
            len: path.len(),
        };
        let mut tile = Tile {
            key,
            dragged: false,
        };
        let step = |a: &mut Launch, mode: Move, hover: i32, t: &Tile| {
            // SAFETY: one stack descriptor borrows the static path throughout.
            unsafe {
                lens_launchpad_tiles(
                    a,
                    &g,
                    View { data: t, len: 1 },
                    mode as i32,
                    0.016,
                    hover,
                    1,
                )
            }
        };
        step(&mut a, Move::Place, -1, &tile);
        let cell = lens_launchpad_cell(&g, 0);
        step(&mut a, Move::Turn, -1, &tile);
        assert!(a.tile(path, cell).0 > cell.x);
        tile.dragged = true;
        for _ in 0..60 {
            step(&mut a, Move::Animate, -1, &tile);
        }
        assert_eq!(a.tile(path, cell).2, 1.12);
        tile.dragged = false;
        for _ in 0..60 {
            step(&mut a, Move::Animate, 0, &tile);
        }
        assert_eq!(a.tile(path, cell).2, 1.06);
        for _ in 0..60 {
            step(&mut a, Move::Animate, -1, &tile);
        }
        assert_eq!(a.tile(path, cell), (cell.x, cell.y, 1.));
        a.reduced = true;
        step(&mut a, Move::Turn, -1, &tile);
        assert_eq!(a.tile(path, cell), (cell.x, cell.y, 1.));
    }
    #[test]
    fn ime_escape_and_capture_have_priority() {
        use Action::*;
        assert_eq!(
            lens_launchpad_key(13, true, true, true, false, false, false, false),
            Ignore
        );
        assert_eq!(
            lens_launchpad_key(27, false, false, false, true, true, true, true),
            CancelDrag
        );
        assert_eq!(
            lens_launchpad_key(27, true, false, false, false, true, true, true),
            Clear
        );
        assert_eq!(
            lens_launchpad_key(27, true, false, false, false, true, false, true),
            Back
        );
        assert_eq!(
            lens_launchpad_key(27, true, false, true, false, true, false, true),
            CancelRename
        );
        let g = grid();
        let release = |pressed, drag, out| {
            lens_launchpad_release(&g, 1, 2, 1, pressed, 2., 2., true, true, drag, out, true)
        };
        assert_eq!(release(g.columns * g.rows + 2, false, false), Open);
        assert_eq!(release(2, false, false), Ignore);
        assert_eq!(release(2, true, true), DropDock);
        assert_eq!(release(2, true, false), LeaveCollection);
    }
}

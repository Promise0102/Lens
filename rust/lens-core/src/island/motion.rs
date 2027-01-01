//! One UI-thread trajectory drives foreground placement and the glass worker.
//! All lengths are DIPs except monitor coordinates and the final HWND bounds.
mod presenter;
use std::array;

const STEP_MS: f32 = 2.;
const MAX_STEPS: usize = 2000;
const WIDTH: usize = 0;
const HEIGHT: usize = 1;
const PRESENCE: usize = 2;
const TUCK: usize = 3;
const FADE: usize = 4;
const SHAPE: usize = 5;
type Sample = [Spring; 6];

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Spring {
    value: f32,
    velocity: f32,
    target: f32,
}

impl Spring {
    fn step(&mut self, seconds: f32, (stiffness, damping): (f32, f32)) {
        let a = -stiffness * (self.value - self.target) - damping * self.velocity;
        self.velocity += a * seconds;
        self.value += self.velocity * seconds;
    }
    fn settled(self) -> bool {
        (self.value - self.target).abs() < 0.05 && self.velocity.abs() < 0.05
    }
    fn snap(&mut self) {
        self.value = self.target;
        self.velocity = 0.;
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Style {
    speed: u32,
    bounce: u32,
}

impl Style {
    fn parameters(self, axis: usize) -> (f32, f32) {
        let rate = match self.speed {
            0 => 0.55,
            2 => 1.75,
            _ => 1.,
        };
        // Only size may overshoot. Time scaling keeps the damping ratio intact.
        let bounce = match (axis, self.bounce) {
            (WIDTH | HEIGHT, 0) => 1.25,
            (WIDTH | HEIGHT, 2) => 0.64,
            _ => 1.,
        };
        let stiffness = [210., 260., 300., 170., 260., 230.][axis];
        let damping = [21., 24., 34., 24., 30., 30.][axis];
        (stiffness * rate * rate, damping * rate * bounce)
    }
}

fn resting(frame: &Sample) -> bool {
    [WIDTH, HEIGHT, TUCK, FADE]
        .into_iter()
        .all(|i| frame[i].settled())
        && (frame[PRESENCE].value - frame[PRESENCE].target).abs() < 0.02
        && (frame[SHAPE].value - frame[SHAPE].target).abs() < 0.001
        && frame[SHAPE].velocity.abs() < 0.005
}

#[derive(Default)]
pub struct Track {
    curve: Vec<Sample>,
    sampled: Sample,
    style: Style,
    start: i64,
    glass: Vec<Keyframe>,
    shapes: Vec<f32>,
}

impl Track {
    fn reset(&mut self) {
        self.curve.clear();
        self.glass.clear();
        self.shapes.clear();
    }
    fn rebuild(&mut self, mut state: Sample, style: Style, start: i64) {
        self.reset();
        self.start = start;
        self.style = style;
        self.curve.push(state);
        let params: [_; 6] = array::from_fn(|i| style.parameters(i));
        for _ in 0..MAX_STEPS {
            if resting(&state) {
                break;
            }
            for (axis, p) in state.iter_mut().zip(params) {
                axis.step(STEP_MS / 1000., p);
            }
            state[PRESENCE].value = state[PRESENCE].value.clamp(0., 1.);
            self.curve.push(state);
        }
    }
    fn advance(&mut self, state: &mut Sample, at: i64, frequency: i64, style: Style) -> bool {
        // Retarget from the exact frame that would have reached the display,
        // preserving velocity. An explicit snap instead supersedes the old curve.
        let follow = !self.curve.is_empty()
            && state
                .iter()
                .zip(self.sampled)
                .all(|(a, b)| a.value == b.value && a.velocity == b.velocity);
        let mut index = 0.;
        if follow {
            index = (at.saturating_sub(self.start) as f64 * 1000.
                / frequency.max(1) as f64
                / f64::from(STEP_MS))
            .clamp(0., (self.curve.len() - 1) as f64);
            let i = index as usize;
            let a = self.curve[i];
            let b = self.curve[(i + 1).min(self.curve.len() - 1)];
            let f = (index - i as f64) as f32;
            for k in 0..6 {
                state[k].value = a[k].value + (b[k].value - a[k].value) * f;
                state[k].velocity = a[k].velocity + (b[k].velocity - a[k].velocity) * f;
            }
        }
        if !follow
            || self.style != style
            || state
                .iter()
                .zip(self.sampled)
                .any(|(a, b)| a.target != b.target)
        {
            self.rebuild(*state, style, at);
            index = 0.;
        }
        self.sampled = *state;
        index >= (self.curve.len() - 1) as f64
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_island_track_new() -> *mut Track {
    Box::into_raw(Box::new(Track::default()))
}
/// # Safety
/// The host owns this track and releases it exactly once, after all views expire.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_island_track_drop(track: *mut Track) {
    if !track.is_null() {
        drop(unsafe { Box::from_raw(track) });
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_track_clear(track: &mut Track) {
    track.reset();
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_advance(
    track: &mut Track,
    state: &mut Sample,
    at: i64,
    frequency: i64,
    style: Style,
    timeline: &mut Timeline,
) -> bool {
    let done = track.advance(state, at, frequency, style);
    if track.glass.is_empty() {
        *timeline = Timeline::default();
    }
    done
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_island_preview(state: &mut [Spring; 4], seconds: f32, style: Style) -> bool {
    if seconds.is_finite() && seconds > 0. {
        let advance = seconds.clamp(0.001, 0.05);
        let steps = (advance / (STEP_MS / 1000.)).ceil() as u32;
        for (axis, i) in state.iter_mut().zip([WIDTH, HEIGHT, SHAPE, SHAPE]) {
            let params = style.parameters(i);
            for _ in 0..steps {
                axis.step(advance / steps as f32, params);
            }
        }
        if !state[0].settled()
            || !state[1].settled()
            || state[2..]
                .iter()
                .any(|s| (s.value - s.target).abs() > 0.001 || s.velocity.abs() > 0.005)
        {
            return true;
        }
    }
    state.iter_mut().for_each(Spring::snap);
    false
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Monitor {
    center: i32,
    work_top: i32,
    top: i32,
    canvas_dpi: u32,
    dpi: u32,
    scale: f32,
}
#[repr(C)]
pub struct Placement {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    opacity: u8,
}

impl Monitor {
    fn pixels(self, n: f32) -> i32 {
        (n * self.canvas_dpi as f32 / 96.).round() as i32
    }
    fn y(self, shape: f32, tuck: f32, height: f32) -> f32 {
        let floating = (self.work_top + self.pixels(8.)) as f32;
        let shown = floating + (self.top as f32 - floating) * shape.clamp(0., 1.);
        let tucked = (self.top + self.pixels(6.)) as f32 - height;
        shown + (tucked - shown) * tuck.clamp(0., 1.2)
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_place(
    screen: Monitor,
    width: f32,
    height: f32,
    shape: f32,
    tuck: f32,
    opacity: f32,
) -> Placement {
    let width = screen.pixels(width.clamp(1., 1536.)).max(1);
    let height = screen.pixels(height.clamp(1., 440.)).max(1);
    Placement {
        x: screen.center - width / 2,
        y: screen.y(shape, tuck, height as f32).round() as i32,
        width,
        height,
        opacity: (opacity.clamp(0., 1.) * 255.).round() as u8,
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_radius(h: f32) -> f32 {
    let e = ((h - 34.) / (236. - 34.)).clamp(0., 1.);
    (h / 2.).min(h / 2. + (30. - h / 2.) * e)
}

// Layout of LumeMaterialKeyframe in material_api.h. The island has no panels.
#[repr(C)]
pub struct Keyframe {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    content: [f32; 4],
    opacity: f32,
    radius: f32,
    panels: u32,
    panel_data: [f32; 40],
    content_opacity: f32,
}
const _: () = assert!(std::mem::size_of::<Keyframe>() == 208);

#[repr(C)]
#[derive(Default)]
pub struct Timeline {
    keys: *const Keyframe,
    shapes: *const f32,
    start: i64,
    count: u32,
    step: f32,
}
/// The returned pointers are borrowed until retarget, clear or destruction.
fn lens_island_timeline(track: &mut Track, m: Monitor, left: i32, top: i32) -> Timeline {
    if track.curve.len() <= 1 {
        return Timeline::default();
    }
    if track.glass.is_empty() {
        let px = m.canvas_dpi as f32 / 96.;
        let dip = m.dpi.max(1) as f32 / 96.;
        track.glass.reserve(track.curve.len());
        track.shapes.reserve(track.curve.len());
        for frame in &track.curve {
            let w = frame[WIDTH].value.clamp(1., 1536.);
            let h = frame[HEIGHT].value.clamp(1., 440.);
            let mix = frame[SHAPE].value.clamp(0., 1.);
            track.shapes.push(mix);
            track.glass.push(Keyframe {
                x: (m.center as f32 - w * px / 2. - left as f32) / dip,
                y: (m.y(mix, frame[TUCK].value, h * px) - top as f32) / dip,
                width: w * m.scale,
                height: h * m.scale,
                opacity: frame[PRESENCE].value.clamp(0., 1.),
                radius: lens_island_radius(h) * m.scale,
                content: [0.; 4],
                panels: 0,
                panel_data: [0.; 40],
                content_opacity: 0.,
            });
        }
    }
    Timeline {
        keys: track.glass.as_ptr(),
        shapes: track.shapes.as_ptr(),
        start: track.start,
        count: track.glass.len() as u32,
        step: STEP_MS,
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Size {
    width: f32,
    height: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Layout {
    page: u32,
    available: f32,
    reserve: f32,
    workspace_size: Size,
    link_size: Size,
    history_size: Size,
    radar_size: Size,
    expanded: bool,
    hover: bool,
    attached: bool,
    suppressed: bool,
    link: bool,
    copy: bool,
    notice: bool,
    detail: bool,
    message: bool,
    workspace: bool,
    explicit_home: bool,
    reminders: bool,
    media: bool,
    playing: bool,
    media_lane: bool,
    lyrics: bool,
    show_clock: bool,
    face: bool,
    time: bool,
    row: bool,
    closing: bool,
    wants_row: bool,
    idle: bool,
    keep_media: bool,
}
#[repr(C)]
pub struct Target {
    page: u32,
    width: f32,
    height: f32,
    presence: f32,
    tuck: f32,
    shape: f32,
    row: bool,
    closing: bool,
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_island_target(mut l: Layout) -> Target {
    let mut page = l.page;
    if !l.reminders && page == 1 {
        page = 0;
    }
    if !l.explicit_home && !l.workspace && !l.media && page == 0 && l.reminders {
        page = 1;
    }
    // While closing, leave the extra row in the layout until the height spring
    // reaches its header. This avoids recentering the clock on the first frame.
    let widgets = l.reserve > 0.;
    let closing = !l.expanded
        && !l.wants_row
        && !l.notice
        && !l.copy
        && !l.link
        && !widgets
        && (l.row || l.closing);
    if !l.expanded {
        l.row = l.wants_row;
    }
    let fit = |w: f32| w.min(l.available);
    let hover = if l.hover { 1. } else { 0. };
    let (width, height) = if l.link {
        (fit(l.link_size.width), l.link_size.height)
    } else if l.copy {
        (236., 34.)
    } else if l.detail && l.notice {
        (404., 208.)
    } else if l.notice && !l.expanded {
        if l.message {
            (fit(384.), 112.)
        } else {
            (340., 62.)
        }
    } else if l.expanded {
        match page {
            1 => (404., 228.),
            2 | 3 => (fit(360.), 184.),
            4 => (fit(l.history_size.width), l.history_size.height),
            5 => (fit(l.radar_size.width), l.radar_size.height),
            _ if l.workspace => (l.workspace_size.width, l.workspace_size.height),
            _ => (fit(540.), 236.),
        }
    } else if widgets {
        if l.media_lane {
            (
                fit((246. + l.reserve).min(440.) + 8. * hover),
                36. + 2. * hover,
            )
        } else {
            (260., 36.)
        }
    } else if !l.show_clock {
        if !l.playing {
            (120. + 6. * hover, 30. + 1.5 * hover)
        } else if l.lyrics {
            (fit(344. + 8. * hover), 36. + 2. * hover)
        } else {
            (236. + 12. * hover, 34. + 3. * hover)
        }
    } else {
        let idle = match (l.face, l.time) {
            (true, true) => 196.,
            (true, false) => 100.,
            (false, true) => 128.,
            _ => 64.,
        };
        let (w, h) = if l.row { (fit(304.), 64.) } else { (idle, 34.) };
        (w + 12. * hover, h + 3. * hover)
    };
    let tuck = l.idle && !l.hover && !l.expanded && !l.notice && !l.keep_media;
    Target {
        page,
        width,
        height,
        presence: (!l.suppressed) as u8 as f32,
        tuck: tuck as u8 as f32,
        shape: l.attached as u8 as f32,
        row: l.row,
        closing,
    }
}

#[repr(C)]
pub struct Reveal {
    pub(super) compact: f32,
    pub(super) workspace: f32,
    pub(super) content: f32,
    pub(super) slide: f32,
    pub(super) navigation: f32,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_reveal(
    e: f32,
    tuck: f32,
    page: f32,
    direction: i32,
    previous: f32,
    workspace: bool,
    expanded: bool,
) -> Reveal {
    let visible = 1. - (tuck * 1.4).clamp(0., 1.);
    let opening = ((e - 0.55) / 0.45).clamp(0., 1.);
    // Bounce changes the outline only. Content opacity is monotone.
    let workspace = match (workspace, expanded) {
        (true, true) => previous.max(opening),
        (true, false) => previous.min(opening),
        _ => opening,
    };
    let page = page.clamp(0., 1.);
    Reveal {
        compact: (1. - e * 3.).clamp(0., 1.) * visible,
        workspace,
        content: workspace * page * visible,
        slide: (1. - page) * 56. * direction as f32,
        navigation: workspace * visible,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opening() -> Sample {
        let mut s = [Spring::default(); 6];
        s[0].value = 196.;
        s[0].target = 540.;
        s[1].value = 34.;
        s[1].target = 236.;
        s[2].target = 1.;
        s[5].target = 1.;
        s
    }
    #[test]
    fn six_axes_settle_and_reversals_keep_velocity() {
        for speed in 0..3 {
            for bounce in 0..3 {
                let style = Style { speed, bounce };
                let mut track = Track::default();
                let mut state = opening();
                assert!(!track.advance(&mut state, 0, 1000, style));
                assert!(track.curve.len() <= MAX_STEPS);
                assert!(resting(track.curve.last().unwrap()));
                let expected = track.curve[40];
                state[0].target = 196.;
                assert!(!track.advance(&mut state, 80, 1000, style));
                assert_eq!(state[0].value, expected[0].value);
                assert_eq!(state[0].velocity, expected[0].velocity);
                assert!(track.advance(&mut state, 5000, 1000, style));
                assert!(resting(&state));
            }
        }
    }
    #[test]
    fn glass_and_window_share_shape_and_negative_monitor_coordinates() {
        let m = Monitor {
            center: -800,
            work_top: -875,
            top: -900,
            canvas_dpi: 144,
            dpi: 120,
            scale: 1.2,
        };
        let mut track = Track::default();
        track.rebuild(
            opening(),
            Style {
                speed: 1,
                bounce: 2,
            },
            42,
        );
        let timeline = lens_island_timeline(&mut track, m, -900, -900);
        assert_eq!(timeline.count as usize, track.curve.len());
        for (i, frame) in track.curve.iter().enumerate() {
            let pos = lens_island_place(
                m,
                frame[0].value,
                frame[1].value,
                frame[5].value,
                frame[3].value,
                frame[2].value,
            );
            assert!((track.glass[i].x * 1.25 - 900. - pos.x as f32).abs() < 1.);
            assert!((track.glass[i].y * 1.25 - 900. - pos.y as f32).abs() < 1.);
            assert_eq!(track.shapes[i], frame[5].value.clamp(0., 1.));
        }
        let tucked = lens_island_place(m, 196., 34., 1., 1., 1.);
        assert_eq!(tucked.y + tucked.height, -891);
    }
    #[test]
    fn layout_prioritizes_overlays_and_hides_tucked_content() {
        let mut l = Layout {
            available: 320.,
            show_clock: true,
            face: true,
            time: true,
            idle: true,
            ..Layout::default()
        };
        assert_eq!(lens_island_target(l).tuck, 1.);
        l.playing = true;
        l.wants_row = true;
        l.keep_media = true;
        let row = lens_island_target(l);
        assert_eq!((row.width, row.height, row.tuck), (304., 64., 0.));
        l.row = true;
        l.wants_row = false;
        assert!(lens_island_target(l).closing);
        l.notice = true;
        l.message = true;
        let msg = lens_island_target(l);
        assert_eq!((msg.width, msg.height, msg.closing), (320., 112., false));
        l.copy = true;
        assert_eq!(lens_island_target(l).width, 236.);
        l.link = true;
        l.link_size = Size {
            width: 392.,
            height: 170.,
        };
        assert_eq!(lens_island_target(l).height, 170.);
        let tucked = lens_island_reveal(0.2, 1., 1., 1, 0.5, true, true);
        assert_eq!(
            (tucked.compact, tucked.content, tucked.navigation),
            (0., 0., 0.)
        );
        assert_eq!(tucked.workspace, 0.5);
    }
    #[test]
    fn preview_snaps_for_reduced_motion_and_eventually_sleeps() {
        let mut s = [opening()[0], opening()[1], opening()[5], opening()[5]];
        let style = Style {
            speed: 0,
            bounce: 2,
        };
        assert!(lens_island_preview(&mut s, 0.016, style));
        for _ in 0..400 {
            if !lens_island_preview(&mut s, 0.016, style) {
                break;
            }
        }
        assert_eq!(s[0].value, 540.);
        s[0].target = 196.;
        assert!(!lens_island_preview(&mut s, 0., style));
        assert_eq!(s[0].value, 196.);
    }
}

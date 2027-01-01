//! V7/V8 presentation clock and contact springs. The host holds contentMutex
//! while passing the timeline, and only the render thread advances interaction.
use super::{scale, Bounds, Panel};

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Frame {
    pub(super) lens: Bounds,
    pub(super) content: Bounds,
    opacity: f32,
    corner: f32,
    count: u32,
    panels: [Panel; 8],
    content_opacity: f32,
}

/// # Safety
/// The caller owns a fresh, writable copy of count V7 frames. Panel slots
/// beyond panelCount need not be initialized by an older caller.
#[no_mangle]
pub unsafe extern "C" fn glass_prepare_frames(frames: *mut Frame, count: usize) {
    for index in 0..count {
        unsafe {
            let frame = frames.add(index);
            let n = (*frame).count.min(8);
            (*frame).count = n;
            let panels = core::ptr::addr_of_mut!((*frame).panels).cast::<Panel>();
            panels.add(n as usize).write_bytes(0, (8 - n) as usize);
        }
    }
}

#[repr(C)]
pub struct Timeline {
    frames: *const Frame,
    count: usize,
}

impl Timeline {
    // The private ABI supplies a live vector, or a possibly null pointer if empty.
    pub(super) fn frames(&self) -> &[Frame] {
        if self.count == 0 {
            return &[];
        }
        unsafe { core::slice::from_raw_parts(self.frames, self.count) }
    }
}

#[repr(C)]
#[derive(Default)]
pub struct Sample {
    frame: Frame,
    island: f32,
    active: u32,
}

/// # Safety
/// The host holds contentMutex and supplies timeline.count initialized frames
/// and the same number of island shape values for the duration of this call.
#[no_mangle]
pub unsafe extern "C" fn glass_sample(
    timeline: Timeline,
    islands: *const f32,
    now: i64,
    vblank: i64,
    frequency: i64,
    start: i64,
    step: f32,
    refresh: f64,
) -> Sample {
    let frames = timeline.frames();
    if frames.is_empty() || step <= 0.0 || frequency <= 0 {
        return Sample::default();
    }
    let ticks = frequency as f64 / 1000.0;
    let mut display = now as f64;
    if vblank != 0 {
        let period = refresh * ticks;
        let since = display - vblank as f64;
        display = vblank as f64 + period * unsafe { super::ceil(since / period) }.max(1.0);
    }
    let t = (display - start as f64) / ticks / step as f64;
    let last = frames.len() - 1;
    let clamped = t.min(last as f64).max(0.0);
    let index = clamped as usize;
    let next = (index + 1).min(last);
    let (Some(a), Some(b)) = (frames.get(index), frames.get(next)) else {
        return Sample::default();
    };
    let fraction = (clamped - index as f64) as f32;
    let mix = |x: f32, y: f32| x + (y - x) * fraction;
    let bounds = |a: Bounds, b: Bounds| Bounds {
        x: mix(a.x, b.x),
        y: mix(a.y, b.y),
        width: mix(a.width, b.width),
        height: mix(a.height, b.height),
    };
    let mut frame = Frame {
        lens: bounds(a.lens, b.lens),
        content: bounds(a.content, b.content),
        opacity: mix(a.opacity, b.opacity),
        corner: mix(a.corner, b.corner),
        content_opacity: mix(a.content_opacity, b.content_opacity),
        count: a.count.min(b.count).min(8),
        ..Frame::default()
    };
    for ((dest, p), q) in frame
        .panels
        .iter_mut()
        .zip(&a.panels)
        .zip(&b.panels)
        .take(frame.count as usize)
    {
        dest.bounds = bounds(p.bounds, q.bounds);
        dest.radius = if p.radius < 0.0 {
            p.radius
        } else {
            mix(p.radius, q.radius)
        };
    }
    // The host supplies one island value per frame, including V7 defaults.
    let island = unsafe { mix(*islands.add(index), *islands.add(next)) };
    // Keep presenting for a refresh past the final keyframe.
    let active = t <= last as f64 + 1.0 / step as f64 * refresh + 1.0;
    Sample {
        frame,
        island,
        active: active as u32,
    }
}

extern "C" {
    fn expf(x: f32) -> f32;
    fn tanhf(x: f32) -> f32;
    fn hypotf(x: f32, y: f32) -> f32;
}

#[repr(C)]
#[derive(Default)]
struct Spring {
    value: f32,
    velocity: f32,
}

impl Spring {
    fn at(value: f32) -> Self {
        Self {
            value,
            velocity: 0.0,
        }
    }

    // Analytic critically damped response. Retargeting keeps the existing velocity.
    fn step(&mut self, target: f32, seconds: f32, frequency: f32) -> bool {
        let before = self.value;
        let offset = self.value - target;
        let c = self.velocity + frequency * offset;
        let decay = unsafe { expf(-frequency * seconds.max(0.0)) };
        self.value = target + (offset + c * seconds) * decay;
        self.velocity = (self.velocity - frequency * c * seconds) * decay;
        if (self.value - target).abs() < 0.0001 && self.velocity.abs() < 0.002 {
            *self = Self::at(target);
        }
        // Zero elapsed time may still require another frame.
        self.value != before || self.value != target || self.velocity != 0.0
    }
}

#[repr(C)]
#[derive(Default)]
pub struct Input {
    pressed: u32,
    reduced: u32,
    x: f32,
    y: f32,
}

#[repr(C)]
#[cfg_attr(test, derive(Default))]
pub struct Interaction {
    pressure: Spring,
    x: Spring,
    y: Spring,
    motion_x: Spring,
    motion_y: Spring,
    light_x: Spring,
    light_y: Spring,
    light: f32,
}

const _: () = assert!(size_of::<Interaction>() == 60 && size_of::<Sample>() == 216);

impl Interaction {
    pub(super) fn contact(&self) -> [f32; 4] {
        [self.pressure.value, self.x.value, self.y.value, self.light]
    }

    pub(super) fn motion(&self) -> [f32; 4] {
        [
            self.motion_x.value,
            self.motion_y.value,
            self.light_x.value,
            self.light_y.value,
        ]
    }
}

#[repr(C)]
pub struct Motion {
    pressure: f32,
    speed: f32,
    dirty: u32,
}

#[no_mangle]
pub extern "C" fn glass_interact(
    s: &mut Interaction,
    input: Input,
    frost: u32,
    seconds: f32,
    dx: i32,
    dy: i32,
    dpi: u32,
) -> Motion {
    let i = if frost != 0 { Input::default() } else { input };
    let pressed = i.pressed != 0;
    let target = pressed as u32 as f32;
    let previous = s.light;
    let mut changed;
    if i.reduced != 0 {
        changed = s.pressure.value != 0.0
            || s.motion_x.value != 0.0
            || s.motion_y.value != 0.0
            || s.x.value != i.x
            || s.y.value != i.y
            || s.light_x.value != i.x
            || s.light_y.value != i.y;
        s.pressure = Spring::default();
        s.motion_x = Spring::default();
        s.motion_y = Spring::default();
        s.x = Spring::at(i.x);
        s.y = Spring::at(i.y);
        s.light_x = Spring::at(i.x);
        s.light_y = Spring::at(i.y);
        s.light = target;
    } else {
        if pressed && s.pressure.value == 0.0 && s.pressure.velocity == 0.0 {
            s.x = Spring::at(i.x);
            s.y = Spring::at(i.y);
        }
        changed = s.pressure.step(target, seconds, 24.0);
        changed |= s.x.step(i.x, seconds, 24.0);
        changed |= s.y.step(i.y, seconds, 24.0);
        changed |= s.light_x.step(i.x, seconds, 5.5);
        changed |= s.light_y.step(i.y, seconds, 5.5);
        let divisor = seconds.max(0.001) * scale(dpi).max(0.5) * 1000.0;
        let motion = |d: i32| {
            if pressed {
                unsafe { tanhf(d as f32 / divisor) }
            } else {
                0.0
            }
        };
        changed |= s.motion_x.step(motion(dx), seconds, 24.0);
        changed |= s.motion_y.step(motion(dy), seconds, 24.0);
        s.light = s.pressure.value;
    }
    Motion {
        pressure: s.pressure.value,
        speed: unsafe { hypotf(s.motion_x.value, s.motion_y.value) },
        dirty: (changed || previous != s.light) as u32,
    }
}

#[test]
fn sample_predicts_the_next_refresh_and_keeps_panel_sentinels() {
    let mut frames = [Frame::default(); 2];
    frames[0].count = 2;
    frames[0].panels[0].radius = -1.0;
    frames[1].count = 1;
    frames[1].lens.x = 5.0;
    frames[1].content_opacity = 1.0;
    let sample = |now| unsafe {
        glass_sample(
            Timeline {
                frames: frames.as_ptr(),
                count: 2,
            },
            [0.0, 1.0].as_ptr(),
            now,
            100,
            1000,
            100,
            20.0,
            10.0,
        )
    };
    let first = sample(103);
    assert_eq!(
        (
            first.frame.lens.x,
            first.frame.content_opacity,
            first.island
        ),
        (2.5, 0.5, 0.5)
    );
    assert_eq!(
        (
            first.frame.count,
            first.frame.panels[0].radius,
            first.active
        ),
        (1, -1.0, 1)
    );
    assert_eq!((sample(240).active, sample(240).frame.lens.x), (0, 5.0));
}

#[test]
fn first_press_and_reduced_motion_have_distinct_light_responses() {
    let mut state = Interaction::default();
    let input = |reduced| Input {
        pressed: 1,
        reduced,
        x: 0.75,
        y: -0.25,
    };
    let start = glass_interact(&mut state, input(0), 0, 0.0, 0, 0, 96);
    assert_eq!(
        (start.dirty, state.x.value, state.pressure.value),
        (1, 0.75, 0.0)
    );
    let moving = glass_interact(&mut state, input(0), 0, 0.01, 10, 4, 96);
    assert!(moving.pressure > 0.0 && moving.speed > 0.0);
    let reduced = glass_interact(&mut state, input(1), 0, 0.01, 10, 4, 96);
    assert_eq!(
        (
            reduced.pressure,
            reduced.speed,
            state.light,
            state.light_x.value
        ),
        (0.0, 0.0, 1.0, 0.75)
    );
}

#[cfg(test)]
impl Timeline {
    pub(super) fn empty() -> Self {
        Self {
            frames: core::ptr::null(),
            count: 0,
        }
    }
}

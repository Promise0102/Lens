//! The UI thread owns one six-axis state. Offscreen previews, hit-testing and
//! the composited overlay all measure the same geometry. A glass worker copies
//! the immutable curve at submission and never retains a host borrow.
#[cfg(test)]
mod tests;
use super::*;
use std::mem::offset_of;

#[repr(C)]
struct Drive {
    at: i64,
    frequency: i64,
    style: Style,
    action: u32,
    transition: bool,
}
const APPEAR: u32 = 0;
const ADVANCE: u32 = 1;

// Called without any active canvas, timer or window-system borrow. A snap
// commits all six axes together, including the independent page opacity.
#[unsafe(no_mangle)]
extern "C" fn lens_island_drive(
    track: &mut Track,
    state: &mut Sample,
    step: Drive,
    timeline: &mut Timeline,
) -> bool {
    if step.action == APPEAR {
        for (axis, ratio) in [(WIDTH, 0.5), (HEIGHT, 0.72), (PRESENCE, 0.)] {
            state[axis].value = state[axis].target * ratio;
            state[axis].velocity = 0.;
        }
        return false;
    }
    if step.action == ADVANCE
        && (!lens_island_advance(track, state, step.at, step.frequency, step.style, timeline)
            || step.transition)
    {
        return false;
    }
    state[FADE].target = 1.;
    state.iter_mut().for_each(Spring::snap);
    true
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Measure {
    surface: Size,
    workspace: Size,
    link: Size,
    history: Size,
    radar: Size,
    page: u32,
    available: f32,
    dpi: u32,
    expanded: bool,
    detail: bool,
    linking: bool,
    cards: bool,
    row: bool,
    closing: bool,
    draw: bool,
}
#[repr(C)]
struct Drawing {
    surface: Size,
    width: f32,
    height: f32,
    expansion: f32,
    mask_width: f32,
    mask_height: f32,
    mask_radius: f32,
    mask_mix: f32,
    scale: f32,
    closing: bool,
}
impl Measure {
    fn content(self) -> Size {
        if self.linking {
            return self.link;
        }
        if self.detail {
            return Size {
                width: 404.,
                height: 208.,
            };
        }
        match self.page {
            1 => Size {
                width: 404.,
                height: 228.,
            },
            2 | 3 => Size {
                width: 360.,
                height: 184.,
            },
            4 => self.history,
            5 => self.radar,
            _ if self.cards => self.workspace,
            _ => Size {
                width: 540.,
                height: 236.,
            },
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_measure(state: &Sample, m: Measure) -> Drawing {
    let mut surface = m.surface;
    let mut content = m.content();
    let mut closing = m.closing;
    let h = state[HEIGHT].value;
    if m.draw {
        if !m.expanded && state[WIDTH].settled() && state[HEIGHT].settled() {
            surface = Size {
                width: 480.,
                height: 260.,
            };
        }
        if m.expanded && !m.detail {
            if m.linking || matches!(m.page, 2..=5) {
                content.width = content.width.min(m.available)
            }
            surface.width = surface.width.max((content.width * 1.18).ceil().min(1536.));
            surface.height = surface.height.max((content.height * 1.18).ceil().min(440.));
        }
        // Don't move the clock until the retracting lyric row is gone.
        if h <= 38. {
            closing = false
        }
    }
    let base = if m.row || closing { 64. } else { 34. };
    let width = state[WIDTH].value.clamp(1., 1536.);
    let height = h.clamp(1., 440.);
    let scale = m.dpi as f32 / 96.;
    Drawing {
        surface,
        width,
        height,
        expansion: ((h - base) / (content.height - base)).clamp(0., 1.),
        mask_width: width * scale,
        mask_height: height * scale,
        mask_radius: lens_island_radius(h) * scale,
        mask_mix: state[SHAPE].value.clamp(0., 1.),
        scale,
        closing,
    }
}

// V9 of platform/windows/material/material_api.h. The caller zeroes the entire
// header (including padding used by the worker's bytewise change detector)
// and supplies its HWND, preferences and normalized pointer position. Only
// optical fields are written; handles and old timeline addresses are opaque.
#[repr(C)]
#[derive(Default)]
struct Material {
    size: u32,
    owner: *mut (),
    frosted: u32,
    profile: u32,
    light: u32,
    pressed: u32,
    reduced: u32,
    contact: [f32; 2],
    panel_count: u32,
    panels: [[f32; 5]; 8],
    radius: f32,
    anchor: *mut (),
    bottom: u32,
    inner: f64,
    opacity_enabled: u32,
    opacity: f32,
    lens_override: u32,
    lens: [f32; 4],
    content_enabled: u32,
    content: [f32; 4],
    pixels: *const u32,
    width: u32,
    height: u32,
    generation: u32,
    keys: *const Keyframe,
    count: u32,
    step: f32,
    start: i64,
    shape: f32,
    shapes: *const f32,
    scope: u32,
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Anchor {
    left: i32,
    top: i32,
    valid: bool,
    running: bool,
}
const _: () = assert!(
    size_of::<Sample>() == 72
        && size_of::<Drive>() == 32
        && size_of::<Measure>() == 60
        && size_of::<Drawing>() == 44
        && size_of::<Anchor>() == 12
        && size_of::<Material>() == 360
        && offset_of!(Material, radius) == 208
        && offset_of!(Material, opacity_enabled) == 240
        && offset_of!(Material, lens_override) == 248
        && offset_of!(Material, keys) == 312
        && offset_of!(Material, shape) == 336
        && offset_of!(Material, scope) == 352
);

#[unsafe(no_mangle)]
extern "C" fn lens_island_glass(
    track: &mut Track,
    state: &Sample,
    timeline: &mut Timeline,
    screen: Monitor,
    anchor: Anchor,
    last: &Material,
    out: &mut Material,
) -> bool {
    out.size = size_of::<Material>() as u32;
    out.profile = 5;
    out.light = 1;
    out.scope = 2; // glass_scope::DynamicIsland
    out.opacity_enabled = 1;
    out.shape = state[SHAPE].value.clamp(0., 1.);
    out.radius = lens_island_radius(state[HEIGHT].value) * screen.scale;
    out.opacity = state[PRESENCE].value.clamp(0., 1.);
    if out.frosted != 0 {
        out.contact = [-0.62, -0.85]
    }
    if out.reduced != 0 || !anchor.running {
        return true;
    }
    if timeline.count == 0 && anchor.valid {
        *timeline = lens_island_timeline(track, screen, anchor.left, anchor.top);
    }
    // The local vector owns the first key. Never dereference an address
    // received through the ABI (including a token from a retired track).
    let Some(first) = track.glass.first() else {
        return true;
    };
    if timeline.count == 0
        || timeline.keys != track.glass.as_ptr()
        || timeline.shapes != track.shapes.as_ptr()
        || timeline.count as usize != track.glass.len()
        || timeline.start != track.start
    {
        return true;
    }
    out.shape = 0.;
    out.lens_override = 2;
    out.lens = [first.x, first.y, first.width, first.height];
    out.opacity = first.opacity;
    out.radius = first.radius;
    out.keys = timeline.keys;
    out.count = timeline.count;
    out.step = timeline.step;
    out.start = timeline.start;
    out.shapes = timeline.shapes;
    // The worker already has a copy. Frosted glass ignores pointer movement.
    !(out.frosted != 0
        && last.owner == out.owner
        && last.keys == out.keys
        && last.count == out.count
        && last.step == out.step
        && last.start == out.start
        && last.shapes == out.shapes)
}

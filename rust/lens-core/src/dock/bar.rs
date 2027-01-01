//! The bar advances on indexed, preallocated slices. Path lookups happen only
//! when the shell inventory changes. A pointer sample never rebuilds the model.
use super::{
    ABSENT, HashMap, Text, View,
    layout::{self, Bar, PITCH, Rect, Tile, lens_dock_anchor, lens_dock_rest, rect},
    motion::{Motion, Spring, lens_dock_label, lens_dock_tick},
    screen::lens_dock_physical,
};
pub(super) const ICON: f32 = 58.;
pub(super) const TOP: f32 = 72.;
const DRAG: f32 = 1.12;
const ABSORB: f64 = 0.210;
const SETTLE: f64 = 0.200;
#[cfg(test)]
thread_local! {static INDEX_BUILDS: std::cell::Cell<usize>=const{std::cell::Cell::new(0)};}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Actor {
    pub(super) motion: Motion,
    previous: f32,
    running: bool,
}
#[repr(C)]
pub struct Identity {
    key: Text,
    running: bool,
}
/// # Safety
/// Input actors and keys belong to one inventory. Output has next.len exclusive
/// slots, distinct from all input slices. Empty inventories may use null pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_dock_adopt(
    keys: View<Text>,
    old: View<Actor>,
    slots: View<Rect>,
    next: View<Identity>,
    dst: *mut Actor,
    origin: f32,
    preserve: bool,
    pop: bool,
) {
    if next.len == 0 || dst.is_null() {
        return;
    }
    #[cfg(test)]
    INDEX_BUILDS.with(|n| n.set(n.get() + 1));
    let mut index = HashMap::with_capacity(keys.len);
    for (i, key) in keys.slice().iter().enumerate() {
        index.insert(key.slice(), i);
    }
    // SAFETY: the shell sizes its output to the new inventory before this call.
    let out = unsafe { std::slice::from_raw_parts_mut(dst, next.len) };
    for (item, dst) in next.slice().iter().zip(out) {
        let i = index.get(item.key.slice()).copied().unwrap_or(ABSENT);
        let motion = if let Some(actor) = old.slice().get(i) {
            actor.motion
        } else {
            let mut fresh = Motion::default();
            fresh.scale.value = if pop { 0.3 } else { 1. };
            fresh.running.value = item.running as i32 as f32;
            fresh
        };
        let previous = if preserve {
            slots
                .slice()
                .get(i)
                .map_or(f32::NAN, |s| origin + s.x + motion.offset.value)
        } else {
            f32::NAN
        };
        *dst = Actor {
            motion,
            previous,
            running: item.running,
        };
    }
}
/// # Safety
/// The mutable actors have slots.len entries and are disjoint from the slots.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_dock_rebase(
    actors: *mut Actor,
    slots: View<Rect>,
    origin: f32,
    save: bool,
) {
    if slots.len == 0 || actors.is_null() {
        return;
    }
    // SAFETY: validated output and caller-provided length.
    let actors = unsafe { std::slice::from_raw_parts_mut(actors, slots.len) };
    for (actor, slot) in actors.iter_mut().zip(slots.slice()) {
        if save {
            actor.previous = origin + slot.x + actor.motion.offset.value;
        } else if actor.previous.is_finite() {
            actor.motion.offset.value = actor.previous - (origin + slot.x);
        }
    }
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Input {
    order: View<usize>,
    rest: View<Rect>,
    pointer_x: f32,
    pointer_y: f32,
    left: f32,
    width: f32,
    spacing: f32,
    mode: i32,
    offset: i32,
    hover: usize,
    pressed: usize,
    dragged: usize,
    gap_slot: usize,
    last_gap: usize,
    stacked: bool,
    bottom: bool,
    hovering: bool,
    removing: bool,
    pinning: bool,
    collection: bool,
    preview: bool,
    reduced: bool,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Dynamics {
    anchor: Spring,
    gap: Spring,
    label: Spring,
    label_index: usize,
}
#[repr(C)]
pub struct Frame {
    bar: Bar,
    left: f32,
    moving: bool,
}
const _: () = {
    assert!(std::mem::size_of::<Actor>() == 48);
    assert!(std::mem::size_of::<Frame>() == 16);
    #[cfg(target_pointer_width = "64")]
    assert!(std::mem::size_of::<Input>() == 112 && std::mem::size_of::<Dynamics>() == 32);
};
/// # Safety
/// actors, tiles and slots point to independent writable arrays of rest.len
/// entries from the same inventory. This is the only writer during the tick.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_dock_frame(
    input: &Input,
    state: &mut Dynamics,
    actors: *mut Actor,
    tiles: *mut Tile,
    slots: *mut Rect,
    elapsed: f64,
) -> Frame {
    let n = input.rest.len;
    let (actors, tiles, slots) = if n == 0 {
        (
            &mut [] as &mut [Actor],
            &mut [] as &mut [Tile],
            &mut [] as &mut [Rect],
        )
    } else {
        // SAFETY: all three vectors have been sized to this inventory.
        unsafe {
            (
                std::slice::from_raw_parts_mut(actors, n),
                std::slice::from_raw_parts_mut(tiles, n),
                std::slice::from_raw_parts_mut(slots, n),
            )
        }
    };
    let dt = (elapsed as f32).clamp(0.0005, 0.05);
    let y = input.pointer_y - TOP;
    let tracking = input.hovering && input.dragged == ABSENT && input.gap_slot == ABSENT;
    let x = if tracking {
        // SAFETY: the borrowed current slots are not changed until this read finishes.
        unsafe {
            lens_dock_rest(
                View {
                    data: slots.as_ptr(),
                    len: n,
                },
                input.rest,
                input.order,
                input.pointer_x - input.left,
                y,
                input.spacing,
                input.stacked,
            )
        }
    } else {
        -1e9
    };
    let mut moving = false;
    for &i in input.order.slice() {
        let Some(actor) = actors.get_mut(i) else {
            continue;
        };
        let slot = input.rest.slice()[i];
        let tile = &mut tiles[i];
        moving |= lens_dock_tick(
            &mut actor.motion,
            dt,
            x,
            slot,
            input.spacing,
            tracking,
            tile.kind != 4 && layout::same_row(input.stacked, slot, y),
            input.stacked && slot.y >= PITCH,
            i == input.dragged,
            input.removing,
            input.dragged == ABSENT && i == input.pressed && i == input.hover,
            actor.running,
            input.reduced,
        );
        tile.scale = actor.motion.scale.value;
    }
    let label = tracking
        && !input.collection
        && !input.preview
        && tiles.get(input.hover).is_some_and(|t| t.kind != 4);
    moving |= lens_dock_label(
        &mut state.label,
        &mut state.label_index,
        input.hover,
        label,
        dt,
        input.reduced,
    );
    moving |= state.gap.step(
        (input.gap_slot != ABSENT) as i32 as f32,
        dt,
        26.,
        0.78,
        0.002,
        input.reduced,
    );
    let bar = layout::arrange(
        tiles,
        input.order.slice(),
        slots,
        input.spacing,
        input.bottom,
        if input.pinning { input.dragged } else { ABSENT },
        if input.removing {
            input.dragged
        } else {
            ABSENT
        },
        input.last_gap,
        state.gap.value * (ICON + input.spacing),
    );
    let target = lens_dock_anchor(input.width, bar.width, input.mode, input.offset);
    let (omega, damping) = if tracking { (78., 0.84) } else { (26., 0.78) };
    moving |= state
        .anchor
        .step(target, dt, omega, damping, 0.05, input.reduced);
    let left = state
        .anchor
        .value
        .clamp(0., (input.width - bar.width).max(0.));
    Frame { bar, left, moving }
}
/// # Safety
/// The view lengths describe the current model. No state is retained.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_dock_hit_animated(
    tiles: View<Tile>,
    slots: View<Rect>,
    order: View<usize>,
    actors: View<Actor>,
    x: f32,
    y: f32,
    width: f32,
    spacing: f32,
    stacked: bool,
) -> usize {
    if y < TOP - 29. || y > TOP + 100. + if stacked { PITCH } else { 0. } || x < 0. || x > width {
        return ABSENT;
    }
    layout::hit(tiles, slots, order, x, y - TOP, spacing, stacked, |i| {
        actors.slice().get(i).map_or(0., |a| a.motion.offset.value)
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_icon_rect(
    actor: &Actor,
    slot: Rect,
    left: f32,
    edge: i32,
    depth: f32,
) -> Rect {
    let m = &actor.motion;
    let s = ICON * m.scale.value;
    lens_dock_physical(
        rect(
            left + slot.x + m.offset.value,
            TOP + slot.y + ICON - s - m.lift.value,
            s,
            s,
        ),
        edge,
        depth,
    )
}
#[repr(C)]
pub struct Recycle {
    pub(super) flight: f32,
    pub(super) settle: f32,
    pub(super) live: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_recycle_phase(elapsed: f64, reduced: bool) -> Recycle {
    Recycle {
        flight: if reduced {
            1.
        } else {
            (elapsed / ABSORB).clamp(0., 1.) as f32
        },
        settle: ((elapsed - ABSORB) / SETTLE).clamp(0., 1.) as f32,
        live: elapsed >= 0. && elapsed < if reduced { 0.150 } else { ABSORB + SETTLE },
    }
}
pub(super) fn lens_dock_highlight(
    value: &mut Spring,
    hot: bool,
    elapsed: f32,
    reduced: bool,
) -> bool {
    value.step(hot as i32 as f32, elapsed, 66., 0.93, 0.015, reduced)
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Drag {
    x: f32,
    y: f32,
    grab_x: f32,
    grab_y: f32,
}
impl Drag {
    fn finite(self) -> bool {
        [self.x, self.y, self.grab_x, self.grab_y]
            .into_iter()
            .all(f32::is_finite)
    }
}
#[repr(C)]
#[derive(Default)]
pub struct Ghost {
    pub icon: Rect,
    pub canvas: Rect,
    pub target: Rect,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_drag_ghost(d: Drag, edge: i32, depth: f32) -> Ghost {
    if !d.finite() || !depth.is_finite() {
        return Ghost::default();
    }
    let size = ICON * DRAG;
    let w = size.max(88.);
    let icon = rect((w - size) / 2., 34., size, size);
    let target = lens_dock_physical(
        rect(d.x - d.grab_x * DRAG, d.y - d.grab_y * DRAG, size, size),
        edge,
        depth,
    );
    Ghost {
        icon,
        canvas: rect(target.x - icon.x, target.y - icon.y, w, icon.y + size),
        target,
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_grab(actor: &Actor, slot: Rect, left: f32, x: f32, y: f32) -> Drag {
    let m = actor.motion;
    let scale = m.scale.value.max(0.001);
    let top = TOP + slot.y + ICON - ICON * scale - m.lift.value;
    Drag {
        x,
        y,
        grab_x: ((x - left - slot.x - m.offset.value) / scale).clamp(0., ICON),
        grab_y: ((y - top) / scale).clamp(0., ICON),
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_land(
    actor: &mut Actor,
    d: Drag,
    left: f32,
    slot: Rect,
    rest: Rect,
    removed: bool,
) {
    if !d.finite() || !left.is_finite() || !slot.x.is_finite() || !rest.y.is_finite() {
        return;
    }
    let m = &mut actor.motion;
    m.offset.value = d.x - d.grab_x * m.scale.value - (left + slot.x);
    let top = TOP + rest.y + ICON - ICON * m.scale.value;
    m.lift.value = (top - (d.y - d.grab_y * DRAG)).clamp(-60., 600.);
    if removed {
        m.scale.value = 0.;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn span<T>(s: &[T]) -> View<T> {
        View {
            data: s.as_ptr(),
            len: s.len(),
        }
    }
    fn actor() -> Actor {
        let mut a = Actor::default();
        a.motion.scale.value = 1.;
        a
    }
    #[test]
    fn indexed_hover_label_and_gap_settle_after_leave() {
        let order = [0, 1, 2];
        let mut tiles = [2, 3, 4].map(|kind| Tile {
            kind,
            scale: 1.,
            rank: 0,
        });
        let mut rest = [Rect::default(); 3];
        let bar = layout::arrange(&tiles, &order, &mut rest, 10., true, ABSENT, ABSENT, 0, 0.);
        let mut slots = rest;
        let mut actors = [actor(); 3];
        actors[0].running = true;
        let mut d = Dynamics {
            anchor: Spring::default(),
            gap: Spring::default(),
            label: Spring::default(),
            label_index: ABSENT,
        };
        let left = lens_dock_anchor(640., bar.width, 0, 0);
        d.anchor.value = left;
        let mut input = Input {
            order: span(&order),
            rest: span(&rest),
            pointer_x: left + rest[0].x + 29.,
            pointer_y: TOP + rest[0].y + 15.,
            left,
            width: 640.,
            spacing: 10.,
            mode: 0,
            offset: 0,
            hover: 0,
            pressed: 0,
            dragged: ABSENT,
            gap_slot: ABSENT,
            last_gap: 0,
            stacked: bar.stacked,
            bottom: true,
            hovering: true,
            removing: false,
            pinning: false,
            collection: false,
            preview: false,
            reduced: false,
        };
        for n in 0..160 {
            match n {
                20 => {
                    input.preview = true;
                    input.pressed = ABSENT;
                }
                45 => {
                    input.preview = false;
                    input.hover = ABSENT;
                    input.hovering = false;
                }
                65 => {
                    input.gap_slot = 1;
                }
                95 => {
                    input.gap_slot = ABSENT;
                }
                _ => {}
            }
            // SAFETY: unique mutable arrays all have the same length as rest.
            let frame = unsafe {
                lens_dock_frame(
                    &input,
                    &mut d,
                    actors.as_mut_ptr(),
                    tiles.as_mut_ptr(),
                    slots.as_mut_ptr(),
                    1. / 60.,
                )
            };
            input.left = frame.left;
            match n {
                0 => {
                    assert_eq!(d.label_index, 0);
                    assert!(d.label.value >= 0.65 && actors[0].motion.press.value > 0.);
                    assert!(tiles[0].scale > 1.);
                    assert!(!frame.bar.stacked && slots[0].y == slots[1].y);
                    assert!(tiles[1].scale > 1. && tiles[1].scale < tiles[0].scale);
                    let x = slots[0].x + 5.;
                    // SAFETY: all views refer to the same model and live through the call.
                    unsafe {
                        assert_eq!(
                            lens_dock_hit_animated(
                                span(&tiles),
                                span(&slots),
                                span(&order),
                                span(&actors),
                                x,
                                input.pointer_y,
                                frame.bar.width,
                                10.,
                                frame.bar.stacked
                            ),
                            0
                        );
                    }
                }
                44 => assert_eq!((d.label_index, d.label.value), (ABSENT, 0.)),
                94 => assert_eq!(d.gap.value, 1.),
                159 => {
                    assert!(!frame.moving);
                    assert_eq!((d.gap.value, tiles[0].scale, frame.left), (0., 1., left));
                    assert_eq!(slots, rest);
                    assert_eq!(actors[0].motion.running.value, 1.);
                }
                _ => {}
            }
        }
        input.reduced = true;
        input.hovering = true;
        input.hover = 0;
        // SAFETY: same disjoint arrays.
        let f = unsafe {
            lens_dock_frame(
                &input,
                &mut d,
                actors.as_mut_ptr(),
                tiles.as_mut_ptr(),
                slots.as_mut_ptr(),
                0.016,
            )
        };
        assert!(!f.moving);
        assert!(tiles[0].scale > 1.);
        assert_eq!(d.label_index, 0);
    }
    #[test]
    fn adoption_reorders_without_jumps_and_new_icons_pop() {
        let old_keys = [span(b"a"), span(b"b")];
        let mut old = [actor(), actor()];
        old[1].motion.offset.value = 2.;
        old[1].motion.scale.value = 1.2;
        let slots = [rect(24., 21., 58., 58.), rect(92., 21., 58., 58.)];
        let next = [
            Identity {
                key: old_keys[1],
                running: true,
            },
            Identity {
                key: span(b"new"),
                running: false,
            },
        ];
        let mut out = [Actor::default(); 2];
        // SAFETY: input and output arrays are live and separate.
        unsafe {
            lens_dock_adopt(
                span(&old_keys),
                span(&old),
                span(&slots),
                span(&next),
                out.as_mut_ptr(),
                -200.,
                true,
                true,
            );
            lens_dock_rebase(out.as_mut_ptr(), span(&slots), -190., false);
        }
        assert_eq!(out[0].motion.scale.value, 1.2);
        assert_eq!(
            -190. + slots[0].x + out[0].motion.offset.value,
            -200. + 92. + 2.
        );
        assert_eq!(out[1].motion.scale.value, 0.3);
        assert_eq!(out[1].motion.offset.value, 0.);
    }
    #[test]
    fn dragged_icon_uses_the_same_grab_for_four_edges() {
        let mut a = actor();
        let slot = rect(24., 21., 58., 58.);
        let mut d = lens_dock_grab(&a, slot, 50., 84., 113.);
        assert_eq!((d.grab_x, d.grab_y), (10., 20.));
        d.x = 220.;
        d.y = 140.;
        for edge in 0..4 {
            let g = lens_dock_drag_ghost(d, edge, 269.);
            for dpi in [96., 120., 144., 192., 240., 288., 384.] {
                for (canvas, icon, target) in [
                    (g.canvas.x, g.icon.x, g.target.x),
                    (g.canvas.y, g.icon.y, g.target.y),
                ] {
                    let physical = |v: f32| v * dpi / 96.;
                    let composed = physical(canvas + icon);
                    let expected = physical(target);
                    assert!((composed - expected).abs() < 0.001);
                    assert_eq!(composed.round(), expected.round());
                    // The native layer rounds its origin independently of the art.
                    assert!((physical(canvas).round() + physical(icon) - expected).abs() <= 0.501);
                }
            }
            assert!(g.target.w > ICON);
        }
        for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let bad = Drag { x: invalid, ..d };
            assert_eq!(lens_dock_drag_ghost(bad, 0, 269.).canvas, Rect::default());
            assert_eq!(lens_dock_drag_ghost(d, 1, invalid).canvas, Rect::default());
            lens_dock_land(&mut a, bad, 50., slot, slot, true);
            assert_eq!((a.motion.scale.value, a.motion.offset.value), (1., 0.));
        }
        lens_dock_land(&mut a, d, 50., slot, slot, false);
        assert_eq!(lens_dock_icon_rect(&a, slot, 50., 0, 269.).x, 210.);
        assert!(lens_dock_recycle_phase(0.205, false).flight < 1.);
        assert_eq!(lens_dock_recycle_phase(0.214, false).flight, 1.);
        assert!(lens_dock_recycle_phase(0.25, false).live);
        assert!(!lens_dock_recycle_phase(0.42, false).live);
        assert_eq!(lens_dock_recycle_phase(0.05, true).flight, 1.);
        assert!(!lens_dock_recycle_phase(0.16, true).live);
    }
    #[test]
    fn synthetic_fast_sweeps_reuse_the_inventory() {
        use std::time::Instant;
        const N: usize = 32;
        let keys = (0..N).map(|i| format!("fixture-{i}")).collect::<Vec<_>>();
        let next = keys
            .iter()
            .map(|key| Identity {
                key: span(key.as_bytes()),
                running: false,
            })
            .collect::<Vec<_>>();
        let mut actors = [Actor::default(); N];
        let mut tiles = std::array::from_fn::<_, N, _>(|rank| Tile {
            kind: 2,
            scale: 1.,
            rank,
        });
        let order = std::array::from_fn::<_, N, _>(|i| i);
        let mut rest = [Rect::default(); N];
        let bar = layout::arrange(&tiles, &order, &mut rest, 10., true, ABSENT, ABSENT, 0, 0.);
        let mut slots = rest;
        let left = lens_dock_anchor(2600., bar.width, 0, 0);
        let mut d = Dynamics {
            anchor: Spring {
                value: left,
                velocity: 0.,
            },
            gap: Spring::default(),
            label: Spring::default(),
            label_index: ABSENT,
        };
        let mut input = Input {
            order: span(&order),
            rest: span(&rest),
            pointer_x: 0.,
            pointer_y: 110.,
            left,
            width: 2600.,
            spacing: 10.,
            mode: 0,
            offset: 0,
            hover: 0,
            pressed: ABSENT,
            dragged: ABSENT,
            gap_slot: ABSENT,
            last_gap: 0,
            stacked: false,
            bottom: true,
            hovering: true,
            removing: false,
            pinning: false,
            collection: false,
            preview: false,
            reduced: false,
        };
        const WARM: usize = 256;
        const SAMPLES: usize = 4096;
        let mut samples = Vec::with_capacity(SAMPLES);
        INDEX_BUILDS.with(|n| n.set(0));
        // SAFETY: fixed-size descriptors and arrays are disjoint and live for the experiment.
        unsafe {
            lens_dock_adopt(
                span(&[]),
                span(&[]),
                span(&[]),
                span(&next),
                actors.as_mut_ptr(),
                0.,
                false,
                false,
            );
            for n in 0..WARM + SAMPLES {
                let i = n % N;
                let i = if (n / N) % 2 == 0 { i } else { N - 1 - i };
                let x = slots[i].x + actors[i].motion.offset.value + slots[i].w / 2.;
                input.pointer_x = x + input.left;
                let at = Instant::now();
                input.hover = lens_dock_hit_animated(
                    span(&tiles),
                    span(&slots),
                    span(&order),
                    span(&actors),
                    x,
                    input.pointer_y,
                    2600.,
                    10.,
                    false,
                );
                let frame = std::hint::black_box(lens_dock_frame(
                    &input,
                    &mut d,
                    actors.as_mut_ptr(),
                    tiles.as_mut_ptr(),
                    slots.as_mut_ptr(),
                    1. / 90.,
                ));
                let ns = at.elapsed().as_nanos();
                if n >= WARM {
                    samples.push(ns);
                }
                assert_eq!(input.hover, i);
                assert_eq!(d.label_index, i);
                input.left = frame.left;
            }
        }
        let builds = INDEX_BUILDS.with(|n| n.get());
        assert_eq!(builds, 1);
        samples.sort_unstable();
        println!(
            "synthetic Dock hit + motion + layout, {} icons, {} warmup, {} samples, {} passes, median {} ns, p95 {} ns, inventory builds {} (initial only); excludes native input, rendering, presentation and VSync",
            N,
            WARM,
            SAMPLES,
            SAMPLES / N,
            (samples[SAMPLES / 2 - 1] + samples[SAMPLES / 2]) / 2,
            samples[(95 * SAMPLES).div_ceil(100) - 1],
            builds
        );
    }
}

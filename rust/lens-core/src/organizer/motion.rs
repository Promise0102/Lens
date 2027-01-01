//! Per-window item springs keyed by stable IDs. A pointer move reuses the
//! inventory and both output buffers. A model reorder carries velocity by ID.
use super::{
    ffi::{Text, View},
    view::{Cell, NONE, Point, intersects},
};
use crate::dock::{Rect, Spring, rect};
use std::collections::HashMap;
#[repr(C)]
struct Input {
    collection: Text,
    ids: View<Text>,
    cells: View<Cell>,
    dragged: View<Text>,
    primary: Text,
    viewport: Rect,
    pointer: Point,
    offset: Point,
    count: usize,
    elapsed: f32,
    scale: i32,
    reduced: bool,
    external: bool,
    has_pointer: bool,
    list: bool,
}
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub(super) struct Render {
    pub index: usize,
    pub bounds: Rect,
    pub scale: f32,
    pub lift: f32,
    pub floating: bool,
}
#[repr(C)]
struct Output {
    cells: View<Render>,
    slots: View<Rect>,
    count: usize,
    feedback: f32,
    external: bool,
    active: bool,
}
#[derive(Default)]
struct Pose {
    x: Spring,
    y: Spring,
    w: Spring,
    h: Spring,
    scale: Spring,
    lift: Spring,
    held: bool,
    floating: bool,
}
#[derive(Default)]
struct Actor {
    pose: Option<Pose>,
    fresh: bool,
    visible: bool,
    rank: usize,
}
#[derive(Default)]
struct Motion {
    collection: Vec<u8>,
    positions: HashMap<Vec<u8>, usize>,
    actors: Vec<Actor>,
    cells: Vec<Render>,
    floating: Vec<(usize, Render)>,
    slots: Vec<Rect>,
    external: bool,
    release: Option<Point>,
    count: usize,
    feedback: Spring,
    active: bool,
    #[cfg(test)]
    inventory_changes: usize,
}
impl Input {
    fn center(&self, r: Rect) -> Point {
        let scale = self.scale.clamp(50, 120) as f32 / 100.;
        if self.list {
            Point {
                x: r.x + 9. + 12. * scale,
                y: r.y + r.h / 2.,
            }
        } else {
            Point {
                x: r.x + r.w / 2.,
                y: r.y + 30.5 * scale,
            }
        }
    }
    fn pointer(&self) -> Option<Point> {
        (self.has_pointer
            && self.pointer.x.is_finite()
            && self.pointer.y.is_finite()
            && self.offset.x.is_finite()
            && self.offset.y.is_finite())
        .then_some(self.pointer)
    }
}
fn step(s: &mut Spring, target: f32, dt: f32, reduced: bool, eps: f32) -> bool {
    if !reduced && dt == 0. {
        return (s.value - target).abs() > eps || s.velocity.abs() > eps * 26.;
    }
    s.step(target, dt, 26., 0.78, eps, reduced)
}
impl Motion {
    fn reconcile(&mut self, input: &Input) {
        if self.collection != input.collection.slice() {
            *self = Self::default();
            self.collection.extend_from_slice(input.collection.slice());
        }
        let ids = input.ids.slice();
        if ids.len() != self.actors.len()
            || ids
                .iter()
                .enumerate()
                .any(|(i, id)| self.positions.get(id.slice()) != Some(&i))
        {
            #[cfg(test)]
            {
                self.inventory_changes += 1;
            }
            let mut actors = Vec::with_capacity(ids.len());
            let mut positions = HashMap::with_capacity(ids.len());
            for (index, id) in ids.iter().enumerate() {
                if let Some((key, old)) = self.positions.remove_entry(id.slice()) {
                    actors.push(std::mem::take(&mut self.actors[old]));
                    positions.insert(key, index);
                } else {
                    actors.push(Actor {
                        fresh: true,
                        ..Default::default()
                    });
                    positions.insert(id.slice().to_vec(), index);
                }
            }
            self.positions = positions;
            self.actors = actors;
        }
        for actor in &mut self.actors {
            actor.visible = false;
            actor.rank = NONE;
        }
        for cell in input.cells.slice() {
            if let Some(actor) = self.actors.get_mut(cell.index) {
                actor.visible = true;
            }
        }
    }
    fn group(&mut self, input: &Input) -> usize {
        let mut count = 0;
        let primary = input.primary.slice();
        let dragged = input.dragged.slice();
        let first = dragged.iter().find(|id| id.slice() == primary);
        for id in first.into_iter().chain(dragged.iter()) {
            if let Some(&index) = self.positions.get(id.slice()) {
                let actor = &mut self.actors[index];
                if actor.visible && actor.rank == NONE {
                    actor.rank = count;
                    count += 1;
                }
            }
        }
        count
    }
    fn update(&mut self, input: &Input) -> Output {
        self.reconcile(input);
        let dt = if input.elapsed.is_finite() {
            input.elapsed.clamp(0., 0.05)
        } else {
            0.
        };
        let pointer = input.pointer();
        if input.external && pointer.is_some() {
            self.release = pointer;
        }
        let n = if pointer.is_some() && !input.external {
            self.group(input)
        } else {
            0
        };
        let dragging = n > 0;
        let was_external = self.external;
        let reduced = input.reduced;
        self.cells.clear();
        self.floating.clear();
        self.active = step(
            &mut self.feedback,
            (dragging || input.external) as i32 as f32,
            dt,
            reduced,
            0.001,
        );
        let feedback = self.feedback.value.clamp(0., 1.);
        let fading = self.active || feedback > 0.;
        self.external = input.external || (!dragging && was_external && fading);
        self.count = if dragging {
            n
        } else if input.external {
            input.count
        } else if self.external {
            self.count
        } else {
            0
        };
        if dragging || input.external || was_external || !fading {
            self.slots.clear();
        }
        for cell in input.cells.slice() {
            let Some(actor) = self.actors.get_mut(cell.index) else {
                continue;
            };
            let r = cell.bounds;
            let center = input.center(r);
            let arrival = actor.fresh
                && !reduced
                && (input.external || was_external)
                && intersects(r, input.viewport);
            let item = actor.pose.get_or_insert_with(|| {
                let mut pose = Pose::default();
                pose.x.value = r.x;
                pose.y.value = r.y;
                pose.w.value = r.w;
                pose.h.value = r.h;
                pose.scale.value = 1.;
                if let Some(p) = self.release.filter(|_| arrival) {
                    let (u, v) = if input.list { (8., 10.) } else { (24., 16.) };
                    pose.x.value += (p.x - center.x).clamp(-u, u);
                    pose.y.value += (p.y - center.y).clamp(-v, v);
                    pose.scale.value = 0.9;
                }
                pose
            });
            let influence = if let Some(p) = pointer.filter(|p| {
                !reduced && !dragging && !input.external && input.viewport.inside(p.x, p.y)
            }) {
                let radius = if input.list { 80. } else { 150. };
                let t = (1. - (p.x - center.x).hypot(p.y - center.y) / radius).clamp(0., 1.);
                t * t * (3. - 2. * t)
            } else {
                0.
            };
            let held = actor.rank != NONE;
            let mut moving = false;
            if let Some(p) = pointer.filter(|_| held) {
                self.slots.push(r);
                let depth = actor.rank.min(2) as f32;
                let track = |s: &mut Spring, target: f32| {
                    if !item.held || reduced {
                        s.velocity = 0.;
                    } else if dt > 0. {
                        s.velocity = ((target - s.value) / dt).clamp(-2400., 2400.);
                    }
                    s.value = target;
                };
                track(&mut item.x, p.x - input.offset.x + depth * 8.);
                track(&mut item.y, p.y - input.offset.y + depth * 6.);
                item.w = Spring {
                    value: r.w,
                    velocity: 0.,
                };
                item.h = Spring {
                    value: r.h,
                    velocity: 0.,
                };
                item.floating = actor.rank < 3;
            } else {
                for (s, target) in [
                    (&mut item.x, r.x),
                    (&mut item.y, r.y),
                    (&mut item.w, r.w),
                    (&mut item.h, r.h),
                ] {
                    moving |= step(s, target, dt, reduced, 0.02);
                }
                if !moving {
                    item.floating = false;
                }
            }
            item.held = held;
            moving |= step(
                &mut item.scale,
                if reduced {
                    1.
                } else if held {
                    1.12
                } else {
                    1. + 0.28 * influence
                },
                dt,
                reduced,
                0.0002,
            );
            moving |= step(
                &mut item.lift,
                if reduced {
                    0.
                } else if held {
                    5.
                } else {
                    5. * influence
                },
                dt,
                reduced,
                0.01,
            );
            self.active |= moving;
            let rendered = Render {
                index: cell.index,
                bounds: rect(item.x.value, item.y.value, item.w.value, item.h.value),
                scale: item.scale.value,
                lift: item.lift.value,
                floating: item.floating,
            };
            if item.floating {
                self.floating.push((actor.rank, rendered));
            } else if !held {
                self.cells.push(rendered);
            }
        }
        for actor in &mut self.actors {
            actor.fresh = false;
            if !actor.visible {
                actor.pose = None;
            }
        }
        if dragging {
            self.floating
                .sort_by_key(|(rank, _)| std::cmp::Reverse(*rank));
        }
        self.cells
            .extend(self.floating.iter().map(|(_, cell)| *cell));
        if !self.external {
            self.release = None;
        }
        Output {
            cells: View::new(&self.cells),
            slots: View::new(&self.slots),
            count: self.count,
            feedback,
            external: self.external,
            active: self.active,
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_motion_new() -> *mut Motion {
    Box::into_raw(Box::new(Motion::default()))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_organizer_motion_free(p: *mut Motion) {
    // SAFETY: the native owner releases this allocation once.
    if !p.is_null() {
        unsafe { drop(Box::from_raw(p)) };
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_motion(m: &mut Motion, input: &Input) -> Output {
    m.update(input)
}
const _: () = {
    use std::mem::size_of;
    #[cfg(target_pointer_width = "64")]
    assert!(size_of::<Input>() == 136 && size_of::<Output>() == 48 && size_of::<Render>() == 40);
};

#[cfg(test)]
mod tests {
    use super::super::ffi::bytes;
    use super::*;
    fn sample(ids: &[Text], cells: &[Cell]) -> Input {
        Input {
            collection: bytes("files"),
            ids: View::new(ids),
            cells: View::new(cells),
            dragged: View::new(&[]),
            primary: bytes(""),
            viewport: rect(0., 0., 700., 350.),
            pointer: Point { x: 100., y: 75. },
            offset: Point { x: 5., y: 4. },
            count: 0,
            elapsed: 0.,
            scale: 100,
            reduced: false,
            external: false,
            has_pointer: false,
            list: false,
        }
    }
    #[test]
    fn stable_multidrag_and_reorder_reuse_index_and_settle_after_leave() {
        let mut m = Motion::default();
        let ids = [bytes("a"), bytes("b"), bytes("c"), bytes("d")];
        let cells: [Cell; 4] = std::array::from_fn(|index| Cell {
            index,
            bounds: rect(index as f32 * 60., 45., 44., 88.),
        });
        let mut input = sample(&ids, &cells);
        m.update(&input);
        let held = [ids[0], ids[1], ids[2], ids[3], ids[1]];
        input.dragged = View::new(&held);
        input.primary = ids[2];
        input.has_pointer = true;
        input.elapsed = 0.016;
        let out = m.update(&input);
        assert_eq!(
            (out.count, out.slots.slice().len(), out.cells.slice().len()),
            (4, 4, 3)
        );
        let front = *out.cells.slice().last().unwrap();
        assert_eq!(front.index, 2);
        assert_eq!((front.bounds.x, front.bounds.y), (95., 71.));
        input.pointer.x = 125.;
        for _ in 0..80 {
            m.update(&input);
        }
        assert_eq!(m.inventory_changes, 1);
        let reorder = [ids[2], ids[1], ids[0], ids[3]];
        input = sample(&reorder, &cells);
        let out = m.update(&input);
        assert_eq!(
            out.cells
                .slice()
                .iter()
                .find(|c| c.index == 0)
                .unwrap()
                .bounds
                .x,
            120.
        );
        input.elapsed = 0.016;
        for _ in 0..100 {
            m.update(&input);
        }
        assert!(!m.active && m.slots.is_empty());
        assert_eq!(m.inventory_changes, 2);
        for c in &m.cells {
            assert_eq!(c.bounds, cells[c.index].bounds);
            assert_eq!(c.scale, 1.);
        }
    }
    #[test]
    fn external_arrival_excludes_filtered_ids_and_reduced_motion_stops_immediately() {
        let ids = [bytes("a"), bytes("b"), bytes("new")];
        let cells: [Cell; 3] = std::array::from_fn(|index| Cell {
            index,
            bounds: rect(0., index as f32 * 60., 44., 88.),
        });
        let mut m = Motion::default();
        let mut i = sample(&ids[..2], &cells[..1]);
        m.update(&i);
        i.external = true;
        i.count = 2;
        i.has_pointer = true;
        i.elapsed = 0.016;
        assert!(m.update(&i).external);
        i = sample(&ids, &cells);
        let frame = m.update(&i);
        assert_eq!(frame.cells.slice()[1].scale, 1.);
        assert_eq!(frame.cells.slice()[2].scale, 0.9);
        for elapsed in [-1., f32::NAN, f32::INFINITY] {
            i.elapsed = elapsed;
            assert_eq!(m.update(&i).cells.slice()[2].scale, 0.9);
        }
        i.reduced = true;
        let frame = m.update(&i);
        assert!(!frame.active && !frame.external);
        assert_eq!(frame.cells.slice()[2].scale, 1.);
    }
}

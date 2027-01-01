//! Snap against monitor or neighboring widget edges in physical pixels.
//! Evaluate the two axes together to avoid snapping into another widget.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl Rect {
    fn spans(self, horizontal: bool) -> (f32, f32, f32, f32) {
        if horizontal {
            (self.x, self.w, self.y, self.h)
        } else {
            (self.y, self.h, self.x, self.w)
        }
    }
    fn separation(self, other: Self) -> f32 {
        (self.x - other.x - other.w)
            .max(other.x - self.x - self.w)
            .max(self.y - other.y - other.h)
            .max(other.y - self.y - self.h)
    }
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Limits {
    pub min_w: f32,
    pub min_h: f32,
    pub max_w: f32,
    pub max_h: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Match {
    active: bool,
    origin: f32,
    delta: f32,
    gap: f32,
    center: f32,
    priority: i32,
    edge: u32,
    target: i32,
    remote: u32,
}
impl Default for Match {
    fn default() -> Self {
        Self {
            active: false,
            origin: 0.,
            delta: 0.,
            gap: 0.,
            center: 0.,
            priority: 0,
            edge: 0,
            target: -1,
            remote: 0,
        }
    }
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct State {
    horizontal: Match,
    vertical: Match,
}

impl State {
    /// Window messages specify zero sizing edges when moving a whole widget.
    /// All four sides can snap in that case, while resize keeps the opposite
    /// side fixed. This matches the native ResolveWidgetMove contract.
    #[allow(clippy::too_many_arguments)]
    pub fn place(
        &mut self,
        source: Rect,
        resize_edges: u32,
        targets: &[Rect],
        area: Rect,
        dpi: u32,
        limits: Limits,
        release: bool,
    ) -> Rect {
        let resize = resize_edges != 0;
        Proposal {
            source,
            edges: if resize { resize_edges } else { 15 },
            targets,
            area,
            spacing: lens_widget_spacing(dpi),
            resize,
            limits,
            release,
        }
        .resolve(self)
    }
    /// A proportionally scaled widget may keep only the nearest matched axis.
    pub fn axes(&self) -> [(bool, f32); 2] {
        [self.horizontal, self.vertical].map(|m| (m.active, m.delta))
    }
    pub fn keep_axis(&mut self, horizontal: bool) {
        if horizontal {
            self.vertical = Default::default()
        } else {
            self.horizontal = Default::default()
        }
    }
    pub fn edges(&self) -> u32 {
        let edge = |m: Match| if m.active { m.edge } else { 0 };
        edge(self.horizontal) | edge(self.vertical)
    }
    pub fn neighbors(&self) -> impl Iterator<Item = (usize, u32)> {
        [self.horizontal, self.vertical]
            .into_iter()
            .filter(|m| m.active && m.target >= 0)
            .map(|m| (m.target as usize, m.remote))
    }
}

#[derive(Clone, Copy, Default)]
struct Choice {
    item: Match,
    coordinate: f32,
    held: bool,
}
impl Choice {
    fn score(self) -> (f32, i32, f32, f32, f32, u32) {
        let m = self.item;
        (
            if self.held { -1. } else { m.delta },
            m.priority,
            m.gap,
            m.center,
            self.coordinate,
            m.edge,
        )
    }
    fn cost(self, maximum: f32) -> f32 {
        if !self.item.active {
            maximum + 1.
        } else if self.held {
            -1.
        } else {
            self.item.delta
        }
    }
}

// Eight best distinct guides per axis plus the option to leave it unsnapped.
#[derive(Default)]
struct Choices {
    items: [Choice; 9],
    len: usize,
}
impl Choices {
    fn insert(&mut self, c: Choice) {
        if let Some(i) = self.items[..self.len]
            .iter()
            .position(|v| v.item.edge == c.item.edge && v.coordinate == c.coordinate)
        {
            if c.score() >= self.items[i].score() {
                return;
            }
            self.items.copy_within(i + 1..self.len, i);
            self.len -= 1;
        }
        let slot = self.items[..self.len].partition_point(|v| v.score() < c.score());
        if slot == 8 {
            return;
        }
        self.len = (self.len + 1).min(8);
        self.items.copy_within(slot..self.len - 1, slot + 1);
        self.items[slot] = c;
    }
    fn all(&self) -> &[Choice] {
        &self.items[..=self.len]
    }
}

fn gap(a: f32, b: f32, c: f32, d: f32) -> f32 {
    0f32.max(c - b).max(a - d)
}
fn edge_pair(horizontal: bool) -> (u32, u32) {
    if horizontal { (1, 2) } else { (4, 8) }
}
struct Proposal<'a> {
    source: Rect,
    edges: u32,
    targets: &'a [Rect],
    area: Rect,
    spacing: f32,
    resize: bool,
    limits: Limits,
    release: bool,
}
impl Proposal<'_> {
    fn guides(&self, horizontal: bool, previous: Match) -> Choices {
        let mut choices = Choices::default();
        let (first, second) = edge_pair(horizontal);
        if self.edges & (first | second) == 0 {
            return choices;
        }
        let (origin, length, cross, span) = self.source.spans(horizontal);
        let (low, size, _, _) = self.area.spans(horizontal);
        let high = low + size;
        let (minimum, maximum) = if horizontal {
            (self.limits.min_w, self.limits.max_w)
        } else {
            (self.limits.min_h, self.limits.max_h)
        };
        let unit = self.spacing.max(1.) / 8.;
        let band = if self.release { 24. } else { 10. } * unit;
        let across = self.spacing + if self.release { band } else { 2. * unit };
        let mut consider =
            |at: f32, edge: u32, priority: i32, target: i32, remote: u32, gap: f32, center: f32| {
                if self.edges & edge == 0 {
                    return;
                }
                let trailing = edge == second;
                let distance = (if trailing { origin + length } else { origin } - at).abs();
                let held = !self.release
                    && previous.active
                    && previous.edge == edge
                    && previous.target == target
                    && previous.remote == remote
                    && distance <= 12. * unit;
                if !held && distance > band {
                    return;
                }
                let start = if !trailing {
                    at
                } else if self.resize {
                    origin
                } else {
                    at - length
                };
                let finish = if trailing {
                    at
                } else if self.resize {
                    origin + length
                } else {
                    at + length
                };
                if self.resize && (finish - start < minimum || finish - start > maximum) {
                    return;
                }
                if high > low && (start < origin.min(low) || finish > (origin + length).max(high)) {
                    return;
                }
                choices.insert(Choice {
                    item: Match {
                        active: true,
                        origin: start,
                        delta: distance,
                        gap,
                        center,
                        priority,
                        edge,
                        target,
                        remote,
                    },
                    coordinate: at,
                    held,
                });
            };
        for (i, &target) in self.targets.iter().enumerate() {
            if target.w <= 0. || target.h <= 0. {
                continue;
            }
            if self.area.w > 0. && self.area.h > 0. && self.area.separation(target) >= 0. {
                continue;
            }
            let (begin, width, other, other_span) = target.spans(horizontal);
            let gap = gap(cross, cross + span, other, other + other_span);
            if gap > across {
                continue;
            }
            let center = (cross + span / 2. - other - other_span / 2.).abs();
            let end = begin + width;
            let index = i as i32;
            consider(begin, first, 0, index, first, gap, center);
            consider(end, second, 0, index, second, gap, center);
            consider(end + self.spacing, first, 1, index, second, gap, center);
            consider(begin - self.spacing, second, 1, index, first, gap, center);
        }
        if high > low {
            consider(low, first, 2, -1, 0, 0., 0.);
            consider(high, second, 2, -1, 0, 0., 0.);
        }
        choices
    }
    fn resolve(&self, state: &mut State) -> Rect {
        let xs = self.guides(true, state.horizontal);
        let ys = self.guides(false, state.vertical);
        *state = State::default();
        let mut best = self.source;
        let mut cost = 1e9f32;
        let maximum = (if self.release { 24. } else { 12. }) * self.spacing.max(1.) / 8.;
        for &a in xs.all() {
            for &b in ys.all() {
                if !a.item.active && !b.item.active {
                    continue;
                }
                let dx = a.cost(maximum);
                let dy = b.cost(maximum);
                let rank = dx.min(dy) * (maximum + 4.) + dx.max(dy);
                if rank >= cost {
                    continue;
                }
                let mut next = self.source;
                if a.item.active {
                    if self.resize {
                        next.w = if a.item.edge == 1 {
                            next.x + next.w - a.coordinate
                        } else {
                            a.coordinate - next.x
                        };
                    }
                    next.x = a.item.origin;
                }
                if b.item.active {
                    if self.resize {
                        next.h = if b.item.edge == 4 {
                            next.y + next.h - b.coordinate
                        } else {
                            b.coordinate - next.y
                        };
                    }
                    next.y = b.item.origin;
                }
                let blocked = self.targets.iter().enumerate().any(|(i, &t)| {
                    if t.w <= 0. || t.h <= 0. {
                        return false;
                    }
                    let after = next.separation(t);
                    after < self.spacing
                        && (a.item.target == i as i32
                            || b.item.target == i as i32
                            || after < self.source.separation(t))
                });
                if !blocked {
                    best = next;
                    cost = rank;
                    *state = State {
                        horizontal: a.item,
                        vertical: b.item,
                    };
                }
            }
        }
        best
    }
}

fn detect(source: Rect, edges: u32, targets: &[Rect], spacing: f32, horizontal: bool) -> Match {
    let (first, second) = edge_pair(horizontal);
    let (origin, length, a, b) = source.spans(horizontal);
    let mut best = Match::default();
    let score = |m: Match| (m.delta, m.priority, m.gap, m.center);
    for edge in [first, second] {
        if edges & edge == 0 {
            continue;
        }
        let trailing = edge == second;
        let offset = if trailing { length } else { 0. };
        for (i, t) in targets.iter().enumerate() {
            let (other, width, c, d) = t.spans(horizontal);
            let gap = gap(a, a + b, c, c + d);
            if gap > spacing + 2. {
                continue;
            }
            let aligned = other + if trailing { width } else { 0. };
            let adjacent = if trailing {
                other - spacing
            } else {
                other + width + spacing
            };
            for (at, priority, remote) in [
                (aligned, 0, edge),
                (adjacent, 1, if trailing { first } else { second }),
            ] {
                let item = Match {
                    active: true,
                    origin: at - offset,
                    delta: (origin + offset - at).abs(),
                    gap,
                    center: (a + b / 2. - c - d / 2.).abs(),
                    priority,
                    edge,
                    target: i as i32,
                    remote,
                };
                if item.delta <= 2. && (!best.active || score(item) < score(best)) {
                    best = item;
                }
            }
        }
    }
    best
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_widget_spacing(dpi: u32) -> f32 {
    (8. * (if dpi == 0 { 96 } else { dpi }) as f32 / 96.).round()
}

/// # Safety
/// targets points to count readable, layout-checked rectangles, disjoint from state.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_widget_snap(
    source: Rect,
    edges: u32,
    targets: *const Rect,
    count: usize,
    area: Rect,
    state: &mut State,
    spacing: f32,
    resize: bool,
    limits: Limits,
    release: bool,
) -> Rect {
    // SAFETY: the caller owns the unchanged neighbors for this synchronous operation.
    let targets = if count == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(targets, count) }
    };
    Proposal {
        source,
        edges,
        targets,
        area,
        spacing,
        resize,
        limits,
        release,
    }
    .resolve(state)
}
/// # Safety
/// targets points to count readable, layout-checked rectangles throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_widget_detect(
    source: Rect,
    edges: u32,
    targets: *const Rect,
    count: usize,
    spacing: f32,
) -> State {
    // SAFETY: the caller owns the unchanged neighbors for this synchronous operation.
    let targets = if count == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(targets, count) }
    };
    State {
        horizontal: detect(source, edges, targets, spacing, true),
        vertical: detect(source, edges, targets, spacing, false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn window_move_searches_all_sides_and_preserves_size() {
        let mut state = State::default();
        let area = Rect {
            x: -1920.,
            y: 0.,
            w: 1920.,
            h: 1080.,
        };
        let neighbor = Rect {
            x: -900.,
            y: 120.,
            w: 200.,
            h: 200.,
        };
        let mut source = Rect {
            x: -686.,
            y: 124.,
            w: 180.,
            h: 200.,
        };
        // A 14-pixel cross-axis gap permits horizontal snapping but exceeds
        // the 10-pixel vertical guide band. A 9-pixel gap accepts both.
        for (initial, expected, y) in [
            (-686., -692., 124.),
            (-691., -692., 120.),
            (-1089., -1088., 120.),
        ] {
            source.x = initial;
            let r = state.place(source, 0, &[neighbor], area, 96, Limits::default(), false);
            assert_eq!((r.x, r.y, r.w, r.h), (expected, y, 180., 200.));
            assert_ne!(state.edges() & 3, 0);
            assert!(state.neighbors().any(|(i, e)| i == 0 && e & 3 != 0));
        }
    }
    #[test]
    fn held_edge_survives_until_release_and_resize_respects_minimum() {
        let targets = [Rect {
            x: -900.,
            y: 0.,
            w: 200.,
            h: 200.,
        }];
        let mut p = Proposal {
            source: Rect {
                x: -686.,
                y: 4.,
                w: 180.,
                h: 200.,
            },
            edges: 15,
            targets: &targets,
            area: Rect {
                x: -1920.,
                y: 0.,
                w: 1920.,
                h: 1080.,
            },
            spacing: 8.,
            resize: false,
            limits: Limits::default(),
            release: false,
        };
        let mut state = State::default();
        assert_eq!(p.resolve(&mut state).x, -692.);
        p.source.x = -681.;
        assert_eq!(p.resolve(&mut state).x, -692.);
        p.source.x = -670.;
        assert_eq!(p.resolve(&mut state).x, -670.);
        p.release = true;
        assert_eq!(p.resolve(&mut state).x, -692.);
        p.resize = true;
        p.limits = Limits {
            min_w: 210.,
            max_w: 420.,
            min_h: 100.,
            max_h: 420.,
        };
        assert_eq!(p.resolve(&mut state).w, 180.);
        assert_eq!(lens_widget_spacing(144), 12.);
    }
}

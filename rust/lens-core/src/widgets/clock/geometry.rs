//! Window geometry is physical pixels, profile dimensions are DIPs.
use super::*;
type Point = [i32; 2];
type Bounds = [i32; 4];
const LEFT: u32 = 1;
const RIGHT: u32 = 2;
const TOP: u32 = 4;
const BOTTOM: u32 = 8;
impl Clock {
    pub fn percent(&self, card: bool) -> i32 {
        if self.legacy && (!card || self.width == 0 && self.height == 0) {
            ((self.scale * 8 + 50) / 100) * 10
        } else {
            self.scale
        }
    }
    pub(super) fn base(&self) -> [f32; 2] {
        if self.legacy {
            [320., 152.]
        } else {
            [400., 190.]
        }
    }
    pub fn extent(&self, card: bool) -> [f32; 2] {
        let [w, h] = self.base();
        let scale = self.scale as f32 / 100.;
        if card {
            [self.width, self.height].map(|n| if n != 0 { n as f32 } else { h * scale })
        } else {
            [w * scale, h * scale]
        }
    }
    pub fn pixels(&self, card: bool, dpi: u32) -> Point {
        self.extent(card)
            .map(|n| (n * (dpi as f32 / 96.)).ceil() as i32)
    }
    fn minimum(&self) -> i32 {
        if self.legacy { 50 } else { 40 }
    }
}
pub fn position(
    start: &Bounds,
    edges: u32,
    size: &Point,
    snap: &Bounds,
    aligned: u32,
    out: &mut Point,
) {
    for i in 0..2 {
        let (a, b) = (LEFT << (i * 2), RIGHT << (i * 2));
        out[i] = if aligned & a != 0 {
            snap[i]
        } else if aligned & b != 0 {
            snap[i + 2] - size[i]
        } else if edges & a != 0 {
            start[i + 2] - size[i]
        } else {
            start[i]
        };
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_clock_grip(size: &mut Point, dpi: u32) {
    let grip = (32. * dpi as f32 / 96.).round().max(1.) as i32;
    *size = size.map(|n| n.min(grip));
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_clock_reachable(r: &Bounds, work: &Bounds, grip: &Point) -> bool {
    (0..2).all(|i| r[i + 2].min(work[i + 2]) - r[i].max(work[i]) >= grip[i])
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_clock_recover(pos: &mut Point, size: &Point, work: &Bounds, grip: &Point) {
    for i in 0..2 {
        let g = grip[i].min(work[i + 2] - work[i]);
        pos[i] = pos[i].max(work[i] - size[i] + g).min(work[i + 2] - g);
    }
}
pub fn center(work: &Bounds, size: &Point, out: &mut Point) {
    for i in 0..2 {
        out[i] = work[i] + (work[i + 2] - work[i] - size[i]) / 2;
    }
}
pub fn edges(pt: &Point, size: &Point, radius: f32, dpi: u32) -> u32 {
    let [x, y] = *pt;
    let [w, h] = *size;
    if x < 0 || y < 0 || x >= w || y >= h {
        return 0;
    }
    let edge = |z, length, n, a, b| {
        if z < n {
            a
        } else if z >= length - n {
            b
        } else {
            0
        }
    };
    let n = ((12. + radius * 0.3) * dpi as f32 / 96.).ceil() as i32;
    let horizontal = edge(x, w, n, LEFT, RIGHT);
    let vertical = edge(y, h, n, TOP, BOTTOM);
    if horizontal != 0 && vertical != 0 {
        return horizontal | vertical;
    }
    let n = (8. * dpi as f32 / 96.).round() as i32;
    let h_edge = edge(x, w, n, LEFT, RIGHT);
    if h_edge != 0 {
        h_edge
    } else {
        edge(y, h, n, TOP, BOTTOM)
    }
}
fn dips(px: i32, dpi: u32) -> i32 {
    (px as f64 * 96. / dpi.max(1) as f64).round() as i32
}
pub fn resize(
    card: bool,
    p: &mut Clock,
    start: &Bounds,
    edges: u32,
    origin: &Point,
    pt: &Point,
    dpi: u32,
) -> bool {
    let outward = |i: usize, near, far| {
        let delta = pt[i] - origin[i];
        if edges & near != 0 {
            -delta
        } else if edges & far != 0 {
            delta
        } else {
            0
        }
    };
    let dx = outward(0, LEFT, RIGHT);
    let dy = outward(1, TOP, BOTTOM);
    let moved = dx != 0 || dy != 0;
    if card {
        if moved {
            let [w, h] = p.extent(true);
            p.width = (w.round() as i32 + dips(dx, dpi)).clamp(76, 720);
            p.height = (h.round() as i32 + dips(dy, dpi)).clamp(76, 720);
        }
    } else {
        let w = (start[2] - start[0]).max(1) as f64;
        let h = (start[3] - start[1]).max(1) as f64;
        let (x, y) = (dx as f64, dy as f64);
        let factor = if dx != 0 && dy != 0 {
            1. + (x * w + y * h) / (w * w + h * h)
        } else {
            1. + x / w + y / h
        };
        p.scale =
            ((p.scale as f64 * factor / 10.).round() * 10.).clamp(p.minimum() as f64, 300.) as i32;
    }
    moved
}
pub fn limits(card: bool, p: &Clock, dpi: u32, low: &mut Point, high: &mut Point) {
    for (out, scale, extent) in [(low, p.minimum(), 76), (high, 300, 720)] {
        let mut q = *p;
        if card {
            q.width = extent;
            q.height = extent
        } else {
            q.scale = scale
        }
        *out = q.pixels(card, dpi)
    }
}
pub fn snap(
    card: bool,
    p: &mut Clock,
    dpi: u32,
    bounds: &Bounds,
    horizontal: bool,
    vertical: bool,
    dx: f32,
    dy: f32,
) -> bool {
    let [x, y, r, b] = *bounds;
    if card {
        let [w, h] = p.extent(true);
        p.width = if horizontal {
            dips(r - x, dpi).clamp(76, 720)
        } else {
            w.round() as i32
        };
        p.height = if vertical {
            dips(b - y, dpi).clamp(76, 720)
        } else {
            h.round() as i32
        };
        return false;
    }
    let hor = horizontal && (!vertical || dx <= dy);
    let target = if hor { r - x } else { b - y };
    let error = |q: &Clock| q.pixels(false, dpi)[usize::from(!hor)].abs_diff(target);
    for scale in (p.minimum()..=300).step_by(10) {
        let trial = Clock { scale, ..*p };
        if error(&trial) < error(p) {
            p.scale = scale
        }
    }
    hor
}
pub fn delay(style: i32, second: u16, ms: u16) -> u32 {
    let seconds = if matches!(style, 3..=7 | 9 | 10) {
        1
    } else {
        60 - second.min(59) as u32
    };
    (seconds * 1000).saturating_sub(ms as u32).max(1)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn negative_monitors_and_snap() {
        let work = [-1600, -10, 0, 900];
        let mut p = [120, 330];
        let size = [350, 160];
        let grip = [40, 40];
        lens_clock_recover(&mut p, &size, &work, &grip);
        assert_eq!(p, [-40, 330]);
        assert!(lens_clock_reachable(&[-40, 330, 310, 490], &work, &grip));
        assert_eq!(edges(&[1, 1], &size, 22., 120), LEFT | TOP);
        let mut profile = default_profile(0);
        assert!(resize(
            false,
            &mut profile,
            &[0, 0, 400, 190],
            RIGHT,
            &[0, 0],
            &[80, 0],
            96
        ));
        assert_eq!(profile.scale, 120);
        assert!(snap(
            false,
            &mut profile,
            96,
            &[0, 0, 402, 270],
            true,
            true,
            1.,
            3.
        ));
        assert_eq!(profile.scale, 100);
        assert_eq!(delay(0, 59, 970), 30);
    }
}

//! In-place effects on borrowed top-down ARGB pixels. Damage includes reads as
//! well as writes so a live stroke cannot sample stale toolbar or preview pixels.
use super::*;

#[repr(C)]
#[derive(Clone, Copy)]
struct Surface {
    width: i32,
    height: i32,
    data: *mut u32,
    len: usize,
}
impl Surface {
    fn valid(self) -> bool {
        lens_shot_dimensions(self.width, self.height)
            && self.len == self.width as usize * self.height as usize
            && !self.data.is_null()
    }
    fn bounds(self) -> Rect {
        xywh(0, 0, self.width, self.height)
    }
    fn buffer(&mut self) -> &mut [u32] {
        // SAFETY: validated image, writable and exclusive for the duration of this call.
        unsafe { std::slice::from_raw_parts_mut(self.data, self.len) }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_shot_dimensions(w: i32, h: i32) -> bool {
    w > 0 && h > 0 && w <= 64_000_000 / h
}

#[unsafe(no_mangle)]
extern "C" fn lens_shot_crop_rect(w: i32, h: i32, r: Rect) -> Rect {
    r.intersect(xywh(0, 0, w, h))
}
#[unsafe(no_mangle)]
extern "C" fn lens_shot_crop(src: View<u32>, w: i32, h: i32, r: Rect, mut dest: Surface) -> bool {
    if !dest.valid()
        || !lens_shot_dimensions(w, h)
        || src.len != w as usize * h as usize
        || src.ptr.is_null()
        || r != lens_shot_crop_rect(w, h, r)
        || r.w() != dest.width
        || r.h() != dest.height
    {
        return false;
    }
    let source = src.slice();
    for (i, row) in dest.buffer().chunks_exact_mut(r.w() as usize).enumerate() {
        let start = (r.top as usize + i) * w as usize + r.left as usize;
        row.copy_from_slice(&source[start..start + row.len()]);
    }
    true
}
#[unsafe(no_mangle)]
extern "C" fn lens_shot_dim(mut frame: Surface) -> bool {
    if !frame.valid() {
        return false;
    }
    for p in frame.buffer() {
        let channel = |shift: u32| (((*p >> shift) & 255) * 145 / 255) << shift;
        *p = 0xff000000 | channel(16) | channel(8) | channel(0)
    }
    true
}
#[unsafe(no_mangle)]
extern "C" fn lens_shot_restore(
    mut frame: Surface,
    dim: View<u32>,
    composed: View<u32>,
    dirty: Rect,
    selection: Rect,
) -> bool {
    if !frame.valid()
        || dim.slice().len() != frame.len
        || composed.slice().len() != frame.len
        || dirty.empty()
        || dirty != dirty.intersect(frame.bounds())
    {
        return false;
    }
    let w = frame.width as usize;
    let pixels = frame.buffer();
    let overlap = dirty.intersect(selection);
    for y in dirty.top..dirty.bottom {
        let row = y as usize * w;
        let range = row + dirty.left as usize..row + dirty.right as usize;
        pixels[range.clone()].copy_from_slice(&dim.slice()[range]);
        if (overlap.top..overlap.bottom).contains(&y) {
            let range = row + overlap.left as usize..row + overlap.right as usize;
            pixels[range.clone()].copy_from_slice(&composed.slice()[range]);
        }
    }
    true
}
fn expand(r: Rect, amount: f64, clip: Rect) -> Rect {
    rect(
        (r.left as f64 - amount).floor() as i32,
        (r.top as f64 - amount).floor() as i32,
        (r.right as f64 + amount).ceil() as i32,
        (r.bottom as f64 + amount).ceil() as i32,
    )
    .intersect(clip)
}
fn envelope(p: &[Point]) -> Rect {
    let mut r = normalize(p[0], p[p.len() - 1]);
    for &pt in p {
        r.left = r.left.min(pt.x);
        r.top = r.top.min(pt.y);
        r.right = r.right.max(pt.x);
        r.bottom = r.bottom.max(pt.y)
    }
    r
}
fn block(s: Style) -> i32 {
    s.width.saturating_mul(3).max(6)
}
fn radius(s: Style) -> i32 {
    s.width.saturating_mul(2).clamp(3, 40)
}
fn brush(a: Mark, clip: Rect) -> Rect {
    expand(
        envelope(a.points.slice()),
        a.style.radius() as f64 + 1.,
        clip,
    )
}
fn grid(r: Rect, b: Rect, k: i32) -> Rect {
    if r.empty() {
        return EMPTY;
    }
    let low = |v: i32, o: i32| (o as i64 + (v as i64 - o as i64) / k as i64 * k as i64) as i32;
    let high = |v: i32, o: i32, e: i32| {
        (o as i64 + ((v as i64 - o as i64) + k as i64 - 1) / k as i64 * k as i64).min(e as i64)
            as i32
    };
    rect(
        low(r.left, b.left),
        low(r.top, b.top),
        high(r.right, b.left, b.right),
        high(r.bottom, b.top, b.bottom),
    )
}
#[unsafe(no_mangle)]
pub(super) extern "C" fn lens_shot_damage(a: Mark, clip: Rect, text_w: f32, text_h: f32) -> Rect {
    let p = a.points.slice();
    if p.is_empty() || clip.empty() {
        return EMPTY;
    }
    let s = a.style;
    let r = normalize(p[0], p[p.len() - 1]);
    match s.tool {
        ERASER => brush(a, clip),
        MOSAIC if s.variant < 2 => r.intersect(clip),
        MOSAIC => {
            let r = brush(a, clip);
            if r.empty() {
                EMPTY
            } else if s.variant == 3 {
                expand(r, radius(s) as f64, clip)
            } else {
                grid(r, clip, block(s))
            }
        }
        TEXT => {
            if a.text.len == 0 {
                return EMPTY;
            }
            if text_h <= 0. {
                return clip;
            }
            let m = 3_f64.max(s.font() * 0.5);
            let (x, y) = (p[0].x as f32, p[0].y as f32);
            rect(
                (x as f64 - m).floor() as i32,
                (y as f64 - m).floor() as i32,
                ((x + text_w) as f64 + m).ceil() as i32,
                ((y + text_h) as f64 + m).ceil() as i32,
            )
            .intersect(clip)
        }
        SHAPE | ARROW | PEN | MARKER => {
            let mut m = s.width.max(1) as f64 * if s.tool == MARKER { 2.5 } else { 0.5 } + 3.;
            if s.tool == ARROW && s.variant != 1 {
                m = m.max(s.head() + 3.)
            }
            expand(
                if matches!(s.tool, PEN | MARKER) {
                    envelope(p)
                } else {
                    r
                },
                m,
                clip,
            )
        }
        _ => EMPTY,
    }
}

// Scan-convert the two end disks and the segment's oriented rectangle. A mask
// takes the union first so crossing or retracing a path never doubles its effect.
fn capsule(mask: &mut [u8], r: Rect, a: Point, b: Point, rad: f64) {
    let (dx, dy) = (b.x as f64 - a.x as f64, b.y as f64 - a.y as f64);
    let length = dx.hypot(dy);
    let (nx, ny) = if length > 0. {
        (-dy / length * rad, dx / length * rad)
    } else {
        (0., 0.)
    };
    let xs = [
        a.x as f64 + nx,
        b.x as f64 + nx,
        b.x as f64 - nx,
        a.x as f64 - nx,
    ];
    let ys = [
        a.y as f64 + ny,
        b.y as f64 + ny,
        b.y as f64 - ny,
        a.y as f64 - ny,
    ];
    let top = r.top.max((a.y.min(b.y) as f64 - rad).ceil() as i32);
    let end = r
        .bottom
        .min(((a.y.max(b.y) as f64 + rad).floor() as i32).saturating_add(1));
    for y in top..end {
        let (mut left, mut right) = (f64::INFINITY, f64::NEG_INFINITY);
        let mut include = |x: f64| {
            left = left.min(x);
            right = right.max(x)
        };
        for c in [a, b] {
            let dy = y as f64 - c.y as f64;
            if dy.abs() <= rad {
                let d = (rad * rad - dy * dy).max(0.).sqrt();
                include(c.x as f64 - d);
                include(c.x as f64 + d)
            }
        }
        for i in 0..4 {
            let j = (i + 1) % 4;
            let row = y as f64;
            if length == 0. || row < ys[i].min(ys[j]) || row > ys[i].max(ys[j]) {
                continue;
            }
            if ys[i] == ys[j] {
                include(xs[i]);
                include(xs[j])
            } else {
                include(xs[i] + (row - ys[i]) * (xs[j] - xs[i]) / (ys[j] - ys[i]))
            }
        }
        if left > right || left > (r.right - 1) as f64 || right < r.left as f64 {
            continue;
        }
        let l = r.left.max((left - 1e-7).ceil() as i32);
        let h = (r.right - 1).min((right + 1e-7).floor() as i32);
        let row = (y - r.top) as usize * r.w() as usize;
        if l <= h {
            mask[row + (l - r.left) as usize..=row + (h - r.left) as usize].fill(1)
        }
    }
}
struct Coverage {
    r: Rect,
    mask: Vec<u8>,
}
impl Coverage {
    fn at(&self, x: i32, y: i32) -> bool {
        self.mask.is_empty()
            || self.mask[((y - self.r.top) * self.r.w() + x - self.r.left) as usize] != 0
    }
    fn brush(a: Mark, r: Rect) -> Option<Self> {
        let p = a.points.slice();
        let len = r.w() as usize * r.h() as usize;
        let mut mask = Vec::new();
        mask.try_reserve_exact(len).ok()?;
        mask.resize(len, 0);
        for i in 0..p.len().saturating_sub(1).max(1) {
            capsule(
                &mut mask,
                r,
                p[i],
                p[(i + 1).min(p.len() - 1)],
                a.style.radius() as f64,
            )
        }
        Some(Self { r, mask })
    }
}
#[derive(Clone, Copy, Default)]
struct Sum(u64, u64, u64);
impl Sum {
    fn add(&mut self, c: u32) {
        self.0 += ((c >> 16) & 255) as u64;
        self.1 += ((c >> 8) & 255) as u64;
        self.2 += (c & 255) as u64
    }
    fn sub(&mut self, c: u32) {
        self.0 -= ((c >> 16) & 255) as u64;
        self.1 -= ((c >> 8) & 255) as u64;
        self.2 -= (c & 255) as u64
    }
    fn mean(self, n: i32) -> u32 {
        let n = n as u64;
        0xff000000 | ((self.0 / n) << 16 | (self.1 / n) << 8 | (self.2 / n)) as u32
    }
}
fn mosaic(px: &mut [u32], stride: i32, c: &Coverage, domain: Rect, k: i32) {
    let g = grid(c.r, domain, k);
    for y in (g.top..g.bottom).step_by(k as usize) {
        for x in (g.left..g.right).step_by(k as usize) {
            let block = rect(
                x,
                y,
                x.saturating_add(k).min(g.right),
                y.saturating_add(k).min(g.bottom),
            );
            let target = block.intersect(c.r);
            if !c.mask.is_empty()
                && !(target.top..target.bottom)
                    .any(|j| (target.left..target.right).any(|i| c.at(i, j)))
            {
                continue;
            }
            let mut sum = Sum::default();
            for j in y..block.bottom {
                for i in x..block.right {
                    sum.add(px[(j * stride + i) as usize])
                }
            }
            let color = sum.mean(block.w() * block.h());
            for j in target.top..target.bottom {
                for i in target.left..target.right {
                    if c.at(i, j) {
                        px[(j * stride + i) as usize] = color
                    }
                }
            }
        }
    }
}
// A ring of horizontal averages lets the vertical pass update in place without
// ever reading overwritten pixels. Both passes round down independently.
fn blur(px: &mut [u32], stride: i32, c: &Coverage, b: Rect, rad: i32) -> bool {
    let r = c.r;
    let w = r.w() as usize;
    let rows = 2 * rad + 1;
    let mut horizontal = Vec::<u32>::new();
    let mut sums = Vec::new();
    let len = w * (rows.min(b.h()) as usize);
    if horizontal.try_reserve_exact(len).is_err() || sums.try_reserve_exact(w).is_err() {
        return false;
    }
    horizontal.resize(len, 0);
    sums.resize(w, Sum::default());
    let mut low = (r.top - rad).max(b.top);
    let mut high = low;
    for y in r.top..r.bottom {
        while low < (y - rad).max(b.top) {
            let start = ((low - b.top) % rows) as usize * w;
            for (i, sum) in sums.iter_mut().enumerate() {
                sum.sub(horizontal[start + i])
            }
            low += 1;
        }
        while high < (y + rad + 1).min(b.bottom) {
            let start = ((high - b.top) % rows) as usize * w;
            let mut sum = Sum::default();
            let mut l = (r.left - rad).max(b.left);
            let mut h = l;
            for (i, s) in sums.iter_mut().enumerate() {
                let x = r.left + i as i32;
                while h < (x + rad + 1).min(b.right) {
                    sum.add(px[(high * stride + h) as usize]);
                    h += 1
                }
                while l < (x - rad).max(b.left) {
                    sum.sub(px[(high * stride + l) as usize]);
                    l += 1
                }
                let avg = sum.mean(h - l);
                horizontal[start + i] = avg;
                s.add(avg);
            }
            high += 1;
        }
        for (i, s) in sums.iter().enumerate() {
            let x = r.left + i as i32;
            if c.at(x, y) {
                px[(y * stride + x) as usize] = s.mean(high - low)
            }
        }
    }
    true
}

#[unsafe(no_mangle)]
extern "C" fn lens_shot_filter(mut dst: Surface, original: View<u32>, a: Mark, clip: Rect) -> bool {
    if !dst.valid() {
        return false;
    }
    let p = a.points.slice();
    let clip = clip.intersect(dst.bounds());
    if p.is_empty() || clip.empty() {
        return true;
    }
    let s = a.style;
    let masked = s.tool == ERASER || s.variant >= 2;
    let r = if masked {
        brush(a, clip)
    } else {
        normalize(p[0], p[p.len() - 1]).intersect(clip)
    };
    if r.empty() {
        return true;
    }
    let c = if masked {
        let Some(mask) = Coverage::brush(a, r) else {
            return false;
        };
        mask
    } else {
        Coverage { r, mask: vec![] }
    };
    let w = dst.width;
    let px = dst.buffer();
    if s.tool == ERASER {
        let src = original.slice();
        if src.len() != px.len() {
            return false;
        }
        for y in r.top..r.bottom {
            for x in r.left..r.right {
                if c.at(x, y) {
                    let i = (y * w + x) as usize;
                    px[i] = src[i]
                }
            }
        }
    } else {
        let domain = if masked { clip } else { r };
        if matches!(s.variant, 1 | 3) {
            return blur(px, w, &c, domain, radius(s));
        }
        mosaic(px, w, &c, domain, block(s))
    }
    true
}

#[unsafe(no_mangle)]
extern "C" fn lens_shot_outline(mut dest: Surface, mask: View<u32>, size: f32, color: u32) -> bool {
    if !dest.valid() || mask.slice().len() != dest.len {
        return false;
    }
    let (w, h) = (dest.width, dest.height);
    let stroke = dest.buffer();
    let radius = (size / 48.).max(0.5);
    let offsets: [(f32, f32); 8] = std::array::from_fn(|i| {
        let t = i as f64 * std::f64::consts::FRAC_PI_4;
        (radius * t.cos() as f32, radius * t.sin() as f32)
    });
    let at = |x: i32, y: i32| {
        if (0..w).contains(&x) && (0..h).contains(&y) {
            (mask.slice()[(y * w + x) as usize] >> 24) as f32
        } else {
            0.
        }
    };
    let sample = |x: f32, y: f32| {
        let (l, t) = (x.floor() as i32, y.floor() as i32);
        let (u, v) = (x - l as f32, y - t as f32);
        at(l, t) * (1. - u) * (1. - v)
            + at(l + 1, t) * u * (1. - v)
            + at(l, t + 1) * (1. - u) * v
            + at(l + 1, t + 1) * u * v
    };
    for y in 0..h {
        for x in 0..w {
            let mut lo = at(x, y);
            let mut hi = lo;
            for (dx, dy) in offsets {
                let a = sample(x as f32 + dx, y as f32 + dy);
                lo = lo.min(a);
                hi = hi.max(a)
            }
            let alpha = (hi - lo).round().clamp(0., 255.) as u32;
            let channel = |shift: u32| (((color >> shift) & 255) * alpha / 255) << shift;
            stroke[(y * w + x) as usize] = (alpha << 24) | channel(16) | channel(8) | channel(0)
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn surface(data: &mut [u32], width: i32, height: i32) -> Surface {
        Surface {
            width,
            height,
            data: data.as_mut_ptr(),
            len: data.len(),
        }
    }

    #[test]
    fn restore_preserves_undamaged_rows_and_unselected_dimming() {
        let mut dim = [0xffff_ffff; 20];
        assert!(lens_shot_dim(surface(&mut dim, 5, 4)));
        assert!(dim.iter().all(|&c| c == 0xff91_9191));
        let base = [0xff00_00ff; 20];
        let mut frame = [0; 20];
        let dirty = rect(1, 1, 5, 3);
        let selection = rect(2, 0, 4, 4);
        assert!(lens_shot_restore(
            surface(&mut frame, 5, 4),
            dim.as_slice().into(),
            base.as_slice().into(),
            dirty,
            selection
        ));
        for y in 0..4 {
            for x in 0..5 {
                let expected = if !dirty.contains(pt(x, y)) {
                    0
                } else if selection.contains(pt(x, y)) {
                    base[0]
                } else {
                    dim[0]
                };
                assert_eq!(frame[(5 * y + x) as usize], expected);
            }
        }
        assert!(!lens_shot_dim(surface(&mut frame, 4, 4)));
        assert!(!lens_shot_dimensions(i32::MAX, i32::MAX));
    }

    #[test]
    fn retracing_a_brush_does_not_double_the_filter() {
        let clip = rect(3, 2, 18, 15);
        let base: Vec<_> = (0..320).map(|i| 0xff00_0000 | (i * 37 % 256)).collect();
        let mut a = Annotation::default();
        a.style.tool = MOSAIC;
        a.style.width = 3;
        a.style.brush = 6;
        for v in [2, 3] {
            a.style.variant = v;
            a.points = vec![pt(4, 5), pt(14, 9)];
            let mut first = base.clone();
            assert!(lens_shot_filter(
                surface(&mut first, 20, 16),
                (&[][..]).into(),
                a.view(),
                clip
            ));
            assert_ne!(first, base);
            a.points.extend([pt(4, 5), pt(14, 9)]);
            let mut second = base.clone();
            assert!(lens_shot_filter(
                surface(&mut second, 20, 16),
                (&[][..]).into(),
                a.view(),
                clip
            ));
            assert_eq!(first, second);
            let damage = lens_shot_damage(a.view(), clip, 0., 0.);
            for (i, (&new, &original)) in first.iter().zip(&base).enumerate() {
                if new != original {
                    assert!(damage.contains(pt(i as i32 % 20, i as i32 / 20)))
                }
            }
            let mut eraser = a.clone();
            eraser.style.tool = ERASER;
            assert!(lens_shot_filter(
                surface(&mut second, 20, 16),
                base.as_slice().into(),
                eraser.view(),
                clip
            ));
            assert_eq!(second, base);
        }
    }
}

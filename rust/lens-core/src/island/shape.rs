//! Antialiased capsule-to-attached outline. The cache stores sparse geometry
//! and coverage only. It never owns a pixel or retains notification content.
use std::slice;

#[repr(C)]
#[derive(Clone, Copy, PartialEq)]
pub struct Shape {
    stride: u32,
    rows: u32,
    width: f32,
    height: f32,
    radius: f32,
    mix: f32,
    scale: f32,
}

struct Outline {
    key: Shape,
    shoulder: f32,
    lower: f32,
    band: u32,
    separate: bool,
}
impl Shape {
    fn valid(self, count: usize) -> bool {
        count != 0
            && count <= 16_777_216
            && self.stride as usize * self.rows as usize == count
            && [self.width, self.height, self.radius, self.mix, self.scale]
                .into_iter()
                .all(f32::is_finite)
            && self.width > 0.
            && self.height > 0.
            && self.width <= 8192.
            && self.height <= 8192.
            && self.radius >= 0.
            && self.scale > 0.
    }
}
impl Outline {
    fn new(mut key: Shape) -> Self {
        key.mix = key.mix.clamp(0., 1.);
        let h = key.height / key.scale;
        let shoulder = 10_f32.min(h * 0.25);
        let lower = 28_f32.min(h * 0.25);
        let reach = (shoulder + lower) * key.scale;
        let band = (key.radius.max(reach) + 2.)
            .ceil()
            .min(key.width.ceil())
            .min(key.stride as f32) as u32;
        let separate = key.width >= (2 * band + 4) as f32
            && key.height >= 4.
            && key.radius <= key.width.min(key.height) * 0.5
            && (0.5..=4.).contains(&key.scale)
            && key.stride >= key.width.ceil() as u32
            && key.rows >= key.height.ceil() as u32;
        Self {
            key,
            shoulder: shoulder * key.scale,
            lower: lower * key.scale,
            band,
            separate,
        }
    }
    #[inline]
    fn attached(&self, x: f32, y: f32) -> f32 {
        let (w, h, s, r) = (self.key.width, self.key.height, self.shoulder, self.lower);
        let bounds = (-x).max(x - w).max(-y).max(y - h);
        if y < s {
            if x < s {
                return bounds.max(s - x.hypot(y - s));
            }
            if x > w - s {
                return bounds.max(s - (x - w).hypot(y - s));
            }
            return bounds;
        }
        if y > h - r {
            if x < s + r {
                return bounds.max((x - s - r).hypot(y - h + r) - r);
            }
            if x > w - s - r {
                return bounds.max((x - w + s + r).hypot(y - h + r) - r);
            }
        }
        bounds.max(s - x).max(x - w + s)
    }
    #[inline]
    fn distance(&self, x: f32, y: f32) -> f32 {
        let k = self.key;
        let qx = (x - k.width * 0.5).abs() - k.width * 0.5 + k.radius;
        let qy = (y - k.height * 0.5).abs() - k.height * 0.5 + k.radius;
        let capsule = qx.max(qy).min(0.) + qx.max(0.).hypot(qy.max(0.)) - k.radius;
        capsule + (self.attached(x, y) - capsule) * k.mix
    }
    fn center(&self, x: u32, y: u32) -> f32 {
        self.distance(x as f32 + 0.5, y as f32 + 0.5)
    }
    fn coverage(&self, x: u32, y: u32) -> u8 {
        let center = self.center(x, y);
        if center <= -0.708 {
            return 64;
        }
        if center >= 0.708 {
            return 0;
        }
        let mut count = 0;
        for sy in 0..8 {
            for sx in 0..8 {
                count += u8::from(
                    self.distance(
                        x as f32 + (sx as f32 + 0.5) / 8.,
                        y as f32 + (sy as f32 + 0.5) / 8.,
                    ) <= 0.,
                );
            }
        }
        count
    }
    fn scan(&self, entries: &mut Vec<Entry>, y: u32, first: u32, mut end: u32, right: bool) {
        let record = |entries: &mut Vec<Entry>, x: u32, coverage: u8| {
            if coverage < 64 {
                entries.push(Entry {
                    index: y * self.key.stride + x,
                    coverage,
                });
            }
        };
        if self.separate && right && end > first && (end - 1) as f32 + 0.5 > self.key.width {
            end -= 1;
            record(entries, end, self.coverage(end, y));
        }
        let count = end - first;
        let x_at = |offset: u32| {
            if right {
                end - 1 - offset
            } else {
                first + offset
            }
        };
        let distance = |offset: u32| self.center(x_at(offset), y);
        // The signed distances are monotone on each half when the corner
        // reaches do not overlap. Leave clipped and narrow cases on the full
        // scan, and supersample conservatively around each boundary.
        if self.separate && count >= 12 && distance(0) >= distance(count - 1) {
            let boundary = |threshold: f32| {
                let (mut lo, mut hi) = (0, count);
                while lo < hi {
                    let mid = lo + (hi - lo) / 2;
                    if distance(mid) > threshold {
                        lo = mid + 1;
                    } else {
                        hi = mid;
                    }
                }
                lo
            };
            let outside = boundary(2.);
            let inside = boundary(-2.);
            if outside <= inside
                && (outside == 0 || distance(outside - 1) >= 2.)
                && (inside == count || distance(inside) <= -2.)
            {
                let start = outside.saturating_sub(1);
                for i in 0..start {
                    record(entries, x_at(i), 0);
                }
                for i in start..(inside + 1).min(count) {
                    let x = x_at(i);
                    record(entries, x, self.coverage(x, y));
                }
                return;
            }
        }
        for x in first..end {
            record(entries, x, self.coverage(x, y));
        }
    }
    fn build(&self, entries: &mut Vec<Entry>) {
        let k = self.key;
        entries.clear();
        if k.mix <= 0. {
            return;
        }
        let w = k.stride.min(k.width.ceil() as u32);
        let h = k.rows.min(k.height.ceil() as u32);
        let right = (k.width.floor() - self.band as f32).clamp(self.band as f32, w as f32) as u32;
        for y in 0..h {
            self.scan(entries, y, 0, self.band, false);
            // Only the final partial row can intersect the straight center.
            if self.band < right && y as f32 + 0.9375 > k.height {
                let coverage = self.coverage(self.band, y);
                if coverage < 64 {
                    for x in self.band..right {
                        entries.push(Entry {
                            index: y * k.stride + x,
                            coverage,
                        });
                    }
                }
            }
            self.scan(entries, y, right, w, true);
        }
    }
}

struct Entry {
    index: u32,
    coverage: u8,
}

#[derive(Default)]
pub struct Mask {
    key: Option<Shape>,
    entries: Vec<Entry>,
    generation: u64,
}
#[repr(C)]
pub struct Stats {
    generation: u64,
    entries: usize,
    capacity: usize,
}

impl Mask {
    pub fn apply_preview(
        &mut self,
        pixels: &mut [u32],
        width: u32,
        height: u32,
        radius: f32,
        mix: f32,
        scale: f32,
    ) -> bool {
        let shape = Shape {
            stride: width,
            rows: height,
            width: width as f32,
            height: height as f32,
            radius,
            mix,
            scale,
        };
        if !shape.valid(pixels.len()) {
            return false;
        }
        self.apply(pixels, shape);
        true
    }
    fn apply(&mut self, pixels: &mut [u32], key: Shape) {
        if self.key != Some(key) {
            Outline::new(key).build(&mut self.entries);
            self.key = Some(key);
            self.generation = self.generation.wrapping_add(1);
        }
        for entry in &self.entries {
            let pixel = &mut pixels[entry.index as usize];
            if *pixel == 0 {
                continue;
            }
            if entry.coverage == 0 {
                *pixel = 0;
                continue;
            }
            let coverage = u32::from(entry.coverage);
            let channels = pixel
                .to_le_bytes()
                .map(|x| ((u32::from(x) * coverage + 32) / 64) as u8);
            *pixel = u32::from_le_bytes(channels);
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_island_mask_new() -> *mut Mask {
    Box::into_raw(Box::new(Mask::default()))
}
/// # Safety
/// The original UI-thread owner releases this handle exactly once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_island_mask_drop(mask: *mut Mask) {
    if !mask.is_null() {
        drop(unsafe { Box::from_raw(mask) });
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_mask_reset(mask: &mut Mask) {
    mask.entries = Vec::new();
    mask.key = None;
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_mask_stats(mask: &Mask) -> Stats {
    Stats {
        generation: mask.generation,
        entries: mask.entries.len(),
        capacity: mask.entries.capacity(),
    }
}
/// # Safety
/// The host borrows the bitmap exclusively for this call. It contains count
/// initialized premultiplied BGRA pixels, separate from the cache itself.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_island_mask_apply(
    mask: &mut Mask,
    pixels: *mut u32,
    count: usize,
    key: Shape,
) -> bool {
    if pixels.is_null() || !key.valid(count) {
        return false;
    }
    mask.apply(unsafe { slice::from_raw_parts_mut(pixels, count) }, key);
    true
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_distance(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    radius: f32,
    mix: f32,
) -> f32 {
    Outline::new(Shape {
        stride: 0,
        rows: 0,
        width,
        height,
        radius,
        mix,
        scale: 1.,
    })
    .distance(x, y)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mask_reuses_geometry_and_never_reuses_pixels() {
        let mut mask = Mask::default();
        let key = Shape {
            stride: 122,
            rows: 34,
            width: 120.375,
            height: 32.5,
            radius: 15.,
            mix: 1.,
            scale: 1.,
        };
        let mut pixels = vec![0xffffffff; 122 * 34];
        mask.apply(&mut pixels, key);
        assert_eq!(pixels[60], 0xffffffff);
        assert_eq!(pixels[122 * 32 + 60], 0x80808080);
        assert_eq!(pixels[122 * 25], 0);
        pixels.fill(0);
        mask.apply(&mut pixels, key);
        assert!(pixels.iter().all(|&p| p == 0));
        assert_eq!(mask.generation, 1);
        lens_island_mask_reset(&mut mask);
        assert_eq!(mask.entries.capacity(), 0);
        assert!(
            !Shape {
                mix: f32::NAN,
                ..key
            }
            .valid(pixels.len())
        );
    }
}

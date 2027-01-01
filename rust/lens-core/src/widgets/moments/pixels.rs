//! Premultiplied BGRA geometry and media-time scheduling.
#[unsafe(no_mangle)]
extern "C" fn lens_moments_photo(w: u32, h: u32, sw: &mut u32, sh: &mut u32) -> bool {
    let longer = w.max(h);
    if longer <= 2560 {
        return false;
    }
    let scale = |n: u32| ((n as f64 * 2560. / longer as f64).round() as u32).max(1);
    *sw = scale(w);
    *sh = scale(h);
    true
}
#[unsafe(no_mangle)]
extern "C" fn lens_moments_crop(sw: u32, sh: u32, w: u32, h: u32, out: &mut [i32; 4]) {
    let k = (w as f64 / sw as f64).max(h as f64 / sh as f64);
    let width = (w as f64 / k).round().max(1.).min(sw as f64) as i32;
    let height = (h as f64 / k).round().max(1.).min(sh as f64) as i32;
    *out = [
        (sw as i32 - width) / 2,
        (sh as i32 - height) / 2,
        width,
        height,
    ]
}
#[unsafe(no_mangle)]
extern "C" fn lens_moments_cover(
    source: *const u8,
    sw: i32,
    sh: i32,
    stride: i32,
    turn: i32,
    w: u32,
    h: u32,
    pixels: *mut u32,
) -> bool {
    if sw <= 0
        || sh <= 0
        || w == 0
        || h == 0
        || source.is_null()
        || pixels.is_null()
        || (stride.unsigned_abs() as u64) < sw as u64 * 4
    {
        return false;
    }
    let (uw, uh) = if matches!(turn, 90 | 270) {
        (sh, sw)
    } else {
        (sw, sh)
    };
    let step = 1. / (w as f32 / uw as f32).max(h as f32 / uh as f32);
    let (left, top) = (
        (uw as f32 - w as f32 * step) / 2.,
        (uh as f32 - h as f32 * step) / 2.,
    );
    let grid = (step.ceil() as u32).clamp(1, 4);
    let at = |x: i32, y: i32| {
        let (x, y) = (x.clamp(0, uw - 1), y.clamp(0, uh - 1));
        let (x, y) = match turn {
            90 => (y, sh - 1 - x),
            180 => (sw - 1 - x, sh - 1 - y),
            270 => (sw - 1 - y, x),
            _ => (x, y),
        };
        // SAFETY: scan points at the first row of a locked frame with sw*4
        // bytes per row and possibly negative stride. Both indices are clamped.
        let [b, g, r, _] = unsafe {
            source
                .offset(y as isize * stride as isize + x as isize * 4)
                .cast::<[u8; 4]>()
                .read()
        };
        [b as f32, g as f32, r as f32]
    };
    // SAFETY: C++ sized the separate destination bitmap to width*height.
    let out = unsafe { std::slice::from_raw_parts_mut(pixels, w as usize * h as usize) };
    for (i, pixel) in out.iter_mut().enumerate() {
        let (column, row) = ((i % w as usize) as f32, (i / w as usize) as f32);
        let mut color = [0.; 3];
        if grid == 1 {
            let x = left + (column + 0.5) * step - 0.5;
            let y = top + (row + 0.5) * step - 0.5;
            let (ix, iy) = (x.floor() as i32, y.floor() as i32);
            let (dx, dy) = (x - ix as f32, y - iy as f32);
            for (x, y, weight) in [
                (ix, iy, (1. - dx) * (1. - dy)),
                (ix + 1, iy, dx * (1. - dy)),
                (ix, iy + 1, (1. - dx) * dy),
                (ix + 1, iy + 1, dx * dy),
            ] {
                for (n, v) in color.iter_mut().zip(at(x, y)) {
                    *n += v * weight
                }
            }
        } else {
            for j in 0..grid {
                for i in 0..grid {
                    let x = left + (column + (i as f32 + 0.5) / grid as f32) * step;
                    let y = top + (row + (j as f32 + 0.5) / grid as f32) * step;
                    for (n, v) in color.iter_mut().zip(at(x as i32, y as i32)) {
                        *n += v
                    }
                }
            }
            for n in &mut color {
                *n /= (grid * grid) as f32
            }
        }
        let [b, g, r] = color.map(|n| (n + 0.5) as u8);
        *pixel = u32::from_le_bytes([b, g, r, 255])
    }
    true
}
#[unsafe(no_mangle)]
extern "C" fn lens_moments_round(pixels: *mut u32, n: usize, w: usize, h: usize, r: f32) {
    let r = r.min(w.min(h) as f32 / 2.);
    if r < 0.5 || w.checked_mul(h) != Some(n) || pixels.is_null() {
        return;
    }
    // SAFETY: all n pixels belong to the host bitmap, exclusively for this call.
    let out = unsafe { std::slice::from_raw_parts_mut(pixels, n) };
    for y in 0..r.ceil() as usize {
        for x in 0..r.ceil() as usize {
            let dx = r - x as f32 - 0.5;
            let dy = r - y as f32 - 0.5;
            let a = (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0., 1.);
            if a >= 1. {
                continue;
            }
            for yy in [y, h - 1 - y] {
                for xx in [x, w - 1 - x] {
                    let px = &mut out[yy * w + xx];
                    *px = u32::from_le_bytes(px.to_le_bytes().map(|v| (v as f32 * a + 0.5) as u8))
                }
            }
        }
    }
}
// Media Foundation timestamps are in 100 ns units. Skip closely spaced
// frames and re-anchor after falling behind to avoid catch-up bursts.
#[unsafe(no_mangle)]
extern "C" fn lens_moments_delay(
    first: i64,
    shown: i64,
    time: i64,
    elapsed: i64,
    shift: &mut i64,
) -> i64 {
    if shown >= 0 && time.saturating_sub(shown) < 300000 {
        return -1;
    }
    let wait = time
        .saturating_sub(first)
        .saturating_mul(100)
        .saturating_sub(elapsed);
    *shift = if wait < -250_000_000 {
        wait.saturating_neg()
    } else {
        0
    };
    wait.max(0)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rotated_synthetic_pixels_and_late_frame() {
        let src = [0u8, 0, 255, 0, 255, 0, 0, 0];
        let mut pixels = [0; 2];
        assert!(lens_moments_cover(
            src.as_ptr(),
            2,
            1,
            8,
            90,
            1,
            2,
            pixels.as_mut_ptr()
        ));
        assert_eq!(pixels, [0xffff0000, 0xff0000ff]);
        let mut shift = 0;
        assert_eq!(lens_moments_delay(0, 0, 100000, 1, &mut shift), -1);
        assert_eq!(lens_moments_delay(0, 0, 400000, 500_000_000, &mut shift), 0);
        assert_eq!(shift, 460_000_000)
    }
}

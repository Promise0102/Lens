//! Premultiplied BGRA. A one-bit interior alpha keeps blank areas of layered
//! windows clickable without dimming the text or applying window opacity.
fn rounded(x: f32, y: f32, w: f32, h: f32, radius: f32) -> f32 {
    if w <= 0. || h <= 0. {
        return 0.;
    }
    let rad = radius.min(w * 0.5).min(h * 0.5);
    let dx = (x - w * 0.5).abs() - (w * 0.5 - rad);
    let dy = (y - h * 0.5).abs() - (h * 0.5 - rad);
    let distance = dx.max(0.).hypot(dy.max(0.)) + dx.max(dy).min(0.) - rad;
    (0.5 - distance).clamp(0., 1.)
}
fn highlight(x: f32, y: f32, w: f32, h: f32, s: f32) -> u32 {
    if y > 10. * s + 1. && y < h - 10. * s - 1. {
        return 0;
    }
    let mask = |offset| rounded(x - s, y - s - offset, w - 2. * s, h - 2. * s, 7. * s);
    (mask(0.) * (1. - mask(s)) * 0.14 * 255.).round() as u32
}
fn coverage(x: f32, y: f32, w: f32, h: f32, rad: f32) -> f32 {
    let dx = (rad - x.min(w - x)).max(0.);
    let dy = (rad - y.min(h - y)).max(0.);
    (rad + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0., 1.)
}
const CHANNELS: [u32; 3] = [0, 8, 16];
#[unsafe(no_mangle)]
pub(super) extern "C" fn lens_calendar_composite(
    data: *mut u32,
    white: *const u32,
    width: u32,
    height: u32,
    scale: f32,
    radius: f32,
    inset: bool,
) {
    if width == 0 || height == 0 {
        return;
    }
    let len = width as usize * height as usize;
    // SAFETY: The caller owns contiguous top-down DIBs of width*height pixels.
    // If present the second matte lives in a separate, equally sized buffer.
    let out = unsafe { std::slice::from_raw_parts_mut(data, len) };
    let matte = (!white.is_null()).then(|| unsafe { std::slice::from_raw_parts(white, len) });
    let (w, h) = (width as f32, height as f32);
    let rad = radius.min(w * 0.5).min(h * 0.5);
    for (i, pixel) in out.iter_mut().enumerate() {
        let x = (i % width as usize) as f32 + 0.5;
        let y = (i / width as usize) as f32 + 0.5;
        let black = *pixel;
        let light = if inset {
            highlight(x, y, w, h, scale)
        } else {
            0
        };
        if radius < 0. {
            // Month picker was rasterized directly onto a transparent WIC surface.
            let extra = (light * (255 - (black >> 24)) + 127) / 255;
            *pixel = black.wrapping_add(extra * 0x01010101);
            continue;
        }
        let cover = coverage(x, y, w, h, rad);
        if let Some(other) = matte {
            // Maximum channel coverage absorbs small rounding differences in the two
            // passes, so the output RGB never exceeds its alpha.
            let mut alpha = 0;
            for shift in CHANNELS {
                alpha = alpha.max(255 - ((other[i] >> shift) & 255) + ((black >> shift) & 255));
            }
            alpha = alpha.min(255);
            let extra = (light * (255 - alpha) + 127) / 255;
            alpha += extra;
            let mut result = ((alpha as f32 * cover).round() as u32) << 24;
            for shift in CHANNELS {
                let v = (((black >> shift) & 255) + extra).min(alpha);
                result |= ((v as f32 * cover).round() as u32) << shift;
            }
            *pixel = if cover == 1. && alpha == 0 {
                0x01000000
            } else {
                result
            };
        } else {
            let alpha = (cover * 255.).round() as u32;
            *pixel = alpha << 24;
            for shift in CHANNELS {
                *pixel |= ((((black >> shift) & 255) * alpha + 127) / 255) << shift;
            }
        }
    }
}
// 8 DIP down, sigma 12 DIP. Both convolution passes use the same normalized
// Gaussian kernel. Only the shadow outside the panel is retained.
#[unsafe(no_mangle)]
extern "C" fn lens_calendar_shadow(
    pixels: *mut u32,
    width: i32,
    height: i32,
    padding: i32,
    scale: f32,
) {
    if width <= 0 || height <= 0 || padding < 1 || !scale.is_finite() || scale <= 0. {
        return;
    }
    let w = width as usize;
    let h = height as usize;
    let p = padding as f32;
    let sigma = scale * 12.;
    let offset = scale * 8.;
    let reach = (sigma * 3.).ceil() as i32;
    let mut kernel: Vec<_> = (-reach..=reach)
        .map(|i| (-(i * i) as f32 / (2. * sigma * sigma)).exp())
        .collect();
    let sum: f32 = kernel.iter().sum();
    for x in &mut kernel {
        *x /= sum;
    }
    let mask = |x: usize, y: usize, dy: f32| {
        rounded(
            x as f32 + 0.5 - p,
            y as f32 + 0.5 - p - dy,
            w as f32 - 2. * p,
            h as f32 - 2. * p,
            offset,
        )
    };
    let mut horizontal = vec![0.; w * h];
    let mut line = vec![0.; w];
    let reach = reach as usize;
    for y in 0..h {
        for (x, a) in line.iter_mut().enumerate() {
            *a = mask(x, y, offset);
        }
        for x in 0..w {
            let left = x.saturating_sub(reach);
            let right = (x + reach + 1).min(w);
            horizontal[y * w + x] = line[left..right]
                .iter()
                .zip(&kernel[(reach + left - x)..])
                .map(|(a, b)| a * b)
                .sum::<f32>();
        }
    }
    // SAFETY: MakeCalendarCssShadow allocates the padded width*height first.
    let out = unsafe { std::slice::from_raw_parts_mut(pixels, w * h) };
    for y in 0..h {
        line.fill(0.);
        for j in y.saturating_sub(reach)..(y + reach + 1).min(h) {
            let weight = kernel[reach + j - y];
            for (sum, a) in line.iter_mut().zip(&horizontal[j * w..(j + 1) * w]) {
                *sum += a * weight;
            }
        }
        for x in 0..w {
            out[y * w + x] = ((line[x] * (1. - mask(x, y, 0.)) * 0.18 * 255.).round() as u32) << 24;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn glass_keeps_transparent_interior_clickable() {
        let mut pixels = vec![0; 1024];
        let mut white = vec![0xffffff; 1024];
        pixels[500] = 0x402010;
        white[500] = 0xc0a090;
        lens_calendar_composite(pixels.as_mut_ptr(), white.as_ptr(), 32, 32, 1., 8., false);
        assert_eq!(pixels[0], 0);
        assert_eq!(pixels[512 + 16], 0x01000000);
        assert_eq!(pixels[500], 0x7f402010);
        lens_calendar_shadow(pixels.as_mut_ptr(), 32, 32, 10, 0.2);
        assert_eq!(pixels[512 + 16], 0);
        assert!(pixels.iter().any(|&p| p > 0));
    }
}

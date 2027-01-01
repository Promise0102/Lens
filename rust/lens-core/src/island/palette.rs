//! Accent color for a premultiplied album cover. Vote by visible area,
//! including neutral pixels, to avoid coloring a monochrome cover by its logo.
const FALLBACK: u32 = 0xd8d8d8;
#[derive(Clone, Copy, Default)]
struct Bin {
    weight: f64,
    rgb: [f64; 3],
}
impl Bin {
    fn add(&mut self, sample: Self, factor: f64) {
        self.weight += sample.weight * factor;
        for (dst, src) in self.rgb.iter_mut().zip(sample.rgb) {
            *dst += src * factor;
        }
    }
}
fn accent(pixels: &[u32], w: usize, h: usize) -> u32 {
    if w == 0 || h == 0 || w > pixels.len() / h {
        return FALLBACK;
    }
    let (cols, rows) = (w.min(48), h.min(48));
    let mut votes = [Bin::default(); 24];
    let mut neutral = Bin::default();
    for j in 0..rows {
        for i in 0..cols {
            let x = (2 * i + 1) * w / (2 * cols);
            let y = (2 * j + 1) * h / (2 * rows);
            let pixel = pixels[y * w + x];
            let a = pixel >> 24;
            if a < 96 {
                continue;
            }
            let rgb =
                [16, 8, 0].map(|shift| f64::from(((pixel >> shift) & 255u32).min(a)) / a as f64);
            let [r, g, b] = rgb;
            let high = r.max(g).max(b);
            let chroma = high - r.min(g).min(b);
            let rim =
                i < cols / 12 || i >= cols - cols / 12 || j < rows / 12 || j >= rows - rows / 12;
            let area = if rim { 0.55 } else { 1. } * (a as f64 / 255.);
            let sample = Bin {
                weight: area,
                rgb: rgb.map(|v| area * v),
            };
            let strength = ((chroma - 0.035) / 0.055).clamp(0., 1.);
            neutral.add(sample, 1. - strength);
            if strength <= 0. {
                continue;
            }
            let mut hue = if high == r {
                (g - b) / chroma
            } else if high == g {
                2. + (b - r) / chroma
            } else {
                4. + (r - g) / chroma
            };
            if hue < 0. {
                hue += 6.;
            }
            votes[((hue * 4. + 0.5) as usize) % 24].add(sample, strength);
        }
    }
    let mut best = Bin::default();
    for (i, mut candidate) in votes.iter().copied().enumerate() {
        if candidate.weight <= 0. {
            continue;
        }
        candidate.add(votes[(i + 23) % 24], 0.85);
        candidate.add(votes[(i + 1) % 24], 0.85);
        if candidate.weight > best.weight {
            best = candidate;
        }
    }
    if neutral.weight >= best.weight {
        if neutral.weight == 0. {
            return FALLBACK;
        }
        let [r, g, b] = neutral.rgb;
        let light = (0.2126 * r + 0.7152 * g + 0.0722 * b) / neutral.weight;
        return (205. + 50. * light.clamp(0., 1.)).round() as u32 * 0x010101;
    }
    let rgb = best.rgb.map(|v| v / best.weight);
    let [r, g, b] = rgb;
    let high = r.max(g).max(b);
    let chroma = high - r.min(g).min(b);
    if chroma <= 0. {
        return FALLBACK;
    }
    let peak = (0.88 + 0.14 * high).clamp(0.92, 1.);
    let range = (peak - 0.47).min(chroma * 1.65f64.min(peak / high));
    let [r, g, b] = rgb.map(|v| (255. * (peak - (high - v) * range / chroma)).round() as u32);
    r << 16 | g << 8 | b
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lens_album_accent(
    ptr: *const u32,
    count: usize,
    width: u32,
    height: u32,
) -> u32 {
    let Some(n) = (width as usize).checked_mul(height as usize) else {
        return FALLBACK;
    };
    if ptr.is_null() || n == 0 || n > count || n > isize::MAX as usize / 4 {
        return FALLBACK;
    }
    accent(
        unsafe { std::slice::from_raw_parts(ptr, n) },
        width as usize,
        height as usize,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn malformed_covers_are_neutral_and_visible_hues_keep_order() {
        assert_eq!(accent(&[0xff889966], 2, 1), FALLBACK);
        assert_eq!(accent(&[0x5f220001], 1, 1), FALLBACK);
        assert_eq!(accent(&[0xff000000], 1, 1), 0xcdcdcd);
        assert_eq!(accent(&[0xffffffff], 1, 1), 0xffffff);
        for (i, p) in [0xff800000, 0xff008000, 0xff000080].into_iter().enumerate() {
            let color = accent(&[p], 1, 1);
            assert!((color >> (16 - 8 * i)) & 255 > 220);
        }
        assert_eq!(
            accent(&[0xff804a4a; 63], 9, 7),
            accent(&[0xff804a4a; 4000], 100, 40)
        );
    }
}

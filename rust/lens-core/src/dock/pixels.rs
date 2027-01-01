//! Premultiplied BGRA. Blur and reflection never sample outside the source.
use super::View;
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Size {
    w: u32,
    h: u32,
}
impl Size {
    fn valid(self, count: usize) -> bool {
        self.w != 0 && self.h != 0 && (self.w as usize).checked_mul(self.h as usize) == Some(count)
    }
    fn reduced(self) -> Self {
        Self {
            w: self.w.div_ceil(2),
            h: self.h.div_ceil(2),
        }
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_blur_size(mut size: Size) -> Size {
    while size.w.max(size.h) > 512 {
        size = size.reduced();
    }
    size
}
fn reduce(pixels: &[u32], src: Size) -> Vec<u32> {
    let w = src.w as usize;
    let size = src.reduced();
    let mut result = Vec::with_capacity(size.w as usize * size.h as usize);
    for y in 0..size.h {
        let row = (2 * y) as usize * w;
        let next = (2 * y + 1).min(src.h - 1) as usize * w;
        for i in 0..size.w {
            let x = (2 * i) as usize;
            let r = (x + 1).min(w - 1);
            let a = pixels[row + x].to_le_bytes();
            let b = pixels[row + r].to_le_bytes();
            let c = pixels[next + x].to_le_bytes();
            let d = pixels[next + r].to_le_bytes();
            result.push(u32::from_le_bytes(std::array::from_fn(|j| {
                ((a[j] as u16 + b[j] as u16 + c[j] as u16 + d[j] as u16) / 4) as u8
            })));
        }
    }
    result
}
fn pass(src: &[u32], out: &mut [u32], rows: usize, len: usize, stride: usize, r: usize) {
    for row in 0..rows {
        let base = if stride == 1 { row * len } else { row };
        let pixel = |x: usize| src[base + x.min(len - 1) * stride].to_le_bytes();
        let mut acc = pixel(0).map(|b| b as u32 * r as u32);
        for i in 0..=r {
            let c = pixel(i);
            for channel in 0..4 {
                acc[channel] += c[channel] as u32;
            }
        }
        for x in 0..len {
            out[base + x * stride] =
                u32::from_le_bytes(acc.map(|v| (v / (2 * r + 1) as u32) as u8));
            let first = pixel(x.saturating_sub(r));
            let last = pixel(x + r + 1);
            for j in 0..4 {
                acc[j] = acc[j] - first[j] as u32 + last[j] as u32;
            }
        }
    }
}
fn blur(data: &[u32], out: &mut [u32], size: Size, r: usize) {
    if size.w.max(size.h) > 512 {
        blur(&reduce(data, size), out, size.reduced(), r.div_ceil(2));
        return;
    }
    let (w, h) = (size.w as usize, size.h as usize);
    let mut buf = vec![0u32; data.len()];
    pass(data, &mut buf, h, w, 1, r);
    pass(&buf, out, w, h, w, r);
}
/// # Safety
/// Input and output pixels must be disjoint and contain the declared number of entries.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_launchpad_blur(
    input: View<u32>,
    size: Size,
    radius: i32,
    output: *mut u32,
    count: usize,
) -> bool {
    if !size.valid(input.len)
        || !lens_launchpad_blur_size(size).valid(count)
        || !(1..=16384).contains(&radius)
        || output.is_null()
    {
        return false;
    }
    // SAFETY: checked destination size, exclusive pixels provided by host.
    let out = unsafe { std::slice::from_raw_parts_mut(output, count) };
    blur(input.slice(), out, size, radius as usize);
    true
}
/// # Safety
/// The bitmap must be writable for count pixels and exclusively owned during clipping.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_launchpad_clip(
    pixels: *mut u32,
    count: usize,
    size: Size,
    radius: f32,
) {
    if !size.valid(count) || pixels.is_null() || radius <= 0. {
        return;
    }
    // SAFETY: count checked against source dimensions and supplied by the owning bitmap.
    let out = unsafe { std::slice::from_raw_parts_mut(pixels, count) };
    let radius = radius.min(size.w.min(size.h) as f32 / 2.);
    let edge = radius.ceil() as u32;
    for y in 0..edge {
        for x in 0..edge {
            let dx = radius - (x as f32 + 0.5);
            let dy = radius - (y as f32 + 0.5);
            let coverage =
                ((radius + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0., 1.) * 255.).round() as u32;
            if coverage == 255 {
                continue;
            }
            for row in [y, size.h - 1 - y] {
                for col in [x, size.w - 1 - x] {
                    let p = &mut out[row as usize * size.w as usize + col as usize];
                    *p = u32::from_le_bytes(
                        p.to_le_bytes()
                            .map(|c| ((c as u32 * coverage + 127) / 255) as u8),
                    );
                }
            }
        }
    }
}
/// # Safety
/// Source and destination hold input.len disjoint pixels, destination starts zeroed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_dock_reflect(
    input: View<u32>,
    size: Size,
    ratio: i32,
    edge: i32,
    output: *mut u32,
) -> bool {
    if !size.valid(input.len) || output.is_null() || ratio <= 0 {
        return false;
    }
    // SAFETY: input and output have the same verified dimensions.
    let out = unsafe { std::slice::from_raw_parts_mut(output, input.len) };
    let (w, h) = (size.w as usize, size.h as usize);
    let across = matches!(edge, 2 | 3);
    let reverse = matches!(edge, 1 | 2);
    let (extent, span) = if across { (w, h) } else { (h, w) };
    let rows = ((extent as f64 * (ratio.min(100) as f64 / 100.)).round() as usize).max(1);
    let depth = (rows as f32 - 1.).max(1.);
    for y in 0..rows {
        let t = y as f32 / depth;
        let opacity = 1. - t * t * (3. - 2. * t);
        let (src, dst) = if reverse {
            (y, extent - 1 - y)
        } else {
            (extent - 1 - y, y)
        };
        for x in 0..span {
            let offset = |j| if across { x * w + j } else { j * w + x };
            let pixel = input.slice()[offset(src)];
            out[offset(dst)] = u32::from_le_bytes(
                pixel
                    .to_le_bytes()
                    .map(|c| (c as f32 * opacity).round() as u8),
            );
        }
    }
    true
}
pub(crate) fn edit_matte(black: u32, white: u32) -> [u8; 4] {
    let mut rgba = black.to_le_bytes();
    let matte = white.to_le_bytes();
    let a = (0..3)
        .map(|i| (255 - matte[i]).saturating_add(rgba[i]))
        .max()
        .unwrap_or_default();
    rgba[3] = a;
    for v in &mut rgba[..3] {
        *v = (*v).min(a);
    }
    rgba
}

/// Reconstruct premultiplied BGRA from the native edit's black and white
/// background passes. Keep empty pixels hit-testable for selection and focus.
/// # Safety
/// Both DIBs have count pixels. Only the black DIB is writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_launchpad_search(
    black: *mut u32,
    white: View<u32>,
    size: Size,
) -> bool {
    if black.is_null() || !size.valid(white.len) {
        return false;
    }
    // SAFETY: validated dimensions, exclusive DIB storage borrowed for this call.
    let out = unsafe { std::slice::from_raw_parts_mut(black, white.len) };
    for (dst, src) in out.iter_mut().zip(white.slice()) {
        let mut rgba = edit_matte(*dst, *src);
        rgba[3] = rgba[3].max(1);
        *dst = u32::from_le_bytes(rgba);
    }
    true
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_matte_preserves_caret_and_transparent_hit_area() {
        let mut black = [0, 0xffffff, 0x606060, 0x00110102];
        let white = [0xffffff, 0xffffff, 0xbfbfbf, 0x00908080];
        let src = View {
            data: white.as_ptr(),
            len: white.len(),
        };
        // SAFETY: local DIBs are live and disjoint.
        unsafe {
            assert!(!lens_launchpad_search(
                black.as_mut_ptr(),
                src,
                Size { w: 3, h: 2 }
            ));
            assert!(lens_launchpad_search(
                black.as_mut_ptr(),
                src,
                Size { w: 2, h: 2 }
            ));
        }
        assert_eq!(black, [0x01000000, 0xffffffff, 0xa0606060, 0x81110102]);
    }
    #[test]
    fn blur_preserves_constant_premultiplied_colors() {
        for (w, h) in [(1, 37), (55, 1), (1123, 987), (257, 213)] {
            let size = Size { w, h };
            let n = lens_launchpad_blur_size(size);
            let mut output = vec![0; (n.w * n.h) as usize];
            blur(&vec![0x5533211f; (w * h) as usize], &mut output, size, 9);
            assert!(output.iter().all(|&p| p == 0x5533211f));
        }
    }
}

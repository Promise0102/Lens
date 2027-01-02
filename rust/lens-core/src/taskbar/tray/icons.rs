//! Extract only the glyphs from a top-down Explorer overflow bitmap. Preserve
//! real transparency when available, otherwise estimate it from the local matte.
use super::Bounds;

const MAX_SLOTS: usize = 128;
const TOLERANCE: u8 = 6;

fn pixels(dip: i32, dpi: i32) -> i32 {
    (dip * dpi + 48) / 96
}

// Explorer uses a 4 DIP inset and 40 DIP cells. At fractional scales it may
// round the cell pitch or round the accumulated layout at each boundary.
fn axis(size: i32, dpi: i32) -> Option<Vec<i32>> {
    let pad = pixels(4, dpi);
    let step = pixels(40, dpi);
    let cells = (size - 2 * pad + step / 2) / step;
    let error = (size - pixels(8 + 40 * cells, dpi))
        .abs()
        .min((size - 2 * pad - cells * step).abs());
    if !(1..=MAX_SLOTS as i32).contains(&cells) || error > pixels(2, dpi) {
        return None;
    }
    Some(
        (0..=cells)
            .map(|i| pad + ((size - 2 * pad) * i + cells / 2) / cells)
            .collect(),
    )
}

fn layout(w: i32, h: i32, dpi: i32, slots: &[Bounds]) -> Option<Vec<Bounds>> {
    if slots.is_empty() {
        let xs = axis(w, dpi)?;
        let ys = axis(h, dpi)?;
        let count = (xs.len() - 1) * (ys.len() - 1);
        if count > MAX_SLOTS {
            return None;
        }
        let mut grid = Vec::with_capacity(count);
        for y in ys.windows(2) {
            for x in xs.windows(2) {
                grid.push(Bounds {
                    left: x[0],
                    top: y[0],
                    right: x[1],
                    bottom: y[1],
                });
            }
        }
        return Some(grid);
    }

    // UIA button rectangles are in physical client coordinates. A stale
    // screen-space or overlapping snapshot must never index the source DIB.
    let side = pixels(24, dpi)..=pixels(64, dpi);
    for (i, &r) in slots.iter().enumerate() {
        if r.left < 0
            || r.top < 0
            || r.right > w
            || r.bottom > h
            || r.left >= r.right
            || r.top >= r.bottom
            || !side.contains(&r.width())
            || !side.contains(&r.height())
            || slots[..i].iter().any(|s| r.intersects(*s, pixels(1, dpi)))
        {
            return None;
        }
    }
    Some(slots.to_vec())
}

type Pixel = [u8; 4];

fn distance(a: Pixel, b: Pixel) -> u8 {
    a[0].abs_diff(b[0])
        .max(a[1].abs_diff(b[1]))
        .max(a[2].abs_diff(b[2]))
}

// Only unmix a boundary sample when it lies on the colour line from the local
// background to the pixel directly inward. Leave opaque artwork untouched
// when one capture cannot reliably determine its original coverage.
fn edge(p: Pixel, inner: Pixel, bg: Pixel) -> Pixel {
    let d = i32::from(distance(p, bg));
    let full = i32::from(distance(inner, bg));
    if full < d + 8 {
        return p;
    }
    let alpha = (255 * d + full / 2) / full;
    let mut result = [alpha as u8; 4];
    for c in 0..3 {
        let base = i32::from(bg[c]);
        let value = i32::from(p[c]);
        if ((value - base) * 255 - (i32::from(inner[c]) - base) * alpha).abs() > 3 * 255 {
            return p;
        }
        result[c] = (value - (base * (255 - alpha) + 127) / 255).clamp(0, alpha) as u8;
    }
    result
}

struct Icon {
    slot: Bounds,
    offset: usize,
    tile: Vec<Pixel>,
    bg: Option<Pixel>,
}

impl Icon {
    // A 22 DIP square gives a 16 DIP glyph 3 DIP of clear background on
    // each side, still inside the native hover highlight. Check the whole rim
    // before removing pixels, so a shifted or clipped icon fails closed.
    fn read(input: &[u32], stride: usize, slot: Bounds, n: usize) -> Option<Self> {
        let x = (slot.left + slot.right - n as i32) / 2;
        let y = (slot.top + slot.bottom - n as i32) / 2;
        let offset = y as usize * stride + x as usize;
        let mut tile = Vec::with_capacity(n * n);
        for row in 0..n {
            let start = offset + row * stride;
            tile.extend(input[start..start + n].iter().map(|v| v.to_le_bytes()));
        }
        let rim = (0..n)
            .flat_map(|x| [x, n * (n - 1) + x])
            .chain((1..n - 1).flat_map(|y| [y * n, y * n + n - 1]));
        if rim.clone().all(|i| tile[i] == [0; 4])
            && tile.iter().all(|&[b, g, r, a]| b.max(g).max(r) <= a)
        {
            return Some(Self {
                slot,
                offset,
                tile,
                bg: None,
            });
        }
        for pixel in &mut tile {
            pixel[3] = 255;
        }
        let mut sum = [0; 4];
        for i in rim.clone() {
            for (s, v) in sum.iter_mut().zip(tile[i]) {
                *s += usize::from(v);
            }
        }
        let count = 4 * (n - 1);
        let bg = sum.map(|s| ((s + count / 2) / count) as u8);
        if bg[0].max(bg[1]).max(bg[2]) - bg[0].min(bg[1]).min(bg[2]) > 32
            || rim.clone().any(|i| distance(tile[i], bg) > TOLERANCE)
        {
            return None;
        }

        // Flood only from the outside. Equal-coloured enclosed details and
        // white fills are part of the icon, even on a near-white panel.
        let mut flood: Vec<_> = rim.collect();
        for &i in &flood {
            tile[i] = [0; 4];
        }
        while let Some(i) = flood.pop() {
            let mut visit = |j: usize| {
                if tile[j][3] != 0 && distance(tile[j], bg) <= TOLERANCE {
                    tile[j] = [0; 4];
                    flood.push(j);
                }
            };
            if i >= n {
                visit(i - n);
            }
            if i + n < n * n {
                visit(i + n);
            }
            if i % n != 0 {
                visit(i - 1);
            }
            if i % n != n - 1 {
                visit(i + 1);
            }
        }
        Some(Self {
            slot,
            offset,
            tile,
            bg: Some(bg),
        })
    }

    fn paint(&self, out: &mut [u32], stride: usize, n: usize) {
        for (i, &p) in self.tile.iter().enumerate() {
            if p[3] == 0 {
                continue;
            }
            // The transparent rim guarantees four valid neighbours.
            let mut color = p;
            if let Some(bg) = self.bg {
                for (outside, inside) in [
                    (i - n, i + n),
                    (i + n, i - n),
                    (i - 1, i + 1),
                    (i + 1, i - 1),
                ] {
                    if self.tile[outside][3] == 0 && self.tile[inside][3] != 0 {
                        color = edge(p, self.tile[inside], bg);
                        if color[3] != 255 {
                            break;
                        }
                    }
                }
            }
            out[self.offset + i / n * stride + i % n] = u32::from_le_bytes(color);
        }
    }
}

/// Returns the number of occupied slots. A zero leaves both destinations
/// unchanged, allowing the host to keep the original Explorer popup.
///
/// # Safety
/// The host supplies disjoint aligned buffers for the duration of the call.
/// Both DIBs contain width * height tightly packed pixels. The two RECT
/// arrays hold count and capacity elements. Only an empty input may be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_tray_icons(
    input: *const u32,
    output: *mut u32,
    width: i32,
    height: i32,
    dpi: u32,
    slots: *const Bounds,
    count: u32,
    occupied: *mut Bounds,
    capacity: u32,
) -> u32 {
    if input.is_null()
        || output.is_null()
        || occupied.is_null()
        || input == output
        || (count != 0 && slots.is_null())
        || count as usize > MAX_SLOTS
        || capacity == 0
        || !(8..=2048).contains(&width)
        || !(8..=2048).contains(&height)
        || !(48..=768).contains(&dpi)
    {
        return 0;
    }
    let slots = if count == 0 {
        &[]
    } else {
        // SAFETY: caller provides count live, aligned RECTs.
        unsafe { std::slice::from_raw_parts(slots, count as usize) }
    };
    let dpi = dpi as i32;
    let Some(grid) = layout(width, height, dpi, slots) else {
        return 0;
    };
    let stride = width as usize;
    let len = stride * height as usize;
    // SAFETY: layout was validated against the host's bounded, top-down DIB.
    let input = unsafe { std::slice::from_raw_parts(input, len) };
    let n = pixels(22, dpi) as usize;
    let minimum = pixels(2, dpi).pow(2) as usize;
    let mut icons = Vec::with_capacity(grid.len());
    for slot in grid {
        let Some(icon) = Icon::read(input, stride, slot, n) else {
            return 0;
        };
        if icon.tile.iter().filter(|p| p[3] != 0).take(minimum).count() == minimum {
            if icons.len() >= capacity as usize {
                return 0;
            }
            icons.push(icon);
        }
    }
    if icons.is_empty() {
        return 0;
    }
    // SAFETY: both buffers are exclusively writable and we checked capacity.
    let output = unsafe { std::slice::from_raw_parts_mut(output, len) };
    output.fill(0);
    for (i, icon) in icons.iter().enumerate() {
        icon.paint(output, stride, n);
        // SAFETY: i is smaller than the checked capacity.
        unsafe { occupied.add(i).write(icon.slot) };
    }
    icons.len() as u32
}

#[cfg(test)]
mod tests;

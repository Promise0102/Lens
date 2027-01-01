//! Coordinate transforms used by the Windows shell, desktop widgets and glass layers.

/// The native rectangular types use signed 32-bit coordinates.
#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    fn with_origin(self, x: i64, y: i64) -> Self {
        Self {
            x: coord(x),
            y: coord(y),
            ..self
        }
    }

    fn right(self) -> i64 {
        i64::from(self.x) + i64::from(self.width)
    }
    fn bottom(self) -> i64 {
        i64::from(self.y) + i64::from(self.height)
    }

    fn overlaps(self, other: Self, gap: i64) -> bool {
        i64::from(self.x) < other.right() + gap
            && i64::from(other.x) < self.right() + gap
            && i64::from(self.y) < other.bottom() + gap
            && i64::from(other.y) < self.bottom() + gap
    }
}

// Widen edge arithmetic first: monitors to the left or above the primary have
// negative origins. Only the final Win32 coordinates are limited to i32.
fn coord(n: i64) -> i32 {
    n.clamp(i32::MIN.into(), i32::MAX.into()) as i32
}

fn dpi_or_default(dpi: u32) -> f64 {
    if dpi == 0 { 96.0 } else { f64::from(dpi) }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_logical_to_physical(px: i32, dpi: u32) -> i32 {
    (f64::from(px) * dpi_or_default(dpi) / 96.0).round() as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_physical_to_logical(px: i32, dpi: u32) -> i32 {
    (f64::from(px) * 96.0 / dpi_or_default(dpi)).round() as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_clamp_to_work_area(bounds: Rect, area: Rect) -> Rect {
    let limit = |p: i32, origin: i32, end: i64, size: i32| {
        let min = i64::from(origin);
        i64::from(p).clamp(min, (end - i64::from(size.max(0))).max(min))
    };
    bounds.with_origin(
        limit(bounds.x, area.x, area.right(), bounds.width),
        limit(bounds.y, area.y, area.bottom(), bounds.height),
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_contains(r: Rect, x: i32, y: i32) -> bool {
    x >= r.x && y >= r.y && i64::from(x) < r.right() && i64::from(y) < r.bottom()
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_fit_scale(width: f64, height: f64) -> f64 {
    if !(width > 0.0 && height > 0.0) {
        return 1.0;
    }
    (width / 2048.0).min(height / 1152.0).clamp(0.7, 1.0)
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_fit_length(length: i32, scale: f64, minimum: i32) -> i32 {
    minimum.max((f64::from(length) * scale.clamp(0.0, 1.0)).round() as i32)
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_fit_inside(
    mut r: Rect,
    area: Rect,
    min_width: i32,
    min_height: i32,
) -> Rect {
    if area.width <= 0 || area.height <= 0 {
        return r;
    }
    r.width = r.width.min(area.width.max(min_width));
    r.height = r.height.min(area.height.max(min_height));
    let x = area.right() - i64::from(r.width);
    let y = area.bottom() - i64::from(r.height);
    r.x = r.x.clamp(area.x, coord(x).max(area.x));
    r.y = r.y.clamp(area.y, coord(y).max(area.y));
    r
}

/// Try the rightmost free column first, then proceed down each column. A
/// crowded desktop falls back to the same stepped cascade as existing widgets.
pub fn free_slot(
    area: Rect,
    width: i32,
    height: i32,
    margin: i32,
    gap: i32,
    occupied: &[Rect],
) -> Rect {
    let (margin, gap) = (i64::from(margin), i64::from(gap));
    let x_min = i64::from(area.x) + margin;
    let x_max = area.right() - margin - i64::from(width);
    let y_min = i64::from(area.y) + margin;
    let y_max = area.bottom() - margin - i64::from(height);
    let mut columns = Vec::with_capacity(occupied.len() + 1);
    let mut rows = Vec::with_capacity(occupied.len() + 1);
    columns.push(x_max);
    rows.push(y_min);
    for r in occupied {
        columns.push(i64::from(r.x) - gap - i64::from(width));
        rows.push(r.bottom() + gap);
    }
    columns.sort_unstable_by(|a, b| b.cmp(a));
    rows.sort_unstable();
    columns.dedup();
    rows.dedup();
    let bounds = Rect {
        x: 0,
        y: 0,
        width,
        height,
    };
    for x in columns {
        if !(x_min..=x_max).contains(&x) {
            continue;
        }
        for &y in &rows {
            if !(y_min..=y_max).contains(&y) {
                continue;
            }
            let candidate = bounds.with_origin(x, y);
            if !occupied.iter().any(|r| candidate.overlaps(*r, gap - 1)) {
                return candidate;
            }
        }
    }
    let offset = (2 * gap).max(1).saturating_mul(occupied.len() as i64);
    let next = bounds.with_origin(x_max.saturating_sub(offset), y_min.saturating_add(offset));
    lens_fit_inside(next, area, width, height)
}

/// # Safety
/// For a nonzero count, `items` must point to that many contiguous, initialized
/// native physical rectangles. The caller keeps the vector alive and immutable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_free_slot(
    area: Rect,
    width: i32,
    height: i32,
    margin: i32,
    gap: i32,
    items: *const Rect,
    count: usize,
) -> Rect {
    let occupied = if count == 0 {
        &[]
    } else {
        // SAFETY: std::vector::data and size are borrowed together for this call only.
        unsafe { std::slice::from_raw_parts(items, count) }
    };
    free_slot(area, width, height, margin, gap, occupied)
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_glass_sample(owner: Rect, background: Rect, padding: i32) -> Rect {
    let pad = i64::from(padding.max(0));
    let x = i64::from(background.x).max(i64::from(owner.x) - pad);
    let y = i64::from(background.y).max(i64::from(owner.y) - pad);
    let right = background.right().min(owner.right() + pad);
    let bottom = background.bottom().min(owner.bottom() + pad);
    Rect {
        x: coord(x),
        y: coord(y),
        width: coord((right - x).max(0)),
        height: coord((bottom - y).max(0)),
    }
}

const ASPECT: f64 = 16.0 / 9.0;

// The manager inherited JavaScript Math.round, which rounds half ties upward.
// The DPI helpers above instead preserve the native lround semantics.
fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

fn centered(area: Rect, width: f64, height: f64) -> Rect {
    let top = f64::from(area.height) - height;
    Rect {
        x: (f64::from(area.x) + ((f64::from(area.width) - width) / 2.0).floor()) as i32,
        y: (f64::from(area.y) + (top / 2.0).floor().clamp(24.0, (top - 24.0).max(24.0))) as i32,
        width: width as i32,
        height: height as i32,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_original_window(area: Rect) -> Rect {
    let max_width = (f64::from(area.width) - 32.0).max(640.0);
    let max_height = (f64::from(area.height) - 32.0).max(360.0);
    let mut width = js_round(f64::from(area.width) * 0.75);
    let mut height = js_round(width / ASPECT);
    let scaled_height = js_round(f64::from(area.height) * 0.75);
    if height > scaled_height {
        height = scaled_height;
        width = js_round(height * ASPECT);
    }
    if width < 960.0 && max_width >= 960.0 && max_height >= 540.0 {
        (width, height) = (960.0, 540.0);
    }
    if width > max_width {
        width = max_width;
        height = js_round(width / ASPECT);
    }
    if height > max_height {
        height = max_height;
        width = js_round(height * ASPECT);
    }
    centered(area, width, height)
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_manager_window(area: Rect) -> Rect {
    let original = lens_original_window(area);
    if original.width >= 1152 {
        return original;
    }
    let mut width = (f64::from(area.width) - 32.0).min(1152.0);
    let mut height = js_round(width * 9.0 / 16.0);
    if height > f64::from(area.height) - 32.0 {
        height = f64::from(area.height) - 32.0;
        width = js_round(height * 16.0 / 9.0);
    }
    if width <= f64::from(original.width) {
        original
    } else {
        centered(area, width, height)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_original_zoom(width: i32, height: i32) -> f64 {
    if width <= 0 || height <= 0 {
        return 1.0;
    }
    (f64::from(width) / 1536.0)
        .min(f64::from(height) / 864.0)
        .clamp(0.5, 2.0)
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_manager_zoom(width: i32, height: i32, percent: i32) -> f64 {
    lens_original_zoom(width, height) * f64::from(percent.clamp(50, 75)) / 75.0
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_scale_manager(mut baseline: Rect, percent: i32) -> Rect {
    let ratio = f64::from(percent.clamp(50, 75)) / 75.0;
    baseline.width = (js_round(f64::from(baseline.width) * ratio) as i32).max(1);
    baseline.height = (js_round(f64::from(baseline.height) * ratio) as i32).max(1);
    baseline
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_restore_window(
    saved: Rect,
    old: Rect,
    current: Rect,
    saved_dpi: i32,
    current_dpi: i32,
) -> Rect {
    if current.width <= 0 || current.height <= 0 {
        return Rect {
            width: 0,
            height: 0,
            ..current
        };
    }
    let dpi = |value| if value > 0 { f64::from(value) } else { 96.0 };
    let scale = dpi(current_dpi) / dpi(saved_dpi);
    let mut width = js_round(f64::from(saved.width) * scale).max(1.0);
    let mut height = js_round(f64::from(saved.height) * scale).max(1.0);
    let (w, h) = (f64::from(current.width), f64::from(current.height));
    if width > w || height > h {
        width = w.min(js_round(h * ASPECT));
        height = h.min(js_round(width / ASPECT)).max(1.0);
    }
    let relative = |p, origin| js_round((f64::from(p) - f64::from(origin)) * scale);
    Rect {
        x: (f64::from(current.x) + relative(saved.x, old.x).clamp(0.0, w - width)) as i32,
        y: (f64::from(current.y) + relative(saved.y, old.y).clamp(0.0, h - height)) as i32,
        width: width as i32,
        height: height as i32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const DESKTOP: Rect = Rect {
        x: -1920,
        y: -200,
        width: 1920,
        height: 1040,
    };

    #[test]
    fn dpi_rounds_away_from_zero_and_accepts_missing_dpi() {
        assert_eq!(lens_logical_to_physical(-1, 144), -2);
        assert_eq!(lens_physical_to_logical(-3, 192), -2);
        assert_eq!(lens_physical_to_logical(140, 0), 140);
        assert_eq!(lens_logical_to_physical(i32::MAX, 192), i32::MAX);
    }
    #[test]
    fn thin_work_area_keeps_size_and_excludes_lower_edges() {
        let area = Rect {
            width: 1,
            height: 1,
            ..DESKTOP
        };
        let fit = lens_fit_inside(DESKTOP, area, 240, 150);
        assert_eq!(
            fit,
            Rect {
                width: 240,
                height: 150,
                ..DESKTOP
            }
        );
        assert!(lens_contains(fit, fit.x, fit.y));
        assert!(!lens_contains(fit, fit.x + 240, fit.y));
        assert!(!lens_contains(fit, fit.x, fit.y + 150));
    }
    #[test]
    fn placement_traverses_columns_then_cascades() {
        let area = Rect {
            x: 0,
            y: 0,
            width: 60,
            height: 60,
        };
        let next = |occupied: &[Rect]| free_slot(area, 20, 20, 5, 5, occupied);
        let a = next(&[]);
        let b = next(&[a]);
        let c = next(&[a, b]);
        assert_eq!((a.x, a.y, b.x, b.y, c.x, c.y), (35, 5, 35, 30, 10, 5));
        assert_eq!(
            next(&[area]),
            Rect {
                x: 25,
                y: 15,
                width: 20,
                height: 20
            }
        );
    }
    #[test]
    fn sample_is_clipped_without_losing_owner_origin() {
        let owner = Rect {
            x: -10,
            y: -205,
            width: 40,
            height: 10,
        };
        assert_eq!(
            lens_glass_sample(owner, DESKTOP, 2),
            Rect {
                x: -12,
                y: -200,
                width: 12,
                height: 7
            }
        );
        assert_eq!(
            lens_glass_sample(owner, DESKTOP, -1),
            lens_glass_sample(owner, DESKTOP, 0)
        );
    }
    #[test]
    fn manager_preserves_original_centering_and_recovers_offscreen_windows() {
        assert_eq!(
            lens_original_window(DESKTOP),
            Rect {
                x: -1654,
                y: -70,
                width: 1387,
                height: 780
            }
        );
        assert_eq!(lens_manager_window(DESKTOP), lens_original_window(DESKTOP));
        assert_eq!(lens_manager_zoom(100, 70, 50), 1.0 / 3.0);
        let tiny = Rect {
            width: 800,
            height: 600,
            ..DESKTOP
        };
        let restored = lens_restore_window(DESKTOP, DESKTOP, tiny, 0, 144);
        assert_eq!(
            restored,
            Rect {
                width: 800,
                height: 450,
                ..DESKTOP
            }
        );
        assert_eq!(lens_fit_scale(f64::NAN, 500.0), 1.0);
    }
}

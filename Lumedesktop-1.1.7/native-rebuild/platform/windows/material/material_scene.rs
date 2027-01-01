//! Scene coverage, feed readiness and Windows Graphics Capture buffering.
//! Keep borrowed rectangle slices local to a single window in the Z-order walk.
use super::Rect;

#[repr(C)]
pub struct Coverage {
    interior: Rect,
    visible: u32,
    needed: u32,
    subtract: u32,
}

// Source bounds are window bounds for normal captures and owner bounds for
// published glass. The backing canvas of a glass is often much larger.
#[no_mangle]
pub unsafe extern "C" fn glass_coverage(
    lens: Rect,
    bounds: Rect,
    native: u32,
    owner: u32,
    layered: u32,
    uncovered: *const Rect,
    count: usize,
) -> Coverage {
    let regions = if count == 0 {
        &[]
    } else {
        // The host passes the current vector's data() and size() as a pair.
        unsafe { core::slice::from_raw_parts(uncovered, count) }
    };
    let area = if native != 0 {
        bounds.grow(34, 34)
    } else {
        bounds
    };
    let visible = regions.iter().any(|region| !region.clip(area).empty());
    // Keep rounded corners and shadows over the next source.
    let interior = bounds.grow(-16, -16);
    Coverage {
        interior,
        visible: visible as u32,
        needed: (!lens.clip(area).empty()) as u32,
        subtract: (visible && native == 0 && owner == 0 && layered == 0 && !interior.empty())
            as u32,
    }
}

#[repr(C)]
#[derive(Default)]
pub struct Pieces {
    rects: [Rect; 4],
    count: u32,
}

#[no_mangle]
pub extern "C" fn glass_subtract(source: Rect, cut: Rect) -> Pieces {
    let overlap = source.clip(cut);
    let mut result = Pieces::default();
    if overlap.empty() {
        result.rects[0] = source;
        result.count = 1;
        return result;
    }
    // Stable top, bottom, left, right order preserves the host's traversal.
    let mut slots = result.rects.iter_mut();
    for piece in [
        Rect {
            bottom: overlap.top,
            ..source
        },
        Rect {
            top: overlap.bottom,
            ..source
        },
        Rect {
            left: source.left,
            right: overlap.left,
            ..overlap
        },
        Rect {
            left: overlap.right,
            right: source.right,
            ..overlap
        },
    ] {
        if !piece.empty() {
            if let Some(slot) = slots.next() {
                *slot = piece;
                result.count += 1;
            }
        }
    }
    result
}

#[repr(C)]
#[derive(Default)]
pub struct Counts {
    sources: u32,
    ready: u32,
    icons: u32,
    ready_icons: u32,
    waiting: u32,
}

#[no_mangle]
pub extern "C" fn glass_feed(
    counts: &mut Counts,
    needed: u32,
    icons: u32,
    view: u32,
    live_capture: u32,
    age_ms: u64,
) {
    counts.sources += (needed != 0) as u32;
    counts.icons += (icons != 0) as u32;
    if needed != 0 {
        if view != 0 {
            counts.ready += 1;
            counts.ready_icons += (icons != 0 && live_capture != 0) as u32;
        } else if live_capture != 0 && age_ms < 250 {
            // Only a healthy, recently opened session can defer presentation.
            // Neither a missing source nor a failed stream can hold up others.
            counts.waiting = 1;
        }
    }
}

#[repr(u32)]
#[derive(Debug, PartialEq)]
pub enum SceneStep {
    Defer,
    Reuse,
    Redraw,
}

#[no_mangle]
pub extern "C" fn glass_scene_step(
    counts: &Counts,
    changed: u32,
    frames: u32,
    previous_frames: u32,
    previous_ready: u32,
) -> SceneStep {
    if counts.waiting != 0 {
        SceneStep::Defer
    } else if changed != 0 || frames != previous_frames || counts.ready != previous_ready {
        SceneStep::Redraw
    } else {
        SceneStep::Reuse
    }
}

#[repr(C)]
pub struct Backdrop {
    width: i32,
    height: i32,
    allocate: u32,
}

#[no_mangle]
pub extern "C" fn glass_backdrop(
    width: i32,
    height: i32,
    scale: i32,
    prior_width: i32,
    prior_height: i32,
    cached: u32,
) -> Backdrop {
    let divisor = scale.clamp(1, 8);
    let width = width / divisor;
    let height = height / divisor;
    Backdrop {
        width: width.max(1),
        height: height.max(1),
        allocate: (divisor > 1 && (cached == 0 || width != prior_width || height != prior_height))
            as u32,
    }
}

#[repr(C)]
pub struct CapturePlan {
    resize: u32,
    direct: u32,
    allocate_copy: u32,
}

#[no_mangle]
pub extern "C" fn glass_capture_plan(
    width: i32,
    height: i32,
    old_width: i32,
    old_height: i32,
    shader_resource: u32,
    texture_width: u32,
    texture_height: u32,
    previous_width: u32,
    previous_height: u32,
) -> CapturePlan {
    // ContentSize can already describe the next pool while the current
    // texture still has the old dimensions. Size copies from the texture.
    let resize = width != old_width || height != old_height;
    CapturePlan {
        resize: resize as u32,
        direct: (!resize && shader_resource != 0) as u32,
        allocate_copy: (previous_width == 0
            || previous_width != texture_width
            || previous_height != texture_height) as u32,
    }
}

#[no_mangle]
pub extern "C" fn glass_capture_retry(now: u64) -> u64 {
    now.wrapping_add(1000)
}

#[no_mangle]
pub extern "C" fn glass_capture_reopen(now: u64, retry: u64, failed: u32, alone: u32) -> u32 {
    (failed != 0 && alone != 0 && now >= retry) as u32
}

const _: () = assert!(
    size_of::<Coverage>() == 28
        && size_of::<Pieces>() == 68
        && size_of::<Counts>() == 20
        && size_of::<Backdrop>() == 12
        && size_of::<CapturePlan>() == 12
);

#[cfg(test)]
mod tests {
    use super::*;
    const LENS: Rect = Rect {
        left: -50,
        top: 0,
        right: 50,
        bottom: 80,
    };

    #[test]
    fn opaque_interiors_leave_a_border_for_shadows() {
        let coverage = unsafe { glass_coverage(LENS, LENS, 0, 0, 0, &LENS, 1) };
        assert_eq!(
            (coverage.visible, coverage.needed, coverage.subtract),
            (1, 1, 1)
        );
        let parts = glass_subtract(LENS, coverage.interior);
        assert_eq!(parts.count, 4);
        let mut area = 0;
        for p in parts.rects {
            assert!(p.clip(coverage.interior).empty());
            area += (p.right - p.left) * (p.bottom - p.top);
        }
        assert_eq!(area, 100 * 80 - 68 * 48);
        assert_eq!(glass_subtract(LENS, LENS).count, 0);
        let owner = Rect {
            left: 53,
            right: 80,
            ..LENS
        };
        let glass = unsafe { glass_coverage(LENS, owner, 1, 0, 0, &LENS, 1) };
        assert_eq!((glass.visible, glass.needed, glass.subtract), (1, 1, 0));
        let empty = unsafe { glass_coverage(LENS, LENS, 0, 0, 0, core::ptr::null(), 0) };
        assert_eq!(empty.visible, 0);
    }

    #[test]
    fn waiting_is_bounded_and_other_sources_keep_rendering() {
        let mut c = Counts::default();
        glass_feed(&mut c, 1, 1, 1, 1, 10);
        glass_feed(&mut c, 1, 0, 0, 0, 1);
        glass_feed(&mut c, 1, 0, 0, 1, 250);
        assert_eq!((c.sources, c.ready, c.icons, c.ready_icons), (3, 1, 1, 1));
        assert_eq!(glass_scene_step(&c, 0, 9, 9, 1), SceneStep::Reuse);
        assert_eq!(glass_scene_step(&c, 0, 10, 9, 1), SceneStep::Redraw);
        glass_feed(&mut c, 1, 0, 0, 1, 249);
        assert_eq!(glass_scene_step(&c, 1, 10, 9, 1), SceneStep::Defer);
    }

    #[test]
    fn resize_and_fallback_use_different_dimensions() {
        let plan = glass_capture_plan(150, 110, 100, 100, 1, 100, 100, 100, 100);
        assert_eq!((plan.resize, plan.direct, plan.allocate_copy), (1, 0, 0));
        let plan = glass_capture_plan(150, 110, 150, 110, 1, 150, 110, 100, 100);
        assert_eq!((plan.resize, plan.direct, plan.allocate_copy), (0, 1, 1));
        let bg = glass_backdrop(1024, 768, 4, 256, 192, 1);
        assert_eq!((bg.width, bg.height, bg.allocate), (256, 192, 0));
        let now = 1000;
        let retry = glass_capture_retry(now);
        assert_eq!(glass_capture_reopen(1999, retry, 1, 1), 0);
        assert_eq!(glass_capture_reopen(2000, retry, 1, 0), 0);
        assert_eq!(glass_capture_reopen(2000, retry, 1, 1), 1);
    }
}

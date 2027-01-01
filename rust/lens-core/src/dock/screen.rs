//! Monitor-relative Dock geometry. Use 96-DPI logical coordinates for art,
//! physical pixels for margins, edge triggers, popup and overlay origins.
use super::layout::{Rect, rect};
use crate::taskbar::tray::{Bounds, Point};

#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_physical(r: Rect, edge: i32, depth: f32) -> Rect {
    match edge {
        1 => rect(r.x, depth - r.y - r.h, r.w, r.h),
        2 => rect(depth - r.y - r.h, r.x, r.h, r.w),
        3 => rect(r.y, r.x, r.h, r.w),
        _ => r,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_window_box(
    left: f32,
    bottom: f32,
    size: f32,
    source_w: i32,
    source_h: i32,
    vertical: bool,
) -> Rect {
    let aspect = if source_w > 0 && source_h > 0 {
        source_w as f32 / source_h as f32
    } else {
        1.
    };
    let mut w = size;
    let mut h = size / aspect;
    if h > size * 0.82 {
        h = size * 0.82;
        w = h * aspect;
    }
    if vertical {
        rect(left + (size - h) / 2., bottom - w, h, w)
    } else {
        rect(left + (size - w) / 2., bottom - h, w, h)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_occupied(screen: Bounds, work: Bounds, edge: i32) -> bool {
    work.width() > 0
        && work.height() > 0
        && match edge {
            0 => work.bottom < screen.bottom,
            1 => work.top > screen.top,
            2 => work.left > screen.left,
            3 => work.right < screen.right,
            _ => false,
        }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_edge(point: Point, screen: Bounds, work: Bounds, edge: i32) -> bool {
    let (area, depth) = if lens_dock_occupied(screen, work, edge) {
        (work, 4)
    } else {
        (screen, 1)
    };
    screen.contains(point)
        && area.contains(point)
        && match edge {
            0 => area.bottom - point.y <= depth,
            1 => point.y - area.top < depth,
            2 => point.x - area.left < depth,
            3 => area.right - point.x <= depth,
            _ => false,
        }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_space(mut work: Bounds, anchor: Bounds, edge: i32, gap: i32) -> Bounds {
    if anchor.width() <= 0 || anchor.height() <= 0 || work.height() < 0 || work.width() < 0 {
        return work;
    }
    match edge {
        1 => work.top = (anchor.bottom + gap).clamp(work.top, work.bottom),
        2 => work.left = (anchor.right + gap).clamp(work.left, work.right),
        3 => work.right = (anchor.left - gap).clamp(work.left, work.right),
        _ => work.bottom = (anchor.top - gap).clamp(work.top, work.bottom),
    }
    work
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_origin(
    space: Bounds,
    anchor: Bounds,
    edge: i32,
    w: i32,
    h: i32,
) -> Point {
    let x = match edge {
        2 => space.left,
        3 => space.right - w,
        _ => anchor.left + (anchor.width() - w) / 2,
    };
    let y = match edge {
        1 => space.top,
        0 => space.bottom - h,
        _ => anchor.top + (anchor.height() - h) / 2,
    };
    space.fit(Point { x, y }, w, h)
}

#[repr(C)]
pub struct Stage {
    origin: Point,
    width: f32,
    dpi: u32,
}

#[repr(C)]
pub struct Pointer {
    x: f32,
    y: f32,
    inside: bool,
}

/// Inverse of lens_dock_physical. Keep signed coordinates when captured
/// outside the window. Screen samples use the pending surface origin rather
/// than the HWND's (possibly previous) position during a DPI change.
#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_pointer(point: Point, stage: Stage, edge: i32, depth: f32) -> Pointer {
    let scale = |v: i32, origin: i32| {
        (i64::from(v) - i64::from(origin)) as f32 * 96. / stage.dpi.max(1) as f32
    };
    let x = scale(point.x, stage.origin.x);
    let y = scale(point.y, stage.origin.y);
    let (along, across) = if matches!(edge, 2 | 3) {
        (y, x)
    } else {
        (x, y)
    };
    Pointer {
        x: along,
        y: if matches!(edge, 1 | 2) {
            depth - across
        } else {
            across
        },
        inside: stage.dpi != 0
            && (0.0..stage.width).contains(&along)
            && (0.0..depth).contains(&across),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_stage(
    work: Bounds,
    monitor_dpi: u32,
    edge: i32,
    icon_scale: i32,
    fit: f64,
    mode: i32,
    position: i32,
    offset: i32,
    rest: f32,
    spacing: f32,
    base: f32,
    extra: f32,
) -> Stage {
    let vertical = matches!(edge, 2 | 3);
    let mut dpi = (monitor_dpi as f64 * icon_scale as f64 / 100. * fit)
        .round()
        .max(48.) as u32;
    let needed = rest + (if edge == 0 { 116. } else { 58. }) + spacing;
    let available = if vertical {
        work.height()
    } else {
        work.width()
    };
    if needed * dpi as f32 / 96. > available as f32 {
        dpi = (available as f32 * 96. / needed).floor().max(1.) as u32;
    }
    let px = |dip: f32| (dip * dpi as f32 / 96.).round() as i32;
    let width = (rest + 200. + 58. + spacing).min(available as f32 * 96. / dpi as f32);
    let free = (available - px(width)).max(0);
    let toward = (free as f64 * position.clamp(0, 50) as f64 / 100.).round() as i32;
    let along = if vertical { work.top } else { work.left }
        + match mode {
            1 => toward,
            2 => free - toward,
            _ => free / 2,
        };
    let offset = (offset as f64 * monitor_dpi as f64 / 96.).round() as i32;
    let height = px(base);
    let (x, y) = match edge {
        1 => (
            along,
            (work.top + offset).min(work.top.max(work.bottom - height)) - px(extra),
        ),
        2 => (
            (work.left + offset).min(work.left.max(work.right - height)) - px(extra),
            along,
        ),
        3 => (work.left.max(work.right - height - offset), along),
        _ => (along, work.top.max(work.bottom - height - offset)),
    };
    Stage {
        origin: Point { x, y },
        width,
        dpi,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_bounds(
    work: Bounds,
    dock: Bounds,
    edge: i32,
    dpi: u32,
    compact: bool,
    full: bool,
    scale: i32,
) -> Bounds {
    let px = |dip: f32| (dip * dpi as f32 / 96.).round() as i32;
    let gap = px(16.);
    let w = px(if compact {
        390.
    } else {
        900. * scale as f32 / 100.
    });
    let h = px(if compact {
        400.
    } else {
        540. * scale as f32 / 100.
    });
    let min_w = px(if compact { 280. } else { 480. });
    let min_h = px(if compact { 280. } else { 320. });
    let (origin, w, h) = if edge != 0 {
        let space = lens_dock_space(work, dock, edge, if full { gap / 2 } else { gap });
        let w = if full {
            space.width()
        } else {
            w.min(space.width() - gap)
        };
        let h = if full {
            space.height()
        } else {
            h.min(space.height() - gap)
        };
        (lens_dock_origin(space, dock, edge, w, h), w, h)
    } else {
        let below = if dock.bottom > dock.top {
            dock.top
        } else {
            work.bottom
        } - gap;
        if full {
            let bottom = work.bottom.min(below + gap / 2);
            if bottom - work.top < px(320.) || work.width() < px(480.) {
                return Bounds::default();
            }
            return Bounds { bottom, ..work };
        }
        let w = w.min(work.width() - px(40.));
        let h = h.min(below - work.top - gap);
        let x = if compact {
            ((dock.left + dock.right - w) / 2).clamp(work.left + px(12.), work.right - w - px(12.))
        } else {
            work.left + (work.width() - w) / 2
        };
        (
            Point {
                x,
                y: (work.top + gap).max(below - h),
            },
            w,
            h,
        )
    };
    if w < min_w || h < min_h {
        return Bounds::default();
    }
    Bounds {
        left: origin.x,
        top: origin.y,
        right: origin.x + w,
        bottom: origin.y + h,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refreshed_and_captured_pointer_match_on_all_dpis_and_monitor_edges() {
        let depth = 324.;
        for dpi in [48, 96, 120, 144, 168, 192, 240, 288] {
            for edge in 0..4 {
                let origin = Point {
                    x: -50000,
                    y: -1700,
                };
                let px = |v: f32| (v * dpi as f32 / 96.).round() as i32;
                let sample = |x, y| {
                    lens_dock_pointer(
                        Point { x, y },
                        Stage {
                            origin,
                            width: 900.,
                            dpi,
                        },
                        edge,
                        depth,
                    )
                };
                let rect = lens_dock_physical(rect(174., 102., 58., 58.), edge, depth);
                let p = sample(origin.x + px(rect.x + 29.), origin.y + px(rect.y + 29.));
                assert!(p.inside);
                assert!(((p.x - 203.) * dpi as f32 / 96.).abs() <= 0.501);
                assert!(((p.y - 131.) * dpi as f32 / 96.).abs() <= 0.501);
                let out = sample(origin.x - 1, origin.y - 1);
                assert!(!out.inside && out.x < 0.);
                let end = px(900.);
                assert!(!sample(origin.x + end, origin.y + end).inside);
            }
        }
    }
    #[test]
    fn reserved_taskbar_strip_stays_outside_dock_trigger() {
        let screen = Bounds {
            left: -1920,
            top: -200,
            right: 0,
            bottom: 880,
        };
        let work = Bounds {
            bottom: 840,
            ..screen
        };
        for (y, expected) in [
            (835, false),
            (836, true),
            (839, true),
            (840, false),
            (879, false),
        ] {
            assert_eq!(
                lens_dock_edge(Point { x: -32, y }, screen, work, 0),
                expected
            );
        }
        assert!(lens_dock_edge(Point { x: -32, y: 879 }, screen, screen, 0));
        assert!(!lens_dock_edge(Point { x: -32, y: 878 }, screen, screen, 0));
    }
    #[test]
    fn popup_never_overlaps_dock_on_all_edges() {
        let work = Bounds {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
        };
        for (edge, dock) in [
            (0, Bounds { top: 980, ..work }),
            (
                1,
                Bounds {
                    bottom: 100,
                    ..work
                },
            ),
            (
                2,
                Bounds {
                    right: -1820,
                    ..work
                },
            ),
            (3, Bounds { left: -100, ..work }),
        ] {
            for compact in [true, false] {
                let p = lens_launchpad_bounds(work, dock, edge, 120, compact, false, 100);
                assert!(p.width() > 0 && p.height() > 0);
                assert!(
                    p.bottom <= dock.top
                        || p.top >= dock.bottom
                        || p.left >= dock.right
                        || p.right <= dock.left
                );
            }
        }
    }
}

//! Physical window coordinates. The scale reference always describes the 75%
//! size, independent of the last slider value and the current monitor.
use lens_core::geometry::{
    Rect, lens_logical_to_physical, lens_manager_window, lens_physical_to_logical,
    lens_restore_window, lens_scale_manager,
};
use windows_sys::Win32::Foundation::RECT;

pub(super) fn bounds(rect: RECT) -> Rect {
    Rect {
        x: rect.left,
        y: rect.top,
        width: rect.right.saturating_sub(rect.left),
        height: rect.bottom.saturating_sub(rect.top),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Reference {
    width: i32,
    height: i32,
    dpi: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Restore {
    bounds: Rect,
    work: Rect,
    dpi: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Geometry {
    pub percent: i32,
    reference: Reference,
    restore: Option<Restore>,
}

fn ratio(value: i32, mul: i32, div: i32) -> i32 {
    (f64::from(value) * f64::from(mul) / f64::from(div)).round() as i32
}

impl Geometry {
    pub fn open(work: Rect, dpi: u32, percent: i32) -> (Self, Rect) {
        let dpi = if dpi == 0 { 96 } else { dpi };
        let logical = lens_manager_window(Rect {
            x: 0,
            y: 0,
            width: lens_physical_to_logical(work.width, dpi),
            height: lens_physical_to_logical(work.height, dpi),
        });
        // Snap each length to whole device pixels before scaling. Round the
        // origin separately to keep the historical half-step centering.
        let (mut a, mut b) = (96, dpi);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        let step = (96 / a) as i32;
        let physical = |dip| lens_logical_to_physical(dip, dpi);
        let initial = Rect {
            x: work
                .x
                .saturating_add(physical(logical.x + (logical.width % step) / 2)),
            y: work
                .y
                .saturating_add(physical(logical.y + (logical.height % step) / 2)),
            width: physical(logical.width - logical.width % step),
            height: physical(logical.height - logical.height % step),
        };
        let geometry = Self {
            percent,
            reference: Reference {
                width: initial.width,
                height: initial.height,
                dpi: dpi as i32,
            },
            restore: None,
        };
        (geometry, lens_scale_manager(initial, percent))
    }

    pub fn fullscreen(self) -> bool {
        self.restore.is_some()
    }

    pub fn remember(&mut self, rect: Rect, dpi: i32) {
        self.reference = Reference {
            width: ratio(rect.width, 75, self.percent),
            height: ratio(rect.height, 75, self.percent),
            dpi: if dpi > 0 { dpi } else { 96 },
        };
    }

    pub fn rescale(&mut self, percent: i32, dpi: i32) -> Option<Rect> {
        let target = self.restore.map_or(dpi, |saved| saved.dpi);
        let reference = self.reference;
        self.percent = percent;
        let scaled = lens_scale_manager(
            Rect {
                x: 0,
                y: 0,
                width: ratio(reference.width, target, reference.dpi),
                height: ratio(reference.height, target, reference.dpi),
            },
            percent,
        );
        if let Some(saved) = self.restore.as_mut() {
            saved.bounds.width = scaled.width;
            saved.bounds.height = scaled.height;
            return None;
        }
        Some(scaled)
    }

    pub fn toggle(&mut self, current: Rect, work: Rect, monitor: Rect, dpi: i32) -> Rect {
        if let Some(saved) = self.restore.take() {
            let restored = lens_restore_window(saved.bounds, saved.work, work, saved.dpi, dpi);
            self.remember(restored, dpi);
            restored
        } else {
            self.restore = Some(Restore {
                bounds: current,
                work,
                dpi,
            });
            monitor
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect {
        x: -1920,
        y: -200,
        width: 1920,
        height: 1040,
    };

    #[test]
    fn opening_keeps_dip_grid_and_anchor_through_slider_round_trips() {
        for dpi in [96, 120, 144, 168, 192, 216] {
            let (mut session, baseline) = Geometry::open(AREA, dpi, 75);
            let physical = |v| lens_logical_to_physical(lens_physical_to_logical(v, dpi), dpi);
            assert_eq!(baseline.width, physical(baseline.width));
            assert_eq!(baseline.height, physical(baseline.height));
            for percent in (50..=75).chain((50..=75).rev()) {
                let (_, opened) = Geometry::open(AREA, dpi, percent);
                assert_eq!(opened, lens_scale_manager(baseline, percent));
                let size = session.rescale(percent, dpi as i32).unwrap();
                assert_eq!((size.width, size.height), (opened.width, opened.height));
            }
        }
    }

    #[test]
    fn scale_in_fullscreen_updates_only_the_future_windowed_size() {
        let (mut session, initial) = Geometry::open(AREA, 120, 75);
        let full = Rect {
            height: 1080,
            ..AREA
        };
        assert_eq!(session.toggle(initial, AREA, full, 120), full);
        assert!(session.fullscreen());
        assert!(session.rescale(50, 144).is_none());
        let next = Rect {
            x: 40,
            y: 20,
            width: 1280,
            height: 720,
        };
        let restored = session.toggle(full, next, next, 144);
        assert!(!session.fullscreen());
        assert_eq!(
            restored,
            lens_restore_window(lens_scale_manager(initial, 50), AREA, next, 120, 144)
        );
        let repeated = session.rescale(50, 144).unwrap();
        assert_eq!(
            (repeated.width, repeated.height),
            (restored.width, restored.height)
        );
    }

    #[test]
    fn manual_resize_resets_reference_without_accumulating_rounding_error() {
        let (mut session, _) = Geometry::open(AREA, 96, 50);
        session.remember(
            Rect {
                width: 900,
                height: 640,
                ..AREA
            },
            120,
        );
        let scaled = session.rescale(75, 144).unwrap();
        assert_eq!((scaled.width, scaled.height), (1620, 1152));
        let back = session.rescale(50, 120).unwrap();
        assert_eq!((back.width, back.height), (900, 640));
    }
}

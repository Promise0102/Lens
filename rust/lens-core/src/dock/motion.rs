//! Closed-form under-damped springs. Keep velocity when a target changes.
use super::layout::{Rect, lens_dock_magnification};
#[derive(Clone, Copy, Default)]
#[repr(C)]
pub struct Spring {
    pub(crate) value: f32,
    pub(crate) velocity: f32,
}
impl Spring {
    pub(crate) fn step(
        &mut self,
        target: f32,
        dt: f32,
        omega: f32,
        zeta: f32,
        epsilon: f32,
        reduced: bool,
    ) -> bool {
        if reduced {
            self.value = target;
            self.velocity = 0.;
            return false;
        }
        if dt <= 0. {
            return self.value != target;
        }
        let decay = zeta * omega;
        let frequency = omega * (1. - zeta * zeta).sqrt();
        let delta = self.value - target;
        let fall = (-decay * dt).exp();
        let cosine = (frequency * dt).cos();
        let sine = (frequency * dt).sin();
        let v = self.velocity;
        self.value = target + fall * (delta * cosine + (v + decay * delta) * sine / frequency);
        self.velocity =
            fall * (v * cosine - (decay * v + omega * omega * delta) * sine / frequency);
        if (self.value - target).abs() <= epsilon && (self.velocity.abs() <= epsilon * omega) {
            self.value = target;
            self.velocity = 0.;
            return false;
        }
        true
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_spring(
    s: &mut Spring,
    target: f32,
    dt: f32,
    omega: f32,
    zeta: f32,
    epsilon: f32,
    reduced: bool,
) -> bool {
    s.step(target, dt, omega, zeta, epsilon, reduced)
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Motion {
    pub(super) scale: Spring,
    pub(super) offset: Spring,
    pub(super) lift: Spring,
    pub(super) running: Spring,
    pub(super) press: Spring,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_tick(
    m: &mut Motion,
    dt: f32,
    x: f32,
    slot: Rect,
    spacing: f32,
    tracking: bool,
    in_row: bool,
    lower: bool,
    dragged: bool,
    removing: bool,
    down: bool,
    running: bool,
    reduced: bool,
) -> bool {
    let target = if dragged {
        if removing { 0. } else { 1.12 }
    } else if tracking && in_row {
        let zoom = lens_dock_magnification((x - (slot.x + slot.w / 2.)).abs(), spacing);
        if lower { 1. + (zoom - 1.) * 0.64 } else { zoom }
    } else {
        1.
    };
    let (omega, zeta) = if tracking { (78., 0.84) } else { (24., 0.68) };
    m.scale.step(target, dt, omega, zeta, 0.0005, reduced)
        | m.offset.step(0., dt, 26., 0.78, 0.05, reduced)
        | m.lift
            .step(if dragged { 12. } else { 0. }, dt, 26., 0.78, 0.05, reduced)
        | m.press
            .step(down as i32 as f32, dt, 60., 0.86, 0.01, reduced)
        | m.running
            .step(running as i32 as f32, dt, 42., 0.85, 0.01, reduced)
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_label(
    opacity: &mut Spring,
    index: &mut usize,
    hover: usize,
    visible: bool,
    dt: f32,
    reduced: bool,
) -> bool {
    if visible && *index != hover {
        *index = hover;
        *opacity = Spring {
            value: 0.65,
            velocity: 0.,
        };
    }
    let moving = opacity.step(visible as i32 as f32, dt, 64., 0.92, 0.01, reduced);
    if !visible && opacity.value <= 0.01 {
        *index = usize::MAX;
    }
    moving
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_tick(
    x: &mut Spring,
    y: &mut Spring,
    fade: &mut Spring,
    dt: f32,
    closing: bool,
    close: f32,
    reduced: bool,
) -> bool {
    if closing {
        x.step(close, dt, 30., 0.9, 0.002, reduced);
        y.step(close, dt, 30., 0.9, 0.002, reduced);
        fade.step(0., dt, 30., 0.9, 0.002, reduced)
    } else {
        x.step(1., dt, 17., 0.97, 0.001, reduced)
            | y.step(1., dt, 17., 0.97, 0.001, reduced)
            | fade.step(1., dt, 17.32, 0.98, 0.002, reduced)
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_launchpad_tile_tick(
    x: &mut Spring,
    y: &mut Spring,
    scale: &mut Spring,
    cell: Rect,
    dt: f32,
    hover: bool,
    drag: bool,
    reduced: bool,
) -> bool {
    x.step(cell.x, dt, 26., 0.78, 0.05, reduced)
        | y.step(cell.y, dt, 26., 0.78, 0.05, reduced)
        | scale.step(
            if drag {
                1.12
            } else if hover {
                1.06
            } else {
                1.
            },
            dt,
            24.,
            0.68,
            0.0005,
            reduced,
        )
}
#[repr(C)]
#[derive(Default, Debug)]
pub struct Preview {
    pub(super) alpha: f64,
    dx: i32,
    dy: i32,
    opacity: u8,
    pub(super) done: bool,
}
pub(super) fn lens_dock_preview(
    elapsed: f64,
    alpha: f64,
    dpi: u32,
    edge: i32,
    fading: bool,
    paging: bool,
    animate: bool,
) -> Preview {
    let p = if animate {
        (elapsed / if fading || paging { 0.10 } else { 0.22 }).clamp(0., 1.)
    } else {
        1.
    };
    let remaining = (1. - p) * (1. - p) * (1. - p);
    let alpha = if fading {
        alpha
    } else {
        1. - remaining * if paging { 0.4 } else { 1. }
    };
    let offset = if paging {
        0
    } else {
        (36. * dpi as f64 / 96. * (1. - alpha)).round() as i32
    };
    let opacity = (255. * alpha * if fading { 1. - p * p } else { 1. }).round() as u8;
    let (dx, dy) = match edge {
        1 => (0, -offset),
        2 => (-offset, 0),
        3 => (offset, 0),
        _ => (0, offset),
    };
    Preview {
        alpha,
        dx,
        dy,
        opacity,
        done: p >= 1.,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn immediate_hover_and_reduced_motion() {
        let mut opacity = Spring::default();
        let mut label = usize::MAX;
        assert!(lens_dock_label(
            &mut opacity,
            &mut label,
            2,
            true,
            1. / 90.,
            false
        ));
        assert!(opacity.value >= 0.65);
        lens_dock_label(&mut opacity, &mut label, 4, true, 1. / 90., false);
        assert_eq!(label, 4);
        assert!(!lens_dock_label(
            &mut opacity,
            &mut label,
            4,
            false,
            1. / 90.,
            true
        ));
        assert_eq!(label, usize::MAX);
        assert_eq!((opacity.value, opacity.velocity), (0., 0.));
    }
    #[test]
    fn preview_can_fade_mid_slide_and_page_in_place() {
        let frame = lens_dock_preview(0.03, 0., 144, 2, false, false, true);
        assert!(frame.dx < 0 && frame.alpha > 0. && frame.alpha < 1.);
        let exit = lens_dock_preview(0., frame.alpha, 144, 2, true, false, true);
        assert_eq!((exit.dx, exit.opacity), (frame.dx, frame.opacity));
        let next = lens_dock_preview(0., 0., 144, 0, false, true, true);
        assert_eq!((next.dy, next.opacity), (0, 153));
        assert_eq!(
            lens_dock_preview(0., 0., 144, 0, false, false, false).opacity,
            255
        );
    }
}

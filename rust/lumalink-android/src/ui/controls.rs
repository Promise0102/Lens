//! The host supplies the measured slot, text, theme and event samples. Do not
//! send text-field values, passwords or clipboard content through this interface.
use super::{Op, Rect, android::paint, color};
use jni::{
    JNIEnv,
    objects::{JFloatArray, JObject},
    sys::{jfloat, jint},
};

fn alpha(c: u32, k: f32) -> u32 {
    color(c, ((c >> 24) as f32 / 255.) * k)
}

// IDs shared with RustControls.kt. Width, height, state interpolation, phase,
// stroke width and press intensity are in logical units (independent of DPI).
fn control(kind: i32, m: [f32; 6], fill: u32, ink: u32, edge: u32) -> Vec<Op<'static>> {
    let [w, h, value, phase, stroke, press] = m;
    let mut out = Vec::with_capacity(5);
    if w <= 0. || h <= 0. || !m.iter().all(|x| x.is_finite()) {
        return out;
    }
    let radius = (w.min(h) * 0.5).min(16.);
    let center = (w / 2., h / 2.);
    let t = value.clamp(0., 1.);
    let press = press.clamp(0., 1.);
    let full = Rect(0., 0., w, h);
    let line = |x, y, u, v, s, c| Op::Line([x, y, u, v], s, c);
    let solid = |r: Rect, k: f32, c| Op::Box(r, k.min(r.2.min(r.3) * 0.5).max(0.), c);
    match kind {
        // Pixel-aligned paragraph. The platform has already shaped the run
        // within the maximum width. Respect the parent's minimum width as
        // extra space on the appropriate side, not a wider wrap measure.
        23 if value >= 0. && phase >= 0. => {
            let space = (w - value).max(0.);
            let x = if stroke == 1. {
                (space * 0.5).round()
            } else if (stroke == 2.) != (press > 0.) {
                space
            } else {
                0.
            };
            out.push(Op::Paragraph(Rect(x, 0., w, h.min(phase)), ink));
        }
        25 => {
            // A small palette may be narrower than 42dp. Keep the selected
            // ring circular and separated from the actual colour sample.
            let (x, y) = center;
            let r = x.min(y);
            let dot = (r - 4.).max(0.);
            out.push(solid(Rect(x - dot, y - dot, 2. * dot, 2. * dot), dot, fill));
            if t > 0. && r > 4. {
                let point = |index| {
                    let (s, c) = (std::f32::consts::TAU * index as f32 / 40.).sin_cos();
                    (x + (r - 1.) * c, y + (r - 1.) * s)
                };
                for n in 0..40 {
                    let (a, b) = point(n);
                    let (u, v) = point(n + 1);
                    out.push(line(a, b, u, v, 2., alpha(ink, t)));
                }
            }
        }
        24 => {
            // The focus rail stays visible when pointer contact ends.
            if t > 0. {
                out.push(solid(full, radius.min(10.), alpha(ink, 0.14 * t)));
            }
            if phase > 0. && w >= 4. && h >= 4. {
                out.push(line(2., h - 2., w - 2., h - 2., 2., ink));
            }
        }
        1..=5 => {
            // action, outline, ghost, icon, selectable chip
            let k = if kind == 4 { w.min(h) * 0.5 } else { radius };
            let inset = (press * 1.3).min(k * 0.2);
            let r = full.inset(inset);
            if kind == 2 || kind == 5 {
                // Stroke with straight edges and round corner joins. The interior
                // may be translucent, so avoid stacking opaque outline fills.
                out.push(solid(r, k, alpha(edge, 0.35)));
                if w > 2. && h > 2. {
                    out.push(solid(r.inset(1.), k - 1., fill))
                }
            } else if fill >> 24 != 0 {
                out.push(solid(r, k, fill))
            }
            if kind == 5 && t > 0. {
                out.push(solid(r, k, alpha(ink, 0.15 * t)))
            }
            if press > 0. {
                out.push(solid(r, k, alpha(ink, 0.15 * press)))
            }
        }
        6 => {
            // dialog
            let k = 26_f32.min(w.min(h) / 2.);
            out.push(solid(full, k, edge));
            if w > 2. && h > 2. {
                out.push(solid(full.inset(1.), k - 1., fill))
            }
        }
        7 => {
            // editable field, including focus and validation states
            let thickness = (1. + t).min(radius * 0.5);
            out.push(solid(full, radius, edge));
            out.push(solid(full.inset(thickness), radius - thickness, fill));
            let half = (w * 0.5 - radius).max(0.) * t;
            if half > 0. {
                out.push(line(
                    center.0 - half,
                    h - 1.,
                    center.0 + half,
                    h - 1.,
                    2.,
                    ink,
                ))
            }
        }
        8 | 9 => {
            // radio and check box
            let (x, y) = center;
            let r = radius.min(10.);
            let corner = if kind == 8 { r } else { 5. };
            let rect = Rect(x - r, y - r, 2. * r, 2. * r);
            out.push(solid(rect, corner, edge));
            if r > 2. {
                out.push(solid(rect.inset(2.), corner - 2., fill))
            }
            if t > 0. && kind == 8 {
                out.push(solid(rect.inset(r * (1. - 0.55 * t)), r, ink))
            } else if t > 0. {
                out.push(solid(rect, corner, alpha(ink, t)));
                let a = (t * 3.).min(1.);
                let b = ((t - 1. / 3.) * 1.5).max(0.);
                out.push(line(x - 5., y, x - 5. + 3.5 * a, y + 3.5 * a, 2.2, fill));
                if b > 0. {
                    out.push(line(
                        x - 1.5,
                        y + 3.5,
                        x - 1.5 + 7. * b,
                        y + 3.5 - 7. * b,
                        2.2,
                        fill,
                    ))
                }
            }
        }
        10 => {
            let (x, y) = center;
            out.push(solid(Rect(x - 23., y - 13., 46., 26.), 13., edge));
            out.push(solid(Rect(x - 23., y - 13., 46., 26.), 13., alpha(ink, t)));
            out.push(solid(
                Rect(
                    x - 20. + 20. * if phase > 0. { 1. - t } else { t },
                    y - 10.,
                    20.,
                    20.,
                ),
                10.,
                fill,
            ))
        }
        11 => {
            // linear progress
            out.push(solid(full, h / 2., edge));
            let (left, width) = if value < 0. {
                (0.34 - 0.34 * (std::f32::consts::TAU * phase).cos(), 0.32)
            } else {
                (0., t)
            };
            if width > 0. {
                out.push(solid(
                    Rect(
                        w * if stroke < 0. {
                            (1. - left - width).max(0.)
                        } else {
                            left
                        },
                        0.,
                        w * width,
                        h,
                    ),
                    h / 2.,
                    ink,
                ))
            }
        }
        12 => {
            // short connected segments, rounded by the Android rasterizer
            use std::f32::consts::{FRAC_PI_2, TAU};
            let stroke = stroke.clamp(0.5, w.min(h).max(0.5));
            let radius = (w.min(h) - stroke).max(0.) * 0.5;
            let (start, sweep) = if value < 0. {
                (TAU * phase - FRAC_PI_2, 0.52 - 0.31 * (TAU * phase).cos())
            } else {
                (-FRAC_PI_2, t)
            };
            if sweep > 0. {
                let count = (sweep * 36.).ceil() as i32;
                let point = |n: i32| {
                    let (s, c) = (start + TAU * sweep * n as f32 / count as f32).sin_cos();
                    (center.0 + radius * c, center.1 + radius * s)
                };
                for n in 0..count {
                    let (x, y) = point(n);
                    let (u, v) = point(n + 1);
                    out.push(line(x, y, u, v, stroke, ink))
                }
            }
        }
        13 => {
            // thread selector
            let inset = (w / 2.).min(12.);
            let rtl = phase > 0.;
            let x = inset + (w - inset * 2.) * if rtl { 1. - t } else { t };
            let y = center.1;
            out.push(line(inset, y, w - inset, y, 5., edge));
            let origin = if rtl { w - inset } else { inset };
            if x != origin {
                out.push(line(origin, y, x, y, 5., ink))
            }
            let r = (9. + press * 2.).min(inset);
            out.push(solid(Rect(x - r, y - r, r * 2., r * 2.), r, ink));
            if r > 4. {
                out.push(solid(Rect(x - 3., y - 3., 6., 6.), 3., fill))
            }
        }
        14 => {
            // top bar, below the platform insets
            out.push(solid(full, 0., fill));
            out.push(solid(Rect(0., h - 0.75, w, 0.75), 0., alpha(edge, 0.45)))
        }
        15 => out.push(solid(full, 0., edge)),
        16 => out.push(solid(full, 20., fill)),
        17 => out.push(solid(full, 0., fill)),
        18 => out.push(solid(full, 4., fill)),
        19 if press > 0. => {
            let k = press.min(radius / 2.);
            out.push(solid(full.inset(k), 5. * press, alpha(ink, 0.14 * press)));
        }
        20 => {
            let half = (w * 0.5).min(if h <= 22. { 18. } else { 16. });
            let bar = 4_f32.min(h);
            let y = if h <= 22. {
                12_f32.min(h - bar)
            } else {
                (h - bar) / 2.
            };
            out.push(solid(Rect(center.0 - half, y, 2. * half, bar), 2., ink));
        }
        22 => {
            // Cards have opaque interiors. Non-uniform bubbles and sheets
            // use their own child clip mask and send a zero outer radius.
            let corner = phase.clamp(0., w.min(h) / 2.);
            let border = stroke.clamp(0., w.min(h) / 2.);
            if border > 0. && edge >> 24 != 0 {
                out.push(solid(full, corner, edge));
            }
            if fill >> 24 != 0 && border * 2. < w.min(h) {
                out.push(solid(full.inset(border), corner - border, fill));
            }
            if press > 0. {
                out.push(solid(full, corner, alpha(ink, 0.13 * press)));
            }
        }
        21 => {
            // Fill the lower corners of the opaque sharing surface.
            let k = 28_f32.min(w.min(h) / 2.);
            out.push(solid(full, k, fill));
            out.push(solid(Rect(0., h - k, w, k), 0., fill));
        }
        _ => (),
    }
    out
}

// The host passes layout direction and keyboard focus with the style.
// Compose the focus rail in the same command list as the control itself.
fn chrome(flags: i32, mut m: [f32; 6], fill: u32, ink: u32, edge: u32) -> Vec<Op<'static>> {
    let kind = flags & 0xff;
    if flags & 0x100 != 0 {
        match kind {
            10 | 13 => m[3] = 1.,
            11 => m[4] = -m[4],
            _ => (),
        }
    }
    let mut ops = control(kind, m, fill, ink, edge);
    if flags & 0x200 != 0 && kind != 7 {
        m[2] = 0.;
        m[3] = 1.;
        ops.extend(control(24, m, 0, ink, 0));
    }
    ops
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_ui_rust_RustUi_control(
    mut env: JNIEnv,
    _: JObject,
    kind: jint,
    metrics: JFloatArray,
    fill: jint,
    ink: jint,
    edge: jint,
    surface: JObject,
) {
    let mut m = [0.; 6];
    if surface.is_null() || env.get_float_array_region(metrics, 0, &mut m).is_err() {
        return;
    }
    let ops = chrome(kind, m, fill as u32, ink as u32, edge as u32);
    let _ = paint(&mut env, &surface, &ops);
}

// A fling is integrated analytically. Return the residual speed to the parent
// on boundary contact. dt in seconds; both signs use the same drag constant.
pub(super) fn motion(kind: i32, value: f32, dt: f32, span: f32) -> f32 {
    if ![value, dt, span].iter().all(|x| x.is_finite()) {
        return 0.;
    }
    match kind {
        0 => value * (-5.4 * dt.max(0.)).exp(),
        1 => value * (-(-5.4 * dt.max(0.)).exp_m1()) / 5.4,
        2 if span > 24. => {
            let steps = dt.clamp(1., 10000.).round();
            (((value - 12.) / (span - 24.)).clamp(0., 1.) * steps).round() / steps
        }
        // Pull distance, visible resistance, fresh travel and the 7/8 release
        // threshold are distinct. A re-grab inherits position only.
        3 if span > 0. => (value + dt).clamp(0., 2. * span),
        4 if span > 0. => value / (1. + value.max(0.) / (2. * span)),
        5 if span >= 0. => (value + dt).clamp(0., span),
        6 if span > 0. => u8::from(value >= span * if dt > 0. { 0.875 } else { 1. }) as f32,
        7 | 8 | 11 | 12 | 16 | 18 | 21 => {
            let duration = match kind {
                18 if span > value => 180., // sheet content follows the moving platform anchor
                18 => 150.,
                21 => 260.,                 // pull rebound and list return
                8 => 130.,                  // press
                11 => 200.,                 // page and disclosure arrow
                12 if span > value => 120., // menu opening
                12 => 75.,                  // menu closing
                16 => 180.,                 // link surface
                _ => 210.,
            };
            let t = super::ease(dt * 210. / duration);
            if t >= 1. {
                span
            } else {
                super::mix(value, span, t)
            }
        }
        22 => (value * 1.25).clamp(0., 1.), // page opacity
        23 if span.abs() >= 1. => (1. - value.clamp(0., 1.)) * dt / span,
        25 => (value.clamp(0., 1.) * dt.max(0.)).round(), // disclosure height
        26 => (1. - value.clamp(0., 1.)) * dt.max(0.) / 2., // feedback
        27 => (1. - value.clamp(0., 1.)) * dt.max(0.),    // share sheet
        29 if value > 0. => 1.,                           // pressed
        29 if span > 0. => 0.72,                          // focused
        29 if dt > 0. => 0.45,                            // hovered
        30 => value.max(span * 0.55),                     // down + up between two frames
        34 if dt > 0. => 0.32 * (1. - value / dt).clamp(0., 1.),
        31 => 0.96 + 0.04 * value.clamp(0., 1.), // dialog scale
        // Lazy-item coordinates and opacity. Match the cubic curve's
        // derivative in units per second, including zero terminal velocity.
        32 | 33 => {
            let duration = motion(28, 0., 0., 0.);
            let t = (dt / duration).clamp(0., 1.);
            if kind == 33 {
                3000. * (span - value) * (1. - t).powi(2) / duration
            } else if t >= 1. {
                span
            } else {
                super::mix(value, span, super::ease(t * 210.))
            }
        }
        28 => 180., // platform item placement and content size
        9 => dt.rem_euclid(1100.) / 1100.,
        10 => (value + if dt == 0. { 24. } else { 40. }).ceil().max(48.),
        17 if dt > -96. => 18., // edge auto-scroll: distances to viewport boundaries
        17 if value < 96. => -18.,
        19 => 0.85 + 0.15 * value.clamp(0., 1.),
        20 => 8. * dt.max(0.) * (1. - value.clamp(0., 1.)),
        13 => (value + dt).max(0.), // sheet drag, pixels
        // Critically damped spring, stiffness 400. Re-grabbing cancels this
        // frame source and takes the currently displayed offset.
        14 => {
            let time = dt.max(0.) * 0.020;
            let residual = (value - span) * (1. + time) * (-time).exp();
            if residual.abs() <= 0.01 {
                span
            } else {
                span + residual
            }
        }
        15 => 0.8 + value.clamp(0., 1.) * 0.2, // menu scale
        _ => 0.,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_ui_rust_RustUi_motion(
    _: JNIEnv,
    _: JObject,
    kind: jint,
    value: jfloat,
    elapsed: jfloat,
    span: jfloat,
) -> jfloat {
    motion(kind, value, elapsed, span)
}

// The low bits identify the primary action. Additional actions never enable
// sharing incomplete text or copying an unverified local download.
pub(super) fn history(kind: i32, flags: i32) -> i32 {
    const RESEND: i32 = 8;
    const SHARE: i32 = 16;
    const COPY_DOWNLOAD: i32 = 32;
    const SYSTEM_SHARE: i32 = 64;
    let incoming = flags & 1 != 0;
    let has_files = flags & 2 != 0;
    let readable = flags & 4 != 0;
    let complete = flags & 8 != 0;
    let standalone = flags & 16 != 0;
    let file_share = if has_files { SHARE | SYSTEM_SHARE } else { 0 };
    match kind {
        0 => {
            SYSTEM_SHARE
                | if readable && complete {
                    1 | RESEND | SHARE
                } else {
                    i32::from(readable)
                }
        }
        1 | 2 => {
            (kind + 1)
                | RESEND
                | file_share
                | if incoming && standalone && has_files {
                    COPY_DOWNLOAD
                } else {
                    0
                }
        }
        3 if incoming => 4 | RESEND | file_share,
        3 => 5 | file_share,
        _ => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_ui_rust_RustUi_history(
    _: JNIEnv,
    _: JObject,
    kind: jint,
    flags: jint,
) -> jint {
    history(kind, flags)
}

// No launch request is produced by recomposition, a stale permission result,
// dismissal or a second tap after the foreground session has stopped.
pub(super) fn command(event: i32, flags: i32) -> i32 {
    let running = flags & 1 != 0;
    let active = flags & 2 != 0;
    let permission_required = flags & 4 != 0;
    let granted = flags & 8 != 0;
    match event {
        0 if active => 2,  // stop
        0 if running => 1, // show explicit consent
        1 if running && !active && permission_required => 3,
        1 if running && !active => 4,
        2 if running && !active && granted => 4,
        1 | 2 if !active => 5, // explain why it wasn't started
        4 if flags == 3 => 6,  // touch released AND armed, not a fling or cancel
        5 if flags == 3 => 7,  // enabled control and pointer released inside
        _ => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_ui_rust_RustUi_command(
    _: JNIEnv,
    _: JObject,
    event: jint,
    flags: jint,
) -> jint {
    command(event, flags)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_surfaces_and_retargets_preserve_their_bounds() {
        let ops = control(
            22,
            [96., 52., 0., 14., 1., 0.5],
            0xff112233,
            0xffaabbcc,
            0xff334455,
        );
        assert_eq!(ops.len(), 3);
        assert!(matches!(
            ops[1],
            Op::Box(Rect(1., 1., 94., 50.), 13., 0xff112233)
        ));
        assert!(control(22, [20., 24., 0., 9., 0., 0.], 0, 0, 0).is_empty());
        for track in [11, 18, 21] {
            let p = motion(track, 0., 64., 1.);
            assert!((0.0..1.).contains(&p));
            assert_eq!(motion(track, p, 0., 0.), p);
            assert_eq!(motion(track, p, 300., 0.), 0.);
            assert_eq!(motion(track, 0., 300., 1.), 1.);
        }
        assert_eq!(motion(23, 0., 1080., -10.), -108.);
        assert_eq!(motion(23, 1., 1080., 5.), 0.);
        for kind in 25..=27 {
            for i in 0..=125 {
                assert!((0.0..=480.).contains(&motion(kind, i as f32 / 100., 480., 0.)));
            }
        }
    }

    #[test]
    fn interrupted_motion_restarts_at_the_displayed_position() {
        let mid = motion(7, 0., 75., 1.);
        assert!(mid > 0. && mid < 1.);
        assert_eq!(motion(7, mid, 0., 0.), mid);
        assert_eq!(motion(7, mid, 210., 0.), 0.);
        assert_eq!(motion(8, 0., 130., 1.), 1.);
        assert_eq!(motion(9, 0., 1100., 0.), 0.);
        for flags in 0..3 {
            assert_eq!(command(5, flags), 0)
        }
        assert_eq!(command(5, 3), 7);
    }
    #[test]
    fn sheet_return_is_monotone_and_menu_reversal_continues_from_displayed_scale() {
        assert_eq!(motion(13, 10., -20., 0.), 0.);
        assert_eq!(motion(13, 30., 15., 0.), 45.);
        let mut previous = 96.;
        for ms in 0..1000 {
            let next = motion(14, 96., ms as f32, 0.);
            assert!((0. ..=previous).contains(&next));
            previous = next;
        }
        assert_eq!(previous, 0.);
        let mid = motion(12, 0., 30., 1.);
        assert_eq!(motion(12, mid, 0., 0.), mid);
        assert_eq!(motion(12, mid, 75., 0.), 0.);
        assert_eq!(motion(12, 0., 120., 1.), 1.);
        assert_eq!(motion(11, 0., 200., 180.), 180.);
        assert_eq!(motion(15, 0., 0., 0.), 0.8);
        assert_eq!(motion(15, 1., 0., 0.), 1.);
    }
    #[test]
    fn history_preserves_partial_text_and_transfer_direction() {
        assert_eq!(history(0, 0), 64);
        assert_eq!(history(0, 4), 65);
        assert_eq!(history(0, 12), 64 | 1 | 8 | 16);
        assert_eq!(history(3, 1), 4 | 8);
        assert_eq!(history(3, 2), 5 | 16 | 64);
        assert_eq!(history(1, 19), 2 | 8 | 16 | 32 | 64);
        assert_eq!(history(2, 18), 3 | 8 | 16 | 64);
        assert_eq!(history(-1, 31), 0);
    }
    #[test]
    fn a_regrab_never_inherits_a_clipboard_swap() {
        assert_eq!(motion(3, 96., 900., 96.), 192.);
        assert_eq!(motion(4, 96., 0., 96.), 64.);
        assert_eq!(motion(5, 0., 8., 98.), 8.);
        assert_eq!(motion(6, 90., 0., 96.), 0.);
        assert_eq!(motion(6, 90., 1., 96.), 1.);
        assert_eq!(motion(6, 83., 1., 96.), 0.);
        for flags in [0, 1, 2] {
            assert_eq!(command(4, flags), 0);
        }
        assert_eq!(command(4, 3), 6);
    }
    #[test]
    fn list_feedback_survives_fast_release_and_retains_keyboard_focus() {
        assert_eq!(motion(29, 1., 1., 1.), 1.);
        assert_eq!(motion(29, 0., 1., 1.), 0.72);
        assert_eq!(motion(29, 0., 1., 0.), 0.45);
        assert_eq!(motion(29, 0., 0., 0.), 0.);
        assert_eq!(motion(30, 0., 0., 1.), 0.55);
        assert_eq!(motion(30, 0.9, 0., 1.), 0.9);
        let focused = control(24, [300., 48., 0., 1., 0., 0.], 0, 0xff9988ff, 0);
        assert!(matches!(focused[..], [Op::Line(_, 2., 0xff9988ff)]));
        assert!(control(24, [300., 48., 0., 0., 0., 0.], 0, 0xff9988ff, 0).is_empty());
    }
    #[test]
    fn text_uses_physical_pixels_and_never_overdraws_a_short_parent() {
        for (alignment, rtl, x) in [(0., 0., 0.), (0., 1., 41.), (1., 0., 21.), (2., 1., 0.)] {
            let p = control(23, [101., 30., 60., 90., alignment, rtl], 0, 0x99223344, 0);
            assert!(matches!(p[0],Op::Paragraph(Rect(dx,0.,101.,30.),0x99223344) if dx==x));
        }
        assert!(control(23, [0., 48., 20., 36., 0., 0.], 0, 0, 0).is_empty());
    }
    #[test]
    fn control_geometry_is_bounded_and_determinate_zero_is_empty() {
        for kind in 1..=21 {
            for value in [-1., 0., 0.5, 1., 2.] {
                let ops = control(
                    kind,
                    [112., 48., value, 0.8, 3., 0.7],
                    0xffffffff,
                    0xff334455,
                    0xffaaaaaa,
                );
                if kind == 12 && value == 0. {
                    assert!(ops.is_empty());
                    continue;
                }
                assert!(!ops.is_empty());
                for o in ops {
                    match o {
                        Op::Box(Rect(x, y, w, h), _, _) => {
                            assert!(x >= 0. && y >= 0. && x + w <= 112.001 && y + h <= 48.001)
                        }
                        Op::Line([x, y, u, v], _, _) => {
                            assert!(x >= 0. && y >= 0. && u <= 112.001 && v <= 48.001)
                        }
                        _ => unreachable!(),
                    }
                }
            }
        }
        assert!(control(90, [1.; 6], 0, 0, 0).is_empty());
        assert!(control(3, [f32::NAN; 6], 0, 0, 0).is_empty());
    }
    #[test]
    fn rtl_and_focus_composite_in_one_frame_without_a_second_field_rail() {
        let m = [104., 48., 0.25, 0., 0., 0.];
        let slider = chrome(13 | 0x300, m, 1, 2, 3);
        assert!(matches!(slider[2], Op::Box(Rect(63., _, _, _), _, _)));
        assert!(matches!(slider.last(), Some(Op::Line(_, 2., 2))));
        assert_eq!(slider.len(), control(13, m, 1, 2, 3).len() + 1);
        assert_eq!(
            chrome(7 | 0x200, m, 1, 2, 3).len(),
            control(7, m, 1, 2, 3).len()
        );
    }

    #[test]
    fn slider_track_and_switch_mirror_their_thumb_but_not_the_value() {
        for rtl in [0., 1.] {
            let slider = control(13, [104., 48., 0.25, rtl, 0., 0.], 1, 2, 3);
            assert!(matches!(slider[2],Op::Box(Rect(x,_,_,_),_,_) if x == 23. + rtl*40.));
            let toggle = control(10, [52., 32., 1., rtl, 0., 0.], 1, 2, 3);
            assert!(matches!(toggle[2],Op::Box(Rect(x,_,_,_),_,_) if x == 26. - rtl*20.));
            let bar = control(
                11,
                [80., 4., 0.25, 0., if rtl == 0. { 4. } else { -4. }, 0.],
                1,
                2,
                3,
            );
            assert!(matches!(bar[1],Op::Box(Rect(x,_,20.,_),_,_) if x == rtl*60.));
        }
        for n in [4., 12., 34., 42.] {
            for op in control(25, [n, 42., 1., 0., 0., 0.], 1, 2, 3) {
                if let Op::Line([x, y, _, _], _, _) = op {
                    assert!((0. ..=n).contains(&x) && (0. ..=42.).contains(&y));
                }
            }
        }
    }

    #[test]
    fn list_velocity_matches_cubic_samples_and_reaches_zero() {
        for (a, b) in [(-640., 120.), (1., 0.)] {
            assert_eq!(motion(32, a, 0., b), a);
            assert_eq!(motion(32, a, 180., b), b);
            assert_eq!(motion(33, a, 180., b), 0.);
            for t in [5., 75., 120.] {
                let derivative = (motion(32, a, t + 0.5, b) - motion(32, a, t - 0.5, b)) * 1000.;
                assert!((motion(33, a, t, b) - derivative).abs() < 0.35);
            }
        }
    }

    #[test]
    fn scrolling_is_independent_of_refresh_rate() {
        for v in [-810., 200., 7930.] {
            let one = motion(1, v, 1. / 30., 0.);
            let two =
                motion(1, v, 1. / 60., 0.) + motion(1, motion(0, v, 1. / 60., 0.), 1. / 60., 0.);
            assert!((one - two).abs() < 0.001);
            assert!(motion(0, v, 1., 0.).abs() < v.abs());
        }
    }
    #[test]
    fn thread_selector_clamps_and_snaps() {
        for (x, t) in [(-1., 0.), (12., 0.), (52., 0.5), (95., 1.), (622., 1.)] {
            assert_eq!(motion(2, x, 4., 104.), t)
        }
        assert_eq!(motion(2, f32::INFINITY, 3., 104.), 0.);
    }
    #[test]
    fn background_link_requires_running_session_and_explicit_consent() {
        for mask in 0..16 {
            assert_ne!(command(0, mask), 4);
            if mask & 1 == 0 || mask & 2 != 0 {
                assert_ne!(command(1, mask), 4);
                assert_ne!(command(2, mask), 4);
            }
            if mask & 8 == 0 {
                assert_ne!(command(2, mask), 4);
            }
            assert_eq!(command(3, mask), 0);
        }
        assert_eq!(command(0, 1), 1);
        assert_eq!(command(0, 2), 2);
        assert_eq!(command(1, 5), 3);
        assert_eq!(command(1, 1), 4);
        assert_eq!(command(2, 9), 4);
    }
}

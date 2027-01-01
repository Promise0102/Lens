//! Window coordinates and content constraints for the Android host. The
//! placement buffer contains pixels unless both sides explicitly use dp.
use jni::{
    JNIEnv,
    objects::{JIntArray, JObject},
    sys::{jboolean, jfloat, jint},
};

fn page(slots: &mut [i32], gap: i32) {
    let [
        width,
        height,
        left,
        top,
        right,
        bottom,
        bar,
        fw,
        fh,
        sw,
        sh,
        rtl,
    ] = *slots
    else {
        return;
    };
    let left = left.clamp(0, width);
    let right = right.clamp(0, width - left);
    let bottom = bottom.clamp(0, height);
    let usable = width - left - right;
    let end = height - bottom;
    let overlay = |size: i32, space: i32| size.clamp(0, space);
    let dx = usable - overlay(fw, usable);
    let inset = gap.min(dx);
    let fab_x = left + if rtl != 0 { inset } else { dx - inset };
    let fab_y = if fw > 0 && fh > 0 {
        (end - overlay(fh, end) - gap).max(0)
    } else {
        end
    };
    let snack_x = left + (usable - overlay(sw, usable)) / 2;
    let snack_y = (fab_y - overlay(sh, end)).max(0);
    let header = if bar > 0 { bar } else { top }.clamp(0, height);
    slots[..8].copy_from_slice(&[left, header, right, bottom, fab_x, fab_y, snack_x, snack_y]);
}

/// Insets have already been consumed by the Android root. The header may
/// scroll independently, leaving space for cards and the floating action.
pub(super) fn home_frame(input: &[i32]) -> Vec<i32> {
    let &[w, h, density, rtl, header, fab, sw, sh] = input else {
        return vec![];
    };
    if w < 0 || h < 0 || !(100..=32000).contains(&density) {
        return vec![];
    }
    let gap = (density * 16 + 500) / 1000;
    let side = fab.clamp(0, w.min(h.saturating_sub(gap).max(0)));
    let footer = if side > 0 { side + gap } else { 0 };
    let bar = header.clamp(0, (h / 5 * 3).min(h - footer));
    let mut rect = [w, h, 0, 0, 0, 0, bar, side, side, sw, sh, rtl];
    page(&mut rect, gap);
    vec![
        bar,
        h - bar,
        side,
        rect[4],
        rect[5],
        rect[6],
        rect[7].max(bar),
        sh.clamp(0, h - bar - footer),
    ]
}

// Prefer the leading edge and a downward opening. Flip before shifting.
// The pivot is at the centre of the anchor's intersection with the popup.
fn popup(slots: &mut [i32], margin: i32) {
    let [w, h, x0, y0, x1, y1, pw, ph, rtl] = *slots else {
        return;
    };
    let xmax = (w - pw).max(0);
    let ymax = (h - ph).max(0);
    let inset = margin.min(ymax / 2);
    let right = x1.saturating_sub(pw);
    let (start, other) = if rtl == 0 { (x0, right) } else { (right, x0) };
    let x = if (0..=xmax).contains(&start) {
        start
    } else {
        other.clamp(0, xmax)
    };
    let limits = inset..=ymax - inset;
    let above = y0.saturating_sub(ph);
    let y = if limits.contains(&y1) {
        y1
    } else if limits.contains(&above) {
        above
    } else if y0 > h.saturating_sub(y1) {
        above.clamp(inset, ymax - inset)
    } else {
        y1.clamp(inset, ymax - inset)
    };
    let pivot = |p0: i32, p1: i32, pos: i32, size: i32| {
        let relative = |p: i32| p.saturating_sub(pos).clamp(0, size);
        (relative(p0) + relative(p1)) / 2
    };
    slots[..4].copy_from_slice(&[x, y, pivot(x0, x1, x, pw), pivot(y0, y1, y, ph)]);
}

// Input and output use raw float bits for subpixel precision. Keep the same
// image point under the pinch centroid. Bound pan to the scaled, fitted bitmap
// rather than to the full viewport when the image has letterboxing.
fn preview(zoom: f32, slots: &mut [i32]) {
    let [s, x, y, w, h, iw, ih, cx, cy, dx, dy, double] = *slots else {
        return;
    };
    let [s, x, y, cx, cy, dx, dy] = [s, x, y, cx, cy, dx, dy].map(|n| f32::from_bits(n as u32));
    let [w, h, iw, ih] = [w, h, iw, ih].map(|n| n as f32);
    if ![s, x, y, cx, cy, dx, dy, zoom]
        .iter()
        .all(|n| n.is_finite())
        || w <= 0.
        || h <= 0.
        || iw <= 0.
        || ih <= 0.
        || !(1.0..=5.0).contains(&s)
    {
        return;
    }
    let next = if double != 0 {
        if s > 1.2 { 1. } else { 2.5 }
    } else {
        (s * zoom).clamp(1., 5.)
    };
    let fit = (w / iw).min(h / ih);
    let shift = |offset: f32, focus: f32, delta: f32, viewport: f32, bitmap: f32| {
        if next == 1. {
            return 0.;
        }
        let c = focus - viewport / 2.;
        let max = ((bitmap * fit * next - viewport) / 2.).max(0.);
        if max == 0. {
            return 0.;
        }
        (c + (offset - c) * (next / s) + delta).clamp(-max, max)
    };
    slots[..3].copy_from_slice(
        &[next, shift(x, cx, dx, w, iw), shift(y, cy, dy, h, ih)].map(|n| n.to_bits() as i32),
    );
}

// Keep the on-screen rectangle on reversal. A new measurement never
// resizes from a stale destination. Negative time disables motion.
fn content_size(elapsed: f32, slots: &mut [i32]) {
    let [w, h, from_w, from_h, to_w, to_h, next_w, next_h, _] = *slots else {
        return;
    };
    if next_w < 0 || next_h < 0 || !elapsed.is_finite() {
        return;
    }
    let target = [next_w, next_h];
    let instant = w < 0 || h < 0 || elapsed < 0.;
    let changed = target != [to_w, to_h];
    let from = if instant {
        target
    } else if changed {
        [w, h]
    } else {
        [from_w, from_h]
    };
    let t = if changed {
        0.
    } else {
        super::ease(elapsed * 210. / super::controls::motion(28, 0., 0., 0.))
    };
    let sample = |i: usize| {
        if t >= 1. || instant {
            target[i]
        } else {
            super::mix(from[i] as f32, target[i] as f32, t).round() as i32
        }
    };
    let shown = [sample(0), sample(1)];
    slots[..2].copy_from_slice(&shown);
    slots[2..4].copy_from_slice(&from);
    slots[4..6].copy_from_slice(&target);
    slots[8] = if shown == target {
        0
    } else if changed {
        2
    } else {
        1
    };
}

fn drag_shift(a: i32, top: i32, size: i32, b: i32, other: i32, height: i32) -> i32 {
    other.saturating_sub(top).saturating_add(if a < b {
        height.saturating_sub(size)
    } else {
        0
    })
}

fn place(kind: i32, sample: f32, slots: &mut [i32]) {
    if kind >= 15 {
        return super::interaction::place(kind, sample, slots);
    }
    if kind == 14 {
        return content_size(sample, slots);
    }
    if kind == 13 {
        return preview(sample, slots);
    }
    if kind == 6 {
        // A card moves only after crossing an adjacent visible midpoint.
        let [index, count, top, size, prev, ph, next, nh, ref frame @ ..] = *slots else {
            return;
        };
        let (offset, viewport) = match frame {
            [] => (sample, None),
            &[old, start, end] => (sample + f32::from_bits(old as u32), Some((start, end))),
            _ => return,
        };
        let center = |y: i32, height: i32| y as f32 + height as f32 / 2.;
        let dragged = center(top, size) + offset;
        let valid = offset.is_finite() && index >= 0 && index < count && size > 0;
        let (target, origin, height) =
            if valid && offset > 0. && index + 1 < count && nh > 0 && dragged > center(next, nh) {
                (index + 1, next, nh)
            } else if valid && offset < 0. && index > 0 && ph > 0 && dragged < center(prev, ph) {
                (index - 1, prev, ph)
            } else {
                (-1, top, size)
            };
        slots[0] = target;
        if let Some((start, end)) = viewport {
            let shift = drag_shift(index, top, size, target, origin, height);
            let relative = if offset.is_finite() {
                offset - shift as f32
            } else {
                0.
            };
            let y = origin as f32 + relative;
            let scroll = if valid && start < end {
                super::controls::motion(17, y - start as f32, y + height as f32 - end as f32, 0.)
            } else {
                0.
            };
            slots[1] = relative.to_bits() as i32;
            slots[2] = scroll.to_bits() as i32;
        }
        return;
    }
    let density = sample;
    // Physical Android windows are bounded. Reject sentinel constraints and
    // malformed JNI calls before adding margins or coordinates.
    if !(0.1..=32.).contains(&density) || slots.iter().any(|n| n.unsigned_abs() > 1 << 24) {
        return;
    }
    let px = |dp: f32| (dp * density).round() as i32;
    match (kind, &slots[..]) {
        (1, [w, h, ..]) if *w >= 0 && *h >= 0 => page(slots, px(16.)),
        (2, [w, h, _, _, _, _, pw, ph, _]) if [*w, *h, *pw, *ph].iter().all(|v| *v >= 0) => {
            popup(slots, px(48.))
        }
        // Menu width, scrolling viewport and row metrics in dp. On a short
        // split-screen window prioritise a reachable row over the outer margin.
        (3, &[w, h, ..]) if slots.len() == 8 => {
            let max_width = w.clamp(0, 280);
            let max_height = (h - 96).max(64).min(h.max(0));
            slots.copy_from_slice(&[112.min(max_width), max_width, max_height, 8, 48, 12, 24, 12]);
        }
        // Upper corners, width cap and the total touch area of the handle.
        (4, &[w, compact, ..]) if slots.len() == 3 => {
            let width = w.clamp(0, 640);
            slots.copy_from_slice(&[width, 28.min(width / 2), if compact != 0 { 22 } else { 28 }]);
        }
        // Moving down aligns trailing edges for rows with wrapped labels.
        (7, &[a, top, size, b, other, height]) => {
            slots[0] = drag_shift(a, top, size, b, other, height);
        }
        // Signed divisors for the incoming and outgoing route offsets.
        (5, &[from, to, ..]) if slots.len() == 2 || slots.len() == 3 => {
            let sign = if slots.get(2) == Some(&1) { -1 } else { 1 };
            let offsets = if to >= from { [5, -10] } else { [-10, 5] };
            slots[..2].copy_from_slice(&offsets.map(|n| n * sign));
        }
        _ => (),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_ui_rust_RustUi_place(
    env: JNIEnv,
    _: JObject,
    kind: jint,
    sample: jfloat,
    values: JIntArray,
) {
    let Ok(count @ 2..=262152) = env.get_array_length(&values) else {
        return;
    };
    // Common stacks need no heap allocation. The exceptional case is a
    // long list of certificate names or settings in a single flow.
    let mut local = [0; 48];
    let mut heap;
    let slots = if count <= local.len() as i32 {
        &mut local[..count as usize]
    } else if (8..=12).contains(&kind) {
        heap = vec![0; count as usize];
        &mut heap[..]
    } else {
        return;
    };
    if env.get_int_array_region(&values, 0, slots).is_ok() {
        if (8..=12).contains(&kind) {
            super::stack::arrange(kind, slots);
        } else {
            place(kind, sample, slots);
        }
        let _ = env.set_int_array_region(&values, 0, slots);
    }
}

fn dismiss(offset: f32, velocity: f32, distance: f32, speed: f32) -> bool {
    [offset, velocity, distance, speed]
        .iter()
        .all(|v| v.is_finite())
        && distance > 0.
        && speed > 0.
        && (offset >= distance || velocity >= speed)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_ui_rust_RustUi_dismiss(
    _: JNIEnv,
    _: JObject,
    offset: jfloat,
    velocity: jfloat,
    distance: jfloat,
    speed: jfloat,
) -> jboolean {
    u8::from(dismiss(offset, velocity, distance, speed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaffold_keeps_feedback_above_the_action_and_clear_of_cutouts() {
        let mut p = [900, 1200, 50, 80, 30, 40, 132, 100, 100, 380, 96, 0];
        place(1, 2., &mut p);
        assert_eq!(&p[..8], &[50, 132, 30, 40, 738, 1028, 270, 932]);
        let mut p = [900, 1200, 50, 80, 30, 40, 0, 0, 0, 380, 96, 1];
        place(1, 2., &mut p);
        assert_eq!(&p[..8], &[50, 80, 30, 40, 82, 1160, 270, 1064]);
    }

    #[test]
    fn popup_handles_anchors_at_the_edges_and_in_scrolling_rows() {
        for w in [0, 240, 540, 768] {
            for h in [48, 120, 420, 744] {
                for rtl in [0, 1] {
                    for x in [-100, 0, 64, w / 2, w - 20, w + 100] {
                        for y in [-40, 0, 80, h / 2, h - 48, h + 90] {
                            let mut p = [w, h, x, y, x + 42, y + 42, 280, 294, rtl];
                            place(2, 1., &mut p);
                            assert!((0..=(w - 280).max(0)).contains(&p[0]));
                            assert!((0..=(h - 294).max(0)).contains(&p[1]));
                            assert!((0..=280).contains(&p[2]));
                            assert!((0..=294).contains(&p[3]));
                        }
                    }
                }
            }
        }
        let mut above = [420, 800, 370, 720, 410, 760, 200, 300, 0];
        place(2, 1., &mut above);
        assert_eq!(&above[..4], &[210, 420, 180, 300]);
    }

    #[test]
    fn short_windows_still_scroll_and_routes_have_opposite_offsets() {
        let mut p = [210, 92, 0, 0, 0, 0, 0, 0];
        place(3, 1., &mut p);
        assert_eq!(&p[..3], &[112, 210, 64]);
        let mut sheet = [1080, 0, 0];
        place(4, 1., &mut sheet);
        assert_eq!(sheet, [640, 28, 28]);
        for (a, b, expect) in [(1, 2, [5, -10]), (2, 2, [5, -10]), (3, 2, [-10, 5])] {
            let mut p = [a, b];
            place(5, 1., &mut p);
            assert_eq!(p, expect);
            let mut rtl = [a, b, 1];
            place(5, 1., &mut rtl);
            assert_eq!(rtl[..2], expect.map(|v| -v));
        }
    }

    #[test]
    fn reorder_uses_strict_midpoints_and_compensates_for_wrapping() {
        for (dy, expected) in [(110., -1), (110.5, 2), (-110., -1), (-110.5, 0)] {
            let mut p = [1, 3, 110, 100, 0, 100, 220, 100];
            place(6, dy, &mut p);
            assert_eq!(p[0], expected);
        }
        let mut p = [0, 20, 80, 1, 108, 120];
        place(7, 1., &mut p);
        assert_eq!(p[0], 128);
    }

    #[test]
    fn reorder_and_edge_motion_use_the_same_compensated_frame() {
        let mut down = [
            0,
            2,
            20,
            80,
            0,
            0,
            108,
            120,
            100f32.to_bits() as i32,
            0,
            300,
        ];
        place(6, 20., &mut down);
        assert_eq!(down[0], 1);
        assert_eq!(f32::from_bits(down[1] as u32), -8.);
        assert_eq!(f32::from_bits(down[2] as u32), 18.);
        let mut up = [1, 2, 108, 120, 20, 80, 0, 0, 0, 0, 300];
        place(6, -115., &mut up);
        assert_eq!(up[0], 0);
        assert_eq!(f32::from_bits(up[1] as u32), -27.);
        assert_eq!(f32::from_bits(up[2] as u32), -18.);
        up = [1, 2, 0, 0, 20, 80, 0, 0, 0, 0, 300];
        place(6, -115., &mut up);
        assert_eq!(up[0], -1);
        assert_eq!(f32::from_bits(up[1] as u32), -115.);
        assert_eq!(up[2], 0);
    }

    #[test]
    fn share_drag_dismisses_at_distance_or_positive_velocity_only() {
        for (offset, velocity, expected) in [
            (95., -560., false),
            (96., 0., true),
            (0., 560., true),
            (0., -860., false),
            (f32::NAN, 640., false),
        ] {
            assert_eq!(dismiss(offset, velocity, 96., 560.), expected);
        }
    }

    #[test]
    fn pinch_centroid_fit_bounds_and_double_tap_reset() {
        let bits = |x: f32| x.to_bits() as i32;
        let mut frame = [
            bits(1.),
            0,
            0,
            400,
            600,
            800,
            200,
            bits(300.),
            bits(400.),
            0,
            0,
            0,
        ];
        place(13, 2., &mut frame);
        assert_eq!(frame[..3], [bits(2.), bits(-100.), 0]);
        frame[9] = bits(10000.);
        place(13, 10., &mut frame);
        assert_eq!(frame[..3], [bits(5.), bits(800.), 0]);
        let saved = frame;
        place(13, f32::NAN, &mut frame);
        assert_eq!(frame, saved);
        frame[11] = 1;
        place(13, 1., &mut frame);
        assert_eq!(frame[..3], [bits(1.), 0, 0]);
        frame[9] = 0;
        place(13, 1., &mut frame);
        assert_eq!(frame[..3], [bits(2.5), bits(-150.), 0]);
    }

    #[test]
    fn size_animation_retargets_from_displayed_pixels_and_reduced_motion_snaps() {
        let mut f = [-1, -1, 0, 0, 0, 0, 220, 60, 0];
        place(14, 0., &mut f);
        assert_eq!(f[..2], [220, 60]);
        assert_eq!(f[8], 0);
        f[7] = 260;
        place(14, 500., &mut f);
        assert_eq!(f[1], 60);
        assert_eq!(f[8], 2);
        place(14, 65., &mut f);
        let mid = f[1];
        assert!(mid > 60 && mid < 260);
        f[7] = 40;
        place(14, 72., &mut f);
        assert_eq!(f[1], mid);
        assert_eq!(f[3], mid);
        place(14, 180., &mut f);
        assert_eq!(f[1], 40);
        assert_eq!(f[8], 0);
        f[6] = 310;
        place(14, -1., &mut f);
        assert_eq!(f[0], 310);
        assert_eq!(f[8], 0);
    }
}

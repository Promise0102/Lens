//! Reusable control plans. The adapter supplies input events and measured
//! extents only. Neither the edited string nor the IME selection enters JNI.
use super::controls::motion;

pub(super) fn place(kind: i32, sample: f32, slots: &mut [i32]) {
    if kind == 24 {
        return fling(sample, slots);
    }
    if kind == 30 {
        return super::lists::position(sample, slots);
    }
    if !sample.is_finite() {
        if kind == 26 && slots.len() == 4 {
            slots[0] = 0;
        }
        if kind == 17 && slots.len() == 8 {
            slots[4] = 0;
            slider(0., slots);
        }
        return;
    }
    match (kind, &slots[..]) {
        // A compact panel uses one native view. For reflow or keyboard and
        // accessibility traversal use individually focusable Rust primitives.
        (15, &[width, rtl, assisted, keyboard]) => {
            slots[0] = i32::from(
                width >= 248
                    && sample > 0.
                    && sample <= 1.3
                    && rtl == 0
                    && assisted == 0
                    && keyboard == 0,
            );
        }
        // Field: paint role, focused rail, placeholder, min height, padding,
        // spacing and maximum affix width. Protect the actual editing slot.
        (16, &[enabled, focused, error, empty, width, icons, _, _, _]) => {
            let active = enabled != 0 && focused != 0;
            let role = if enabled == 0 {
                0
            } else if error != 0 {
                3
            } else if active {
                2
            } else {
                1
            };
            let narrow = width < 320 || sample > 1.3;
            let pad = if narrow { 6 } else { 12 };
            let gap = if narrow { 3 } else { 6 };
            let available = width.clamp(0, 640) - 2 * pad - icons.clamp(0, 2) * (48 + gap);
            slots.copy_from_slice(&[
                role,
                i32::from(active),
                i32::from(empty != 0),
                52,
                pad,
                7,
                gap,
                3,
                ((available - 56) / 3).clamp(0, 112),
            ]);
        }
        (17, _) => slider(sample, slots),
        // Dialog and list metrics, in dp. Leave enough width for focused
        // icons and give the supporting text its own unrestricted line.
        (18, &[w, h, supporting, _, _, _, _, _, _]) => {
            let small = w < 320 || h < 360 || sample > 1.3;
            let (pad, gap, edge, spacing) = if small {
                (12, 8, 8, 6)
            } else {
                (22, 14, 16, 12)
            };
            slots.copy_from_slice(&[
                pad,
                gap,
                4,
                if supporting == 0 { 56 } else { 72 },
                edge,
                8,
                spacing,
                4,
                i32::from(small),
            ]);
        }
        (19, _) => sheet(sample, slots),
        // Visible menu width, icon reserve, row insets & focus policy.
        (20, &[width, open, enabled, leading, trailing, _, _]) => {
            let tight = width < 248 || sample > 1.3;
            let gap = if tight { 6 } else { 12 };
            let icons = i32::from(leading != 0) + i32::from(trailing != 0);
            let indent = if tight { 8 } else { 12 };
            let icon = ((width.clamp(0, 280) - 2 * indent - 48) / icons.max(1) - gap).clamp(0, 24);
            slots.copy_from_slice(&[
                i32::from(open != 0 && enabled != 0),
                gap,
                indent,
                icon,
                48,
                3,
                4,
            ]);
        }
        // A single label or an action group may outgrow its panel even at
        // standard font scale. In that case lay out complete wrapping labels.
        (21, &[width, label, group, filled]) => {
            let action = motion(10, sample, filled as f32, 0.);
            let panel = if group != 0 {
                (0..=200).contains(&label) && label + 144 <= width
            } else {
                action < width as f32 / 2.
            };
            slots[0] = i32::from(panel);
            slots[1] = action as i32;
        }
        // History search. Preserve the current query in Android across
        // configuration changes, only its presence is relevant here.
        (22, &[active, query, _]) => {
            let editing = active != 0;
            slots.copy_from_slice(&[
                i32::from(editing),
                i32::from(editing && query != 0),
                i32::from(!editing),
            ]);
        }
        // System-bound icons must use the real Android drawable, including
        // in the preview. Compute its safe zone and the image crop here.
        (23, &[size, w, h, _, _]) if (1..=65536).contains(&size) => {
            if w == 0 && h == 0 {
                let edge = (size as f32 * 0.44) as i32;
                let start = (size - edge) / 2;
                slots[..3].copy_from_slice(&[start, start + edge, i32::from(sample >= 4.5)]);
            } else if w > 0 && h > 0 {
                let center = size as f32 / 2.;
                let radius = center * 0.53;
                let scale = radius * 2. / w.min(h) as f32;
                let shift = |n| center - n as f32 * scale / 2.;
                slots.copy_from_slice(
                    &[center, radius, scale, shift(w), shift(h)].map(|n| n.to_bits() as i32),
                );
            }
        }
        // Limit the animated return to a short, measured tail of the list.
        (25, &[index, offset, total, count, spacing, animate]) => {
            let snap = if animate == 0 {
                0
            } else if index > 4 {
                4
            } else {
                -1
            };
            let average = if count > 0 { total.max(0) / count } else { 0 };
            let distance = offset.saturating_add(
                index
                    .clamp(0, 4)
                    .saturating_mul(average.saturating_add(spacing)),
            );
            slots[..3].copy_from_slice(&[
                snap,
                distance.max(0),
                i32::from(index != 0 || offset != 0),
            ]);
        }
        // Nested sheet: expand before the inner list scrolls, collapse only
        // with motion the list couldn't consume. A release has a single owner.
        (26, &[event, direct, dragging, position]) => {
            let y = f32::from_bits(position as u32);
            slots[0] = i32::from(match event {
                0 => direct != 0 && sample < 0.,
                1 => direct != 0 && sample > 0.,
                2 => dragging != 0 && y.is_finite() && y != 0.,
                3 => dragging != 0,
                _ => false,
            });
        }
        _ => {}
    }
}

// A frame request and its actual consumption are separate Android calls.
// Keep the original velocity until the parent has acknowledged the step,
// even when this would have been the last frame of the fling.
fn fling(sample: f32, slots: &mut [i32]) {
    let [speed, delta, after, phase] = *slots else {
        return;
    };
    let unpack = |n| f32::from_bits(n as u32);
    let bits = |n: f32| n.to_bits() as i32;
    let velocity = unpack(speed);
    slots.fill(0);
    if !sample.is_finite() || !velocity.is_finite() {
        return;
    }
    if phase == 2 && (sample - unpack(delta)).abs() > 0.5 {
        slots[0] = speed;
        return;
    }
    let v = if phase == 2 { unpack(after) } else { velocity };
    if !v.is_finite() || v.abs() < 5. {
        return;
    }
    if phase == 1 && sample > 0. {
        slots.copy_from_slice(&[
            speed,
            bits(motion(1, v, sample, 0.)),
            bits(motion(0, v, sample, 0.)),
            2,
        ]);
    } else {
        slots.copy_from_slice(&[bits(v), 0, 0, 1]);
    }
}

// 0 bind, 1 drag, 2 tap, 3 release, 4 cancel, 5 setProgress, 6..13 keys.
// The committed value can lag the preview until a drag or key press ends.
fn slider(sample: f32, p: &mut [i32]) {
    let [low, high, saved, preview, event, width, density, rtl] = *p else {
        return;
    };
    if high <= low || high.saturating_sub(low) > 10_000 || !(100..=32_000).contains(&density) {
        return;
    }
    let steps = high - low;
    let saved = saved.clamp(low, high);
    let old = preview.clamp(low, high);
    let delta = if rtl != 0 { -1 } else { 1 };
    let page = (steps / 10).clamp(1, 10);
    let next = match event {
        1 | 2 if width > 0 => {
            let w = width as f32 * 1000. / density as f32;
            let x = sample * 1000. / density as f32;
            let x = if rtl != 0 { w - x } else { x };
            let v = if w > 24. {
                motion(2, x, steps as f32, w)
            } else {
                (x / w).clamp(0., 1.)
            };
            low + (v * steps as f32).round() as i32
        }
        4 => saved,
        5 => sample.round() as i32,
        6 => old.saturating_sub(delta),
        7 => old.saturating_add(delta),
        8 => old.saturating_add(1),
        9 => old.saturating_sub(1),
        10 => low,
        11 => high,
        12 => old.saturating_sub(page),
        13 => old.saturating_add(page),
        _ => old,
    }
    .clamp(low, high);
    let changed = next != old;
    let commit = matches!(event, 2 | 3 | 5..=13) && next != saved;
    p[0] = next;
    p[1] = i32::from(commit);
    p[2] = i32::from(changed);
    p[3] = ((next - low) as f32 / steps as f32).to_bits() as i32;
    p[4] = steps - 1;
}

// Anchors are pixels below the fully expanded position. A drag may start
// mid-animation. At release choose the adjacent anchor in the fling
// direction or the nearest one. Back first collapses a tall, expanded sheet.
fn sheet(sample: f32, p: &mut [i32]) {
    let [h, window, allow_half, target, shown, event, density, _, _] = *p else {
        return;
    };
    let y = f32::from_bits(shown as u32);
    if !(1..=1 << 24).contains(&h)
        || !(1..=1 << 24).contains(&window)
        || !y.is_finite()
        || !(100..=32_000).contains(&density)
    {
        return;
    }
    let height = h as f32;
    let partial = allow_half != 0 && h > window / 2;
    let half = if partial {
        height - (window / 2) as f32
    } else {
        0.
    };
    let y = y.clamp(0., height);
    let anchor = |id| match id {
        1 if partial => half,
        2 => height,
        _ => 0.,
    };
    let mut next = if target == 1 && !partial {
        0
    } else {
        target.clamp(0, 2)
    };
    let mut position = y;
    match event {
        0 => {
            next = i32::from(partial);
            position = height;
        }
        1 => position = (y + sample).clamp(0., height),
        2 => {
            let speed = 125. * density as f32 / 1000.;
            next = if sample >= speed {
                if partial && y < half { 1 } else { 2 }
            } else if sample <= -speed {
                i32::from(partial && y > half)
            } else if y >= (height + half) / 2. {
                2
            } else {
                i32::from(partial && y >= half / 2.)
            };
        }
        3 => next = 2,
        4 => next = if partial && next == 0 { 1 } else { 2 },
        5 => next = 0,
        6 => next = if partial { 1 } else { 2 },
        7 => {
            position = super::mix(
                y,
                if partial && next == 0 { half } else { height },
                sample.clamp(0., 1.),
            )
        }
        _ => {}
    }
    let bits = |x: f32| x.to_bits() as i32;
    p[..6].copy_from_slice(&[
        next,
        bits(position),
        bits(anchor(next)),
        i32::from(partial),
        bits(position - y),
        bits(1. - position / height),
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bits(v: f32) -> i32 {
        v.to_bits() as i32
    }

    #[test]
    fn nested_scroll_hands_the_parent_the_pre_boundary_velocity_even_on_the_final_step() {
        for v in [-600., 600.] {
            let mut frame = [bits(v), 0, 0, 0];
            place(24, 0., &mut frame);
            assert_eq!(frame[3], 1);
            place(24, -0.05, &mut frame);
            assert_eq!(frame, [bits(v), 0, 0, 1]);
            place(24, 1., &mut frame);
            assert_eq!(frame[3], 2);
            let mut clipped = frame;
            place(24, 0., &mut clipped);
            assert_eq!(clipped, [bits(v), 0, 0, 0]);
            place(24, f32::from_bits(frame[1] as u32) + 0.5, &mut frame);
            assert_eq!(frame, [0; 4]);
        }
        for v in [4.99, -4.99, f32::NAN, f32::INFINITY] {
            let mut frame = [bits(v), 0, 0, 0];
            place(24, 0., &mut frame);
            assert_eq!(frame, [0; 4]);
        }
    }

    #[test]
    fn return_to_top_skips_unmeasured_items_and_respects_reduced_motion() {
        for (index, offset, animate, expected) in [
            (950, 0, 1, [4, 420, 1]),
            (4, 8, 1, [-1, 428, 1]),
            (0, 7, 1, [-1, 7, 1]),
            (0, 0, 1, [-1, 0, 0]),
            (2, 8, 0, [0, 218, 1]),
        ] {
            let mut frame = [index, offset, 302, 3, 5, animate];
            place(25, 0., &mut frame);
            assert_eq!(frame[..3], expected);
        }
    }

    #[test]
    fn sheet_expands_before_child_scroll_and_collapses_only_with_unconsumed_input() {
        for (event, sample, direct, dragging, y, owns) in [
            (0, -2., 1, 0, 0., 1),
            (1, -2., 1, 0, 0., 0),
            (0, 2., 1, 0, 0., 0),
            (1, 2., 1, 0, 0., 1),
            (1, 2., 0, 0, 0., 0),
            (2, 2., 1, 1, 0., 0),
            (2, 2., 1, 1, 5., 1),
            (3, 2., 1, 1, 0., 1),
            (3, 2., 1, 0, 5., 0),
            (1, f32::NAN, 1, 1, 5., 0),
        ] {
            let mut frame = [event, direct, dragging, bits(y)];
            place(26, sample, &mut frame);
            assert_eq!(frame[0], owns);
        }
    }

    #[test]
    fn panel_policy_preserves_focus_bidi_and_large_text() {
        for width in [120, 247, 248, 480, 1200] {
            for scale in [0.85, 1., 1.3, 1.31, 2.] {
                for mask in 0..8 {
                    let mut p = [width, mask & 1, mask & 2, mask & 4];
                    place(15, scale, &mut p);
                    assert_eq!(p[0] != 0, width >= 248 && mask == 0 && scale <= 1.3);
                }
            }
        }
    }

    #[test]
    fn field_error_does_not_hide_focus_and_disabled_ignores_stale_focus() {
        for mask in 0..16 {
            let mut p = [mask & 1, mask & 2, mask & 4, mask & 8, 220, 2, 0, 0, 0];
            place(16, 1.8, &mut p);
            assert_eq!(
                p[0],
                if mask & 1 == 0 {
                    0
                } else if mask & 4 != 0 {
                    3
                } else if mask & 2 != 0 {
                    2
                } else {
                    1
                }
            );
            assert_eq!(p[1] != 0, mask & 3 == 3);
            assert_eq!(p[2] != 0, mask & 8 != 0);
            assert!(p[8] >= 0 && 2 * p[8] + 2 * (48 + p[6]) + 2 * p[4] + 56 <= 220);
        }
    }

    #[test]
    fn action_wrap_search_and_compact_dialog_do_not_depend_on_contents() {
        for (width, label, expected) in [(340, 196, 1), (340, 197, 0), (900, 201, 0)] {
            let mut p = [width, label, 1, 0];
            place(21, 0., &mut p);
            assert_eq!(p[0], expected);
        }
        for (w, h, scale, full_scroll) in [(328, 360, 1., 0), (328, 320, 1., 1), (720, 980, 2., 1)]
        {
            let mut p = [w, h, 1, 0, 0, 0, 0, 0, 0];
            place(18, scale, &mut p);
            assert_eq!(p[3], 72);
            assert_eq!(p[8], full_scroll);
        }
        for mask in 0..4 {
            let mut p = [mask & 1, mask & 2, 0];
            place(22, 0., &mut p);
            assert_eq!(p, [mask & 1, i32::from(mask == 3), 1 - (mask & 1)]);
            let mut row = [220, mask & 1, mask & 2, 1, 1, 0, 0];
            place(20, 2., &mut row);
            assert_eq!(row[0], i32::from(mask == 3));
            assert!(row[4] >= 48);
        }
    }

    #[test]
    fn slider_drag_commit_cancel_and_accessible_set_progress() {
        for density in [1, 2, 3, 4] {
            for rtl in [0, 1] {
                let at = |sample, event, preview| {
                    let mut p = [3, 7, 5, preview, event, 104 * density, 1000 * density, rtl];
                    place(17, sample, &mut p);
                    p
                };
                for step in 0..=4 {
                    let x = ((12 + 20 * step) * density) as f32;
                    let expected = if rtl == 0 { 3 + step } else { 7 - step };
                    let result = at(x, 1, 5);
                    assert_eq!(&result[..2], &[expected, 0]);
                    assert_eq!(result[3], bits((expected - 3) as f32 / 4.));
                    assert_eq!(&at(0., 4, expected)[..2], &[5, 0]);
                    assert_eq!(
                        &at(0., 3, expected)[..2],
                        &[expected, i32::from(expected != 5)]
                    );
                    assert_eq!(at(x, 2, 5)[0], expected);
                }
                assert_eq!(&at(100., 5, 5)[..3], &[7, 1, 1]);
                assert_eq!(&at(f32::NAN, 5, 5)[..3], &[5, 0, 0]);
                for (event, want) in [
                    (6, 4 + 2 * rtl),
                    (7, 6 - 2 * rtl),
                    (8, 6),
                    (9, 4),
                    (10, 3),
                    (11, 7),
                    (12, 4),
                    (13, 6),
                ] {
                    assert_eq!(&at(0., event, 5)[..3], &[want, 1, 1]);
                }
            }
        }
    }

    #[test]
    fn sheet_half_full_and_hidden_follow_back_and_drag_boundaries() {
        let event = |target, offset, id, sample| {
            let mut p = [720, 1000, 1, target, bits(offset), id, 2000, 0, 0];
            place(19, sample, &mut p);
            p
        };
        assert_eq!(&event(0, 0., 0, 0.)[..4], &[1, bits(720.), bits(220.), 1]);
        assert_eq!(event(0, 0., 4, 0.)[0], 1);
        assert_eq!(event(1, 220., 4, 0.)[0], 2);
        assert_eq!(event(0, 0., 7, 0.5)[1], bits(110.));
        assert_eq!(event(0, 110., 8, 0.)[2], bits(0.));
        assert_eq!(event(1, 220., 1, -400.)[4], bits(-220.));
        for (y, v, want) in [
            (90., 0., 0),
            (110., 0., 1),
            (90., 250., 1),
            (230., 250., 2),
            (480., -250., 1),
            (470., 0., 2),
        ] {
            assert_eq!(event(0, y, 2, v)[0], want);
        }
        for (h, allow) in [(500, 1), (720, 0)] {
            let mut p = [h, 1000, allow, 1, 0, 0, 1000, 0, 0];
            place(19, 0., &mut p);
            assert_eq!(p[0], 0);
            assert_eq!(p[3], 0);
        }
    }

    #[test]
    fn photo_crop_is_centered_and_stays_inside_the_system_mask() {
        for size in [108, 216, 324, 432] {
            for (w, h) in [(320, 40), (60, 320), (320, 320)] {
                let mut p = [size, w, h, 0, 0];
                place(23, 0., &mut p);
                let [center, radius, scale, x, y] = p.map(|n| f32::from_bits(n as u32));
                assert!((center - w as f32 * scale / 2. - x).abs() < 0.001);
                assert!((center - h as f32 * scale / 2. - y).abs() < 0.001);
                assert!((w.min(h) as f32 * scale / 2. - radius).abs() < 0.001);
            }
            let mut p = [size, 0, 0, 0, 0];
            place(23, 4.5, &mut p);
            assert_eq!(p[2], 1);
            assert_eq!(p[1] - p[0], (size as f32 * 0.44) as i32);
        }
    }
}

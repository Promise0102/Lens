//! Measurement budgets and placement for the native Android layouts.
//! The host measures text/IME children once. All inputs are integer pixels.
//! Header: main min/max, cross min/max, gap, line gap, distribution, RTL.
//! Child: main extent, cross extent, weight, gravity. Output replaces each
//! pair of extents with an absolute x/y; the header receives width/height.
const WEIGHTS: i32 = 8;
const ROW: i32 = 9;
const COLUMN: i32 = 10;
const FLOW: i32 = 11;
const BOX: i32 = 12;

fn offset(space: i32, gravity: i32) -> i32 {
    match gravity {
        1 => space / 2 + space % 2,
        2 => space,
        _ => 0,
    }
}

fn ratio(total: i32, part: i64, sum: i64) -> i32 {
    ((i64::from(total) * part + sum / 2) / sum) as i32
}

// Allocate cumulative rounded shares, so fractional pixels neither leak nor
// exceed the last child's constraints. An unbounded axis is measured as wrap.
fn weights(limit: i32, gap: i32, items: &mut [[i32; 4]]) {
    let mut free = limit.saturating_sub(gap.saturating_mul(items.len().saturating_sub(1) as i32));
    let mut sum = 0i64;
    for &[width, _, weight, _] in items.iter() {
        if weight > 0 {
            sum += i64::from(weight);
        } else {
            free = free.saturating_sub(width);
        }
    }
    let (mut used, mut carried) = (0, 0);
    for item in items {
        if item[2] > 0 {
            carried += i64::from(item[2]);
            let end = ratio(free.max(0), carried, sum);
            item[0] = end - used;
            used = end;
        }
    }
}

fn group(items: &[[i32; 4]], gap: i32, wrap: Option<i32>) -> (usize, i32, i32) {
    let (mut width, mut height) = (0i32, 0);
    for (i, &[w, h, ..]) in items.iter().enumerate() {
        let next = width
            .saturating_add(if i == 0 { 0 } else { gap })
            .saturating_add(w);
        if i > 0 && wrap.is_some_and(|limit| next > limit) {
            return (i, width, height);
        }
        width = next;
        height = height.max(h);
    }
    (items.len(), width, height)
}

pub(super) fn arrange(kind: i32, slots: &mut [i32]) {
    let Some((header, rest)) = slots.split_at_mut_checked(8) else {
        return;
    };
    let [min, max, low, high, gap, line_gap, mode, rtl] = *header else {
        return;
    };
    let (items, tail) = rest.as_chunks_mut::<4>();
    if !tail.is_empty()
        || min < 0
        || max < min
        || low < 0
        || high < low
        || gap < 0
        || line_gap < 0
        || !matches!(kind, WEIGHTS | ROW | COLUMN | FLOW | BOX)
        || items.iter().any(|&[w, h, weight, align]| {
            w < 0 || h < 0 || weight > 10_000 || !(0..=8).contains(&align)
        })
    {
        return;
    }
    if kind == WEIGHTS {
        weights(max, gap, items);
        return;
    }

    let vertical = kind == COLUMN;
    let wrap = (kind == FLOW).then_some(max);
    let (mut main, mut cross) = (min, 0i32);
    if kind == BOX {
        for &[w, h, stretch, _] in items.iter() {
            if stretch >= 0 {
                main = main.max(w);
                cross = cross.max(h);
            }
        }
    } else {
        let mut more = &items[..];
        while !more.is_empty() {
            let (n, w, h) = group(more, gap, wrap);
            main = main.max(w);
            cross = cross.saturating_add(h);
            more = &more[n..];
            if !more.is_empty() {
                cross = cross.saturating_add(line_gap);
            }
        }
    }
    main = main.min(max);
    cross = cross.clamp(low, high);
    let (width, height) = if vertical {
        (cross, main)
    } else {
        (main, cross)
    };
    header[..2].copy_from_slice(&[width, height]);
    let position = |item: &mut [i32; 4], a: i32, b: i32| {
        let (x, y, w) = if vertical {
            (b, a, item[1])
        } else {
            (a, b, item[0])
        };
        item[0] = if rtl == 0 {
            x
        } else {
            width.saturating_sub(w).saturating_sub(x)
        };
        item[1] = y;
    };
    if kind == BOX {
        for item in items {
            if item[2] < 0 {
                item[..2].fill(0);
            } else {
                let x = offset(main - item[0], item[3] % 3);
                let y = offset(cross - item[1], item[3] / 3);
                position(item, x, y);
            }
        }
        return;
    }

    let mut top = 0i32;
    let mut more = items;
    while !more.is_empty() {
        let (n, used, h) = group(more, gap, wrap);
        let line = if kind == FLOW { h } else { cross };
        let extra = (main - used).max(0);
        let mut cursor = 0i32;
        for (i, item) in more[..n].iter_mut().enumerate() {
            let inset = match mode {
                3 if n > 1 => ratio(extra, i as i64, n as i64 - 1), // between
                4 => ratio(extra, i as i64 + 1, n as i64 + 1),      // evenly
                _ => offset(extra, mode),
            };
            let x = cursor.saturating_add(inset);
            let y = top.saturating_add(offset(line - item[1], item[3]));
            cursor = cursor.saturating_add(item[0]).saturating_add(gap).min(main);
            position(item, x.min((main - item[0]).max(0)), y);
        }
        top = top.saturating_add(line).saturating_add(line_gap);
        more = &mut more[n..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_buttons_leave_a_bounded_title_and_share_remainders() {
        let mut data = [
            0, 321, 0, 96, 6, 0, 0, 0, 48, 48, 0, 1, 0, 75, 100, 1, 0, 40, 150, 1, 48, 48, 0, 1,
        ];
        arrange(WEIGHTS, &mut data);
        assert_eq!((data[12], data[16]), (83, 124));
        arrange(ROW, &mut data);
        assert_eq!(&data[..2], &[321, 75]);
        assert_eq!(&data[8..10], &[0, 14]);
        assert_eq!(&data[12..14], &[54, 0]);
        assert_eq!(&data[16..18], &[143, 18]);
        assert_eq!(&data[20..22], &[273, 14]);
    }

    #[test]
    fn large_labels_wrap_as_units_and_align_at_the_trailing_edge() {
        for rtl in [0, 1] {
            let mut data = [
                224,
                224,
                0,
                i32::MAX,
                8,
                6,
                2,
                rtl,
                130,
                96,
                0,
                1,
                86,
                48,
                0,
                1,
                182,
                120,
                0,
                1,
            ];
            arrange(FLOW, &mut data);
            assert_eq!(&data[..2], &[224, 222]);
            assert_eq!(&data[8..10], &[94 * rtl, 0]);
            assert_eq!(&data[12..14], &[138 * (1 - rtl), 24]);
            assert_eq!(&data[16..18], &[42 * (1 - rtl), 102]);
        }
    }

    #[test]
    fn overlays_and_columns_mirror_only_the_horizontal_axis() {
        let mut stack = [
            0,
            i32::MAX,
            210,
            210,
            8,
            0,
            0,
            1,
            74,
            50,
            0,
            0,
            180,
            100,
            0,
            2,
        ];
        arrange(COLUMN, &mut stack);
        assert_eq!(&stack[..2], &[210, 262]);
        assert_eq!(&stack[8..10], &[160, 0]);
        assert_eq!(&stack[12..14], &[0, 82]);
        let mut layer = [
            0, 220, 0, 800, 0, 0, 0, 1, 80, 64, 0, 7, 220, 412, 0, 0, 0, 0, -1, 4,
        ];
        arrange(BOX, &mut layer);
        assert_eq!(&layer[..2], &[220, 412]);
        assert_eq!(&layer[8..10], &[70, 348]);
        assert_eq!(&layer[16..18], &[0, 0]);
    }

    #[test]
    fn narrow_windows_never_allocate_negative_weights_or_overshoot() {
        for limit in 0..360 {
            let mut p = [
                0,
                limit,
                0,
                i32::MAX,
                12,
                0,
                0,
                0,
                48.min(limit),
                90,
                0,
                0,
                0,
                80,
                1,
                0,
                0,
                90,
                2,
                0,
            ];
            arrange(WEIGHTS, &mut p);
            assert!(p[12] >= 0 && p[16] >= 0);
            assert_eq!(p[12] + p[16], (limit - 72).max(0));
            arrange(ROW, &mut p);
            assert!(p[12] <= limit && p[16] <= limit);
        }
    }

    #[test]
    fn large_font_labels_and_more_than_ten_children_keep_their_extent() {
        for scale in [1, 2, 3] {
            for rtl in [0, 1] {
                let mut slots = vec![0, i32::MAX, 180, 180, 4, 0, 0, rtl];
                for _ in 0..100 {
                    slots.extend_from_slice(&[48 * scale, 172, 0, 0]);
                }
                arrange(COLUMN, &mut slots);
                assert_eq!(slots[1], 4800 * scale + 396);
                for (i, row) in slots[8..].chunks_exact(4).enumerate() {
                    assert_eq!(row[0], 8 * rtl);
                    assert_eq!(row[1], i as i32 * (48 * scale + 4));
                }
            }
        }
    }

    #[test]
    fn invalid_buffers_are_rejected_before_placement() {
        for mut p in [
            vec![0; 7],
            vec![0; 10],
            vec![0, -1, 0, 0, 0, 0, 0, 0],
            vec![0; 12],
        ] {
            if p.len() == 12 {
                p[8] = -1;
            }
            let saved = p.clone();
            arrange(ROW, &mut p);
            assert_eq!(p, saved);
        }
    }
}

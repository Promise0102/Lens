use super::*;

fn rect(x: i32, y: i32, side: i32) -> Bounds {
    Bounds {
        left: x,
        top: y,
        right: x + side,
        bottom: y + side,
    }
}

fn fill(dib: &mut [u32], w: i32, r: Bounds, color: u32) {
    for y in r.top..r.bottom {
        dib[(y * w + r.left) as usize..(y * w + r.right) as usize].fill(color);
    }
}

fn extract(
    input: &[u32],
    w: i32,
    dpi: u32,
    slots: &[Bounds],
    capacity: u32,
) -> (Vec<u32>, Vec<Bounds>) {
    let mut output = vec![0x12345678; input.len()];
    let mut occupied = [Bounds::default(); MAX_SLOTS];
    let h = input.len() as i32 / w;
    assert!(capacity as usize <= MAX_SLOTS);
    // SAFETY: independent live buffers with their actual lengths.
    let count = unsafe {
        lens_tray_icons(
            input.as_ptr(),
            output.as_mut_ptr(),
            w,
            h,
            dpi,
            if slots.is_empty() {
                std::ptr::null()
            } else {
                slots.as_ptr()
            },
            slots.len() as u32,
            occupied.as_mut_ptr(),
            capacity,
        )
    } as usize;
    if count == 0 {
        assert!(output.iter().all(|&p| p == 0x12345678));
        assert_eq!(occupied, [Bounds::default(); MAX_SLOTS]);
    }
    (output, occupied[..count].to_vec())
}

#[test]
fn light_hover_and_partial_row_keep_exact_glyphs_and_no_backdrop() {
    let mut input: Vec<_> = (0..208 * 128)
        .map(|i| 0xd9d9dc + (i % 3) * 0x010101)
        .collect();
    let mut expected = vec![0; input.len()];
    let mut cells = Vec::new();
    fill(&mut input, 208, rect(7, 7, 34), 0xfffbfbfb);
    for i in 0..12 {
        let x = 4 + 40 * (i % 5);
        let y = 4 + 40 * (i / 5);
        cells.push(rect(x, y, 40));
        let glyph = rect(x + 12, y + 12, 16);
        fill(&mut input, 208, glyph, 0x005e9ade);
        fill(&mut expected, 208, glyph, 0xff5e9ade);
    }
    // Both a white detail within tolerance and a region matching the exact
    // hover colour must survive when enclosed by the opaque outline.
    for (area, color) in [(rect(18, 18, 12), 0xffffff), (rect(22, 22, 4), 0xfbfbfb)] {
        fill(&mut input, 208, area, color);
        fill(&mut expected, 208, area, 0xff00_0000 | color);
    }
    let (output, used) = extract(&input, 208, 96, &[], 128);
    assert_eq!(used, cells);
    assert_eq!(output, expected);
}

#[test]
fn dark_tray_recovers_a_premultiplied_antialiased_edge() {
    let mut input = vec![0xff20_2020; 48 * 48];
    fill(&mut input, 48, rect(16, 16, 16), 0x80ff_ffff);
    input[24 * 48 + 16] = 0x00909090;
    let (output, used) = extract(&input, 48, 96, &[], 1);
    assert_eq!(used, [rect(4, 4, 40)]);
    assert_eq!(output[24 * 48 + 16], 0x80808080);
    assert_eq!(output[24 * 48 + 17], 0xffffffff);
    for pixel in output {
        let [b, g, r, a] = pixel.to_le_bytes();
        assert!(b.max(g).max(r) <= a);
    }
}

#[test]
fn native_transparency_preserves_black_and_partial_coverage() {
    let mut input = vec![0; 48 * 48];
    fill(&mut input, 48, rect(16, 16, 16), 0xff000000);
    fill(&mut input, 48, rect(18, 18, 12), 0x6030150a);
    let (output, used) = extract(&input, 48, 96, &[], 1);
    assert_eq!(used, [rect(4, 4, 40)]);
    assert_eq!(output, input);
}

#[test]
fn fractional_and_high_dpi_keep_the_last_slot_aligned() {
    for dpi in [48, 72, 120, 137, 144, 168, 192, 240, 480, 768] {
        let px = |dip| pixels(dip, dpi);
        let w = px(208);
        let mut input = vec![0x303033; (w * px(128)) as usize];
        let glyph = rect(px(176), px(96), px(16));
        fill(&mut input, w, glyph, 0x5bde3a);
        let (output, used) = extract(&input, w, dpi as u32, &[], 1);
        assert_eq!(used.len(), 1, "DPI {dpi}");
        assert_eq!(used[0].right, w - px(4));
        assert_eq!(used[0].bottom, px(128) - px(4));
        assert_eq!(
            output.iter().filter(|&&p| p == 0xff5bde3a).count(),
            px(16).pow(2) as usize
        );
    }
}

#[test]
fn uia_slots_are_physical_client_rectangles() {
    let slot = rect(13, 21, 34);
    let mut input = vec![0xdddddd; 63 * 61];
    fill(&mut input, 63, rect(22, 30, 16), 0);
    assert!(extract(&input, 63, 96, &[], 1).1.is_empty());
    let (output, used) = extract(&input, 63, 96, &[slot], 1);
    assert_eq!(used, [slot]);
    assert_eq!(output[38 * 63 + 30], 0xff000000);
    for bad in [
        rect(-1, 0, 40),
        rect(30, 0, 40),
        rect(4, 4, 16),
        Bounds {
            left: i32::MAX,
            ..slot
        },
    ] {
        assert!(extract(&input, 63, 96, &[bad], 1).1.is_empty());
    }
    assert!(extract(&input, 63, 96, &[slot, slot], 2).1.is_empty());
}

#[test]
fn no_partial_writes_on_empty_truncated_or_misaligned_frames() {
    let mut input = vec![0xd9d9dc; 88 * 48];
    assert!(extract(&input, 88, 96, &[], 2).1.is_empty());
    fill(&mut input, 88, rect(16, 16, 16), 0x456789);
    fill(&mut input, 88, rect(56, 16, 16), 0x8a234b);
    assert!(extract(&input, 88, 96, &[], 1).1.is_empty());
    assert!(extract(&input, 88, u32::MAX, &[], 2).1.is_empty());
    assert!(extract(&input, 88, 120, &[], 2).1.is_empty());
    fill(&mut input, 88, rect(60, 16, 16), 0x8a234b);
    assert!(extract(&input, 88, 96, &[], 2).1.is_empty());
}

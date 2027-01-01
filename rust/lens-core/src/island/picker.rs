//! Ctrl+V overlay. The native window supplies only monitor geometry, caret
//! samples and at most six borrowed previews. No clipboard reads here.
use super::{Text, paint::*};
use crate::link::Look;

const TOP: f32 = 36.;
const FOOT: f32 = 34.;
const ROWS: usize = 5;
const SCROLL: u64 = 115;

#[unsafe(no_mangle)]
extern "C" fn lens_paste_view_normalize(look: Look) -> Look {
    look.normalized()
}
#[unsafe(no_mangle)]
extern "C" fn lens_paste_view_same(a: &Look, b: &Look) -> bool {
    a == b
}
#[unsafe(no_mangle)]
extern "C" fn lens_paste_view_material(choice: i32, ready: bool) -> i32 {
    if matches!(choice, 1 | 2) && !ready {
        0
    } else {
        choice
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_paste_view_center(position: i32, target: usize, pointer: usize) -> bool {
    position == 0 && target != 0 && target != pointer
}
#[unsafe(no_mangle)]
extern "C" fn lens_paste_view_stride(look: &Look) -> f32 {
    look.font_size as f32 + 20.
}
#[unsafe(no_mangle)]
extern "C" fn lens_paste_view_height(count: usize, look: &Look) -> f32 {
    TOP + lens_paste_view_stride(look) * count.clamp(1, ROWS) as f32 + FOOT
}
#[unsafe(no_mangle)]
extern "C" fn lens_paste_view_first(count: usize, index: usize) -> usize {
    if index >= count {
        0
    } else {
        index
            .saturating_sub(ROWS / 2)
            .min(count.saturating_sub(ROWS))
    }
}

#[repr(C)]
#[derive(Default)]
struct Motion {
    from: f32,
    to: f32,
    started: u64,
}
#[unsafe(no_mangle)]
extern "C" fn lens_paste_view_moving(m: &Motion, now: u64) -> bool {
    m.from != m.to && now.wrapping_sub(m.started) < SCROLL
}
#[unsafe(no_mangle)]
extern "C" fn lens_paste_view_at(m: &Motion, now: u64) -> f32 {
    if !lens_paste_view_moving(m, now) {
        return m.to;
    }
    let remain = 1. - now.wrapping_sub(m.started) as f32 / SCROLL as f32;
    m.to + (m.from - m.to) * remain * remain * remain
}
#[unsafe(no_mangle)]
extern "C" fn lens_paste_view_scroll(m: &mut Motion, first: usize, now: u64, animate: bool) {
    let target = first as f32;
    if !animate {
        m.from = target;
        m.to = target;
        return;
    }
    if target == m.to {
        return;
    }
    // Never scroll through unrelated rows on a wrap or fast fling.
    m.from = if (m.to - target).abs() > 1. {
        target
    } else {
        lens_paste_view_at(m, now).clamp(target - 1., target + 1.)
    };
    m.to = target;
    m.started = now;
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Bounds {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}
#[repr(C)]
#[derive(PartialEq, Debug, Default, Clone, Copy)]
struct Pair {
    x: i32,
    y: i32,
}

#[unsafe(no_mangle)]
extern "C" fn lens_paste_view_caret(c: Bounds, w: Bounds) -> bool {
    let width = c.right as i64 - c.left as i64;
    let height = c.bottom as i64 - c.top as i64;
    (0..=96).contains(&width)
        && (1..=256).contains(&height)
        && (w.left..w.right).contains(&c.left)
        && (w.top..w.bottom).contains(&c.top)
}
fn scaled(units: i32, dpi: u32) -> i64 {
    let product = i64::from(units) * i64::from(dpi);
    (product + 48 * product.signum()) / 96
}
#[unsafe(no_mangle)]
extern "C" fn lens_paste_view_dpi(work: Bounds, count: usize, look: &Look, dpi: u32) -> u32 {
    let width = i64::from(work.right) - i64::from(work.left);
    let height = i64::from(work.bottom) - i64::from(work.top);
    let max = (width * 96 / i64::from(look.width.max(1)))
        .min(height * 96 / (lens_paste_view_height(count, look) as i64).max(1));
    if max < 48 {
        0
    } else {
        dpi.min(max.min(768) as u32)
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_paste_view_place(
    w: Bounds,
    a: Bounds,
    size: Pair,
    dpi: u32,
    look: Look,
) -> Pair {
    let look = look.normalized();
    let gap = scaled(8, dpi);
    let margin = scaled(20, dpi);
    let (left, top) = (i64::from(w.left), i64::from(w.top));
    let right = i64::from(w.right) - i64::from(size.x);
    let bottom = i64::from(w.bottom) - i64::from(size.y);
    let mut x = left + (right - left) / 2;
    let mut y = top + (bottom - top) / 2;
    if look.position <= 1 {
        x = i64::from(a.left);
        y = i64::from(a.bottom) + gap;
        if y > bottom {
            y = i64::from(a.top) - gap - i64::from(size.y);
        }
    } else if look.position >= 3 {
        y = bottom - margin;
        if look.position == 4 {
            x = right - margin;
        }
    }
    Pair {
        x: (x + scaled(look.offset_x, dpi)).clamp(left, right.max(left)) as i32,
        y: (y + scaled(look.offset_y, dpi)).clamp(top, bottom.max(top)) as i32,
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_paste_view_luminance(rgb: u32) -> f64 {
    let linear = |channel: u32| {
        let x = f64::from(channel & 255) / 255.;
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(rgb >> 16) + 0.7152 * linear(rgb >> 8) + 0.0722 * linear(rgb)
}
fn channels(rgb: u32, f: impl Fn(u32) -> u32) -> u32 {
    (f((rgb >> 16) & 255) << 16) | (f((rgb >> 8) & 255) << 8) | f(rgb & 255)
}
#[unsafe(no_mangle)]
extern "C" fn lens_paste_view_highlight(rgb: u32) -> u32 {
    let l = lens_paste_view_luminance(rgb);
    if l <= 0.179 || l >= 0.23 {
        rgb
    } else {
        channels(rgb, |c| (c * 87 + 50) / 100)
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_paste_view_ink(rgb: u32) -> u32 {
    if lens_paste_view_luminance(rgb) > 0.179 {
        0
    } else {
        WHITE
    }
}

/// Shared by the desktop picker and its synthetic settings preview.
/// RGB values for the selected fill, foreground and lighter accent.
pub fn picker_colors(accent: u32) -> (u32, u32, u32) {
    let highlight = lens_paste_view_highlight(accent);
    let ink = lens_paste_view_ink(highlight);
    let pale = channels(accent, |v| (v + 255) / 2);
    (highlight, ink, pale)
}

#[unsafe(no_mangle)]
extern "C" fn lens_paste_view_preview(input: Text, output: &mut [u16; 257]) -> usize {
    let mut len = 0;
    let mut space = false;
    for &ch in input.view().iter().take(256) {
        if matches!(ch, 0..=32 | 0x3000 | 0x2028 | 0x2029) {
            space = true;
            continue;
        }
        if matches!(ch,0x202a..=0x202e|0x2066..=0x2069) {
            continue;
        }
        if space && len > 0 {
            output[len] = 32;
            len += 1;
        }
        space = false;
        output[len] = ch;
        len += 1;
    }
    if len > 0 && matches!(output[len - 1], 0xd800..=0xdbff) {
        len -= 1;
        output[len] = 0;
    }
    if input.size > 256 {
        output[len] = 0x2026;
        len += 1;
    }
    if len == 0 {
        for ch in "（空白）".encode_utf16() {
            output[len] = ch;
            len += 1;
        }
    }
    len
}

#[unsafe(no_mangle)]
extern "C" fn lens_paste_view_draw(
    c: Canvas,
    rows: &[Text; ROWS + 1],
    count: usize,
    selected: usize,
    material: i32,
    look: &Look,
    base: usize,
    scroll: f32,
) {
    let width = look.width as f32;
    let font = look.font_size as f32;
    let (highlight, ink, pale) = picker_colors(look.accent as u32);
    let radius = look.radius as f32;
    let inner = (radius * 0.55).min(10.);
    let stride = lens_paste_view_stride(look);
    let height = lens_paste_view_height(count, look);
    let footer = height - FOOT;
    let tint = match material {
        1 => 0.66,
        2 => 0.56,
        3 => 0.45,
        _ => 1.,
    };
    let alpha = look.opacity as f32 * 0.01 * tint;
    let contrast = alpha < 0.68;
    c.round(
        rect(0., 0., width, height),
        radius,
        if material != 0 { 0x080a19 } else { 0x14151c },
        alpha,
    );
    if material == 0 {
        let spread = radius.max(1.);
        c.line(spread, 0.6, width - spread, 0.6, 0xdedfff, 0.37, 1.);
        c.line(
            spread,
            height - 0.6,
            width - spread,
            height - 0.6,
            0xc4c5e2,
            0.24,
            1.,
        );
        for x in [0.6, width - 0.6] {
            c.line(x, spread, x, height - spread, 0xc4c5e2, 0.28, 1.);
        }
        if radius > 1. {
            for i in 0..4 {
                c.arc(
                    if i < 2 { width - radius } else { radius },
                    if i == 0 || i == 3 {
                        radius
                    } else {
                        height - radius
                    },
                    radius - 1.,
                    radius,
                    90. * i as f32,
                    90.,
                    0xdedfff,
                    0.3,
                );
            }
        }
    }
    let label = |s: &[u16], area: Rect, size, color, weight, align, active: bool| {
        if contrast && !active {
            c.label(
                s,
                Rect {
                    y: area.y + 1.,
                    ..area
                },
                size,
                0,
                0.94,
                weight,
                align,
            );
        }
        c.label(s, area, size, color, 1., weight, align);
    };
    c.round(rect(16., 13., 12., 14.), 3., pale, 1.);
    c.round(rect(17.4, 14.4, 9.2, 11.2), 1.7, 0x171821, 1.);
    c.round(rect(18.7, 11., 6.6, 4.6), 1.6, pale, 1.);
    c.line(19.5, 19., 24.5, 19., pale, 0.9, 1.15);
    c.line(19.5, 22., 23., 22., pale, 0.9, 1.15);
    label(
        &wide("剪贴板"),
        rect(35., 7., 130., 24.),
        13.,
        0xf1f1fb,
        SEMIBOLD,
        LEFT,
        false,
    );
    let counter = if selected < count {
        format!("{} / {count}", selected + 1)
    } else {
        format!("共 {count} 条")
    };
    label(
        &wide(&counter),
        rect(width - 100., 7., 81., 24.),
        11.5,
        if contrast { 0xf1f2fe } else { 0xb8bad1 },
        MEDIUM,
        RIGHT,
        false,
    );
    if count == 0 {
        label(
            &wide(if selected != 0 {
                "正在确认输入框…"
            } else {
                "还没有可选文本，请先复制文字"
            }),
            rect(10., TOP, width - 20., stride),
            13.,
            0xededf4,
            MEDIUM,
            CENTER,
            false,
        );
    }
    let more = count > ROWS;
    if count > 0 {
        c.clip(rect(0., TOP, width, footer - TOP), || {
            for (local, row) in rows.iter().enumerate().take(count.saturating_sub(base)) {
                let i = base + local;
                let y = TOP + (i as f32 - scroll) * stride;
                if y >= footer || y + stride <= TOP {
                    continue;
                }
                let cy = y + stride * 0.5;
                let active = i == selected;
                let right = if more { 16. } else { 9. };
                let card = rect(8., y + 1., width - 8. - right, stride - 2.);
                if active {
                    if lens_paste_view_luminance(highlight) < 0.035 {
                        c.round(card, inner, pale, 0.86);
                        c.round(
                            rect(card.x + 1., card.y + 1., card.w - 2., card.h - 2.),
                            (inner - 1.).max(0.),
                            highlight,
                            1.,
                        );
                    } else {
                        c.round(card, inner, highlight, 1.);
                    }
                    c.round(
                        rect(11., cy - 6.5, 2.5, 13.),
                        1.25,
                        if ink != 0 { pale } else { ink },
                        0.96,
                    );
                } else if alpha < 0.47 {
                    c.round(card, inner, 0x10111c, 0.44 - alpha * 0.46);
                }
                let chip = rect(18., cy - 10., 24., 20.);
                c.round(
                    chip,
                    inner.min(5.),
                    if active {
                        if ink != 0 { 0x06070d } else { WHITE }
                    } else {
                        0x303142
                    },
                    if active { 0.2 } else { 0.94 },
                );
                label(
                    &wide(&(i + 1).to_string()),
                    chip,
                    11.5,
                    if active { ink } else { 0xd0d1e4 },
                    SEMIBOLD,
                    CENTER,
                    active,
                );
                let weight = if active { SEMIBOLD } else { NORMAL };
                let available = width - right - 59.;
                let text = c.fit(row.view(), available, font, weight);
                label(
                    &text,
                    rect(49., y + 1., available, stride - 2.),
                    font,
                    if active { ink } else { 0xe7e8f2 },
                    weight,
                    LEFT,
                    active,
                );
            }
        });
    }
    if more {
        let track = footer - TOP - 8.;
        let thumb = (track * ROWS as f32 / count as f32).max(18.);
        let distance = (scroll / (count - ROWS) as f32).clamp(0., 1.);
        c.round(rect(width - 9.5, TOP + 4., 2.5, track), 1.25, WHITE, 0.13);
        c.round(
            rect(
                width - 9.5,
                TOP + 4. + distance * (track - thumb),
                2.5,
                thumb,
            ),
            1.25,
            pale,
            0.86,
        );
    }
    c.line(15., footer + 3., width - 15., footer + 3., WHITE, 0.12, 1.);
    let hint = if count == 0 {
        if selected != 0 {
            "松开关闭 · Esc 取消"
        } else {
            "只记录开启后复制的文本 · 松开关闭"
        }
    } else if selected >= count {
        "V / 滚轮选择 · 松开关闭 · Esc 取消"
    } else {
        "V / 滚轮切换 · 松开粘贴 · Esc 取消"
    };
    label(
        &wide(hint),
        rect(10., footer + 5., width - 20., 24.),
        if width < 290. { 10.5 } else { 11.5 },
        if contrast { 0xe1e4f4 } else { 0xbec0d5 },
        NORMAL,
        CENTER,
        false,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    fn view(s: &[u16]) -> Text {
        Text {
            ptr: s.as_ptr(),
            size: s.len(),
        }
    }
    #[test]
    fn safe_preview_and_placeholder_never_include_unchecked_rows() {
        let mut output = [0; 257];
        let n = lens_paste_view_preview(view(&wide("  a\u{202e}\t b  ")), &mut output);
        assert_eq!(&output[..n], wide("a b"));
        let n =
            lens_paste_view_preview(view(&wide(&format!("{}🌴", "x".repeat(255)))), &mut output);
        assert_eq!((n, output[255]), (256, 0x2026));
        let row = wide("synthetic");
        let mut log = probe::Probe::default();
        lens_paste_view_draw(
            log.canvas(),
            &[view(&row); 6],
            0,
            1,
            0,
            &Look::default(),
            0,
            0.,
        );
        assert!(!log.labels.iter().any(|label| label.contains("synthetic")));
        assert!(log.labels.iter().any(|label| label.contains("确认输入框")));
        lens_paste_view_draw(
            log.canvas(),
            &[view(&row); 6],
            50,
            49,
            0,
            &Look::default(),
            45,
            45.,
        );
        assert_eq!(log.depth, 0);
        assert_eq!(
            log.labels
                .iter()
                .filter(|&label| label == "synthetic")
                .count(),
            5
        );
    }
    #[test]
    fn placement_and_scroll_preserve_the_visible_window() {
        let work = Bounds {
            left: -1920,
            top: -130,
            right: 0,
            bottom: 910,
        };
        let size = Pair { x: 316, y: 235 };
        for (position, x, y) in [(2, -1118, 272), (3, -1118, 655), (4, -336, 655)] {
            let look = Look {
                position,
                ..Look::default()
            };
            assert_eq!(
                lens_paste_view_place(work, Bounds::default(), size, 96, look),
                Pair { x, y }
            );
        }
        let mut m = Motion::default();
        lens_paste_view_scroll(&mut m, 1, 10, true);
        assert!((0.0..1.).contains(&lens_paste_view_at(&m, 55)));
        lens_paste_view_scroll(&mut m, 45, 60, true);
        assert!(!lens_paste_view_moving(&m, 60));
        for count in 1..=50 {
            for i in 0..count {
                let first = lens_paste_view_first(count, i);
                assert!((first..first + 5).contains(&i));
            }
        }
    }
}

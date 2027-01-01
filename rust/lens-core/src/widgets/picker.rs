//! Color and position editors. The caller supplies the current values and
//! owns HWND, focus, IME, native control creation and the modal loop.
use super::canvas::{Bounds, Canvas, Primitive::*, SizeBox, Text};
use std::f64::consts::PI;

mod session;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Color {
    r: u8,
    g: u8,
    b: u8,
    a: u8,
}
impl Color {
    fn argb(self, alpha: u8) -> u32 {
        u32::from_be_bytes([alpha, self.r, self.g, self.b])
    }
    fn from_rgb(rgb: u32, a: u8) -> Self {
        Self {
            r: (rgb >> 16) as u8,
            g: (rgb >> 8) as u8,
            b: rgb as u8,
            a,
        }
    }
    fn hsv(hue: f64, saturation: f64, value: f64, a: u8) -> Self {
        let chroma = value * saturation;
        let sector = (hue - hue.floor()) * 6.;
        let x = chroma * (1. - (sector % 2. - 1.).abs());
        let (r, g, b) = match sector.floor() as u8 % 6 {
            0 => (chroma, x, 0.),
            1 => (x, chroma, 0.),
            2 => (0., chroma, x),
            3 => (0., x, chroma),
            4 => (x, 0., chroma),
            _ => (chroma, 0., x),
        };
        let channel = |v: f64| ((v + (value - chroma)) * 255.).round() as u8;
        Self {
            r: channel(r),
            g: channel(g),
            b: channel(b),
            a,
        }
    }
    fn tone(hue: f64, tone: f64, a: u8) -> Self {
        if tone <= 0.5 {
            Self::hsv(hue, tone * 2., 1., a)
        } else {
            Self::hsv(hue, 1., (1. - tone) * 2., a)
        }
    }
}
#[repr(C)]
#[derive(Default)]
pub struct Model {
    color: Color,
    hue: f64,
    tone: f64,
}
const SWATCHES: [u32; 14] = [
    0x2c2c2e, 0, 0xffffff, 0xea4335, 0xff8000, 0xffeb14, 0xb79a73, 0x67c849, 0x81cfd3, 0x1e5d91,
    0xa2a1aa, 0x9db2d7, 0x8400ff, 0xff00d6,
];
fn swatch(i: usize, first: u32) -> u32 {
    if i == 0 {
        first.swap_bytes() >> 8
    } else {
        SWATCHES[i]
    }
}
fn center(i: usize) -> (f32, f32) {
    (45. + (i % 7) as f32 * 38.5, 482. + (i / 7) as f32 * 40.)
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_picker_sync(m: &mut Model) {
    let [r, g, b] = [m.color.r, m.color.g, m.color.b].map(|v| f64::from(v) / 255.);
    let max = r.max(g).max(b);
    let delta = max - r.min(g).min(b);
    if delta > 0.0001 {
        m.hue = if max == r {
            ((g - b) / delta % 6.) / 6.
        } else if max == g {
            ((b - r) / delta + 2.) / 6.
        } else {
            ((r - g) / delta + 4.) / 6.
        };
        if m.hue < 0. {
            m.hue += 1.;
        }
    }
    m.tone = if max > 0.995 {
        delta / max * 0.5
    } else {
        1. - max * 0.5
    };
}

fn whitespace(c: u16) -> bool {
    c == 0x180e || char::from_u32(u32::from(c)).is_some_and(char::is_whitespace)
}

// Match the decimal blocks accepted by the Windows wide-character reader.
// A full-width number entered through an IME has the same value as ASCII.
fn digit(code: u16, radix: u32) -> Option<u32> {
    if code < 128 {
        return char::from(code as u8).to_digit(radix);
    }
    const ZEROS: [u16; 17] = [
        0x660, 0x6f0, 0x966, 0x9e6, 0xa66, 0xae6, 0xb66, 0xc66, 0xce6, 0xd66, 0xe50, 0xed0, 0xf20,
        0x1040, 0x17e0, 0x1810, 0xff10,
    ];
    ZEROS.into_iter().find_map(|first| {
        let offset = code.wrapping_sub(first);
        (offset < 10).then_some(u32::from(offset))
    })
}
fn number(units: &[u16], radix: u32) -> Option<i32> {
    let mut v = units;
    while v.first().is_some_and(|&c| whitespace(c)) {
        v = &v[1..];
    }
    let negative = v.first() == Some(&45);
    if negative || v.first() == Some(&43) {
        v = &v[1..];
    }
    if radix == 16 && (v.starts_with(&[48, 88]) || v.starts_with(&[48, 120])) {
        v = &v[2..];
    }
    if v.is_empty() {
        return None;
    }
    let mut value = 0i32;
    for &code in v {
        let digit = digit(code, radix)? as i32;
        value = value.saturating_mul(radix as i32).saturating_add(digit);
    }
    Some(if negative { -value } else { value })
}
fn hex(v: &[u16]) -> Option<u32> {
    let v = v.strip_prefix(&[35]).unwrap_or(v);
    if v.len() != 6 {
        return None;
    }
    number(v, 16).map(|n| n as u32)
}

/// # Safety
/// The five borrowed UTF-16 fields must remain readable until return.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_picker_parse(m: &mut Model, fields: &[Text; 5], use_hex: bool) {
    let channel = |i: usize, fallback: u8| {
        number(fields[i].units(), 10).map_or(fallback, |n| n.clamp(0, 255) as u8)
    };
    let alpha = channel(4, m.color.a);
    if use_hex {
        if let Some(rgb) = hex(fields[0].units()) {
            m.color = Color::from_rgb(rgb, alpha);
        }
    } else {
        m.color.r = channel(1, m.color.r);
        m.color.g = channel(2, m.color.g);
        m.color.b = channel(3, m.color.b);
    }
    m.color.a = alpha;
    lens_picker_sync(m);
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_picker_hit(x: f64, y: f64) -> i32 {
    if x >= 278. && y <= 48. {
        return -1;
    }
    let (dx, dy) = (x - 160., y - 150.);
    if (72.0..=116.).contains(&(dx * dx + dy * dy).sqrt()) {
        return 1;
    }
    if (23.0..=297.).contains(&x) {
        if (303.0..=341.).contains(&y) {
            return 2;
        }
        if (343.0..=381.).contains(&y) {
            return 3;
        }
    }
    for i in 0..SWATCHES.len() {
        let (cx, cy) = center(i);
        let (dx, dy) = (x - f64::from(cx), y - f64::from(cy));
        if dx * dx + dy * dy <= 225. {
            return i as i32 + 4;
        }
    }
    if (568.0..=610.).contains(&y) {
        if (148.0..=220.).contains(&x) {
            return -1;
        }
        if (228.0..=294.).contains(&x) {
            return -2;
        }
    }
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_picker_drag(m: &mut Model, action: i32, x: f64, y: f64, first: u32) {
    let fraction = ((x - 30.) / 260.).clamp(0., 1.);
    match action {
        1 => {
            m.hue = (y - 150.).atan2(x - 160.) / (2. * PI) + 0.25;
            if m.hue < 0. {
                m.hue += 1.;
            }
            if m.hue >= 1. {
                m.hue -= 1.;
            }
            if m.tone <= 0.01 || m.tone >= 0.99 {
                m.tone = 0.5;
            }
        }
        2 => m.tone = fraction,
        3 => {
            m.color.a = (fraction * 255.).round() as u8;
            return;
        }
        4..=17 => {
            m.color = Color::from_rgb(swatch((action - 4) as usize, first), m.color.a);
            lens_picker_sync(m);
            return;
        }
        _ => return,
    }
    m.color = Color::tone(m.hue, m.tone, m.color.a);
}

const FIELDS: [(i32, i32, &str); 5] = [
    (28, 66, "HEX"),
    (101, 40, "红"),
    (148, 40, "绿"),
    (195, 40, "蓝"),
    (242, 50, "透明"),
];
#[unsafe(no_mangle)]
pub extern "C" fn lens_picker_field(index: usize, scale: f64) -> SizeBox {
    let (x, width, _) = FIELDS[index.min(4)];
    SizeBox::scaled(x, 394, width, 34, scale)
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_picker_bounds(
    work: Bounds,
    x: i32,
    y: i32,
    dpi: u32,
    scale: &mut f64,
) -> SizeBox {
    *scale = (f64::from(dpi) / 96.)
        .max(1.)
        .min((f64::from(work.right - work.left) - 16.) / 320.)
        .min((f64::from(work.bottom - work.top) - 16.) / 620.)
        .max(0.5);
    let mut b = SizeBox::scaled(12, 80, 320, 620, *scale);
    b.x = (x + b.x).max(work.left).min(work.right - b.w);
    b.y = (y - b.y).max(work.top).min(work.bottom - b.h);
    b
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_picker_draw(c: &Canvas, m: &Model, first: u32) {
    const WHITE: u32 = 0xffffffff;
    const BORDER: u32 = 0xffc8c8c8;
    c.draw(Rect, [0., 0., 320., 620.], WHITE, 0.);
    c.centered("选择颜色", [55., 12., 210., 34.], 0xff1e1e1e, 18.);
    c.centered("×", [280., 9., 28., 34.], 0xff505050, 28.);
    let direction = |degrees: f64| {
        let angle = (degrees - 90.) * PI / 180.;
        (angle.cos() as f32, angle.sin() as f32)
    };
    for degree in 0..360 {
        let (x, y) = direction(f64::from(degree));
        let color = Color::hsv(f64::from(degree) / 360., 1., 1., 255);
        c.draw(
            Line,
            [
                160. + x * 74.,
                150. + y * 74.,
                160. + x * 112.,
                150. + y * 112.,
            ],
            color.argb(255),
            2.2,
        );
    }
    c.draw(Disc, [97., 87., 126., 126.], m.color.argb(255), 0.);
    c.draw(Ring, [95., 85., 130., 130.], 0xfff5f5f5, 3.);
    let (dx, dy) = direction(m.hue * 360.);
    let (x, y) = (160. + dx * 94., 150. + dy * 94.);
    c.draw(Ring, [x - 14., y - 14., 28., 28.], WHITE, 3.);
    c.draw(Ring, [x - 15., y - 15., 30., 30.], 0x64000000, 1.);
    for alpha in [false, true] {
        let y = if alpha { 350. } else { 310. };
        let slider = [30., y, 260., 24.];
        if alpha {
            c.draw(Rect, slider, 0xfff5f5f5, 0.);
            for row in 0..3 {
                for col in (row % 2..26).step_by(2) {
                    c.draw(
                        Rect,
                        [30. + col as f32 * 10., y + row as f32 * 8., 10., 8.],
                        0xffd3d3d3,
                        0.,
                    );
                }
            }
        }
        for pixel in 0..260 {
            let x = 30. + pixel as f32;
            let color = if alpha {
                m.color.argb((f64::from(pixel) * 255. / 259.).round() as u8)
            } else {
                Color::tone(m.hue, f64::from(pixel) / 259., 255).argb(255)
            };
            c.draw(Line, [x, y, x, y + 24.], color, 1.);
        }
        c.draw(Border, slider, BORDER, 5.);
        let marker = 30.
            + if alpha {
                f32::from(m.color.a) * 260. / 255.
            } else {
                m.tone as f32 * 260.
            };
        let thumb = [marker - 7., y - 1., 14., 26.];
        c.draw(Round, thumb, WHITE, 4.);
        c.draw(Border, thumb, BORDER, 4.);
    }
    for (x, w, label) in FIELDS {
        c.centered(label, [x as f32, 432., w as f32, 24.], 0xff464646, 12.);
    }
    for y in [462., 556.] {
        c.draw(Line, [28., y, 292., y], 0xffe1e1e1, 1.);
    }
    for i in 0..SWATCHES.len() {
        let (x, y) = center(i);
        let r = [x - 14., y - 14., 28., 28.];
        c.draw(Disc, r, 0xff000000 | swatch(i, first), 0.);
        c.draw(Ring, r, 0xff646464, 0.8);
    }
    let cancel = [148., 572., 72., 34.];
    c.draw(Round, cancel, WHITE, 4.);
    c.draw(Border, cancel, 0xffbebebe, 4.);
    c.centered("取消", cancel, 0xff323232, 14.);
    let accept = [228., 572., 64., 34.];
    c.draw(Round, accept, 0xff000000, 4.);
    c.centered("确定", accept, WHITE, 14.);
}

/// # Safety
/// text is a borrowed UTF-16 span. Keep the host's signed coordinate limits.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_position_parse(text: Text, value: &mut i32) -> bool {
    let units = text.units();
    if units.is_empty() {
        return false;
    }
    let mut v = units;
    while v.last().is_some_and(|&c| whitespace(c)) {
        v = &v[..v.len() - 1];
    }
    let n = if v.is_empty() {
        0
    } else if let Some(n) = number(v, 10) {
        n
    } else {
        return false;
    };
    if !(-32768..=32767).contains(&n) {
        return false;
    }
    *value = n;
    true
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_position_bounds(
    owner: Bounds,
    work: Bounds,
    monitor: bool,
    scale: f64,
) -> SizeBox {
    let mut b = SizeBox::scaled(0, 0, 320, 210, scale);
    b.x = owner.left + ((owner.right - owner.left - b.w) / 2).max(0);
    b.y = owner.top + ((owner.bottom - owner.top - b.h) / 2).max(0);
    if monitor {
        b.x = b.x.min(work.right - b.w).max(work.left);
        b.y = b.y.min(work.bottom - b.h).max(work.top);
    }
    b
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_position_field(index: usize, scale: f64) -> SizeBox {
    let (x, y, w, h) = match index {
        0 => (24, 48, 24, 24),
        1 => (24, 88, 24, 24),
        2 => (55, 44, 225, 30),
        3 => (55, 84, 225, 30),
        4 => (132, 136, 72, 32),
        _ => (212, 136, 72, 32),
    };
    SizeBox::scaled(x, y, w, h, scale)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hue_and_alpha_keep_independent_edit_state() {
        let mut model = Model {
            color: Color::from_rgb(0xabcdef, 77),
            ..Default::default()
        };
        lens_picker_sync(&mut model);
        lens_picker_drag(
            &mut model,
            lens_picker_hit(45., 482.),
            45.,
            482.,
            0x00123456,
        );
        assert_eq!(model.color, Color::from_rgb(0x563412, 77));
        lens_picker_drag(&mut model, 3, 160., 360., 0);
        assert_eq!(model.color, Color::from_rgb(0x563412, 128));
        assert_eq!(lens_picker_hit(160., 38.), 1);
        assert_eq!(lens_picker_hit(228., 572.), -2);
        assert_eq!(lens_picker_hit(295., 20.), -1);
    }
    #[test]
    fn legacy_numeric_limits_and_hex() {
        for (input, ok, expected) in [
            (" -32768 ", true, -32768),
            ("32767", true, 32767),
            ("　１２３　", true, 123),
            ("+42", true, 42),
            ("32768", false, 99),
            ("", false, 99),
            ("0x08", false, 99),
        ] {
            let units: Vec<_> = input.encode_utf16().collect();
            let mut value = 99;
            // SAFETY: local vector is live for the parse.
            assert_eq!(
                unsafe {
                    lens_position_parse(
                        Text {
                            data: units.as_ptr(),
                            len: units.len(),
                        },
                        &mut value,
                    )
                },
                ok
            );
            assert_eq!(expected, value);
        }
        assert_eq!(
            hex(&"#12cDef".encode_utf16().collect::<Vec<_>>()),
            Some(0x12cdef)
        );
    }
}

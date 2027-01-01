//! Material roles from the Android seed using OKLCH. Android supplies the
//! system dynamic palette when available, and binds these sRGB roles otherwise.
use std::f64::consts::{FRAC_PI_3, TAU};

fn linear(channel: u8) -> f64 {
    let c = f64::from(f32::from(channel) / 255.);
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn srgb(value: f64) -> u8 {
    let v = value.clamp(0., 1.);
    let encoded = if v <= 0.0031308 {
        12.92 * v
    } else {
        1.055 * v.powf(1. / 2.4) - 0.055
    };
    (encoded as f32 * 255. + 0.5) as u8
}

fn seed_hue_chroma(seed: i32) -> (f64, f64) {
    let [_, r, g, b] = seed.to_be_bytes().map(linear);
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    let x = 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s;
    let y = 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s;
    (y.atan2(x).rem_euclid(TAU), x.hypot(y))
}

fn rgb(light: f64, a: f64, b: f64) -> [f64; 3] {
    let l = (light + 0.3963377774 * a + 0.2158037573 * b).powi(3);
    let m = (light - 0.1055613458 * a - 0.0638541728 * b).powi(3);
    let s = (light - 0.0894841775 * a - 1.2914855480 * b).powi(3);
    [
        4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
        -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
    ]
}

// Preserve tone and hue while reducing chroma only for out-of-gamut colors.
fn palette(hue: f64, chroma: f64) -> impl Fn(u8) -> i32 {
    let (sin, cos) = hue.sin_cos();
    move |tone| {
        let light = match tone {
            0 => return 0xff000000u32 as i32,
            1..=8 => (f64::from(tone) / 903.3).cbrt(),
            9..=99 => (f64::from(tone) + 16.) / 116.,
            _ => return -1,
        };
        let at = |c| rgb(light, c * cos, c * sin);
        let fits = |sample: [f64; 3]| sample.into_iter().all(|v| (0.0..=1.0).contains(&v));
        let mut best = at(chroma);
        if !fits(best) {
            let (mut low, mut high) = (0., chroma);
            best = at(0.);
            for _ in 0..14 {
                let mid = (low + high) * 0.5;
                let candidate = at(mid);
                if fits(candidate) {
                    best = candidate;
                    low = mid;
                } else {
                    high = mid;
                }
            }
        }
        let [r, g, b] = best.map(srgb);
        i32::from_be_bytes([255, r, g, b])
    }
}

pub(super) fn scheme(input: &[i32]) -> Vec<i32> {
    let &[seed, dark, baseline] = input else {
        return vec![];
    };
    let (h, c) = seed_hue_chroma(seed);
    let primary = palette(h, c.max(0.115));
    let secondary = palette(h, (c * 0.34).clamp(0.024, 0.045));
    let tertiary = palette((h + FRAC_PI_3).rem_euclid(TAU), 0.075);
    let neutral = palette(h, 0.010);
    let variant = palette(h, 0.022);
    let error = palette(28_f64.to_radians(), 0.175);
    let tone = |day, night| if dark == 0 { day } else { night };
    let fills = tone([40, 100, 90, 10], [80, 20, 30, 90]);
    let mut roles = Vec::with_capacity(36);
    roles.extend(fills.map(&primary));
    roles.push(primary(if dark == 0 { 80 } else { 40 }));
    roles.extend(fills.map(secondary));
    roles.extend(fills.map(tertiary));
    let [
        surface,
        on_surface,
        muted,
        on_muted,
        inverse,
        on_inverse,
        outline,
        border,
    ] = if dark == 0 {
        [98, 10, 90, 30, 20, 95, 50, 80]
    } else {
        [6, 90, 30, 80, 90, 20, 60, 30]
    };
    let fg = neutral(on_surface);
    let bg = neutral(surface);
    roles.extend([
        bg,
        fg,
        bg,
        fg,
        variant(muted),
        variant(on_muted),
        roles[0],
        neutral(inverse),
        neutral(on_inverse),
    ]);
    roles.extend(fills.map(error));
    roles.extend([variant(outline), variant(border), 0xff000000u32 as i32]);
    let containers = if dark == 0 {
        [98, 87, 100, 96, 94, 92, 90]
    } else {
        [24, 6, 4, 10, 12, 17, 22]
    };
    roles.extend(containers.map(neutral));
    if dark != 0 && baseline != 0 {
        roles[0] = super::BLUE as i32;
        roles[13] = 0xff10131bu32 as i32;
        roles[15] = roles[13];
        roles[32] = 0xff1a1e2cu32 as i32;
    }
    roles
}

pub(super) fn theme(input: &[i32]) -> Vec<i32> {
    let &[mode, system_dark, dynamic, sdk, baseline] = input else {
        return vec![];
    };
    let dark = match mode {
        1 => false,
        2 => true,
        _ => system_dark != 0,
    };
    vec![
        dark.into(),
        (dynamic != 0 && sdk >= 31).into(),
        (dark && dynamic == 0 && baseline != 0).into(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_seed_keeps_contrast_for_both_system_modes() {
        let seeds = [
            0x6750a4, 0x98fb98, 0x87ceeb, 0xffc0cb, 0xb2a2e8, 0x3f51b5, 0x2196f3, 0x009688,
            0x4caf50, 0xffeb3b, 0xffc107, 0xcddc39, 0xff9800, 0xff5722, 0xe91e63, 0x9c27b0,
            0x673ab7, 0xf44336,
        ];
        let luminance = |color: i32| {
            let [_, r, g, b] = color.to_be_bytes().map(linear);
            0.2126 * r + 0.7152 * g + 0.0722 * b
        };
        for seed in seeds {
            for dark in [0, 1] {
                let roles = scheme(&[seed, dark, 0]);
                assert_eq!(roles.len(), 36);
                for (i, j) in [
                    (0, 1),
                    (2, 3),
                    (5, 6),
                    (7, 8),
                    (9, 10),
                    (11, 12),
                    (15, 16),
                    (33, 18),
                    (20, 21),
                    (20, 4),
                    (22, 23),
                    (24, 25),
                ] {
                    let a = luminance(roles[i]);
                    let b = luminance(roles[j]);
                    let min = if (i, j) == (15, 16) || (i, j) == (20, 21) {
                        10.
                    } else {
                        4.5
                    };
                    assert!(
                        (a.max(b) + 0.05) / (a.min(b) + 0.05) >= min,
                        "{seed:x}: {dark} {i} {j}"
                    );
                }
            }
        }
    }
    #[test]
    fn system_palette_and_baseline_override_are_mutually_exclusive() {
        assert_eq!(theme(&[0, 1, 1, 31, 1]), [1, 1, 0]);
        assert_eq!(theme(&[0, 1, 1, 30, 1]), [1, 0, 0]);
        assert_eq!(theme(&[1, 1, 0, 31, 1]), [0, 0, 0]);
        assert_eq!(theme(&[2, 0, 0, 26, 1]), [1, 0, 1]);
        let styled = scheme(&[0x6750a4, 1, 1]);
        assert_eq!(styled[0] as u32, super::super::BLUE);
        assert_eq!(styled[13] as u32, 0xff10131b);
        assert_eq!(styled[32] as u32, 0xff1a1e2c);
        assert!(scheme(&[]).is_empty());
    }
}

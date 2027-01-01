//! CPU constants for the liquid glass shader. Geometry derived from
//! iyinchao/liquid-glass-studio, Copyright (c) 2024 Charles Yin (MIT).
//! See LumeGlass.NOTICE. One quarter of the outline is sampled on the stack
//! and mirrored into the fixed HLSL cbuffer. Coordinates are CSS pixels.
use super::{studio_settings::Studio, DrawPlan};
use core::f64::consts::PI;

extern "C" {
    fn sin(angle: f64) -> f64;
    fn cos(angle: f64) -> f64;
    fn tan(angle: f64) -> f64;
    fn atan2(y: f64, x: f64) -> f64;
    fn hypot(x: f64, y: f64) -> f64;
    fn logf(x: f32) -> f32;
}

type Corner = [f64; 4];

fn transition(angle: f64) -> Corner {
    if angle < 0.0001 {
        return [0.; 4];
    }
    let sine = unsafe { sin(angle) };
    let half = unsafe { sin(angle / 2.) };
    let d = 2. * half * half;
    let c = d / unsafe { tan(angle) };
    let b = 3. * d * d / (2. * sine * sine * sine);
    [b, c, d, 3. * b + c - sine]
}

fn corner(half: f64, r: f64) -> Corner {
    let available = if r > 0. { (half / r - 1.).max(0.) } else { 0. };
    let (mut low, mut high) = (0., PI / 4.);
    let initial = transition(high);
    if initial[3] <= available {
        return initial;
    }
    for _ in 0..32 {
        let mid = (low + high) / 2.;
        if transition(mid)[3] > available {
            high = mid;
        } else {
            low = mid;
        }
    }
    transition(low)
}

fn cubic(t: f64, k: Corner) -> (f64, f64) {
    let cube = t * t * t;
    (k[0] * (6. * t - 3. * t * t) + k[1] * cube, k[2] * cube)
}

#[derive(Clone, Copy, Default)]
struct Sample {
    x: f64,
    y: f64,
    length: f64,
}

fn quarter(w: f64, h: f64, r: f64, top: Corner, side: Corner, points: &mut [Sample; 196]) -> usize {
    // Midpoint + tangent + 64 side + 65 arc + 64 top + midpoint.
    let mut last = Sample {
        x: w,
        ..Sample::default()
    };
    points[0] = last;
    let mut count = 1;
    let mut push = |x: f64, y: f64| {
        let distance = unsafe { hypot(x - last.x, y - last.y) };
        if distance > 0.000001 {
            if let Some(next) = points.get_mut(count) {
                last = Sample {
                    x,
                    y,
                    length: last.length + distance,
                };
                *next = last;
                count += 1;
            }
        }
    };
    if r == 0. {
        push(w, h);
    } else {
        push(w, (h - r * (1. + side[3])).max(0.));
        if side[2] > 0. {
            for i in 1..=64 {
                let (x, y) = cubic(i as f64 / 64., side);
                push(w - r * y, h - r * (1. + side[3]) + r * x);
            }
        }
        let angle = |c: Corner| {
            if c[2] > 0. {
                unsafe { atan2(c[2], c[1]) }
            } else {
                0.
            }
        };
        let from = angle(side);
        let to = PI / 2. - angle(top);
        for i in 0..=64 {
            let a = from + (to - from) * i as f64 / 64.;
            push(w - r + r * unsafe { cos(a) }, h - r + r * unsafe { sin(a) });
        }
        if top[2] > 0. {
            for i in (0..64).rev() {
                let (x, y) = cubic(i as f64 / 64., top);
                push(w - r * (1. + top[3]) + r * x, h - r * y);
            }
        }
    }
    push(0., h);
    count
}

#[derive(Clone, Copy, Default)]
struct Segment {
    start: usize,
    end: usize,
    split: usize,
    error: f64,
}

fn fit(samples: &[Sample], start: usize, end: usize) -> Option<Segment> {
    let segment = samples.get(start..=end)?;
    let a = segment.first()?;
    let b = segment.last()?;
    let mut piece = Segment {
        start,
        end,
        split: start,
        error: 0.,
    };
    for (i, p) in segment.iter().enumerate().skip(1).take(end - start - 1) {
        let t = (p.length - a.length) / (b.length - a.length);
        let error = unsafe { hypot(p.x - a.x - (b.x - a.x) * t, p.y - a.y - (b.y - a.y) * t) };
        if error > piece.error {
            piece.error = error;
            piece.split = start + i;
        }
    }
    Some(piece)
}

fn contour(samples: &[Sample], points: &mut [[f32; 4]; 128]) -> Option<usize> {
    let length = samples.last()?.length;
    if samples.len() < 2 || length <= 0. {
        return None;
    }
    let mut segments = [Segment::default(); 32];
    segments[0] = fit(samples, 0, samples.len() - 1)?;
    let mut count = 1;
    while count < segments.len() {
        let mut worst = None;
        let mut threshold = 0.1;
        for (i, segment) in segments.iter().take(count).enumerate() {
            if segment.error > threshold {
                worst = Some(i);
                threshold = segment.error;
            }
        }
        let Some(index) = worst else {
            break;
        };
        let piece = *segments.get(index)?;
        *segments.get_mut(index)? = fit(samples, piece.start, piece.split)?;
        let mut right = fit(samples, piece.split, piece.end)?;
        for slot in segments.iter_mut().skip(index + 1).take(count - index) {
            core::mem::swap(slot, &mut right);
        }
        count += 1;
    }
    let mut cursor = points.iter_mut();
    let mut emit = |x: f64, y: f64, s: f64| -> Option<()> {
        *cursor.next()? = [
            x as f32,
            y as f32,
            (s / (4. * length)) as f32,
            (1. / length) as f32,
        ];
        Some(())
    };
    let used = segments.get(..count)?;
    for piece in used {
        let p = samples.get(piece.start)?;
        emit(p.x, p.y, p.length)?;
    }
    for piece in used.iter().rev() {
        let p = samples.get(piece.end)?;
        emit(-p.x, p.y, 2. * length - p.length)?;
    }
    for piece in used {
        let p = samples.get(piece.start)?;
        emit(-p.x, -p.y, 2. * length + p.length)?;
    }
    for piece in used.iter().rev() {
        let p = samples.get(piece.end)?;
        emit(p.x, -p.y, 4. * length - p.length)?;
    }
    Some(count * 4)
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Shape {
    horizontal: [f32; 4],
    vertical: [f32; 4],
    info: [f32; 4],
    points: [[f32; 4]; 128],
}
impl Shape {
    const EMPTY: Self = Self {
        horizontal: [0.; 4],
        vertical: [0.; 4],
        info: [0.; 4],
        points: [[0.; 4]; 128],
    };
    fn build([width, height, radius, scale]: [f32; 4]) -> Self {
        let mut shape = Self::EMPTY;
        if !(scale > 0. && width > 0. && height > 0.) {
            return shape;
        }
        let w = (width / scale) as f64 / 2.;
        let h = (height / scale) as f64 / 2.;
        let r = ((radius / scale) as f64).min(w).min(h).max(0.);
        let top = corner(w, r);
        let side = corner(h, r);
        shape.horizontal = top.map(|k| k as f32);
        shape.vertical = side.map(|k| k as f32);
        let mut points = [Sample::default(); 196];
        let n = quarter(w, h, r, top, side, &mut points);
        shape.info[0] =
            contour(points.get(..n).unwrap_or_default(), &mut shape.points).unwrap_or(0) as f32;
        shape.info[1] = radius;
        shape
    }
}

#[repr(C)]
pub struct ShapeCache {
    shape: Shape,
    key: [f32; 4],
}
#[repr(C)]
pub struct Constants {
    shape: Shape,
    controls: [[f32; 4]; 8],
}
const _: () = assert!(
    size_of::<Shape>() == 2096 && size_of::<ShapeCache>() == 2112 && size_of::<Constants>() == 2224
);

#[no_mangle]
pub extern "C" fn glass_sanitize(s: Studio) -> Studio {
    s.sanitized()
}

fn shadow(s: &Studio) -> f32 {
    let a = &s.rest;
    let peak = 0.6 * a[15] / 100.;
    if peak <= 0.00367 {
        return 0.;
    }
    let offset = a[17].abs().max(a[18].abs());
    let reach = a[16] * unsafe { logf(peak / 0.00367) } + offset;
    reach.clamp(0., 160.)
}

#[no_mangle]
pub extern "C" fn glass_shadow(s: &Studio) -> f32 {
    shadow(&s.sanitized())
}

fn controls(s: Studio, dock: u32, wide: u32) -> [[f32; 4]; 8] {
    let reach = if wide != 0 { shadow(&s) } else { 0. };
    let f = s.first;
    let a = s.rest;
    [
        [f[0], f[1], f[2], f[3]],
        [f[4] / 255., f[5] / 255., f[6] / 255., f[7]],
        [f[8], s.edge as f32, reach, reach / 3.],
        [
            (a[0] as f64 * PI / 180.) as f32,
            a[1] / 100.,
            a[2],
            a[3] / 100.,
        ],
        [a[4] / 100., a[5] / 100., a[6] / 100., a[7]],
        [a[8] / 100., a[9] / 100., a[10], a[11] / 100.],
        [
            a[12] / 100.,
            a[13],
            a[14] / 100.,
            u32::from(dock != 0) as f32,
        ],
        [a[15] / 100., a[16], -a[17], -a[18]],
    ]
}

#[no_mangle]
pub extern "C" fn glass_studio(
    cache: &mut ShapeCache,
    plan: &DrawPlan,
    corner_dip: f32,
    s: &Studio,
    dock: u32,
    wide: u32,
    output: &mut Constants,
) {
    let [_, _, width, height] = plan.uniforms.lens;
    let scale = plan.uniforms.effect[3];
    let zoom = (width / (340. * scale))
        .min(height / (360. * scale))
        .max(1.);
    let radius = if corner_dip > 0. {
        corner_dip * scale
    } else {
        22. * scale * zoom
    };
    let radius = radius.min(width.min(height) * 0.5).max(0.);
    if plan.contour == 0 {
        output.shape = Shape::EMPTY;
        output.shape.info[1] = radius;
    } else {
        let key = [width, height, radius, scale];
        if key.map(f32::to_bits) != cache.key.map(f32::to_bits) {
            cache.shape = Shape::build(key);
            cache.key = key;
        }
        output.shape = cache.shape;
    }
    output.controls = controls(s.sanitized(), dock, wide);
}

#[cfg(test)]
#[test]
fn contour_is_ordered_and_mirrors_all_quadrants() {
    for key in [
        [400., 120., 45., 1.25],
        [48., 48., 24., 1.],
        [80., 50., 0., 1.],
    ] {
        let shape = Shape::build(key);
        let n = shape.info[0] as usize;
        assert!((8..=128).contains(&n) && n % 4 == 0);
        for i in 0..n / 2 {
            let a = shape.points[i];
            let b = shape.points[i + n / 2];
            assert_eq!((a[0], a[1]), (-b[0], -b[1]));
            assert!((b[2] - a[2] - 0.5).abs() < 1e-6);
            assert!(shape.points[i + 1][2] > a[2]);
        }
    }
}

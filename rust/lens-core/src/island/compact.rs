//! A single moving media lane serves compact, clock+caption and side-widget modes.
use super::{
    Text,
    clock::{Time, status},
    lyrics::{Ink, Lyrics},
    media::{Media, triangle},
    paint::*,
    smooth,
};
use std::f32::consts::TAU;
use std::ffi::c_void;

#[repr(C)]
#[derive(Default)]
pub struct Compact {
    time: Time,
    blink_start: u64,
    w: f32,
    h: f32,
    alpha: f32,
    shape: f32,
    clock: f32,
    media: f32,
    style: f32,
    face: u8,
    font: u8,
    motion: bool,
    idle: bool,
    row: bool,
    left: bool,
    right: bool,
    media_lane: bool,
    resume: bool,
}
#[repr(C)]
#[derive(Default)]
pub struct Lane {
    area: Rect,
    left: Rect,
    right: Rect,
    alpha: f32,
    title: f32,
    widget_alpha: f32,
    single: bool,
    widgets: bool,
    resume: Rect,
}

impl Lane {
    fn badge(&mut self, c: &Canvas, m: &Media, r: Rect, alpha: f32, resume: bool) {
        m.badge(c, r, alpha);
        if resume && !m.playing && m.available {
            c.round(r, r.w * 0.22, 0, alpha * 0.52);
            let x = r.x + r.w * 0.54;
            let y = r.y + r.h * 0.5;
            triangle(c, x, y, r.w * 0.42 + 2., r.h * 0.52 + 2., false, alpha);
            if alpha > 0.5 {
                self.resume = r;
            }
        }
    }
}

fn face(c: &Canvas, m: &Media, s: &Compact, mut cx: f32, mut cy: f32, alpha: f32) {
    let dance = s.motion && m.available && m.playing && !s.idle;
    let phase = (m.now % 800) as f32 * (TAU / 800.);
    let wave = if dance { phase.sin() } else { 0. };
    let bob = if dance { (2. * phase).sin() } else { 0. };
    let elapsed = m.now.saturating_sub(s.blink_start) as f32;
    let blink = if s.motion && s.blink_start > 0 {
        (1.5 - (elapsed - 120.).abs() / 60.).clamp(0., 1.)
    } else {
        0.
    };
    cx += wave * 2.;
    cy += bob * 1.15;
    let white = 0xf2f4ff;
    let pink = 0xffa3bd;
    let open = 1. - blink;
    for side in [-1., 1.] {
        let x = cx + side * 15.;
        let y = cy - 1.6 + side * wave * 0.9;
        match s.face {
            5 => c.round(rect(x - 5., y + 1., 10., 2. + blink), 1., 0xcfc6ff, alpha),
            1 if side > 0. => {
                c.line(x + 4., y - 3., x - 4., y, white, alpha, 2.2);
                c.line(x - 4., y, x + 4., y + 3., white, alpha, 2.2);
            }
            3 if open > 0.15 => {
                let a = 6.7 + 0.7 * bob;
                let b = a * open;
                c.poly(
                    &[
                        x,
                        y - b,
                        x + 2.,
                        y - 2. * open,
                        x + a,
                        y,
                        x + 2.,
                        y + 2. * open,
                        x,
                        y + b,
                        x - 2.,
                        y + 2. * open,
                        x - a,
                        y,
                        x - 2.,
                        y - 2. * open,
                    ],
                    0xffd887,
                    alpha,
                    0.8,
                );
            }
            4 if open > 0.15 => {
                for sign in [-1., 1.] {
                    c.ellipse(
                        rect(x + sign * 2.7 - 3.7, y - 5. * open, 7.4, 7.4 * open),
                        pink,
                        alpha,
                    );
                }
                c.poly(
                    &[
                        x - 6.05,
                        y + 0.15 * open,
                        x,
                        y - 2. * open,
                        x + 6.05,
                        y + 0.15 * open,
                        x,
                        y + 6.1 * open,
                    ],
                    pink,
                    alpha,
                    0.5,
                );
            }
            _ => {
                let height = 2. + 9. * open;
                c.round(rect(x - 3., y - height * 0.5, 6., height), 3., white, alpha);
            }
        }
        if s.face == 2 {
            let outer = cx + side * 25.;
            c.poly(
                &[
                    outer - side * 7.,
                    y - 4.,
                    outer - side,
                    y - 10. + blink * 2.,
                    outer,
                    y - 2.,
                ],
                0xffd0df,
                alpha,
                1.,
            );
            for k in [0., 3.] {
                c.line(
                    outer - side * 4.,
                    y + 4. + k,
                    outer + side * 2.,
                    y + 3. + 1.6 * k,
                    pink,
                    alpha,
                    1.3,
                );
            }
            c.arc(cx + side * 3.2, cy + 1., 2.4, 4.1, 90., 180., white, alpha);
        } else if !matches!(s.face, 4 | 5) {
            for d in [22., 25.] {
                c.round(
                    rect(cx + side * d - 1., y + 4.4, 2., 3.4),
                    1.,
                    pink,
                    0.88 * alpha,
                );
            }
        }
    }
    match s.face {
        5 => {
            c.ellipse(rect(cx - 2., cy + 2., 4., 4. + 2. * blink), 0xe6e1ff, alpha);
            c.label(
                &[122],
                rect(cx + 19., cy - 14. + blink * 2., 11., 13.),
                10.,
                0xcfc6ff,
                alpha,
                SEMIBOLD,
                CENTER,
            );
        }
        2 => {}
        _ => c.arc(
            cx,
            cy,
            4.1,
            6.,
            118. - 6. * bob,
            124. + 12. * bob,
            white,
            alpha,
        ),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_island_compact(c: Canvas, m: &Media, s: Compact) -> Lane {
    let (w, h, alpha) = (s.w, s.h, s.alpha);
    let mut lane = Lane::default();
    if alpha <= 0.01 {
        return lane;
    }
    let reserve = (u8::from(s.left) + u8::from(s.right)) as f32 * 108.;
    let attached = s.shape.clamp(0., 1.);
    let inset = 10_f32.min(h * 0.25) * attached;
    if reserve > 0. {
        let a = alpha * (0.35 + 0.65 * s.style);
        let inset = 12. + inset;
        lane.widgets = true;
        lane.widget_alpha = a;
        lane.left = rect(inset, 1., 98., h - 2.);
        lane.right = rect(w - inset - 98., 1., 98., h - 2.);
        // The two widgets stay put as the central lane fades and contracts.
        let ink = a * s.media * smooth((w - reserve - 148.) / 60.);
        if s.media_lane && ink > 0.01 {
            let left = inset + if s.left { 108. } else { 0. };
            let side = 22_f32.min(h - 10.);
            lane.badge(
                &c,
                m,
                rect(left, (h - side) / 2., side, side),
                ink,
                s.resume,
            );
            lane.area = rect(
                left + side + 6.,
                (h - 24.) / 2.,
                w - inset * 2. - reserve - side - 6.,
                24.,
            );
            lane.alpha = ink;
            lane.title = 1.;
        }
        return lane;
    }
    let single = s.media
        * if s.row {
            1. - s.clock
        } else {
            smooth(1. - 2. * s.clock)
        };
    if s.clock <= 0. && single <= 0. {
        return lane;
    }
    let header = h.min(34. + (h - 34. - if s.row { 30. } else { 0. }).clamp(0., 3.));
    let fade = if s.row {
        smooth((h - header - 17.) / 13.)
    } else {
        0.
    };
    let left = inset + 66.;
    let end = w - inset - 18.;
    let show_face = s.face != 6;
    let time = s.font != 6;
    let morph = single > 0. && s.row;
    let mix = if morph {
        ((h - 36.) / 28.).clamp(0., 1.)
    } else if single > 0. {
        0.
    } else {
        1.
    };
    let blend = |a: f32, b: f32| a + (b - a) * mix;
    let y = blend(
        (h - 24.) * 0.5,
        if show_face || time {
            header - 2.
        } else {
            (h - 26.) * 0.5
        },
    );
    let center = w * 0.5 + (left + end - w) * 0.5 * if morph { mix } else { fade };
    let top = header + 3. * fade + 4. * (1. - s.style) - if morph { 6. * (1. - mix) } else { 0. };
    let room = if morph {
        smooth((y - top * 0.5 - 8.5) / 5.)
    } else if !s.row && s.media > 0. {
        smooth(2. * s.clock - 1.)
    } else {
        1.
    };
    let fits = match (show_face, time) {
        (true, true) => smooth((w - 156.) / 40.),
        (false, true) => smooth((w - 96.) / 32.),
        (true, false) => smooth((w - 68.) / 32.),
        _ => 1.,
    };
    let a = alpha * (0.35 + 0.65 * s.style) * s.clock * room * fits;
    if !show_face && !time && fade < 1. && s.clock > 0. {
        c.round(
            rect(center - 12., (h - 3.) * 0.5, 24., 3.),
            1.5,
            0xf1f2ff,
            0.48 * a * (1. - fade),
        );
    }
    if a > 0.01 && show_face {
        face(
            &c,
            m,
            &s,
            center - if time { 50. } else { 0. },
            top * 0.5,
            a,
        );
    }
    if a > 0.01 && time {
        let width = w.min(196. + (w - if s.row { 304. } else { 196. }).clamp(0., 12.));
        status(
            &c,
            s.time,
            s.font,
            center
                + if show_face {
                    width * 0.5 - inset - 7.
                } else {
                    46.
                },
            top * 0.5,
            top,
            a,
        );
    }
    let ink = alpha
        * if morph {
            s.media
        } else {
            s.media * s.clock * fade + single
        };
    if ink > 0.01 && m.available {
        let badge = (h - 12.).clamp(16., 26.);
        let side = blend(badge, 44.);
        lane.badge(
            &c,
            m,
            rect(inset + blend(8., 12.), (h - side) * 0.5, side, side),
            ink,
            s.resume,
        );
        const BARS: f32 = 19.5;
        if single > 0.01 {
            let x = w - inset - BARS - 10.;
            if attached < 0.99 {
                m.bars(
                    &c,
                    x,
                    (h + badge) * 0.5,
                    badge * 0.82,
                    4,
                    3.,
                    2.5,
                    alpha * single * (1. - attached),
                );
            }
            if attached > 0.01 {
                m.bars(
                    &c,
                    x,
                    h * 0.5 + 8.,
                    16.,
                    5,
                    2.5,
                    1.75,
                    alpha * single * attached,
                );
            }
        }
        let x = blend(inset + badge + 16., left);
        let right = blend(w - inset - BARS - 18., end);
        if right > x {
            lane.area = rect(x, y, right - x, blend(24., 26.));
            lane.single = single > 0.;
            lane.alpha = ink;
            lane.title = blend(1., 0.8);
        }
    }
    lane
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_island_lane(
    c: Canvas,
    m: &Media,
    lyrics: &Lyrics,
    lane: Lane,
    appear: f32,
) -> Ink {
    let appear = if lane.widgets { 1. } else { smooth(appear) };
    let area = Rect {
        y: lane.area.y + 3. * (1. - appear),
        ..lane.area
    };
    let a = lane.alpha * (0.15 + 0.85 * appear);
    if lyrics.present() {
        let (color, opacity) = if lane.widgets {
            (WHITE, 0.97)
        } else {
            (0xf1f2ff, 0.96)
        };
        return lyrics.draw(&c, area, color, opacity * a, None);
    }
    if area.w >= 8. && m.title.size != 0 {
        let mut combined = Vec::new();
        let title = if lane.widgets && m.artist.size > 0 && m.artist.view() != m.title.view() {
            combined.extend_from_slice(m.title.view());
            combined.extend(" · ".encode_utf16());
            combined.extend_from_slice(m.artist.view());
            &combined[..]
        } else {
            m.title.view()
        };
        c.fitted(
            title,
            area,
            12.,
            WHITE,
            0.95 * (lane.title * a) * m.track,
            MEDIUM,
            CENTER,
        );
    }
    Ink::default()
}

#[repr(C)]
pub struct Reading {
    time: Time,
    text: Text,
    secondary: Text,
    icon: *const c_void,
    progress: f64,
    second_progress: f64,
    kind: u32,
    color: u32,
    files: u32,
    available: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_reading(c: Canvas, v: &Reading, r: Rect, alpha: f32, right: bool) {
    let aligned = |width: f32| if right { r.x + r.w - width } else { r.x };
    let cy = r.y + r.h / 2.;
    let text = v.text.view();
    match v.kind {
        0 => {}
        6..=10 | 13..=17 => {
            if !v.available && v.second_progress < 0. {
                c.label(
                    &wide("N/A"),
                    r,
                    10.,
                    0x929292,
                    alpha,
                    MEDIUM,
                    if right { RIGHT } else { LEFT },
                );
                return;
            }
            let x = aligned(22.) + 11.;
            c.arc(x, cy, 9., 11., 0., 360., 0x353535, alpha);
            if v.progress >= 0. {
                c.arc(
                    x,
                    cy,
                    9.,
                    11.,
                    0.,
                    (v.progress * 360.) as f32,
                    v.color,
                    alpha,
                );
            }
            if v.kind == 17 {
                c.arc(x, cy, 5., 7., 0., 360., 0x353535, alpha);
                if v.second_progress >= 0. {
                    c.arc(
                        x,
                        cy,
                        5.,
                        7.,
                        0.,
                        (v.second_progress * 360.) as f32,
                        0xffd36e,
                        alpha,
                    );
                }
            } else {
                c.label(
                    text,
                    rect(x - 9., cy - 6., 18., 12.),
                    6.5,
                    WHITE,
                    alpha,
                    BOLD,
                    CENTER,
                );
            }
        }
        5 => {
            let x = aligned(24.) + 12.;
            let pi = std::f64::consts::PI;
            let hand = |a: f64, d: f32, len: f32, color: u32| {
                let (sin, cos) = a.sin_cos();
                let (dx, dy) = (sin as f32, cos as f32);
                c.line(
                    x + dx * d,
                    cy - dy * d,
                    x + dx * len,
                    cy - dy * len,
                    color,
                    alpha,
                    1.5,
                );
            };
            for n in 0..4 {
                hand(n as f64 * pi / 2., 9., 11., 0x909090);
            }
            hand(
                (f64::from(v.time.hour % 12) + f64::from(v.time.minute) / 60.) * pi / 6.,
                0.,
                5.,
                WHITE,
            );
            hand(f64::from(v.time.minute) * pi / 30., 0., 8., WHITE);
        }
        12 => {
            let x = aligned(18.);
            c.round(rect(x, cy - 6., 18., 12.), 1.5, 0x989898, alpha);
            c.round(rect(x + 1.5, cy - 4.5, 15., 9.), 0.5, 0x303030, alpha);
            c.line(x + 9., cy + 6., x + 9., cy + 9., 0x989898, alpha, 1.5);
            c.line(x + 5., cy + 9., x + 13., cy + 9., 0x989898, alpha, 1.5);
        }
        1 | 3 => {
            let (first, last) = if v.kind == 3 {
                (
                    wide(&format!("{}/", v.time.month)),
                    wide(&v.time.day.to_string()),
                )
            } else if let Some(i) = text.iter().position(|&u| u == 0x6708) {
                let mut first = text[..i].to_vec();
                first.push(47);
                (first, text[i + 1..].to_vec())
            } else {
                (text.to_vec(), Vec::new())
            };
            let fw = c.measure(&first, 11., SEMIBOLD);
            let lw = c.measure(&last, 11., SEMIBOLD);
            let x = aligned(fw + lw);
            c.label(
                &first,
                rect(x, cy - 9., fw + 1., 18.),
                11.,
                0xf4f7fb,
                alpha,
                SEMIBOLD,
                LEFT,
            );
            c.label(
                &last,
                rect(x + fw, cy - 9., lw + 1., 18.),
                11.,
                0xe83332,
                alpha,
                SEMIBOLD,
                LEFT,
            );
        }
        _ => {
            let icon = v.kind >= 18;
            let two = v.secondary.size > 0;
            let font = if two { 9. } else { 11. };
            let files = if v.kind == 18 {
                wide(&v.files.to_string())
            } else {
                Vec::new()
            };
            let label = if v.kind == 18 { &files[..] } else { text };
            let iw = if icon { 21. } else { 0. };
            let w = (r.w - iw).min(c.measure(label, font, SEMIBOLD).max(c.measure(
                v.secondary.view(),
                font,
                NORMAL,
            )));
            let mut x = aligned(iw + w);
            if icon {
                c.image(v.icon, rect(x, cy - 8.5, 17., 17.), alpha, 0.);
                x += iw;
            }
            let y = cy - if two { 12. } else { 9. };
            let color = if !v.available {
                0xa0afc2
            } else if v.kind == 11 {
                0x35c978
            } else {
                0xf4f7fb
            };
            c.label(
                &c.fit(label, w, font, SEMIBOLD),
                rect(x, y, w + 1., if two { 12. } else { 18. }),
                font,
                color,
                alpha,
                SEMIBOLD,
                LEFT,
            );
            if two {
                c.label(
                    &c.fit(v.secondary.view(), w, font, NORMAL),
                    rect(x, y + 12., w + 1., 12.),
                    font,
                    0x59a7f0,
                    alpha,
                    NORMAL,
                    LEFT,
                );
            }
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_island_widgets_fit(w: f32, reserve: f32, media: bool) -> bool {
    reserve > 0. && (!media || w >= reserve + 148.)
}
const _: () = assert!(
    std::mem::size_of::<Compact>() == 64
        && std::mem::size_of::<Lane>() == 80
        && std::mem::size_of::<Reading>() == 88
);

#[cfg(test)]
mod tests {
    use super::*;
    use probe::Probe;

    #[test]
    fn paused_badge_and_lane_fade_together_without_hiding_side_widgets() {
        let mut media = Media::default();
        for (w, h, clock, widgets) in [
            (304., 64., 1., false),
            (344., 36., 0., false),
            (440., 36., 1., true),
        ] {
            let mut log = Probe::default();
            let scene = |mix| Compact {
                w,
                h,
                clock,
                row: !widgets && clock > 0.,
                left: widgets,
                right: widgets,
                alpha: 1.,
                style: 1.,
                media: mix,
                media_lane: true,
                resume: true,
                ..Default::default()
            };
            media.available = true;
            let full = lens_island_compact(log.canvas(), &media, scene(1.));
            assert!(full.resume.w > 0.);
            assert!(
                log.ops
                    .iter()
                    .any(|(op, _, _, a)| *op == Op::Polygon && *a == 1.)
            );
            let mid = lens_island_compact(log.canvas(), &media, scene(0.4));
            assert!((mid.alpha - 0.4).abs() < 0.001);
            let idle = lens_island_compact(log.canvas(), &media, scene(0.));
            assert_eq!((idle.alpha, idle.resume.w), (0., 0.));
            if widgets {
                assert_eq!(
                    (idle.left.w, idle.right.w, idle.widget_alpha),
                    (98., 98., 1.)
                );
            }
            media.playing = true;
            let playing = lens_island_compact(log.canvas(), &media, scene(1.));
            assert_eq!((playing.resume.w, playing.alpha), (0., 1.));
            media.playing = false;
        }
    }
}

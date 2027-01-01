//! Playback capability gating, hit-testing, spectrum and media scenes.
//! Adapted from BrimDeck.Core/MusicLayout.cs and MusicLyrics, Apache-2.0.
//! See licenses/BrimDeck-SOURCES.md.
#![allow(clippy::too_many_arguments)]
use super::{
    Source, Text,
    lyrics::{Ink, Lyrics},
    paint::*,
};
use std::f32::consts::FRAC_PI_4;
use std::ffi::c_void;

const LIKE: usize = 5;
const REPEAT: usize = 6;
const SEEK: usize = 7;
const SETTINGS: usize = 8;
const DISABLED: i32 = 299;

#[repr(C)]
#[derive(Default, Copy, Clone)]
pub struct Controls {
    liked: i32,
    repeat: i32,
    available: bool,
    preview: bool,
    local: bool,
    can_control: bool,
    previous: bool,
    toggle: bool,
    next: bool,
    can_repeat: bool,
    can_seek: bool,
    handler: bool,
    known: bool,
    duration: bool,
    estimated: bool,
    identified_caption: bool,
}
impl Controls {
    fn enabled(self, id: usize) -> bool {
        if !self.available || self.preview {
            return false;
        }
        match id {
            LIKE => matches!(self.liked, 0 | 1),
            REPEAT => self.can_repeat && (0..=2).contains(&self.repeat),
            SEEK => {
                self.duration
                    && self.known
                    && self.can_seek
                    && self.handler
                    && (!self.estimated || self.identified_caption)
            }
            1..=3 if self.previous || self.toggle || self.next => {
                [self.previous, self.toggle, self.next][id - 1]
            }
            1..=3 => self.local || self.can_control,
            _ => false,
        }
    }
    fn hit(self, id: usize) -> i32 {
        if self.enabled(id) {
            id as i32
        } else {
            DISABLED
        }
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_music_enabled(controls: Controls, id: i32) -> bool {
    controls.enabled(id as usize)
}
fn slot(width: f32, id: usize) -> f32 {
    let index = match id {
        REPEAT => -2,
        LIKE => 2,
        _ => id as i32 - 2,
    };
    width * (0.5 + 0.174 * index as f32)
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_music_hit(controls: Controls, x: f32, y: f32, w: f32) -> i32 {
    if y < 30. && x > w - 40. {
        return SETTINGS as i32;
    }
    if (155.0..182.0).contains(&y) && x >= 12. && x <= w - 12. {
        return controls.hit(SEEK);
    }
    if (183.0..229.0).contains(&y) {
        for id in [REPEAT, 1, 2, 3, LIKE] {
            if (x - slot(w, id)).abs() < (w * 0.085).min(26.) {
                return controls.hit(id);
            }
        }
        return DISABLED;
    }
    0
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_scrub(x: f32, slide: f32, width: f32) -> f32 {
    ((x - slide - 18.) / (width - 36.).max(1.)).clamp(0., 1.)
}

#[repr(C)]
#[cfg_attr(test, derive(Default))]
pub(super) struct Media {
    pub title: Text,
    pub artist: Text,
    cover: *const c_void,
    icon: *const c_void,
    pub now: u64,
    position: f64,
    duration: f64,
    spectrum: [f32; 16],
    energy: f32,
    pub track: f32,
    art: f32,
    play: f32,
    accent: u32,
    pub available: bool,
    pub playing: bool,
    steady: bool,
    pane: bool,
    english: bool,
}

#[repr(C)]
pub struct Music {
    app: Text,
    rows: Source,
    controls: Controls,
    hot: [f32; 9],
    focus: f32,
    dragging: bool,
    waiting: bool,
    missing: bool,
    caption_only: bool,
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Hit {
    area: Rect,
    id: i32,
}
#[repr(C)]
#[derive(Default)]
pub struct Card {
    ink: Ink,
    hits: [Hit; 4],
    count: u32,
}
fn duration(seconds: f64) -> String {
    let value = seconds as u32;
    format!("{}:{:02}", value / 60, value % 60)
}
pub(super) fn triangle(
    c: &Canvas,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    left: bool,
    alpha: f32,
) {
    let d = (width - 2.) * if left { -0.5 } else { 0.5 };
    let dy = (height - 2.) / 2.;
    c.poly(&[x - d, y - dy, x + d, y, x - d, y + dy], WHITE, alpha, 2.);
}

impl Media {
    fn image(&self) -> *const c_void {
        if !self.cover.is_null() {
            self.cover
        } else {
            self.icon
        }
    }
    fn art(&self, c: &Canvas, image: *const c_void, r: Rect, alpha: f32, radius: f32) -> bool {
        let inset = r.w * 0.035 * (1. - self.art);
        c.image(
            image,
            rect(r.x + inset, r.y + inset, r.w - inset * 2., r.h - inset * 2.),
            alpha * (0.32 + 0.68 * self.art),
            radius,
        )
    }
    fn fade(&self, c: &Canvas, r: Rect, radius: f32, alpha: f32) {
        if alpha <= 0.01 {
            return;
        }
        if !self.image().is_null() {
            self.art(c, self.image(), r, alpha, radius);
        } else if self.pane {
            c.round(r, radius, WHITE, 0.16 * alpha);
        } else {
            c.round(r, radius, 0x2c2c30, 1.);
        }
        if !self.pane && alpha < 0.99 {
            c.round(r, radius, 0, 1. - alpha);
        }
    }
    pub fn badge(&self, c: &Canvas, r: Rect, alpha: f32) {
        if self.art(c, self.cover, r, alpha, r.w * 0.22) || self.art(c, self.icon, r, alpha, 0.) {
            return;
        }
        let x = r.x + r.w * 0.5;
        let y = r.y + r.h * 0.5;
        c.arc(x, y, 0., r.w * 0.48, 0., 360., WHITE, 0.12 * alpha);
        c.line(x + 1., y - 5., x + 1., y + 3., WHITE, 0.9 * alpha, 1.4);
        c.line(x + 1., y - 5., x + 5., y - 4., WHITE, 0.9 * alpha, 1.6);
        c.arc(x - 1., y + 3., 0., 2.35, 0., 360., WHITE, 0.9 * alpha);
    }
    pub fn bars(
        &self,
        c: &Canvas,
        x: f32,
        bottom: f32,
        span: f32,
        count: usize,
        width: f32,
        gap: f32,
        alpha: f32,
    ) {
        let live = self.spectrum.iter().any(|&v| v > 0.01);
        let time = (self.now % 100000) as f32 / 1000.;
        for i in 0..count {
            let index = i * self.spectrum.len() / count;
            let i = i as f32;
            let level = if !self.playing || self.steady {
                0.2
            } else if live {
                (self.spectrum[index] * 1.1 + self.energy * 0.15).clamp(0.15, 1.)
            } else {
                (0.45 + 0.35 * (time * (6.1 + 1.7 * i) + i * 1.9).sin() * (time * 2.3 + i).sin())
                    .clamp(0.18, 1.)
            };
            let bar = width.max(span * level);
            c.round(
                rect(
                    x + i * (width + gap),
                    bottom - bar - (span - bar) / 2.,
                    width,
                    bar,
                ),
                width / 2.,
                self.accent,
                alpha * if self.playing { 1. } else { 0.45 },
            );
        }
    }
    fn control(&self, c: &Canvas, m: &Music, id: usize, x: f32, y: f32, alpha: f32) {
        let alpha = if m.controls.enabled(id) {
            alpha
        } else {
            alpha * 0.34
        };
        let hot = m.hot[id];
        if hot > 0. {
            let (color, fill) = if self.pane {
                (WHITE, 0.14)
            } else {
                (0x2c2c2e, 1.)
            };
            c.round(
                rect(x - 20., y - 18., 40., 36.),
                18.,
                color,
                fill * alpha * hot,
            );
        }
        if id == 2 {
            let pause = if self.playing {
                self.play
            } else {
                1. - self.play
            };
            if pause > 0. {
                c.round(rect(x - 7., y - 10., 5., 20.), 2., WHITE, alpha * pause);
                c.round(rect(x + 2., y - 10., 5., 20.), 2., WHITE, alpha * pause);
            }
            if pause < 1. {
                triangle(c, x + 1., y, 18., 22., false, alpha * (1. - pause));
            }
        } else {
            let left = id == 1;
            triangle(c, x + if left { 1. } else { -1. }, y, 13., 15., left, alpha);
            c.round(
                rect(x + if left { -8. } else { 6. }, y - 7.5, 2., 15.),
                1.,
                WHITE,
                alpha,
            );
        }
    }
    fn side(&self, c: &Canvas, m: &Music, id: usize, x: f32, y: f32, alpha: f32) {
        if !m.controls.enabled(id) {
            return;
        }
        if m.hot[id] > 0. {
            c.round(
                rect(x - 18., y - 18., 36., 36.),
                18.,
                WHITE,
                alpha * 0.13 * m.hot[id],
            );
        }
        if id == REPEAT {
            let color = if m.controls.repeat != 0 {
                self.accent
            } else {
                0x9e9ea6
            };
            for sign in [1., -1.] {
                let u = x + sign * 4.;
                let v = y + sign * 4.;
                c.line(x - sign * 5., v, u, v, color, alpha, 1.6);
                c.line(
                    x - sign * 5.,
                    v,
                    x - sign * 7.,
                    y + sign * 2.,
                    color,
                    alpha,
                    1.6,
                );
                c.line(
                    x - sign * 7.,
                    y + sign * 2.,
                    x - sign * 7.,
                    y - sign,
                    color,
                    alpha,
                    1.6,
                );
                c.line(u - sign * 2.5, v - 2.5, u, v, color, alpha, 1.6);
                c.line(u - sign * 2.5, v + 2.5, u, v, color, alpha, 1.6);
            }
            if m.controls.repeat == 1 {
                c.label(
                    &[49],
                    rect(x + 4., y - 12., 9., 11.),
                    9.,
                    color,
                    alpha,
                    SEMIBOLD,
                    LEFT,
                );
            }
        } else {
            let heart = [
                x,
                y + 6.7,
                x - 6.,
                y + 0.8,
                x - 7.,
                y - 2.,
                x - 6.5,
                y - 4.6,
                x - 4.3,
                y - 6.,
                x - 1.9,
                y - 5.8,
                x,
                y - 4.1,
                x + 1.9,
                y - 5.8,
                x + 4.3,
                y - 6.,
                x + 6.5,
                y - 4.6,
                x + 7.,
                y - 2.,
                x + 6.,
                y + 0.8,
            ];
            if m.controls.liked == 1 {
                c.poly(&heart, 0xff4858, alpha, 0.9);
            } else {
                for i in (0..heart.len()).step_by(2) {
                    c.line(
                        heart[i],
                        heart[i + 1],
                        heart[(i + 2) % heart.len()],
                        heart[(i + 3) % heart.len()],
                        0xd5d5dd,
                        alpha,
                        1.55,
                    );
                }
            }
        }
    }
    fn empty(&self) -> Vec<u16> {
        wide(if self.english {
            "Nothing playing"
        } else {
            "暂无播放内容"
        })
    }
    fn fraction(&self) -> f32 {
        if self.duration > 0. {
            (self.position / self.duration).clamp(0., 1.) as f32
        } else {
            0.
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_island_music_header(
    c: Canvas,
    time: Text,
    app: Text,
    w: f32,
    alpha: f32,
    hot: f32,
    gear_only: bool,
) {
    if !gear_only {
        if w < 265. {
            return;
        }
        if w >= 400. {
            c.label(
                &time.view()[..time.size.min(5)],
                rect(w / 2. - 35., 4., 70., 20.),
                11.,
                0xb1b2bc,
                0.9 * alpha,
                MEDIUM,
                CENTER,
            );
        }
        if app.size > 0 {
            let space = 136_f32.min(w - if w >= 400. { w / 2. + 46. } else { 161. } - 42.);
            if space > 26. {
                c.fitted(
                    app.view(),
                    rect(w - 42. - space, 4., space, 20.),
                    11.,
                    0xcbcbd4,
                    0.86 * alpha,
                    MEDIUM,
                    RIGHT,
                );
            }
        }
    }
    let x = w - 23.;
    let y = 14.;
    let a = alpha * (0.64 + 0.36 * hot);
    c.arc(x, y, 4.5, 5.9, 0., 360., 0xe1e1ec, a);
    c.arc(x, y, 1.45, 2.7, 0., 360., 0xe1e1ec, a);
    for i in 0..8 {
        let angle = FRAC_PI_4 * i as f32;
        let (dx, dy) = angle.sin_cos();
        c.line(
            x + dx * 5.4,
            y + dy * 5.4,
            x + dx * 7.,
            y + dy * 7.,
            0xe1e1ec,
            a,
            1.7,
        );
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_island_music_page(
    c: Canvas,
    media: &Media,
    m: &Music,
    lyrics: &Lyrics,
    w: f32,
    alpha: f32,
) -> Ink {
    if alpha <= 0.01 || w < 240. {
        return Ink::default();
    }
    if !media.available {
        c.label(
            &media.empty(),
            rect(18., 89., w - 36., 28.),
            18.,
            WHITE,
            0.95 * alpha,
            SEMIBOLD,
            CENTER,
        );
        c.label(
            &wide(if media.english {
                "Play music to see controls and lyrics"
            } else {
                "播放音乐后显示控制与歌词"
            }),
            rect(18., 122., w - 36., 20.),
            12.,
            0xb5b5bd,
            0.88 * alpha,
            NORMAL,
            CENTER,
        );
        return Ink::default();
    }
    let narrow = w < 420.;
    let side = 18.;
    let info = ((w - 2. * side) * 0.36).clamp(88., 200.);
    let gap = if narrow { 10. } else { 20. };
    let cx = side + info / 2.;
    let divider = side + info + gap;
    let left = divider + gap;
    let art = if narrow { 58. } else { 64. };
    let sz = if narrow { 16. } else { 19. };
    let picture = rect(cx - art / 2., 69. - art / 2., art, art);
    if !media.art(&c, media.image(), picture, alpha, art * 0.17) {
        media.badge(&c, picture, alpha);
    }
    let title = if media.title.size == 0 {
        m.app.view()
    } else {
        media.title.view()
    };
    let artist = if media.artist.size == 0 {
        m.app.view()
    } else {
        media.artist.view()
    };
    c.fitted(
        title,
        rect(side, 107., info, 25.),
        sz,
        0xf9f9fb,
        alpha * media.track,
        BOLD,
        CENTER,
    );
    if artist != title {
        c.fitted(
            artist,
            rect(side, 132., info, 20.),
            if narrow { 12. } else { 13.5 },
            0xafafb8,
            0.93 * alpha * media.track,
            MEDIUM,
            CENTER,
        );
    }
    c.line(divider, 46., divider, 141., WHITE, 0.12 * alpha, 1.);
    let ink = lyrics.page(
        &c,
        &m.rows,
        m.waiting,
        m.missing,
        media.english,
        left,
        w - side - left,
        media.accent,
        alpha,
        narrow,
    );
    media.bars(&c, w - side - 24., 58., 17., 5, 2.5, 2.8, alpha);
    let known = m.controls.known || (m.controls.local && m.controls.duration);
    let hot = if m.dragging { 1. } else { m.hot[SEEK] };
    let bar = 3.6 + 2.4 * hot;
    let extent = w - 2. * side;
    let filled = if known { media.fraction() * extent } else { 0. };
    c.round(
        rect(side, 164. - bar / 2., extent, bar),
        bar / 2.,
        WHITE,
        0.2 * alpha,
    );
    if filled > 0. {
        c.round(
            rect(side, 164. - bar / 2., filled.max(bar), bar),
            bar / 2.,
            media.accent,
            alpha,
        );
    }
    if hot > 0. {
        c.ellipse(rect(side + filled - 4.5, 159.5, 9., 9.), WHITE, alpha * hot);
    }
    let time = if known {
        format!(
            "{}{}",
            if m.controls.estimated { "≈" } else { "" },
            duration(media.position)
        )
    } else {
        "–:––".to_string()
    };
    let total = if media.duration > 0. {
        duration(media.duration)
    } else {
        "–:––".to_string()
    };
    c.label(
        &wide(&time),
        rect(side, 169., 76., 16.),
        10.5,
        0xababba,
        0.95 * alpha,
        MEDIUM,
        LEFT,
    );
    c.label(
        &wide(&total),
        rect(w - side - 76., 169., 76., 16.),
        10.5,
        0xababba,
        0.95 * alpha,
        MEDIUM,
        RIGHT,
    );
    for id in 1..=3 {
        media.control(&c, m, id, slot(w, id), 205., alpha);
    }
    for id in [REPEAT, LIKE] {
        media.side(&c, m, id, slot(w, id), 205., alpha);
    }
    ink
}

fn caption_card(c: &Canvas, media: &Media, lyrics: &Lyrics, card: Rect, a: f32) -> Ink {
    let left = card.x + 12.;
    let inner = card.w - 24.;
    let default = wide(if media.english {
        "Now playing"
    } else {
        "正在播放"
    });
    let title = if media.title.size == 0 {
        &default[..]
    } else {
        media.title.view()
    };
    let image = !media.image().is_null();
    let cy = card.y + card.h * 0.5;
    let mut ink = Ink::default();
    if lyrics.present() {
        let prefix = if image { 23. } else { 0. };
        let fit = c.fit(title, inner - prefix, 12., MEDIUM);
        let width = c.measure(&fit, 12., MEDIUM);
        let x = left + (inner - prefix - width) / 2.;
        if image {
            media.fade(c, rect(x, card.y + 9., 18., 18.), 4., a);
        }
        c.label(
            &fit,
            rect(x + prefix, card.y + 8., width + 2., 20.),
            12.,
            WHITE,
            0.72 * a,
            MEDIUM,
            LEFT,
        );
        let y = cy - if lyrics.has_next() { 23. } else { 12. };
        let below = lyrics.has_next().then_some(rect(left, y + 27., inner, 22.));
        ink = lyrics.draw(c, rect(left, y, inner, 25.), media.accent, a, below);
    } else {
        let mid = left + inner * 0.5;
        if image {
            media.fade(c, rect(mid - 17., cy - 51., 34., 34.), 7., a);
        } else {
            media.badge(c, rect(mid - 14., cy - 46., 28., 28.), a);
        }
        c.fitted(
            title,
            rect(left, cy - 10., inner, 23.),
            16.,
            WHITE,
            0.98 * a,
            SEMIBOLD,
            CENTER,
        );
        c.fitted(
            media.artist.view(),
            rect(left, cy + 15., inner, 18.),
            12.,
            WHITE,
            0.68 * a,
            MEDIUM,
            CENTER,
        );
    }
    media.bars(
        c,
        card.x + card.w * 0.5 - 11.,
        card.y + card.h - 11.,
        15.,
        5,
        2.8,
        2.,
        a * 0.85,
    );
    ink
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_island_music_card(
    c: Canvas,
    media: &Media,
    m: &Music,
    lyrics: &Lyrics,
    card: Rect,
    alpha: f32,
) -> Card {
    let Rect { x, y, w, h } = card;
    let cx = x + w / 2.;
    let mut result = Card {
        count: 1,
        ..Card::default()
    };
    result.hits[0] = Hit {
        area: rect(x, y, w, if m.caption_only { h } else { 100. }),
        id: 154,
    };
    if m.caption_only {
        result.ink = caption_card(&c, media, lyrics, card, alpha);
    } else if media.available {
        if m.focus > 0. {
            c.round(rect(x, y, w, 78.), 10., WHITE, 0.06 * alpha * m.focus);
        }
        media.fade(&c, rect(x, y + 4., 52., 52.), 11., alpha);
        c.fitted(
            media.title.view(),
            rect(x + 64., y + 11., w - 64., 20.),
            13.,
            WHITE,
            alpha * media.track,
            SEMIBOLD,
            LEFT,
        );
        if lyrics.present() {
            let below = rect(x + 64., y + 54., w - 64., 20.);
            result.ink = lyrics.draw(
                &c,
                rect(x + 64., y + 31., w - 64., 22.),
                media.accent,
                alpha,
                Some(below),
            );
        } else {
            c.fitted(
                media.artist.view(),
                rect(x + 64., y + 33., w - 64., 18.),
                11.,
                WHITE,
                0.58 * alpha,
                MEDIUM,
                LEFT,
            );
        }
        let fraction = media.fraction();
        c.round(
            rect(x + 38., y + 85., w - 76., 3.),
            1.5,
            WHITE,
            0.16 * alpha,
        );
        if fraction > 0. {
            c.round(
                rect(x + 38., y + 85., (w - 76.) * fraction, 3.),
                1.5,
                media.accent,
                0.97 * alpha,
            );
        }
        c.label(
            &wide(&duration(media.position)),
            rect(x, y + 79., 34., 14.),
            9.5,
            WHITE,
            0.34 * alpha,
            NORMAL,
            LEFT,
        );
        c.label(
            &wide(&format!("-{}", duration(media.duration - media.position))),
            rect(x + w - 34., y + 79., 34., 14.),
            9.5,
            WHITE,
            0.34 * alpha,
            NORMAL,
            RIGHT,
        );
        for id in 1..=3 {
            let at = cx + (id as f32 - 2.) * 56.;
            media.control(&c, m, id, at, y + 124., alpha);
            result.hits[id] = Hit {
                area: rect(at - 20., y + 106., 40., 36.),
                id: m.controls.hit(id),
            };
        }
        result.count = 4;
    } else {
        c.arc(cx, y + 46., 0., 23., 0., 360., WHITE, 0.07 * alpha);
        c.line(cx + 4., y + 32., cx + 4., y + 54., WHITE, 0.7 * alpha, 2.);
        c.line(cx + 4., y + 32., cx + 12., y + 36., WHITE, 0.7 * alpha, 2.);
        c.arc(cx, y + 55., 0., 5., 0., 360., WHITE, 0.7 * alpha);
        c.label(
            &media.empty(),
            rect(x, y + 86., w, 20.),
            13.,
            WHITE,
            alpha,
            SEMIBOLD,
            CENTER,
        );
        c.label(
            &wide(if media.english {
                "Play a song to begin"
            } else {
                "播放音乐后显示控制"
            }),
            rect(x, y + 109., w, 18.),
            11.,
            WHITE,
            0.45 * alpha,
            NORMAL,
            CENTER,
        );
    }
    result
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_island_focus_card(
    c: Canvas,
    card: Rect,
    alpha: f32,
    remaining: u32,
    focusing: bool,
    finished: bool,
    english: bool,
    hot: f32,
) -> Hit {
    let Rect { x, y, w, .. } = card;
    let cx = x + w / 2.;
    let inner = w - 24.;
    let seconds = if focusing {
        remaining
    } else if finished {
        0
    } else {
        1500
    };
    let label = match (focusing, finished, english) {
        (true, _, true) => "in focus",
        (true, _, false) => "专注中",
        (_, true, true) => "well done",
        (_, true, false) => "专注完成",
        (_, _, true) => "a little focus",
        _ => "一段专注",
    };
    c.label(
        &wide(&duration(f64::from(seconds))),
        rect(x + 10., y + 23., w - 20., 30.),
        24.,
        WHITE,
        alpha,
        BOLD,
        CENTER,
    );
    c.fitted(
        &wide(label),
        rect(x + 13., y + 53., inner, 17.),
        9.,
        0xe9a16b,
        0.9 * alpha,
        MEDIUM,
        LEFT,
    );
    let progress = seconds as f32 / 1500.;
    let arm = w - 36.;
    let angle = (-18. - 24. * (1. - progress)) * std::f32::consts::PI / 180.;
    let px = x + 17.;
    let py = y + 112.;
    c.line(px, py, x + w - 15., py + 2., 0xb57e4d, 0.5 * alpha, 2.);
    c.line(
        px,
        py,
        px + angle.cos() * arm,
        py + angle.sin() * arm,
        0xe8b885,
        0.85 * alpha,
        2.,
    );
    c.arc(px, py, 0., 4., 0., 360., 0xe2b36f, alpha);
    c.arc(
        px + angle.cos() * arm,
        py + angle.sin() * arm,
        0.,
        2.5,
        0.,
        360.,
        0xffd6ad,
        alpha,
    );
    let area = rect(x + 12., y + 128., inner, 26.);
    if hot > 0. {
        c.round(area, 13., WHITE, 0.07 * alpha * hot);
    }
    if focusing {
        c.round(rect(cx - 5., y + 136., 10., 10.), 2., WHITE, 0.85 * alpha);
    } else {
        triangle(&c, cx, y + 141., 10., 12., false, 0.9 * alpha);
    }
    Hit {
        area,
        id: if focusing { 701 } else { 700 },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn seek_requires_a_real_timeline_or_verified_caption_identity() {
        let mut m = Controls {
            available: true,
            known: true,
            duration: true,
            handler: true,
            can_seek: true,
            estimated: true,
            ..Controls::default()
        };
        assert_eq!(lens_island_music_hit(m, 100., 160., 540.), DISABLED);
        m.identified_caption = true;
        assert_eq!(lens_island_music_hit(m, 100., 160., 540.), SEEK as i32);
        m.preview = true;
        assert_eq!(lens_island_music_hit(m, 100., 160., 540.), DISABLED);
        assert_eq!(lens_island_music_hit(m, 530., 20., 540.), SETTINGS as i32);
        assert_eq!(lens_island_scrub(275., 5., 540.), 0.5);
        assert_eq!(lens_island_scrub(-30., 0., 540.), 0.);
    }
    #[test]
    fn individual_player_capabilities_override_generic_control() {
        let mut m = Controls {
            available: true,
            can_control: true,
            liked: -1,
            repeat: 1,
            ..Controls::default()
        };
        for id in 1..=3 {
            assert!(m.enabled(id));
        }
        m.next = true;
        for id in [1, 2, 3, LIKE, REPEAT] {
            let hit = lens_island_music_hit(m, slot(540., id), 205., 540.);
            assert_eq!(hit, if id == 3 { 3 } else { DISABLED });
        }
    }
}

const _: () = assert!(
    std::mem::size_of::<Controls>() == 24
        && std::mem::size_of::<Media>() == 168
        && std::mem::size_of::<Music>() == 112
        && std::mem::size_of::<Card>() == 92
);

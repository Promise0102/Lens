//! Caption composition in DIPs. Only the current line's measured edges and
//! optional raster strips are borrowed. No player data is cached by the renderer.
use super::{ScrollInput, Source, Span, Text, paint::*, scroll, smooth};
use std::ffi::c_void;

#[repr(C)]
#[derive(Default)]
pub(super) struct Ink {
    progress: f32,
    moving: bool,
    drawn: bool,
}

#[repr(C)]
pub(super) struct Lyrics {
    text: Text,
    previous: Text,
    next: Text,
    start: f64,
    end: f64,
    now: f64,
    elapsed: u64,
    words: *const Span,
    count: usize,
    ink: *const c_void,
    sung: *const c_void,
    pixel_width: f32,
    pixel_height: f32,
    scale: f32,
    bitmap_width: u32,
    bitmap_height: u32,
    pub size: f32,
    track: f32,
    progress: f32,
    from_progress: f32,
    phase: f32,
    bounce: u32,
    compact: bool,
    centered: bool,
    caption_only: bool,
    playing: bool,
    live: bool,
    motion: bool,
    lift: bool,
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_island_roll_duration(speed: u32, compact: bool) -> f32 {
    let ms = match speed {
        2 => 375.,
        0 => 665.,
        _ => 515.,
    };
    if compact { ms * 0.35 } else { ms }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_island_position(
    position: f64,
    duration: f64,
    elapsed: u64,
    playing: bool,
    known: bool,
    local: bool,
) -> f64 {
    let running = playing && (known || (local && duration > 0.));
    let value = if running {
        position + elapsed as f64 / 1000.
    } else {
        position
    };
    if duration > 0. {
        value.min(duration)
    } else {
        value
    }
}

impl Lyrics {
    pub fn present(&self) -> bool {
        self.text.size > 0
    }
    pub fn has_next(&self) -> bool {
        self.next.size > 0
    }

    fn spring(&self, t: f32) -> f32 {
        if t >= 1. {
            return 1.;
        }
        if t <= 0. {
            return 0.;
        }
        let decay = match self.bounce {
            0 => 8.5,
            2 => 5.9,
            _ => 7.1,
        };
        1. - (-decay * t).exp() * ((7.1 * t).cos() + (decay / 7.1) * (7.1 * t).sin())
    }

    fn line(&self, c: &Canvas, area: Rect, rgb: u32, alpha: f32, line: i8) -> Ink {
        let current = line == 0;
        let text = match line {
            -1 => self.previous.view(),
            0 => self.text.view(),
            _ => self.next.view(),
        };
        let mut ink = Ink::default();
        if text.is_empty() || alpha <= 0.01 || area.w < 1. {
            return ink;
        }
        let size = if line > 0 {
            self.size * 0.89
        } else {
            self.size
        };
        let weight = if line > 0 || self.compact {
            MEDIUM
        } else {
            SEMIBOLD
        };
        let compact = current && self.compact;
        let pixel = compact && !self.ink.is_null() && self.scale > 0.;
        let width = if pixel {
            self.pixel_width
        } else {
            c.measure(text, size, weight)
        };
        let words = if current && self.count > 0 {
            // The host owns the prepared edges through this synchronous paint.
            unsafe { std::slice::from_raw_parts(self.words, self.count) }
        } else {
            &[]
        };
        let mut progress = match line {
            -1 => self.from_progress,
            0 => self.progress,
            _ => 0.,
        };
        let mut travel = (width - area.w + 1.).max(0.);
        let mut edge = 0.;
        let mut sweep = false;
        if current {
            let m = scroll(
                ScrollInput {
                    start: self.start,
                    end: self.end,
                    now: self.now,
                    elapsed: self.elapsed,
                    width: area.w,
                    text_width: width,
                    progress,
                    playing: self.playing,
                    compact,
                    live: self.live,
                    motion: self.motion,
                },
                words,
            );
            progress = m.progress;
            travel = m.travel;
            edge = m.edge;
            sweep = m.sweep;
            ink = Ink {
                progress: if travel > 0. { progress } else { self.progress },
                moving: m.moving,
                drawn: true,
            };
        }
        let origin = area.x
            + if travel > 0. {
                -progress * travel
            } else if self.centered {
                (area.w - width) / 2.
            } else {
                0.
            };
        let draw = rect(origin, area.y, width + 2., area.h);
        let alpha = alpha * self.track;
        let sung = if compact { 0xb8fff0 } else { rgb };
        let dim = if compact { 0.57 } else { 0.51 };
        let paint = |opacity: f32, color: u32| {
            if pixel {
                let snap = |v: f32| (v * self.scale).round() / self.scale;
                let area = rect(
                    snap(draw.x),
                    snap(draw.y + (draw.h - self.pixel_height) / 2.),
                    self.bitmap_width as f32 / self.scale,
                    self.bitmap_height as f32 / self.scale,
                );
                let image = if color == 0xb8fff0 {
                    self.sung
                } else {
                    self.ink
                };
                if c.frame(image, area, alpha * opacity) {
                    return;
                }
            }
            c.label(text, draw, size, color, alpha * opacity, weight, LEFT);
        };
        if words.is_empty() && !sweep {
            paint(1., rgb);
        } else if edge >= width - 0.1 {
            paint(1., sung);
        } else if edge <= 0. {
            paint(dim, rgb);
        } else {
            // Keep each shaped line stationary. Four adjacent clip bands
            // soften the highlight without remeasuring individual glyphs.
            let cursor = origin + edge;
            let feather = if self.motion {
                (size * 0.24).min(edge)
            } else {
                0.
            };
            let band = |a: f32, b: f32, opacity: f32, color: u32| {
                let x = a.max(area.x);
                let end = b.min(area.x + area.w);
                if end > x {
                    c.clip(rect(x, area.y, end - x, area.h), || paint(opacity, color));
                }
            };
            band(area.x, cursor - feather, 1., sung);
            if feather > 0. {
                band(cursor - feather, cursor, 0.91, sung);
                band(cursor, cursor + feather, 0.70, rgb);
            }
            band(cursor + feather, area.x + area.w, dim, rgb);
        }
        ink
    }

    pub fn draw(&self, c: &Canvas, area: Rect, rgb: u32, alpha: f32, next: Option<Rect>) -> Ink {
        let mut ink = Ink::default();
        if area.w < 1. {
            return ink;
        }
        let t = self.phase;
        let enter = self.spring(t / 0.88);
        let inverse = 1. - (t / 0.72).clamp(0., 1.);
        let leave = 1. - inverse * inverse * inverse;
        let follow = self.spring((t - 0.115) / 0.885);
        let rise = area.h + 3.;
        let bottom = next.map_or(area.y + area.h, |r| r.y + r.h);
        let bleed = if self.caption_only { 7. } else { 1. };
        c.clip(
            rect(area.x, area.y - bleed, area.w, bottom - area.y + 2. * bleed),
            || {
                if !self.compact && leave < 1. {
                    self.line(
                        c,
                        Rect {
                            y: area.y - rise * 0.8 * leave,
                            ..area
                        },
                        rgb,
                        alpha * (1. - smooth(t / 0.265)),
                        -1,
                    );
                }
                let from = if self.compact {
                    5_f32.min((area.h - self.size) * 0.42)
                } else {
                    next.map_or(rise, |r| r.y - area.y)
                };
                let lift = if self.lift {
                    smooth((1. - (self.end - self.now) / 0.12) as f32)
                } else {
                    0.
                };
                let delta = if self.compact {
                    from * (1. - smooth(t)) - 0.6 * from * lift
                } else {
                    from * (1. - enter)
                };
                let onset = if self.compact {
                    1.
                } else if next.is_some() {
                    0.48
                } else {
                    0.
                };
                ink = self.line(
                    c,
                    Rect {
                        y: area.y + delta,
                        ..area
                    },
                    rgb,
                    alpha * (onset + (1. - onset) * smooth(t / 0.49)),
                    0,
                );
                if let Some(row) = next {
                    self.line(
                        c,
                        Rect {
                            y: row.y + (row.h + 3.) * (1. - follow),
                            ..row
                        },
                        rgb,
                        alpha * 0.48 * smooth((t - 0.115) / 0.57),
                        1,
                    );
                }
            },
        );
        ink
    }

    /// Adapted from BrimDeck.Core/MusicLayout.cs and MusicLyrics, Apache-2.0.
    /// See licenses/BrimDeck-SOURCES.md. Rows are fetched on demand.
    #[allow(clippy::too_many_arguments)]
    pub fn page(
        &self,
        c: &Canvas,
        rows: &Source,
        waiting: bool,
        missing: bool,
        en: bool,
        left: f32,
        span: f32,
        rgb: u32,
        alpha: f32,
        narrow: bool,
    ) -> Ink {
        let current = self.present();
        let size = if narrow { 11. } else { 12.5 };
        let label = |s: &[u16], center: f32, length: f32, opacity: f32| {
            c.fitted(
                s,
                rect(left, center - 10., length, 20.),
                size,
                0xc2c2cb,
                opacity * alpha,
                MEDIUM,
                LEFT,
            )
        };
        let mut ink = Ink::default();
        c.clip(rect(left, 37., span, 113.), || {
            if current && (rows.read.is_none() || self.live) {
                ink = self.draw(c, rect(left, 82., span, 26.), rgb, alpha, None);
                if self.has_next() {
                    label(self.next.view(), 120., span, 0.72);
                }
            } else if waiting && rows.len() != 0 {
                label(
                    &wide(if en {
                        "Waiting for timing"
                    } else {
                        "等待播放进度"
                    }),
                    51.,
                    10_f32.max(span - 31.),
                    0.95,
                );
                for i in 0..rows.len().min(3) {
                    label(
                        rows.at(i).text.view(),
                        81. + i as f32 * 22.,
                        span,
                        0.75 - 0.09 * i as f32,
                    );
                }
            } else if rows.len() != 0 {
                let (mut lo, mut hi) = (0, rows.len());
                while lo < hi {
                    let mid = lo + (hi - lo) / 2;
                    let start = rows.at(mid).start;
                    if if current {
                        start <= self.start
                    } else {
                        start < self.now
                    } {
                        lo = mid + 1;
                    } else {
                        hi = mid;
                    }
                }
                let index = if !current && lo == rows.len() {
                    lo as isize
                } else {
                    lo as isize - 1
                };
                let shift = 1. - self.spring(self.phase);
                for n in -3..=2 {
                    let pos = index + n;
                    if pos < 0 || pos as usize >= rows.len() {
                        continue;
                    }
                    let delta = n as f32 + shift;
                    let center = 94. + delta * 22.;
                    let length = 10_f32.max(span - if center < 65. { 31. } else { 0. });
                    let edge = (3. - delta.abs()).clamp(0., 1.);
                    if edge <= 0.005 {
                        continue;
                    }
                    if n == 0 && current {
                        ink = self.line(
                            c,
                            rect(left, center - 12., length, 24.),
                            rgb,
                            alpha * (0.73 + 0.27 * smooth(self.phase)),
                            0,
                        );
                    } else {
                        label(
                            rows.at(pos as usize).text.view(),
                            center,
                            length,
                            edge * if delta.abs() > 1.55 { 0.61 } else { 0.79 },
                        );
                    }
                }
            } else if missing {
                label(
                    &wide(if en {
                        "No local lyrics"
                    } else {
                        "未找到本地歌词"
                    }),
                    81.,
                    span,
                    0.95,
                );
                label(
                    &wide(if en {
                        "Enable online lyrics in Settings"
                    } else {
                        "可在设置中开启在线歌词"
                    }),
                    105.,
                    span,
                    0.72,
                );
            } else {
                label(
                    &wide(if en {
                        "Lyrics unavailable"
                    } else {
                        "暂无可用歌词"
                    }),
                    94.,
                    span,
                    0.78,
                );
            }
        });
        ink
    }
}

const _: () = assert!(std::mem::size_of::<Lyrics>() == 168 && std::mem::size_of::<Ink>() == 8);

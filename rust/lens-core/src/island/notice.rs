//! Presentation of already-authorized UI data. No identity lookup, network,
//! storage, permission requests, or audio access from the paint path.
use super::{Text, paint::*};
use std::ffi::c_void;

#[repr(C)]
pub struct Notice {
    title: Text,
    body: Text,
    caption: Text,
    image: *const c_void,
    w: f32,
    h: f32,
    hot: f32,
    level: f32,
    enter: f32,
    exit: f32,
    scroll: f32,
    kind: u32,
    english: bool,
    transient: bool,
    update: bool,
    voice: bool,
    captioned: bool,
    activate: bool,
    detail: bool,
}
#[repr(C)]
#[derive(Default)]
pub struct Scroll {
    height: f32,
    position: f32,
    changed: bool,
}

const GREEN: u32 = 0x30d158;
const ORANGE: u32 = 0xff9f0a;
const LAVENDER: u32 = 0xbba8ff;
const VIEWPORT: f32 = 128.;

fn agent(c: &Canvas, image: *const c_void, area: Rect, alpha: f32) {
    if c.image(image, area, alpha, 0.) {
        return;
    }
    // Unknown or hidden applications always get a neutral mark.
    let x = area.x + area.w * 0.5;
    let y = area.y + area.h * 0.5;
    let r = area.w * 0.36;
    let d = r * 0.28;
    c.round(area, area.w * 0.28, LAVENDER, 0.16 * alpha);
    c.poly(
        &[
            x,
            y - r,
            x + d,
            y - d,
            x + r,
            y,
            x + d,
            y + d,
            x,
            y + r,
            x - d,
            y + d,
            x - r,
            y,
            x - d,
            y - d,
        ],
        LAVENDER,
        alpha,
        0.,
    );
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_agent(c: Canvas, image: *const c_void, area: Rect, alpha: f32) {
    agent(&c, image, area, alpha);
}

fn excerpt(text: &[u16]) -> &[u16] {
    let mut n = text.len().min(190);
    if n > 0 && matches!(text[n - 1], 0xd800..=0xdbff) {
        n -= 1;
    }
    &text[..n]
}

impl Notice {
    fn name(&self) -> &'static str {
        match (self.kind, self.english) {
            (3, true) => "AI messages",
            (3, false) => "AI 消息",
            (2, _) => "QQ",
            (_, true) => "WeChat",
            _ => "微信",
        }
    }
    fn bars(&self, c: &Canvas, x: f32, y: f32, alpha: f32, wide: bool) {
        if !self.voice {
            return;
        }
        let level = if self.level.is_finite() {
            self.level.clamp(0., 1.)
        } else {
            0.
        };
        let gains = [0.55, 1., 0.78, 0.42, 0.82, 0.61, 0.95, 0.5, 0.88, 0.58];
        let colors = [
            0x9bdfbd, 0xbbe9cf, 0xccebdc, 0xe2eee5, 0xdaf0e4, 0xf4f0dc, 0xf0dfce, 0xf2d4b9,
            0xf4c9aa, 0xe7bb9a,
        ];
        for i in 0..if wide { 10 } else { 4 } {
            let h = 3. + 25. * level * gains[i];
            let rect = rect(
                x + i as f32 * if wide { 4. } else { 5. },
                y - h / 2.,
                if wide { 2.5 } else { 3. },
                h,
            );
            c.round(
                rect,
                1.25,
                if wide { colors[i] } else { 0x83e6c5 },
                0.92 * alpha,
            );
        }
    }
    fn message(&self, c: &Canvas, alpha: f32) {
        let (w, h) = (self.w, self.h);
        if w < 200. || h < 35. || alpha < 0.01 {
            return;
        }
        let (t, out) = (self.enter, self.exit);
        let rise = 1. - t;
        // Preserve the original transition curve's angular rate.
        let offset =
            -17. * rise * rise * rise + 2.2 * (314159_f32 / 100000. * t).sin() - 14. * out * out;
        let ink = alpha * (t * 2.4).min(1.) * (1. - out * out);
        let tint = match self.kind {
            3 => LAVENDER,
            2 => 0x69beff,
            _ => 0x49df98,
        };
        let top = (h - 112.) / 2. + offset;
        let left = 63.;
        let right = w - 18.;
        c.clip(rect(4., 4., w - 8., h - 8.), || {
            if self.kind == 3 {
                agent(c, self.image, rect(18., top + 17., 32., 32.), ink);
            } else {
                c.round(rect(16., top + 15., 36., 36.), 12., tint, 0.13 * ink);
                if !c.image(self.image, rect(20., top + 19., 28., 28.), ink, 0.) {
                    c.arc(34., top + 33., 0., 10., 0., 360., tint, ink);
                }
            }
            c.label(
                &wide(self.name()),
                rect(left, top + 10., 90., 18.),
                11.,
                tint,
                0.98 * ink,
                SEMIBOLD,
                LEFT,
            );
            c.label(
                &wide(if self.english { "Just now" } else { "刚刚" }),
                rect(right - 98., top + 10., 72., 18.),
                10.,
                WHITE,
                0.53 * ink,
                NORMAL,
                RIGHT,
            );
            let x = w - 25.;
            c.round(
                rect(x - 9., top + 10., 18., 18.),
                9.,
                WHITE,
                (0.095 + 0.125 * self.hot) * ink,
            );
            c.line(
                x - 3.,
                top + 16.,
                x + 3.,
                top + 22.,
                WHITE,
                0.78 * ink,
                1.25,
            );
            c.line(
                x + 3.,
                top + 16.,
                x - 3.,
                top + 22.,
                WHITE,
                0.78 * ink,
                1.25,
            );
            let a = ((t - 0.12) * 1.65).clamp(0., 1.) * ink;
            let span = right - left;
            c.fitted(
                self.title.view(),
                rect(left, top + 29., span, 21.),
                15.,
                WHITE,
                ink,
                SEMIBOLD,
                LEFT,
            );
            let text = excerpt(self.body.view());
            let longer =
                self.body.size > text.len() || c.wrap_height(text, span, 12.5, NORMAL) > 45.;
            let y = top + 53. + 6. * (1. - t);
            c.clip(rect(left, y, span, if longer { 32. } else { 45. }), || {
                c.wrapped(
                    text,
                    rect(left, y, span, 140.),
                    12.5,
                    WHITE,
                    0.84 * a,
                    NORMAL,
                );
            });
            if longer {
                c.label(
                    &wide(if self.english {
                        "Show full message  ›"
                    } else {
                        "展开全文  ›"
                    }),
                    rect(left, top + 86., span, 17.),
                    10.5,
                    tint,
                    a,
                    MEDIUM,
                    LEFT,
                );
            }
            c.round(
                rect(w * 0.5 - 15., h - 7., 30., 2.5),
                1.25,
                WHITE,
                0.28 * ink,
            );
        });
    }
    fn compact(&self, c: &Canvas, a: f32) {
        if self.kind != 0 {
            self.message(c, a);
            return;
        }
        if a <= 0.01 {
            return;
        }
        let y = self.h / 2.;
        if self.transient && self.captioned {
            if !c.image(self.image, rect(18., y - 22., 44., 44.), a, 0.) {
                c.arc(40., y, 0., 22., 0., 360., 0x83e6c5, a);
            }
            let w = (self.w - 150.).max(0.);
            c.fitted(
                self.title.view(),
                rect(76., y - 21., w, 16.),
                11.5,
                WHITE,
                0.55 * a,
                NORMAL,
                LEFT,
            );
            c.fitted(
                self.caption.view(),
                rect(76., y - 4., w, 25.),
                if self.caption.size == 1 { 20. } else { 15. },
                WHITE,
                a,
                NORMAL,
                LEFT,
            );
            self.bars(c, self.w - 57., y, a, true);
            return;
        }
        if self.update {
            c.round(rect(17., y - 17., 34., 34.), 10., 0x546ff9, 0.75 * a);
            c.resource(6209, rect(25., y - 9., 18., 18.));
            c.line(self.w - 23., y - 4., self.w - 19., y, WHITE, 0.75 * a, 1.5);
            c.line(self.w - 19., y, self.w - 23., y + 4., WHITE, 0.75 * a, 1.5);
        } else if !self.transient || !c.image(self.image, rect(17., y - 17., 34., 34.), a, 0.) {
            c.arc(34., y, 0., 17., 0., 360., ORANGE, a);
            c.arc(34., y - 1.5, 4.2, 6.2, -90., 180., WHITE, a);
            c.round(rect(27.8, y - 1.5, 12.4, 6.), 1.5, WHITE, a);
            c.round(rect(26., y + 3.5, 16., 2.), 1., WHITE, a);
            c.arc(34., y + 7.2, 0., 1.8, 0., 360., WHITE, a);
        }
        let voice = self.transient && self.voice;
        if voice {
            self.bars(c, 61., y, a, false);
        }
        let left = if voice { 90. } else { 62. };
        let w = self.w - if self.update { 42. } else { 20. } - left;
        let mut heading = Vec::new();
        if !self.transient {
            heading = wide(if self.english {
                "To-do reminder"
            } else {
                "待办提醒"
            });
            if self.title.size != 0 {
                heading.extend(" · ".encode_utf16());
            }
        }
        heading.extend_from_slice(self.title.view());
        c.fitted(
            &heading,
            rect(left, y - 21., w, 16.),
            11.5,
            WHITE,
            0.55 * a,
            NORMAL,
            LEFT,
        );
        c.fitted(
            self.body.view(),
            rect(left, y - 4., w, 22.),
            14.5,
            WHITE,
            a,
            SEMIBOLD,
            LEFT,
        );
    }
    fn detail(&self, c: &Canvas, a: f32) -> Scroll {
        let w = self.w;
        if self.kind == 3 {
            agent(c, self.image, rect(20., 18., 28., 28.), a);
        } else if !c.image(self.image, rect(20., 18., 28., 28.), a, 0.) {
            c.arc(34., 32., 0., 13., 0., 360., ORANGE, a);
        }
        self.bars(c, 58., 32., a, false);
        let heading_x = if self.voice { 86. } else { 58. };
        let mut heading = if self.kind != 0 {
            wide(self.name())
        } else {
            wide(if self.english {
                "Notification"
            } else {
                "通知详情"
            })
        };
        if self.kind != 0 && self.activate {
            heading.extend(
                if self.english {
                    "  ·  Open app  ›"
                } else {
                    "  ·  打开应用  ›"
                }
                .encode_utf16(),
            );
        }
        c.label(
            &heading,
            rect(heading_x, 21., w - heading_x - 58., 22.),
            12.,
            WHITE,
            0.55 * a,
            NORMAL,
            LEFT,
        );
        let x = w - 42.;
        c.round(
            rect(x, 18., 26., 26.),
            13.,
            WHITE,
            (0.08 + 0.08 * self.hot) * a,
        );
        c.line(x + 9., 27., x + 17., 35., WHITE, 0.7 * a, 1.5);
        c.line(x + 17., 27., x + 9., 35., WHITE, 0.7 * a, 1.5);
        // Use the final width throughout expansion so text never reflows.
        let title = c.wrap_height(self.title.view(), 364., 17., SEMIBOLD);
        let body = c.wrap_height(self.body.view(), 364., 14., NORMAL);
        let height = title + if self.body.size == 0 { 0. } else { 8. + body };
        let limit = (height - VIEWPORT).max(0.);
        let position = self.scroll.clamp(0., limit);
        c.clip(
            rect(
                20.,
                60.,
                (w - 40.).max(0.),
                (self.h - 80.).clamp(0., VIEWPORT),
            ),
            || {
                c.wrapped(
                    self.title.view(),
                    rect(20., 60. - position, 364., title),
                    17.,
                    WHITE,
                    a,
                    SEMIBOLD,
                );
                c.wrapped(
                    self.body.view(),
                    rect(20., 68. + title - position, 364., body),
                    14.,
                    WHITE,
                    0.82 * a,
                    NORMAL,
                );
            },
        );
        if limit > 0. {
            let thumb = (VIEWPORT * VIEWPORT / height).max(16.);
            c.round(rect(w - 10., 60., 3., VIEWPORT), 1.5, WHITE, 0.08 * a);
            c.round(
                rect(
                    w - 10.,
                    60. + (VIEWPORT - thumb) * position / limit,
                    3.,
                    thumb,
                ),
                1.5,
                WHITE,
                0.4 * a,
            );
        }
        Scroll {
            height,
            position,
            changed: true,
        }
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_notice(c: Canvas, n: &Notice) -> Scroll {
    let collapsed = if n.kind == 0 { 62. } else { 112. };
    if n.detail {
        let alpha = ((n.h - collapsed) / (208. - collapsed)).clamp(0., 1.);
        n.compact(&c, 1. - alpha);
        if alpha > 0.01 {
            return n.detail(&c, alpha);
        }
    } else {
        n.compact(&c, ((n.h - 34.) / (collapsed - 34.)).clamp(0., 1.));
    }
    Scroll::default()
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_scroll_detail(scroll: f32, height: f32, wheel: i32) -> f32 {
    (scroll - wheel as f32 * 42. / 120.).clamp(0., (height - VIEWPORT).max(0.))
}

#[repr(C)]
pub struct Reminder {
    title: Text,
    time: Text,
    notes: Text,
    color: u32,
    hot: f32,
    live: bool,
    done: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_reminders(c: Canvas, w: f32, a: f32, hot: f32, more: usize) {
    c.arc(31., 66., 0., 9., 0., 360., ORANGE, a);
    c.round(rect(27.5, 62., 7., 6.), 2., WHITE, a);
    c.round(rect(26., 67., 10., 1.6), 0.8, WHITE, a);
    c.label(
        &wide("提醒"),
        rect(48., 55., 120., 22.),
        15.,
        WHITE,
        a,
        SEMIBOLD,
        LEFT,
    );
    c.label(
        &wide("清空"),
        rect(w - 66., 58., 44., 18.),
        12.,
        WHITE,
        (0.5 + 0.4 * hot) * a,
        NORMAL,
        RIGHT,
    );
    if more > 0 {
        c.label(
            &wide(&format!("还有 {more} 条提醒")),
            rect(22., 216., w - 44., 14.),
            10.5,
            WHITE,
            0.45 * a,
            NORMAL,
            LEFT,
        );
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_reminder(c: Canvas, w: f32, a: f32, i: usize, r: &Reminder) -> Rect {
    let y = 83. + i as f32 * 44.;
    let row = rect(14., y, w - 28., 41.);
    let (color, fill) = if r.color != 0 {
        (r.color, if r.done { 0.16 } else { 0.28 })
    } else {
        (WHITE, 0.07)
    };
    c.round(row, 10., color, fill * a);
    if r.hot > 0. {
        c.round(row, 10., WHITE, 0.08 * a * r.hot);
    }
    let top = y + 11.5;
    if r.done {
        c.arc(33., top + 9., 0., 9., 0., 360., GREEN, a);
        c.line(29., top + 9.5, 32., top + 12.5, WHITE, a, 1.8);
        c.line(32., top + 12.5, 37.5, top + 6., WHITE, a, 1.8);
    } else {
        c.arc(
            33.,
            top + 9.,
            7.6,
            9.,
            0.,
            360.,
            WHITE,
            if r.live { 0.75 * a } else { 0.25 * a },
        );
    }
    let span = w - 86.;
    let title = c.fit(r.title.view(), span, 13.5, SEMIBOLD);
    c.label(
        &title,
        rect(52., y + 3., span, 19.),
        13.5,
        WHITE,
        if r.done { 0.5 * a } else { 0.95 * a },
        SEMIBOLD,
        LEFT,
    );
    if r.done {
        c.line(
            52.,
            y + 13.,
            52. + span.min(c.measure(&title, 13.5, SEMIBOLD)),
            y + 15.,
            WHITE,
            0.45 * a,
            1.,
        );
    }
    let mut detail = if r.live {
        r.time.view().to_vec()
    } else {
        wide("已删除")
    };
    if r.live && r.notes.size != 0 {
        if !detail.is_empty() {
            detail.extend(" · ".encode_utf16());
        }
        detail.extend_from_slice(r.notes.view());
    }
    c.fitted(
        &detail,
        rect(52., y + 22., span, 16.),
        11.5,
        WHITE,
        0.55 * a,
        NORMAL,
        LEFT,
    );
    row
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_never_splits_a_utf16_pair_and_detail_scroll_is_bounded() {
        let mut body = vec![0x4e00; 189];
        body.extend([0xd83d, 0xdc31]);
        assert_eq!(excerpt(&body).len(), 189);
        assert_eq!(lens_island_scroll_detail(0., 300., -120), 42.);
        assert_eq!(lens_island_scroll_detail(160., 300., -120), 172.);
        assert_eq!(lens_island_scroll_detail(42., 70., 0), 0.);
    }
}

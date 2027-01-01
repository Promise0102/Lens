//! Two-pane notice inbox. Inspired by MoFeng2223/BrimDeck's notice columns
//! (Apache-2.0, see licenses/BrimDeck-SOURCES.md). Rows are borrowed only
//! for a single update. Only visible rows need formatted excerpts.
#[path = "history.rs"]
mod history;
use super::{
    Text,
    paint::*,
    timing::{Hover, lens_island_highlight},
};
use std::ffi::c_void;
const BLUE: u32 = 0x339dff;
const STEP: f32 = 50.;
// Match the per-app history cap so every retained chat row is reachable.
const DETAIL_ROWS: usize = 15;
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    All,
    Wechat,
    Qq,
    Ai,
    Unread,
    ReadAll,
    Select,
    Pick,
    Toggle,
    Back,
    Remove,
    Copy,
    Open,
    Search,
    Close,
    Split,
    Fold,
    More,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Controls {
    ctx: *mut c_void,
    add: unsafe extern "C" fn(*mut c_void, Rect, Kind, u64) -> i32,
    query: Text,
    hover: Hover,
    filter: u32,
    slide: f32,
    alpha: f32,
    en: bool,
    searching: bool,
}
impl Controls {
    fn hit(&self, mut r: Rect, kind: Kind, id: u64) -> i32 {
        r.x += self.slide;
        unsafe { (self.add)(self.ctx, r, kind, id) }
    }
    fn hot(&self, id: i32) -> f32 {
        lens_island_highlight(&self.hover, id)
    }
    fn tr(&self, zh: &str, en: &str) -> Vec<u16> {
        wide(if self.en { en } else { zh })
    }
    fn filters(&self, c: &Canvas, w: f32, y: f32) -> Rect {
        let a = self.alpha;
        let total = if self.en { 186. } else { 164. };
        let mut left = w - total - 44.;
        let field = rect(left + 9., y + 3., total - 3., 22.);
        if self.searching || self.query.size > 0 {
            c.round(rect(left, y, total + 30., 28.), 8., WHITE, 0.12 * a);
            self.hit(field, Kind::Search, 0);
            if !self.searching {
                c.fitted(self.query.view(), field, 12., WHITE, 0.92 * a, NORMAL, LEFT);
            }
            let hit = self.hit(rect(left + total + 5., y + 1., 24., 26.), Kind::Close, 0);
            let mid = left + total + 17.;
            for d in [-4., 4.] {
                c.line(
                    mid - 4.,
                    y + 14. + d,
                    mid + 4.,
                    y + 14. - d,
                    WHITE,
                    (0.64 + 0.36 * self.hot(hit)) * a,
                    1.3,
                );
            }
        } else {
            c.round(rect(left, y, total, 28.), 8., WHITE, 0.06 * a);
            for (kind, label, width) in [
                (Kind::All, self.tr("全部", "All"), 44.),
                (
                    Kind::Wechat,
                    self.tr("微信", "WeChat"),
                    if self.en { 65. } else { 43. },
                ),
                (Kind::Qq, wide("QQ"), 41.),
                (Kind::Ai, wide("AI"), 36.),
            ] {
                let area = rect(left, y, width, 28.);
                let hi = self.hot(self.hit(area, kind, 0));
                let on = self.filter == kind as u32;
                if on || hi > 0. {
                    c.round(
                        rect(left + 2., y + 2., width - 4., 24.),
                        6.,
                        WHITE,
                        if on { 0.15 } else { 0.075 * hi } * a,
                    );
                }
                c.label(
                    &label,
                    area,
                    11.5,
                    WHITE,
                    if on { 0.99 } else { 0.64 } * a,
                    if on { SEMIBOLD } else { NORMAL },
                    CENTER,
                );
                left += width;
            }
            let hit = self.hit(rect(left + 2., y, 28., 28.), Kind::Search, 0);
            let ink = (0.53 + 0.47 * self.hot(hit)) * a;
            c.arc(left + 15., y + 13., 4., 5.25, 0., 360., WHITE, ink);
            c.line(left + 18., y + 16., left + 22., y + 20., WHITE, ink, 1.3);
        }
        field
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_filters(
    c: Canvas,
    p: &Controls,
    w: f32,
    y: f32,
    clock: Text,
) -> Rect {
    let field = p.filters(&c, w - 32., y);
    if w >= 620. && clock.size > 0 {
        c.label(
            clock.view(),
            rect(w / 2. - 53., y + 4., 106., 20.),
            11.5,
            WHITE,
            0.58 * p.alpha,
            NORMAL,
            CENTER,
        );
    }
    field
}

// One premultiplied texture per source, cached by the native bitmap adapter.
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_inbox_glow(color: u32, pixels: &mut [u32; 128 * 80]) {
    for (i, pixel) in pixels.iter_mut().enumerate() {
        let dx = ((i % 128) as f32 - 51.) / 76.;
        let dy = ((i / 128) as f32 - 37.) / 38.;
        let k = (1. - dx * dx - dy * dy).max(0.);
        let a = (44. * k * k).round() as u32;
        let channel = |shift: u32| (((color >> shift & 255) * a + 127) / 255) << shift;
        *pixel = a << 24 | channel(16) | channel(8) | channel(0);
    }
}
#[repr(C)]
pub struct Row {
    id: u64,
    count: usize,
    title: Text,
    age: Text,
    preview: Text,
    unread: bool,
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Detail {
    id: u64,
    body: Text,
    time: Text,
    message: bool,
    has_text: bool,
    ai: bool,
}
#[repr(C)]
pub struct Inbox {
    controls: Controls,
    ctx: *mut c_void,
    row: unsafe extern "C" fn(*mut c_void, usize) -> Row,
    icon: unsafe extern "C" fn(*mut c_void, usize, Rect, f32),
    glow: *const c_void,
    groups: usize,
    current: usize,
    count: usize,
    today: usize,
    selected: u64,
    identity: Text,
    items: [Detail; DETAIL_ROWS],
    copied: i32,
    w: f32,
    h: f32,
    share: f32,
    rail: bool,
    unread: bool,
    menu: bool,
    allow_open: bool,
    allow_delete: bool,
    previous: bool,
    terms: bool,
}
#[repr(C)]
#[derive(Default)]
pub struct Metrics {
    field: Rect,
    list_scroll: f32,
    detail_scroll: f32,
    list_limit: f32,
    detail_limit: f32,
    divider: f32,
    measured_width: f32,
    measured_ids: [u64; DETAIL_ROWS],
    heights: [f32; DETAIL_ROWS],
}
const _: () = assert!(
    size_of::<Controls>() == 72
        && size_of::<Row>() == 72
        && size_of::<Detail>() == 48
        && size_of::<Inbox>() == 904
        && size_of::<Metrics>() == 224
);
fn thumb(c: &Canvas, r: Rect, limit: f32, scroll: f32, a: f32) {
    if limit <= 0. || r.h < 15. {
        return;
    }
    let h = (r.h * r.h / (r.h + limit)).max(16.);
    c.round(
        rect(r.x + r.w - 2., r.y + (r.h - h) * scroll / limit, 2.4, h),
        1.2,
        0xb9c4d7,
        0.34 * a,
    );
}
fn symbol(c: &Canvas, k: Kind, x: f32, y: f32, a: f32, check: bool) {
    let lines: &[(f32, f32, f32, f32)] = if check {
        &[(-5., 0., -1., 4.), (-1., 4., 5., -4.)]
    } else {
        match k {
            Kind::Remove => &[
                (-6., -4., 6., -4.),
                (-2., -6., 2., -6.),
                (-4., -2., -3., 5.),
                (-3., 5., 3., 5.),
                (3., 5., 4., -2.),
                (-1., -1., -1., 3.),
                (1., -1., 1., 3.),
            ],
            Kind::Copy => &[
                (-5., -2., -5., 5.),
                (-5., 5., 2., 5.),
                (-2., -5., 5., -5.),
                (5., -5., 5., 2.),
                (5., 2., -2., 2.),
                (-2., 2., -2., -5.),
            ],
            _ => &[(2., -5., -3., 0.), (-3., 0., 2., 5.)],
        }
    };
    for &(x0, y0, x1, y1) in lines {
        c.line(x + x0, y + y0, x + x1, y + y1, WHITE, a, 1.2);
    }
}
impl Inbox {
    fn at(&self, i: usize) -> Row {
        // The age and search excerpt are valid only until the next row callback.
        unsafe { (self.row)(self.ctx, i) }
    }
    fn icon(&self, i: usize, r: Rect) {
        unsafe { (self.icon)(self.ctx, i, r, self.controls.alpha) }
    }
    fn list(&self, c: &Canvas, m: &mut Metrics, top: f32, rail: bool) {
        let v = &self.controls;
        let a = v.alpha;
        let left = if self.w >= 540. { m.divider + 7. } else { 12. };
        let right = self.w - 15.;
        let gap = right - left;
        let controls = if v.en { 108. } else { 82. };
        let y = top + 34.;
        if !rail {
            c.fitted(
                &v.tr("通知", "Notifications"),
                rect(left + 7., top, gap - controls - 8., 29.),
                15.,
                WHITE,
                a,
                SEMIBOLD,
                LEFT,
            );
            let offset = if v.en { 108. } else { 43. };
            let span = gap - controls - offset;
            if span >= 40. {
                let today = self.today > 0 && self.today == self.count && span >= 84.;
                let summary = if v.en {
                    format!("{} {}", self.count, if today { "today" } else { "items" })
                } else {
                    format!("{}{} 条", if today { "今天 " } else { "" }, self.count)
                };
                c.fitted(
                    &wide(&summary),
                    rect(left + offset, top, span, 29.),
                    11.5,
                    WHITE,
                    0.57 * a,
                    NORMAL,
                    LEFT,
                );
            }
            let unread = rect(right - controls, top + 2., controls - 48., 25.);
            let all = rect(right - 48., top + 2., 24., 25.);
            let more = rect(right - 24., top + 2., 24., 25.);
            let u = v.hot(v.hit(unread, Kind::Unread, 0));
            let read = v.hot(v.hit(all, Kind::ReadAll, 0));
            let menu = v.hot(v.hit(more, Kind::More, 0));
            if self.unread || u > 0. {
                c.round(
                    unread,
                    7.,
                    BLUE,
                    if self.unread { 0.23 } else { 0.12 * u } * a,
                );
            }
            if read > 0. {
                c.round(all, 7., WHITE, 0.1 * a * read);
            }
            if self.menu || menu > 0. {
                c.round(more, 7., WHITE, 0.1 * a * if self.menu { 1. } else { menu });
            }
            c.label(
                &v.tr("未读", "Unread"),
                unread,
                11.,
                if self.unread { 0x80c6ff } else { WHITE },
                0.67 * a,
                NORMAL,
                CENTER,
            );
            let x = right - 36.;
            let mid = top + 14.;
            for (x0, y0, x1, y1) in [(-5., 0., -2., 3.), (-2., 3., 4., -3.), (1., 3., 5., -1.)] {
                c.line(x + x0, mid + y0, x + x1, mid + y1, WHITE, 0.65 * a, 1.1);
            }
            for d in [-4., 0., 4.] {
                c.ellipse(rect(right - 13. + d, mid - 1., 2., 2.), WHITE, 0.65 * a);
            }
        } else {
            c.fitted(
                &wide(&self.count.to_string()),
                rect(left, top, gap, 29.),
                12.,
                WHITE,
                0.68 * a,
                SEMIBOLD,
                CENTER,
            );
        }
        let viewport = rect(left, y, gap, (self.h - y - 16.).max(0.));
        m.list_limit = (STEP * self.groups as f32 - 2. - viewport.h).max(0.);
        m.list_scroll = m.list_scroll.clamp(0., m.list_limit);
        if self.groups == 0 {
            let empty = if rail {
                wide("—")
            } else if self.terms {
                v.tr("没有匹配的通知", "No matches")
            } else if self.unread {
                v.tr("暂无未读消息", "No unread messages")
            } else {
                v.tr("暂无通知", "No notifications")
            };
            c.label(
                &empty,
                rect(left, y + viewport.h * 0.42, gap, 22.),
                12.,
                WHITE,
                0.55 * a,
                NORMAL,
                CENTER,
            );
            return;
        }
        c.clip(viewport, || {
            let start = (m.list_scroll / STEP) as usize;
            let bottom = viewport.y + viewport.h;
            for i in start..self.groups {
                let y = viewport.y + i as f32 * STEP - m.list_scroll;
                if y >= bottom {
                    break;
                }
                let row = rect(left, y, gap - if m.list_limit > 0. { 9. } else { 0. }, STEP);
                let y0 = viewport.y.max(y);
                let y1 = bottom.min(y + STEP);
                if y1 <= y0 {
                    continue;
                }
                let e = self.at(i);
                let hi = v.hot(v.hit(rect(left, y0, row.w, y1 - y0), Kind::Select, e.id));
                if i == self.current || hi > 0. {
                    c.round(
                        row,
                        10.,
                        WHITE,
                        if i == self.current { 0.135 } else { 0.075 * hi } * a,
                    );
                }
                self.icon(i, rect(left + 8., y + 13., 24., 24.));
                if e.unread {
                    c.ellipse(rect(left + 26., y + 10., 8., 8.), 0, a);
                    c.ellipse(rect(left + 27.5, y + 11.5, 5., 5.), BLUE, a);
                }
                if rail {
                    continue;
                }
                let x = left + 42.;
                let span = row.w - 50.;
                let mut meta = if e.count > 1 {
                    wide(&format!(
                        "{}{}",
                        e.count,
                        if v.en { " · " } else { " 条 · " }
                    ))
                } else {
                    Vec::new()
                };
                meta.extend(e.age.view());
                let stamp = (span * 0.49).min(c.measure(&meta, 11., NORMAL) + 2.);
                c.fitted(
                    e.title.view(),
                    rect(x, y + 7., span - stamp - 4., 20.),
                    13.,
                    WHITE,
                    a,
                    SEMIBOLD,
                    LEFT,
                );
                c.fitted(
                    &meta,
                    rect(x + span - stamp, y + 7., stamp, 20.),
                    11.,
                    WHITE,
                    0.58 * a,
                    NORMAL,
                    RIGHT,
                );
                c.fitted(
                    e.preview.view(),
                    rect(x, y + 24., span, 20.),
                    12.,
                    WHITE,
                    0.67 * a,
                    NORMAL,
                    LEFT,
                );
            }
        });
        thumb(c, viewport, m.list_limit, m.list_scroll, a);
    }
    fn detail(&self, c: &Canvas, m: &mut Metrics, top: f32, dual: bool) {
        let v = &self.controls;
        let a = v.alpha;
        let head = self.at(self.current);
        let shown = if self.items[0].ai {
            1
        } else {
            head.count.clamp(1, DETAIL_ROWS)
        };
        let items = &self.items[..shown];
        let left = 20.;
        let right = m.divider - 20.;
        let span = right - left;
        let footer = self.h - 47.;
        let tight = self.h < 277. || self.w < 454. || shown >= 3;
        let size = if tight { 32. } else { 52. };
        let icon_y = top + if tight { 23. } else { 38. };
        let mut heading = left;
        if !dual {
            let back = rect(left - 5., top - 2., 28., 25.);
            let hi = v.hot(v.hit(back, Kind::Back, 0));
            if hi > 0. {
                c.round(back, 7., WHITE, 0.12 * a * hi);
            }
            symbol(c, Kind::Back, back.x + 12., back.y + 12., a, false);
            heading += 24.;
        }
        let title = if shown == 1 {
            v.tr("最新", "Latest")
        } else {
            let mut text = if head.count > shown {
                v.tr("最近 ", "Latest ")
            } else {
                Vec::new()
            };
            text.extend(wide(&shown.to_string()));
            text.extend(v.tr(" 条消息", " messages"));
            text
        };
        c.fitted(
            &title,
            rect(heading, top, span * 0.45, 21.),
            11.,
            WHITE,
            0.68 * a,
            SEMIBOLD,
            LEFT,
        );
        if items[0].message && !self.previous {
            let width = if v.en { 95. } else { 73. };
            let r = rect(right - width, top - 1., width, 23.);
            let hi = v.hot(v.hit(r, Kind::Toggle, head.id));
            if hi > 0. {
                c.round(r, 6., WHITE, 0.12 * a * hi);
            }
            let text = if head.unread {
                v.tr("标为已读", "Mark read")
            } else {
                v.tr("标为未读", "Mark unread")
            };
            c.label(&text, r, 10.8, WHITE, 0.67 * a, NORMAL, RIGHT);
        } else {
            c.fitted(
                &wide("Windows"),
                rect(right - 79., top, 79., 21.),
                11.,
                WHITE,
                0.52 * a,
                NORMAL,
                RIGHT,
            );
        }
        self.icon(self.current, rect(left, icon_y, size, size));
        let x = left + size + 20.;
        let app = [self.identity.view(), &wide(" · "), head.age.view()].concat();
        // The sender or subject may be the only place containing message text.
        // Move a long title into the scrollable area instead of losing its tail.
        let title = head.title.view();
        let title_size = if tight { 14. } else { 20. };
        let long_title = title.iter().any(|u| matches!(*u, 10 | 13))
            || c.measure(title, title_size, SEMIBOLD) > right - x;
        c.fitted(
            &app,
            rect(
                x,
                icon_y
                    + if long_title {
                        (size - 17.) / 2.
                    } else if tight {
                        -2.
                    } else {
                        4.
                    },
                right - x,
                17.,
            ),
            12.,
            WHITE,
            0.61 * a,
            NORMAL,
            LEFT,
        );
        if !long_title {
            c.label(
                title,
                rect(
                    x,
                    icon_y + if tight { 13. } else { 21. },
                    right - x,
                    if tight { 22. } else { 29. },
                ),
                title_size,
                WHITE,
                a,
                SEMIBOLD,
                LEFT,
            );
        }
        let y0 = icon_y + size + if tight { 7. } else { 19. };
        let bounds = rect(left, y0, span, (footer - y0 - 10.).max(1.));
        let width = span - 14.;
        let group = shown > 1;
        let title_height = if long_title && title != items[0].body.view() {
            c.wrap_height(title, width, 15., SEMIBOLD).ceil() + 7.
        } else {
            0.
        };
        let ids = std::array::from_fn(|i| self.items[i].id);
        if m.measured_ids != ids || m.measured_width != width {
            m.measured_ids = ids;
            m.measured_width = width;
            for (i, e) in items.iter().enumerate() {
                m.heights[i] = c
                    .wrap_height(e.body.view(), width, 14., NORMAL)
                    .ceil()
                    .max(19.);
            }
        }
        let extra = if group { 30. } else { 0. };
        let total =
            title_height + m.heights[..shown].iter().sum::<f32>() + shown as f32 * extra + 2.;
        m.detail_limit = (total - bounds.h).max(0.);
        m.detail_scroll = m.detail_scroll.clamp(0., m.detail_limit);
        let active = items
            .iter()
            .find(|e| e.id == self.selected)
            .unwrap_or(&items[0]);
        c.clip(bounds, || {
            let mut y = y0 - m.detail_scroll;
            let bottom = y0 + bounds.h;
            if title_height > 0. {
                c.wrapped(
                    title,
                    rect(left, y, width, title_height),
                    15.,
                    WHITE,
                    a,
                    SEMIBOLD,
                );
                y += title_height;
            }
            for (i, e) in items.iter().enumerate() {
                if y >= bottom {
                    break;
                }
                let end = y + m.heights[i] + extra;
                if end > y0 {
                    if group {
                        let from = y0.max(y);
                        let to = (end - 4.).min(bottom);
                        if to > from {
                            let hi = v.hot(v.hit(
                                rect(left, from, span - 6., to - from),
                                Kind::Pick,
                                e.id,
                            ));
                            if active.id == e.id || hi > 0. {
                                c.round(
                                    rect(left, y, span - 6., end - y - 5.),
                                    7.,
                                    WHITE,
                                    if active.id == e.id { 0.07 } else { 0.04 * hi } * a,
                                );
                            }
                        }
                        c.fitted(
                            e.time.view(),
                            rect(left + 5., y + 1., width, 16.),
                            10.,
                            WHITE,
                            0.56 * a,
                            NORMAL,
                            LEFT,
                        );
                    }
                    let area = rect(
                        left + if group { 5. } else { 0. },
                        y + if group { 19. } else { 0. },
                        width,
                        m.heights[i],
                    );
                    c.wrapped(
                        e.body.view(),
                        area,
                        14.,
                        WHITE,
                        if !e.message || e.has_text { 0.94 } else { 0.59 } * a,
                        NORMAL,
                    );
                }
                y = end;
            }
        });
        thumb(c, bounds, m.detail_limit, m.detail_scroll, a);
        for (kind, x, enabled) in [
            (Kind::Remove, left, self.allow_delete),
            (Kind::Copy, left + 40., active.has_text),
        ] {
            let r = rect(x, footer, 32., 32.);
            let hit = if enabled {
                v.hit(r, kind, active.id)
            } else {
                -2
            };
            c.round(r, 16., WHITE, (0.07 + 0.10 * v.hot(hit)) * a);
            symbol(
                c,
                kind,
                x + 16.,
                footer + 16.,
                if enabled { 0.91 } else { 0.3 } * a,
                enabled && self.copied == hit,
            );
        }
        if self.allow_open && !active.ai {
            let r = rect(right - 82., footer, 82., 32.);
            let hit = v.hit(r, Kind::Open, active.id);
            c.round(r, 16., WHITE, (0.98 - 0.16 * v.hot(hit)) * a);
            let text = if active.message {
                v.tr("打开应用", "Open app")
            } else {
                v.tr("打开", "Open")
            };
            c.label(&text, r, 12., 0x101217, a, SEMIBOLD, CENTER);
        }
    }
}

fn lens_island_columns(c: Canvas, p: &Inbox, m: &mut Metrics) {
    let v = &p.controls;
    let w = p.w;
    let h = p.h;
    let a = v.alpha;
    if a < 0.01 || w < 265. || h < 160. {
        return;
    }
    let dual = w >= 540.;
    let detail_only = !dual && p.current < p.groups;
    let top = if w < 454. {
        m.field = v.filters(&c, w, 32.);
        62.
    } else {
        40.
    };
    let rail = dual && p.rail;
    let inner = w - 34.;
    let split = if dual {
        w - 14.
            - if rail {
                53.
            } else {
                (inner * p.share).clamp(228., inner - 170.)
            }
    } else {
        0.
    };
    m.divider = if detail_only { w } else { split };
    if dual {
        let center = (top + h - 14.) * 0.5;
        let toggle = v.hit(rect(split - 6., center - 14., 12., 28.), Kind::Fold, 0);
        let lit = if rail {
            1.
        } else {
            let grip = v.hit(rect(split - 6., top, 12., h - top - 14.), Kind::Split, 0);
            v.hot(grip).max(v.hot(toggle))
        };
        c.line(
            split,
            top,
            split,
            h - 14.,
            WHITE,
            (0.12 + 0.26 * lit) * a,
            1. + 0.6 * lit,
        );
        if lit > 0. {
            c.round(
                rect(split - 6., center - 13., 12., 26.),
                6.,
                0x222224,
                a * lit,
            );
            let dx = if rail { -2. } else { 2. };
            for d in [-4., 4.] {
                c.line(
                    split - dx,
                    center + d,
                    split + dx,
                    center,
                    WHITE,
                    0.84 * a * lit,
                    1.3,
                );
            }
        }
        c.image(p.glow, rect(1., top - 10., split - 8., h - top), a, 0.);
    }
    if !detail_only {
        p.list(&c, m, top, rail);
    }
    if p.current >= p.groups {
        m.detail_limit = 0.;
        if dual {
            c.label(
                &v.tr("选择一条通知查看详情", "Select a notification"),
                rect(20., h * 0.49, split - 40., 23.),
                13.,
                WHITE,
                0.47 * a,
                NORMAL,
                CENTER,
            );
        }
    } else {
        p.detail(&c, m, top, dual);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_island_inbox_fallback(c: Canvas, x: f32, y: f32, a: f32, kind: u32) {
    let line = |x1, y1, x2, y2| c.line(x + x1, y + y1, x + x2, y + y2, WHITE, 0.92 * a, 1.4);
    let bg = match kind {
        1 => 0x5472ed,
        2 => 0x2f8c6a,
        3 => 0xc04d53,
        4 => 0x8264a5,
        _ => 0x6e778d,
    };
    c.round(rect(x, y, 26., 26.), 7., bg, 0.75 * a);
    match kind {
        1 => {
            line(13., 18., 13., 7.);
            line(9., 11., 13., 7.);
            line(13., 7., 17., 11.);
        }
        2 => {
            line(7., 13., 11., 17.);
            line(11., 17., 19., 9.);
        }
        3 => {
            c.arc(x + 13., y + 13., 5.5, 7., 0., 360., WHITE, 0.92 * a);
            line(13., 10., 13., 13.);
            line(13., 13., 16., 13.);
        }
        4 => {
            c.round(rect(x + 7., y + 8., 12., 11.), 2., WHITE, 0.23 * a);
            line(8., 11., 18., 11.);
            line(10., 7., 10., 10.);
            line(16., 7., 16., 10.);
            line(11., 15., 15., 15.);
        }
        _ => {
            c.round(rect(x + 9., y + 7., 8., 10.), 4., WHITE, 0.92 * a);
            line(8., 16., 18., 16.);
            line(12., 19., 14., 19.);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::paint::probe::Probe;
    use super::*;
    struct Log {
        actions: Vec<(Rect, Kind, u64)>,
        rows: Vec<usize>,
    }
    unsafe extern "C" fn add(ctx: *mut c_void, r: Rect, k: Kind, id: u64) -> i32 {
        let log = unsafe { &mut *ctx.cast::<Log>() };
        let hit = 170 + log.actions.len() as i32;
        log.actions.push((r, k, id));
        hit
    }
    unsafe extern "C" fn read(ctx: *mut c_void, i: usize) -> Row {
        unsafe { &mut *ctx.cast::<Log>() }.rows.push(i);
        Row {
            id: i as u64 + 1,
            count: 3,
            title: Text::default(),
            age: Text::default(),
            preview: Text::default(),
            unread: true,
        }
    }
    unsafe extern "C" fn icon(_: *mut c_void, _: usize, _: Rect, _: f32) {}
    #[test]
    fn cached_glow_fades_and_stays_premultiplied() {
        let mut pixels = [0; 128 * 80];
        lens_island_inbox_glow(0xff8000, &mut pixels);
        assert_eq!(pixels[37 * 128 + 51], 0x2c2c1600);
        assert_eq!(pixels[0], 0);
        assert!(pixels.iter().all(|p| ((p >> 16) & 255) <= (p >> 24)));
    }
    #[test]
    fn hidden_text_has_no_copy_action_and_only_visible_rows_are_borrowed() {
        let mut log = Log {
            actions: Vec::new(),
            rows: Vec::new(),
        };
        let ctx = (&mut log as *mut Log).cast();
        let mut probe = Probe::default();
        let controls = Controls {
            ctx,
            add,
            query: Text::default(),
            hover: Hover::default(),
            filter: 0,
            slide: 0.,
            alpha: 1.,
            en: true,
            searching: false,
        };
        let mut p = Inbox {
            controls,
            ctx,
            row: read,
            icon,
            glow: std::ptr::null(),
            groups: 100,
            current: 0,
            count: 100,
            today: 0,
            selected: 1,
            identity: Text::default(),
            items: [Detail::default(); DETAIL_ROWS],
            copied: -1,
            w: 760.,
            h: 330.,
            share: 0.405,
            rail: false,
            unread: false,
            menu: false,
            allow_open: true,
            allow_delete: true,
            previous: false,
            terms: false,
        };
        p.items[0] = Detail {
            id: 1,
            ai: true,
            message: true,
            ..Default::default()
        };
        let mut m = Metrics {
            list_scroll: 25.,
            ..Default::default()
        };
        lens_island_columns(probe.canvas(), &p, &mut m);
        assert_eq!(probe.depth, 0);
        assert_eq!(log.rows, &[0, 1, 2, 3, 4, 5, 0]);
        assert!(
            log.actions
                .iter()
                .all(|(_, k, _)| !matches!(k, Kind::Open | Kind::Copy | Kind::Pick))
        );
        assert!(
            log.actions
                .iter()
                .any(|(r, k, _)| *k == Kind::Select && r.h == 25.)
        );
        log.actions.clear();
        p.items[0].ai = false;
        p.items[1] = Detail {
            id: 2,
            has_text: true,
            ..Default::default()
        };
        p.items[2].id = 3;
        p.selected = 2;
        p.w = 440.;
        lens_island_columns(probe.canvas(), &p, &mut m);
        assert_eq!(probe.depth, 0);
        for kind in [Kind::Open, Kind::Copy, Kind::Remove] {
            assert!(log.actions.iter().any(|(_, k, id)| *k == kind && *id == 2));
        }
        assert!(log.actions.iter().any(|(_, k, _)| *k == Kind::Back));
        assert!(log.actions.iter().all(|(_, k, _)| *k != Kind::Select));
    }
}

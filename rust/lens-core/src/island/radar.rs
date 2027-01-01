//! AIHOT reset cards. Rendering and input use identical DIP geometry.
use super::{
    forecast::{Phase, Product, date},
    paint::*,
    timing::{Hover, lens_island_highlight},
};
const FIRST_ROW: i32 = 156;
const FIRST_CHOICE: i32 = 158;
const REFRESH: i32 = 164;
const MUTED: u32 = 0xb6bcc8;
const AMBER: u32 = 0xffc980;
const BRIGHT: u32 = 0xf6f7fc;
const TOP: f32 = 306.;
#[repr(C)]
pub struct Layout {
    refresh: f32,
    left: f32,
    step: f32,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_radar_layout(w: f32) -> Layout {
    let left = if w < 345. { 63. } else { 87. };
    Layout {
        refresh: if w < 378. { 28. } else { 66. },
        left,
        step: (w - 18. - left) / 6.,
    }
}
fn card(w: f32, i: usize) -> Rect {
    rect(16., 60. + 123. * i as f32, w - 32., 115.)
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_radar_hit(x: f32, y: f32, w: f32, disabled: bool) -> i32 {
    if w < 265. {
        return 299;
    }
    let l = lens_island_radar_layout(w);
    if !disabled && rect(w - 16. - l.refresh, 30., l.refresh, 27.).contains(x, y) {
        return REFRESH;
    }
    for i in 0..2 {
        if card(w, i).contains(x, y) {
            return FIRST_ROW + i as i32;
        }
    }
    if rect(l.left, TOP, w - 18. - l.left, 28.).contains(x, y) {
        return FIRST_CHOICE + (((x - l.left) / l.step) as i32).clamp(0, 5);
    }
    299
}
#[repr(C)]
pub struct Snapshot {
    products: [Product; 2],
    now: i64,
    intervals: [i32; 6],
    interval: i32,
    previous: i32,
    hover: Hover,
    w: f32,
    alpha: f32,
    selection: f32,
    en: bool,
    loading: bool,
    limited: bool,
    save_failed: bool,
}
const _: () = assert!(size_of::<Product>() == 120 && size_of::<Snapshot>() == 320);
fn glyph(c: &Canvas, i: usize, x: f32, y: f32, color: u32, a: f32) {
    c.round(rect(x, y, 33., 33.), 10., color, 0.12 * a);
    if i == 0 {
        for sign in [-1., 1.] {
            c.line(
                x + 8.5,
                y + 16.5 + sign * 5.,
                x + 14.,
                y + 16.5,
                color,
                a,
                2.05,
            );
        }
        c.round(rect(x + 15.5, y + 20.5, 9., 2.), 1., color, a);
    } else {
        c.poly(
            &[
                x + 5.5,
                y + 22.,
                x + 10.,
                y + 17.5,
                x + 14.5,
                y + 9.,
                x + 18.5,
                y + 9.,
                x + 23.,
                y + 17.5,
                x + 27.5,
                y + 22.,
                x + 24.,
                y + 23.,
                x + 19.5,
                y + 19.,
                x + 16.5,
                y + 14.,
                x + 13.5,
                y + 19.,
                x + 9.,
                y + 23.,
            ],
            color,
            a,
            0.65,
        );
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_island_radar(c: Canvas, v: &Snapshot) {
    let w = v.w;
    let a = v.alpha;
    let en = v.en;
    if a <= 0.01 || w < 265. {
        return;
    }
    let hot = |id| lens_island_highlight(&v.hover, id);
    let tr = |zh: &str, en_us: &str| wide(if en { en_us } else { zh });
    let narrow = w < 378.;
    let draw = |s: &[u16], r: Rect, size: f32, color, opacity: f32, weight, align| {
        if r.w < 1. || s.is_empty() {
            return;
        }
        let natural = c.measure(s, size, weight);
        let size = if natural > r.w - 1. {
            ((r.w - 1.) * size / natural).max(9.)
        } else {
            size
        };
        c.fitted(s, r, size, color, opacity * a, weight, align);
    };
    let failed = v.products.iter().any(|p| p.failed);
    let stale = failed || v.products.iter().any(|p| p.degraded);
    let cache = v.products.each_ref().map(|p| wide(&date(p.fetched)));
    let stamp = cache.iter().max().unwrap();
    draw(
        &tr("重置预告", "Reset forecast"),
        rect(19., 30., if en { 114. } else { 88. }, 26.),
        15.,
        BRIGHT,
        1.,
        SEMIBOLD,
        LEFT,
    );
    let l = lens_island_radar_layout(w);
    let bw = l.refresh;
    let bx = w - 16. - bw;
    let mut badge = wide(if w < 345. {
        "UTC+8"
    } else if narrow || en {
        "AIHOT · UTC+8"
    } else {
        "AIHOT · 北京时间"
    });
    if v.loading {
        badge.extend(tr("  更新中…", "  Updating…"));
    } else if v.limited {
        badge = tr("请求受限，稍后再试", "Try again later");
    } else if v.save_failed {
        badge = tr("刷新间隔未能保存", "Could not save interval");
    } else if stale {
        badge.extend(if failed {
            tr("  更新失败", "  Offline")
        } else {
            tr("  核验延迟", "  Delayed")
        });
    } else if stamp.len() == 16 {
        badge.extend(wide("  "));
        badge.extend(&stamp[if narrow { 11 } else { 5 }..]);
        if !en && !narrow {
            badge.extend(wide(" 更新"));
        }
    }
    let left = if en { 134. } else { 104. };
    draw(
        &badge,
        rect(left, 31., bx - left - 8., 25.),
        10.5,
        if v.loading {
            0x65e5c3
        } else if stale || v.save_failed || v.limited {
            0xffc680
        } else {
            0xb8bcc7
        },
        0.95,
        NORMAL,
        RIGHT,
    );
    let disabled = v.loading || v.limited;
    let hi = if disabled { 0. } else { hot(REFRESH) };
    let opacity = if disabled { 0.42 } else { 0.88 + 0.12 * hi };
    c.round(rect(bx, 30., bw, 27.), 9., WHITE, (0.09 + 0.10 * hi) * a);
    let cx = bx + if narrow { 14. } else { 13. };
    let cy = 43.5;
    c.arc(cx, cy, 4.6, 6., 92., 325., WHITE, opacity * a);
    c.line(cx + 5., cy - 2., cx + 5., cy - 6., WHITE, opacity * a, 1.4);
    c.line(cx + 5., cy - 2., cx + 1., cy - 2., WHITE, opacity * a, 1.4);
    if !narrow {
        draw(
            &tr("刷新", "Refresh"),
            rect(bx + 22., 30., bw - 26., 27.),
            if en { 10. } else { 11. },
            WHITE,
            opacity,
            SEMIBOLD,
            CENTER,
        );
    }
    for (i, p) in v.products.iter().enumerate() {
        let r = card(w, i);
        let y = r.y;
        let tint = if i == 0 { 0x65e5c3 } else { 0x9ebcff };
        let f = p.forecast(v.now, en);
        let pending = f.phase == Phase::Pending;
        let dated = matches!(f.phase, Phase::Planned | Phase::Window);
        let hi = hot(FIRST_ROW + i as i32);
        let estimate = &wide(&f.estimate);
        let left = if narrow { 26. } else { 30. };
        let right = w - left;
        let span = right - left;
        let start = left + 40.;
        let color = if p.failed || pending {
            AMBER
        } else if dated {
            tint
        } else {
            MUTED
        };
        c.round(r, 15., WHITE, (0.078 + 0.057 * hi) * a);
        if dated {
            c.round(r, 15., tint, 0.04 * a);
        }
        glyph(&c, i, left, y + 4., tint, a);
        let mut title = wide(if i == 0 { "Codex" } else { "Antigravity" });
        if p.fetched > 0 && p.credit && f.phase != Phase::Missing {
            title.extend(tr(" · 发卡", " · Credits"));
        }
        let size = if narrow { 12.5 } else { 14. };
        let tw =
            (c.measure(&title, size, SEMIBOLD) + 3.).min(span * if narrow { 0.43 } else { 0.46 });
        draw(
            &title,
            rect(start, y + 8., tw, 24.),
            size,
            BRIGHT,
            1.,
            SEMIBOLD,
            LEFT,
        );
        let edge = right - if narrow { 0. } else { 14. };
        let state = &wide(&f.state);
        if !state.is_empty() {
            let sw = (edge - start - tw - 5.).min(c.measure(state, 11., SEMIBOLD) + 18.);
            if sw > 14. {
                c.round(rect(edge - sw, y + 9., sw, 22.), 11., color, 0.115 * a);
                draw(
                    state,
                    rect(edge - sw + 5., y + 9., sw - 10., 22.),
                    11.,
                    color,
                    1.,
                    SEMIBOLD,
                    CENTER,
                );
            }
        }
        if !narrow {
            for d in [-3., 3.] {
                c.line(
                    right - 5.,
                    y + 20. + d,
                    right - 2.,
                    y + 20.,
                    BRIGHT,
                    (0.55 + 0.45 * hi) * a,
                    1.2,
                );
            }
        }
        let main = if narrow {
            15.5
        } else if dated {
            18.5
        } else {
            16.
        };
        let more = !estimate.is_empty() || pending || f.phase == Phase::Window;
        draw(
            &wide(&f.headline),
            rect(left, y + if more { 37. } else { 45. }, span, 25.),
            main,
            if dated {
                tint
            } else if pending {
                BRIGHT
            } else {
                0xd5d8e0
            },
            1.,
            SEMIBOLD,
            LEFT,
        );
        if !estimate.is_empty() {
            let hint = tr("AIHOT 推算", "AIHOT estimate");
            let size = if narrow { 10. } else { 11. };
            let hw = c.measure(&hint, size, SEMIBOLD) + 2.;
            if narrow && c.measure(estimate, size, NORMAL) + hw + 8. > span {
                draw(
                    &hint,
                    rect(left, y + 61., span, 12.),
                    9.5,
                    AMBER,
                    0.98,
                    SEMIBOLD,
                    LEFT,
                );
                draw(
                    estimate,
                    rect(left, y + 73., span, 13.),
                    10.5,
                    AMBER,
                    0.98,
                    NORMAL,
                    LEFT,
                );
            } else {
                draw(
                    &hint,
                    rect(left, y + 62., hw, 19.),
                    size,
                    AMBER,
                    0.98,
                    SEMIBOLD,
                    LEFT,
                );
                draw(
                    estimate,
                    rect(left + hw + 8., y + 62., span - hw - 8., 19.),
                    if narrow { 10.5 } else { 12. },
                    AMBER,
                    0.98,
                    NORMAL,
                    LEFT,
                );
            }
        } else if pending || f.phase == Phase::Window {
            let text = if pending {
                tr("等待来源确认结果", "Awaiting a new report")
            } else {
                tr("尚未确认实际重置时间", "No confirmed reset yet")
            };
            draw(
                &text,
                rect(left, y + 62., span, 19.),
                11.,
                MUTED,
                0.9,
                NORMAL,
                LEFT,
            );
        }
        c.line(left, y + 87., right, y + 87., WHITE, 0.085 * a, 1.);
        if p.fetched > 0 {
            let count = wide(&format!(
                "{}{}{}",
                if en {
                    "90d · "
                } else if narrow {
                    "90天 "
                } else {
                    "90 天自动重置 "
                },
                p.count,
                if en { " resets" } else { " 次" }
            ));
            let size = if narrow { 10. } else { 11. };
            let cw = (span * 0.39).min(c.measure(&count, size, NORMAL) + 2.);
            let delayed = p.failed || p.degraded;
            let mut last = wide(&p.last(en, narrow));
            if delayed && cache[i].len() == 16 {
                last.extend(tr("  ·  缓存 ", "  ·  Saved "));
                last.extend(&cache[i][if narrow { 11 } else { 5 }..]);
            }
            draw(
                &last,
                rect(left, y + 89., span - cw - 6., 22.),
                size,
                if delayed { AMBER } else { MUTED },
                0.94,
                NORMAL,
                LEFT,
            );
            draw(
                &count,
                rect(right - cw, y + 89., cw, 22.),
                size,
                MUTED,
                0.94,
                NORMAL,
                RIGHT,
            );
        } else {
            draw(
                &tr("点按查看 AIHOT 来源", "View source on AIHOT"),
                rect(left, y + 89., span, 22.),
                11.,
                MUTED,
                0.9,
                NORMAL,
                LEFT,
            );
        }
    }
    let left = l.left;
    let step = l.step;
    let text = if w < 345. {
        tr("间隔", "Every")
    } else {
        tr("刷新间隔", "Refresh")
    };
    draw(
        &text,
        rect(20., TOP, left - 23., 28.),
        11.,
        MUTED,
        1.,
        NORMAL,
        LEFT,
    );
    c.round(rect(left, TOP, w - 18. - left, 28.), 9., BRIGHT, 0.075 * a);
    for (i, &value) in v.intervals.iter().enumerate() {
        let active = value == v.interval;
        let x = left + i as f32 * step;
        let hi = hot(FIRST_CHOICE + i as i32);
        if active {
            let shift = v
                .intervals
                .iter()
                .position(|&n| n == v.previous)
                .map_or(0., |k| (k as f32 - i as f32) * step * (1. - v.selection));
            c.round(
                rect(x + 2. + shift, TOP + 2., step - 4., 24.),
                7.,
                WHITE,
                0.21 * a,
            );
        } else if hi > 0. {
            c.round(
                rect(x + 2., TOP + 2., step - 4., 24.),
                7.,
                WHITE,
                0.11 * hi * a,
            );
        }
        let compact = en || w < 395.;
        let (number, unit) = if value < 60 {
            (value, if compact { "m" } else { "分钟" })
        } else {
            (value / 60, if compact { "h" } else { "小时" })
        };
        draw(
            &wide(&format!("{number}{unit}")),
            rect(x + 1., TOP, step - 2., 28.),
            if w < 345. { 10. } else { 11. },
            BRIGHT,
            if active { 1. } else { 0.70 },
            if active { SEMIBOLD } else { NORMAL },
            CENTER,
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cards_refresh_and_all_six_intervals_have_disjoint_targets() {
        for w in [265., 280., 344., 345., 377., 378., 480.] {
            let l = lens_island_radar_layout(w);
            let x = w - 16. - l.refresh / 2.;
            let hit = |x, y| lens_island_radar_hit(x, y, w, false);
            assert_eq!(hit(x, 43.), REFRESH);
            assert_eq!(lens_island_radar_hit(x, 43., w, true), 299);
            assert_eq!(hit(x, 57.), 299);
            for (y, id) in [
                (60., 156),
                (140., 156),
                (175., 299),
                (183., 157),
                (219., 157),
                (298., 299),
                (305., 299),
                (334., 299),
            ] {
                assert_eq!(hit(x, y), id);
            }
            assert_eq!(hit(15.9, 90.), 299);
            assert_eq!(hit(w - 16., 219.), 299);
            assert_eq!(hit(l.left - 0.01, 320.), 299);
            assert_eq!(hit(w - 18., 320.), 299);
            for i in 0..6 {
                for y in [306., 320., 333.99] {
                    assert_eq!(hit(l.left + (i as f32 + 0.5) * l.step, y), FIRST_CHOICE + i);
                }
            }
        }
        assert_eq!(lens_island_radar_hit(90., 90., 264., false), 299);
    }
}

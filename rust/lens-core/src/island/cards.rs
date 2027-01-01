//! Expanded cards consume bounded UI snapshots only. No sampling or device I/O.
use super::{Text, paint::*};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Workspace {
    width: f32,
    height: f32,
    scale: f32,
    centered: f32,
    max_height: f32,
    next_x: f32,
    almanac: bool,
}
fn widget(id: i32, almanac: bool) -> (f32, f32) {
    match id {
        0 | 4 => (232., 144.),
        1 if almanac => (208., 208.),
        1 => (300., 144.),
        2 => (130., 154.),
        3 => (276., 144.),
        5 | 6 => (200., 144.),
        _ => (180., 144.),
    }
}
/// # Safety
/// The host borrows its expanded widget array for this call. No layout data
/// points back into the original array.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_island_workspace(
    items: *const i32,
    count: usize,
    almanac: bool,
    available: f32,
    live_width: f32,
    dpi: u32,
) -> Workspace {
    let ids = if count == 0 {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(items, count) }
    };
    let mut desired = if count == 0 {
        372.
    } else {
        36. + (count - 1) as f32 * 18.
    };
    let mut max_height = 144_f32;
    for &id in ids {
        let (w, h) = widget(id, almanac);
        desired += w;
        max_height = max_height.max(h);
    }
    let fit = if count == 0 {
        1.
    } else {
        (available / desired).min(1.)
    };
    let width = desired * fit;
    let height = 30. + (max_height + 14.) * fit;
    let scale = (width / desired).clamp(0.01, 1.);
    // Keep the settled row stationary under the shell spring. Match the
    // integer HWND center so one pixel cannot alternate the text antialiasing.
    let dpi = dpi.max(1) as f32;
    let half = |w: f32| (w * dpi / 96.).round() as i32 / 2;
    let centered = (half(live_width) - half(width)) as f32 / (dpi / 96.);
    Workspace {
        width,
        height,
        scale,
        centered,
        max_height,
        next_x: 18.,
        almanac,
    }
}
fn lens_island_next_card(row: &mut Workspace, id: i32) -> Rect {
    let (w, h) = widget(id, row.almanac);
    let r = rect(
        row.next_x,
        30. / row.scale + (row.max_height - h) / 2.,
        w,
        h,
    );
    row.next_x += w + 18.;
    r
}

// Keep the geometry that produced the visible frame until the next render.
// Hit testing must follow that frame, including slide and DPI centering.
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Region {
    area: Rect,
    id: i32,
}
#[repr(C)]
#[derive(Default)]
struct Map {
    slots: [Region; 5],
    count: u32,
    scale: f32,
    shift: f32,
    almanac: bool,
}
#[repr(C)]
struct Deck {
    ctx: *mut std::ffi::c_void,
    draw: unsafe extern "C" fn(*mut std::ffi::c_void, i32, Rect, f32, f32),
    ids: *const i32,
    count: usize,
    row: Workspace,
    w: f32,
    alpha: f32,
    slide: f32,
    en: bool,
}
const _: () = assert!(size_of::<Map>() == 116 && size_of::<Deck>() == 80);
impl Map {
    fn project(&self, r: Rect) -> Rect {
        rect(
            r.x * self.scale + self.shift,
            r.y * self.scale,
            r.w * self.scale,
            r.h * self.scale,
        )
    }
    fn slots(&self) -> &[Region] {
        &self.slots[..(self.count as usize).min(self.slots.len())]
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_cards(c: Canvas, d: &Deck) -> Map {
    let mut map = Map::default();
    if d.alpha <= 0.01 {
        return map;
    }
    if d.count == 0 {
        lens_island_empty_row(c, d.w, d.alpha, d.en);
        return map;
    }
    if d.ids.is_null() || d.count > map.slots.len() {
        return map;
    }
    let ids = unsafe { std::slice::from_raw_parts(d.ids, d.count) };
    let mut row = d.row;
    map.scale = row.scale;
    map.shift = d.slide + row.centered;
    map.almanac = row.almanac;
    let slide = map.shift / map.scale;
    c.scale(map.scale);
    c.offset(slide, 0.);
    for &id in ids {
        let area = lens_island_next_card(&mut row, id);
        map.slots[map.count as usize] = Region {
            area: map.project(area),
            id,
        };
        map.count += 1;
        let draw = || unsafe { (d.draw)(d.ctx, id, area, d.alpha, slide) };
        if matches!(id, 0 | 2) {
            c.clip(area, draw);
        } else {
            draw();
        }
    }
    c.scale(1.);
    c.offset(d.slide, 0.);
    map
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_over_todos(map: &Map, x: f32, y: f32) -> bool {
    map.slots()
        .iter()
        .any(|r| r.id == 4 && r.area.contains(x, y))
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_card_hit(
    map: &Map,
    actions: *const Region,
    count: usize,
    x: f32,
    y: f32,
    edit: bool,
    away: bool,
) -> i32 {
    if !actions.is_null() && count > 0 {
        for r in unsafe { std::slice::from_raw_parts(actions, count) } {
            if map.project(r.area).contains(x, y) {
                return r.id;
            }
        }
    }
    for r in map.slots().iter().filter(|r| r.area.contains(x, y)) {
        if r.id == 6 && edit {
            return 1006;
        }
        if r.id == 1 && map.almanac {
            let k = map.scale;
            let today = rect(r.area.x + 51. * k, r.area.y + 54. * k, 106. * k, 96. * k);
            return if away && today.contains(x, y) {
                942
            } else {
                950
            };
        }
    }
    0
}
#[repr(C)]
struct HistoryAction {
    r: Rect,
    kind: u32,
    id: u64,
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_history_hit(
    rows: *const HistoryAction,
    count: usize,
    x: f32,
    y: f32,
) -> i32 {
    if rows.is_null() || count == 0 {
        return 299;
    }
    unsafe { std::slice::from_raw_parts(rows, count) }
        .iter()
        .position(|v| v.r.contains(x, y))
        .map_or(299, |i| 170 + i as i32)
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_reminder_hit(rows: *const Rect, count: usize, x: f32, y: f32) -> i32 {
    if rows.is_null() || count == 0 {
        return 299;
    }
    unsafe { std::slice::from_raw_parts(rows, count) }
        .iter()
        .position(|r| r.contains(x, y))
        .map_or(299, |i| {
            if x < 48. {
                500 + i as i32
            } else {
                520 + i as i32
            }
        })
}

fn lens_island_empty_row(c: Canvas, w: f32, alpha: f32, english: bool) {
    c.fitted(
        &wide(if english {
            "No enabled widgets"
        } else {
            "暂无启用的组件"
        }),
        rect(24., 90., w - 48., 26.),
        16.,
        WHITE,
        alpha,
        MEDIUM,
        LEFT,
    );
    c.fitted(
        &wide(if english {
            "Enable music in island settings"
        } else {
            "可在灵动岛设置中启用音乐"
        }),
        rect(24., 122., w - 48., 22.),
        12.,
        0xa1a1a6,
        alpha,
        MEDIUM,
        LEFT,
    );
}

#[repr(C)]
pub struct Event {
    year: i32,
    month: i32,
    day: i32,
    weekday: i32,
    delta: i32,
    up: bool,
    english: bool,
}
#[repr(C)]
pub struct Reading {
    number: [u16; 16],
    unit: [u16; 8],
    date: [u16; 48],
}
fn terminated<const N: usize>(value: &str) -> [u16; N] {
    let mut units = [0; N];
    for (dst, src) in units[..N - 1].iter_mut().zip(value.encode_utf16()) {
        *dst = src;
    }
    units
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_island_countdown_read(e: Event) -> Reading {
    if e.year == 0 {
        let label = match (e.up, e.english) {
            (true, true) => "Start date not set",
            (true, false) => "未设置起始日",
            (false, true) => "Target date not set",
            _ => "未设置目标日",
        };
        return Reading {
            number: terminated("—"),
            unit: [0; 8],
            date: terminated(label),
        };
    }
    let days = if e.up {
        e.delta.unsigned_abs()
    } else {
        e.delta.max(0) as u32
    };
    let unit = if !e.english {
        "天"
    } else if days == 1 {
        "day"
    } else {
        "days"
    };
    let date = format!("{}.{:02}.{:02}", e.year, e.month, e.day);
    let phrase = |en: &str, zh: &str| format!("{}{date}", if e.english { en } else { zh });
    let date = match (e.delta, e.up) {
        (0, _) => phrase("Today  ·  ", "今天  ·  "),
        (d, true) if d < 0 => phrase("Since  ", "开始于  "),
        (_, true) => phrase("Starts  ", "将开始于  "),
        (d, false) if d < 0 => phrase("Ended  ", "已结束  ·  "),
        _ => {
            let days = if e.english {
                ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]
            } else {
                ["周日", "周一", "周二", "周三", "周四", "周五", "周六"]
            };
            format!("{date}  ·  {}", days[e.weekday.rem_euclid(7) as usize])
        }
    };
    Reading {
        number: terminated(&days.to_string()),
        unit: terminated(unit),
        date: terminated(&date),
    }
}
#[repr(C)]
pub struct Countdown {
    title: Text,
    number: Text,
    unit: Text,
    date: Text,
    text: u32,
    background: u32,
    solid: u32,
    text_alpha: u32,
    background_alpha: u32,
    solid_alpha: u32,
    violet: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_countdown(c: Canvas, card: Rect, v: &Countdown, alpha: f32) {
    if alpha <= 0.01 {
        return;
    }
    c.clip(card, || {
        let (saved, default, a) = if v.violet {
            (v.solid, 0x8264a5, v.solid_alpha)
        } else {
            (v.background, 0x2183c0, v.background_alpha)
        };
        let accent = if saved == default { 0xff7868 } else { saved };
        let ink = if !v.violet && v.text != 0x262626 {
            v.text
        } else {
            accent
        };
        let tint = alpha * a as f32 / 255.;
        let Rect { x, y, w, .. } = card;
        let title = c.fit(v.title.view(), w - 33., 16., SEMIBOLD);
        let tx = x + (w - c.measure(&title, 16., SEMIBOLD) - 22.) / 2.;
        c.round(rect(tx, y + 17., 15., 14.), 3., accent, tint);
        c.round(rect(tx + 3., y + 15., 2., 4.), 1., accent, tint);
        c.round(rect(tx + 10., y + 15., 2., 4.), 1., accent, tint);
        c.round(rect(tx + 2., y + 21., 11., 8.), 1.3, 0x101012, tint);
        c.round(rect(tx + 4., y + 23., 3., 3.), 0.6, accent, tint);
        c.label(
            &title,
            rect(tx + 22., y + 10., w - 22., 26.),
            16.,
            ink,
            if v.violet {
                tint
            } else {
                alpha * v.text_alpha as f32 / 255.
            },
            SEMIBOLD,
            LEFT,
        );
        let unit = if v.unit.size == 0 {
            0.
        } else {
            c.measure(v.unit.view(), 16., SEMIBOLD) + 6.
        };
        let measured = c.measure(v.number.view(), 64., BOLD);
        let size = 64. * ((w - 18. - unit) / measured.max(1.)).min(1.);
        let digits = c.measure(v.number.view(), size, BOLD);
        let left = x + (w - digits - unit) / 2.;
        c.label(
            v.number.view(),
            rect(left - 3., y + 33., digits + 6., 76.),
            size,
            WHITE,
            alpha,
            BOLD,
            CENTER,
        );
        c.label(
            v.unit.view(),
            rect(left + digits + 6., y + 59. + size * 0.28, unit, 23.),
            16.,
            WHITE,
            0.8 * alpha,
            SEMIBOLD,
            LEFT,
        );
        c.label(
            v.date.view(),
            rect(x + 4., y + 107., w - 8., 24.),
            13.,
            WHITE,
            0.62 * alpha,
            MEDIUM,
            CENTER,
        );
    });
}

#[repr(C)]
pub struct Battery {
    name: Text,
    kind: u32,
    percent: i32,
    charging: bool,
}
#[repr(C)]
pub struct Performance {
    readings: [f64; 3],
    devices: [Battery; 3],
    count: u32,
    pending: bool,
    english: bool,
}
fn glyph(c: &Canvas, kind: u32, x: f32, y: f32, s: f32, a: f32) {
    let line = |x1: f32, y1: f32, x2: f32, y2: f32, thick: f32| {
        c.line(
            x + x1 * s,
            y + y1 * s,
            x + x2 * s,
            y + y2 * s,
            WHITE,
            a,
            thick * s,
        )
    };
    match kind {
        0 => {
            c.arc(x, y - 3. * s, 5.8 * s, 7.3 * s, 270., 180., WHITE, a);
            c.arc(x, y + 3. * s, 5.8 * s, 7.3 * s, 90., 180., WHITE, a);
            line(-6.55, -3., -6.55, 3., 1.6);
            line(6.55, -3., 6.55, 3., 1.6);
            line(0., -6., 0., -2., 2.);
        }
        1 => {
            line(-11., -7., 11., -7., 1.6);
            line(11., -7., 11., 7., 1.6);
            line(-11., 7., 11., 7., 1.6);
            line(-11., -7., -11., 7., 1.6);
            for i in -2..=2 {
                for j in 0..2 {
                    c.round(
                        rect(
                            x + (3.7 * i as f32 - 0.9) * s,
                            y + (3.25 * j as f32 - 4.5) * s,
                            1.8 * s,
                            1.8 * s,
                        ),
                        0.4 * s,
                        WHITE,
                        a,
                    );
                }
            }
            line(-5., 3.5, 5., 3.5, 1.6);
        }
        _ => {
            line(-5., -5., 5., 5., 2.);
            line(5., 5., 0., 10., 2.);
            line(0., 10., 0., -10., 2.);
            line(0., -10., 5., -5., 2.);
            line(5., -5., -5., 5., 2.);
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_island_performance(c: Canvas, card: Rect, p: &Performance, alpha: f32) {
    if alpha <= 0.01 || card.w <= 0. || card.h <= 0. {
        return;
    }
    let s = 1_f32.min(card.w / 276.).min(card.h / 144.);
    let width = 276. * s;
    let left = card.x + (card.w - width) / 2.;
    let top = card.y + (card.h - 144. * s) / 2.;
    let ring = |x: f32, y: f32, value: Option<f64>, color: u32, charging: bool| {
        c.arc(x, y, 16.5 * s, 23. * s, 0., 360., WHITE, 0.12 * alpha);
        if let Some(percent) = value.filter(|&n| n > 0.) {
            let sweep = percent as f32 * 3.6;
            c.arc(x, y, 16.5 * s, 23. * s, 0., sweep, color, alpha);
            if sweep < 360. {
                let angle = sweep * std::f32::consts::PI / 180.;
                let end_x = x + angle.sin() * 19.75 * s;
                let end_y = y - angle.cos() * 19.75 * s;
                c.ellipse(
                    rect(x - 3.25 * s, y - 23. * s, 6.5 * s, 6.5 * s),
                    color,
                    alpha,
                );
                c.ellipse(
                    rect(end_x - 3.25 * s, end_y - 3.25 * s, 6.5 * s, 6.5 * s),
                    color,
                    alpha,
                );
            }
        }
        if charging {
            let bx = x + if value.is_some() { 31. * s } else { 0. };
            let k = if value.is_some() { s } else { 1.45 * s };
            c.poly(
                &[
                    bx + k,
                    y - 6. * k,
                    bx - 4. * k,
                    y + k,
                    bx - k,
                    y + k,
                    bx - 2. * k,
                    y + 6. * k,
                    bx + 4. * k,
                    y - k,
                    bx + k,
                    y - k,
                ],
                0x6fe3b0,
                alpha,
                0.,
            );
            if value.is_none() {
                return;
            }
        }
        let text = value.map_or_else(|| wide("—"), |n| wide(&format!("{}%", n.round() as u32)));
        c.label(
            &text,
            rect(x - 25. * s, y - 16. * s, 50. * s, 32. * s),
            if text.len() == 4 { 10.5 * s } else { 13. * s },
            WHITE,
            alpha,
            BOLD,
            CENTER,
        );
    };
    c.clip(card, || {
        for (i, n) in p.readings.iter().copied().enumerate() {
            let x = left + (45. + 93. * i as f32) * s;
            c.label(
                &wide(["CPU", "GPU", "MEM"][i]),
                rect(x - 37. * s, top, 74. * s, 14. * s),
                10.5 * s,
                WHITE,
                0.62 * alpha,
                SEMIBOLD,
                CENTER,
            );
            ring(
                x,
                top + 39. * s,
                n.is_finite().then(|| n.clamp(0., 100.)),
                [0x36b9ef, 0xd46df5, 0xffb66e][i],
                false,
            );
        }
        let mid = top + 107. * s;
        c.round(
            rect(left, top + 71. * s, width, 72. * s),
            12. * s,
            WHITE,
            0.065 * alpha,
        );
        let devices = &p.devices[..p.count.min(3) as usize];
        if devices.is_empty() {
            let status = wide(match (p.pending, p.english) {
                (true, true) => "Checking batteries…",
                (true, false) => "正在读取外设电量…",
                (false, true) => "No accessory battery data",
                _ => "暂无外设电量",
            });
            let tw = c.measure(&status, 12. * s, MEDIUM);
            let x = left + (width - tw - 24. * s) / 2.;
            glyph(&c, 2, x + 7. * s, mid, 0.85 * s, 0.55 * alpha);
            c.label(
                &status,
                rect(x + 24. * s, mid - 12. * s, tw + 2. * s, 24. * s),
                12. * s,
                WHITE,
                0.62 * alpha,
                MEDIUM,
                LEFT,
            );
            return;
        }
        let palette = [0x60e3b1, 0xff7996, 0x9993ff, 0x5ddcdf, 0xf6d46e];
        let mut used = [false; 3];
        let mut extra = 3;
        let width = match devices.len() {
            1 => 228.,
            2 => 115.,
            _ => 70.,
        } * s;
        let small = devices
            .iter()
            .any(|d| c.measure(d.name.view(), 10.5 * s, MEDIUM) > width);
        let size = if small { 9.5 * s } else { 10.5 * s };
        for (i, d) in devices.iter().enumerate() {
            let gap = if devices.len() == 2 { 138. } else { 93. };
            let x = left + (138. + (i as f32 - 0.5 * (devices.len() - 1) as f32) * gap) * s;
            let kind = d.kind.min(2) as usize;
            let color = if used[kind] {
                let k = palette[extra];
                extra += 1;
                k
            } else {
                palette[kind]
            };
            used[kind] = true;
            let value = (0..=100)
                .contains(&d.percent)
                .then_some(f64::from(d.percent));
            ring(x, top + 99. * s, value, color, d.charging);
            let name = d.name.view();
            let short = devices.len() == 3
                && name
                    .iter()
                    .copied()
                    .eq("VGN DragonFly F2 Ultra+".encode_utf16());
            let short_name = short.then(|| wide("VGN F2 Ultra+"));
            let label = c.fit(short_name.as_deref().unwrap_or(name), width, size, MEDIUM);
            let tw = c.measure(&label, size, MEDIUM);
            let left = x - (tw + 17. * s) / 2.;
            glyph(
                &c,
                d.kind,
                left + 6.5 * s,
                top + 132. * s,
                0.56 * s,
                0.82 * alpha,
            );
            c.label(
                &label,
                rect(left + 17. * s, top + 123. * s, tw + s, 18. * s),
                size,
                WHITE,
                0.91 * alpha,
                MEDIUM,
                LEFT,
            );
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn five_expanded_cards_fit_a_narrow_display_at_a_stable_scale() {
        let widgets = [0, 1, 2, 3, 4];
        let mut row = unsafe {
            lens_island_workspace(widgets.as_ptr(), widgets.len(), true, 640., 687., 144)
        };
        assert!((row.width - 640.).abs() < 0.001);
        let last = widgets.map(|id| lens_island_next_card(&mut row, id))[4];
        assert!(((last.x + last.w + 18.) * row.scale - row.width).abs() < 0.001);
        assert_eq!(row.max_height, 208.);
    }
    #[test]
    fn deck_paint_and_hits_share_the_same_fractional_origin() {
        use super::super::paint::probe::Probe;
        unsafe extern "C" fn visit(
            ctx: *mut std::ffi::c_void,
            id: i32,
            r: Rect,
            _: f32,
            slide: f32,
        ) {
            unsafe { &mut *ctx.cast::<Vec<(i32, Rect, f32)>>() }.push((id, r, slide));
        }
        let mut visits: Vec<(i32, Rect, f32)> = Vec::new();
        let mut p = Probe::default();
        let ids = [0, 4, 6, 1];
        let row = unsafe { lens_island_workspace(ids.as_ptr(), ids.len(), true, 511., 532., 144) };
        let deck = Deck {
            ctx: (&mut visits as *mut Vec<_>).cast(),
            draw: visit,
            ids: ids.as_ptr(),
            count: ids.len(),
            row,
            w: 532.,
            alpha: 1.,
            slide: -8.5,
            en: false,
        };
        let map = lens_island_cards(p.canvas(), &deck);
        assert_eq!(p.depth, 0);
        assert_eq!(visits.len(), 4);
        assert_eq!(visits[1].2, (-8.5 + row.centered) / row.scale);
        let tasks = map.slots[1].area;
        assert!(lens_island_over_todos(&map, tasks.x, tasks.y));
        assert!(!lens_island_over_todos(&map, tasks.x + tasks.w, tasks.y));
        let event = map.slots[2].area;
        let hit =
            |x, y, edit, away| lens_island_card_hit(&map, std::ptr::null(), 0, x, y, edit, away);
        assert_eq!(hit(event.x, event.y, true, false), 1006);
        assert_eq!(hit(event.x, event.y, false, false), 0);
        let cal = map.slots[3].area;
        let mid = (cal.x + cal.w / 2., cal.y + cal.h / 2.);
        assert_eq!(hit(mid.0, mid.1, false, true), 942);
        assert_eq!(hit(mid.0, mid.1, false, false), 950);
        let region = Region {
            area: visits[1].1,
            id: 805,
        };
        assert_eq!(
            lens_island_card_hit(&map, &region, 1, tasks.x, tasks.y, false, false),
            805
        );
        assert_eq!(
            lens_island_card_hit(&map, &region, 1, tasks.x - 0.1, tasks.y, false, false),
            0
        );
    }
    #[test]
    fn reminder_and_inbox_edges_stay_disjoint() {
        let rows = [rect(20., 10., 100., 25.), rect(20., 35., 100., 25.)];
        let hit = |x, y| lens_island_reminder_hit(rows.as_ptr(), rows.len(), x, y);
        assert_eq!(
            (hit(47., 10.), hit(48., 35.), hit(120., 40.), hit(60., 60.)),
            (500, 521, 299, 299)
        );
        let h = HistoryAction {
            r: rows[0],
            kind: 8,
            id: 123,
        };
        assert_eq!(lens_island_history_hit(&h, 1, 30., 10.), 170);
        assert_eq!(lens_island_history_hit(&h, 1, 30., 35.), 299);
    }
    #[test]
    fn elapsed_events_count_up_but_expired_countdowns_stop() {
        let mut event = Event {
            year: 2026,
            month: 1,
            day: 2,
            weekday: 5,
            delta: -25,
            up: false,
            english: true,
        };
        let off = lens_island_countdown_read(Event { up: true, ..event });
        assert_eq!(off.number, terminated("25"));
        assert_eq!(off.date, terminated("Since  2026.01.02"));
        event.delta = -1;
        assert_eq!(lens_island_countdown_read(event).number, terminated("0"));
    }
}

#[repr(C)]
pub struct Almanac {
    year: i32,
    month: i32,
    day: i32,
    weekday: i32,
    year_label: Text,
    lunar: Text,
    yi: [Text; 4],
    ji: [Text; 4],
    directions: [Text; 4],
    sunrise: Text,
    sunset: Text,
    available: bool,
    english: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_almanac(c: Canvas, card: Rect, d: &Almanac, alpha: f32) {
    if alpha <= 0.01 {
        return;
    }
    const INK: u32 = 0x287f65;
    const PAPER: u32 = 0xf6f3eb;
    let s = (card.w / 208.).min(card.h / 208.);
    let x = card.x + (card.w - 208. * s) / 2.;
    let y = card.y + (card.h - 208. * s) / 2.;
    let r = |a: f32, b: f32, w: f32, h: f32| rect(x + a * s, y + b * s, w * s, h * s);
    let line = |a: f32, b: f32, u: f32, v: f32| {
        c.line(
            x + a * s,
            y + b * s,
            x + u * s,
            y + v * s,
            INK,
            0.54 * alpha,
            0.55 * s,
        )
    };
    let print = |text: &[u16], area: Rect, size: f32, color: u32, weight: u32| {
        c.font(text, area, size * s, color, alpha, weight, CENTER, 1)
    };
    c.clip(card, || {
        c.round(r(0., 0., 208., 208.), 12. * s, INK, alpha);
        c.round(r(0., 1.5, 208., 206.5), 11.5 * s, PAPER, alpha);
        c.round(r(0., 2., 208., 17.), 10. * s, 0xe9e8e3, alpha);
        for a in [30., 165.] {
            c.round(r(a, 8., 13., 2.5), 1.25 * s, 0xc0c3bb, alpha);
        }
        c.ellipse(r(100., 6., 8., 8.), 0xc8cbc3, alpha);
        c.ellipse(r(101., 7., 6., 6.), 0xe1e3dc, alpha);
        for i in 0..44 {
            let px = (10 + (i * 43 + 17) % 187) as f32;
            let py = (27 + (i * 31 + 11) % 173) as f32;
            c.ellipse(r(px, py, 0.65, 0.65), 0xa29d8d, 0.14 * alpha);
        }
        for i in 0..13 {
            let at = i as f32 * 16.;
            c.line(
                x + at * s,
                y + 21. * s,
                x + (at + 8.) * s,
                y + 22.7 * s,
                0xdad6cd,
                0.65 * alpha,
                0.7 * s,
            );
            c.line(
                x + (at + 8.) * s,
                y + 22.7 * s,
                x + (at + 16.) * s,
                y + 21. * s,
                0xdad6cd,
                0.65 * alpha,
                0.7 * s,
            );
        }
        line(7., 30., 201., 30.);
        line(7., 201., 201., 201.);
        line(7., 30., 7., 201.);
        line(201., 30., 201., 201.);
        for at in [54., 150., 174.] {
            line(7., at, 201., at);
        }
        line(68., 30., 68., 54.);
        line(140., 30., 140., 54.);
        line(51., 54., 51., 150.);
        line(157., 54., 157., 150.);
        for at in [55.5, 104., 152.5] {
            line(at, 174., at, 201.);
        }
        let months = [
            "一月 Jan",
            "二月 Feb",
            "三月 Mar",
            "四月 Apr",
            "五月 May",
            "六月 Jun",
            "七月 Jul",
            "八月 Aug",
            "九月 Sep",
            "十月 Oct",
            "十一月 Nov",
            "十二月 Dec",
        ];
        print(
            &wide(months[d.month.clamp(1, 12) as usize - 1]),
            r(69., 30., 70., 24.),
            12.,
            INK,
            BOLD,
        );
        for (left, value, rise) in [(11., d.sunrise, true), (145., d.sunset, false)] {
            let cx = x + (left + 8.) * s;
            let cy = y + 42. * s;
            c.arc(
                cx,
                cy,
                3.5 * s,
                4.15 * s,
                if rise { 270. } else { 90. },
                180.,
                INK,
                0.8 * alpha,
            );
            c.line(
                cx - 5.5 * s,
                cy,
                cx + 5.5 * s,
                cy,
                INK,
                0.8 * alpha,
                0.65 * s,
            );
            for i in -1..=1 {
                let xx = cx + i as f32 * 4. * s;
                c.line(
                    xx,
                    cy + if rise { -7. * s } else { 5.5 * s },
                    xx,
                    cy + if rise { -5.5 * s } else { 7. * s },
                    INK,
                    0.65 * alpha,
                    0.65 * s,
                );
            }
            let missing = wide("--:--");
            c.label(
                if value.size == 0 {
                    &missing
                } else {
                    value.view()
                },
                r(left + 16., 31., 39., 22.),
                8.4 * s,
                INK,
                0.86 * alpha,
                MEDIUM,
                LEFT,
            );
        }
        let empty = wide("—");
        for (left, label, values) in [(7., "宜", &d.yi), (157., "忌", &d.ji)] {
            c.ellipse(r(left + 8., 63., 28., 18.), INK, alpha);
            print(&wide(label), r(left + 8., 62., 28., 20.), 14., PAPER, BOLD);
            for (i, text) in values.iter().enumerate() {
                let v = if i == 0 && text.size == 0 {
                    &empty[..]
                } else {
                    text.view()
                };
                let size = match v.len() {
                    0..=2 => 11.5,
                    3 => 10.,
                    _ => 8.5,
                };
                print(
                    v,
                    r(left + 2., 84. + i as f32 * 15., 40., 15.),
                    size,
                    INK,
                    BOLD,
                );
            }
        }
        print(
            &wide(&d.day.to_string()),
            r(52., 52., 104., 98.),
            82.,
            INK,
            BOLD,
        );
        let days = if d.english {
            ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]
        } else {
            ["周日", "周一", "周二", "周三", "周四", "周五", "周六"]
        };
        let mut footer = wide(&format!("{} · ", d.year));
        footer.extend_from_slice(if d.available {
            d.year_label.view()
        } else {
            &empty
        });
        footer.extend(" · ".encode_utf16());
        if d.available {
            footer.extend_from_slice(d.lunar.view());
        } else {
            footer.extend("农历暂无数据".encode_utf16());
        }
        footer.extend(" · ".encode_utf16());
        footer.extend(days[d.weekday.rem_euclid(7) as usize].encode_utf16());
        print(&footer, r(8., 150., 192., 24.), 9.1, INK, BOLD);
        for (i, label) in ["财神", "喜神", "福神", "阳贵"].into_iter().enumerate() {
            let left = 7. + i as f32 * 48.5;
            print(
                &wide(label),
                r(left, 175., 48.5, 12.),
                8.5,
                0x788477,
                NORMAL,
            );
            let value = d.directions[i].view();
            print(
                if value.is_empty() { &empty } else { value },
                r(left, 187., 48.5, 13.),
                10.5,
                INK,
                BOLD,
            );
        }
    });
}

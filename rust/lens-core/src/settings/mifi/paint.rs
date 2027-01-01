//! The feed retains every message string. Rust places fields by row and column,
//! asking DirectWrite to measure or paint them in the existing host buffer.
use crate::widgets::{
    paint::{Area, CENTER, LEFT, MEDIUM, NORMAL, Panel, RIGHT, WHITE, Wide, contains, wide},
    wire::Ptr,
};

const SEMIBOLD: i32 = 600;
const BOLD: i32 = 700;

#[repr(C)]
#[derive(Default)]
struct Button {
    area: Area,
    pressed: bool,
    hover: bool,
}

#[repr(i32)]
#[derive(Debug, PartialEq)]
enum Input {
    Ignore,
    Paint,
    Capture,
    Release,
    Open,
}

#[unsafe(no_mangle)]
extern "C" fn lens_mifi_hit(b: &Button, shown: bool, x: f32, y: f32) -> bool {
    shown && contains(b.area, x, y)
}

#[unsafe(no_mangle)]
extern "C" fn lens_mifi_pointer(b: &mut Button, msg: u32, over: bool) -> Input {
    const MOVE: u32 = 0x200;
    const DOWN: u32 = 0x201;
    const UP: u32 = 0x202;
    const DOUBLE: u32 = 0x203;
    const CANCEL: u32 = 0x215;
    const LEAVE: u32 = 0x2a3;
    match msg {
        MOVE | LEAVE if b.hover != over => {
            b.hover = over;
            Input::Paint
        }
        DOWN | DOUBLE if over => {
            b.hover = true;
            b.pressed = true;
            Input::Capture
        }
        UP if b.pressed => {
            b.pressed = false;
            if over { Input::Open } else { Input::Release }
        }
        CANCEL if b.pressed => {
            b.pressed = false;
            Input::Paint
        }
        _ => Input::Ignore,
    }
}

// The private message buffer stays in the native feed. Measure candidates
// synchronously, with a single flag for a prefix ending inside a surrogate
// pair. The caller paints either the complete text or the chosen prefix + ….
#[unsafe(no_mangle)]
extern "C" fn lens_mifi_prefix(
    ctx: Ptr,
    units: usize,
    width: f32,
    measure: extern "C" fn(Ptr, usize, bool, &mut bool) -> f32,
) -> usize {
    if measure(ctx, units, false, &mut false) <= width {
        return units;
    }
    let (mut lo, mut hi) = (0, units);
    let mut best = 0;
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        let mut split = false;
        let extent = measure(ctx, mid, true, &mut split);
        let chosen = mid - usize::from(split);
        if extent <= width {
            best = chosen;
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    best
}

#[repr(i32)]
#[derive(Clone, Copy)]
enum Column {
    Sender,
    Time,
    Body,
}

#[repr(C)]
struct Field {
    placeholder: Wide,
    area: Area,
    size: f32,
    color: u32,
    alpha: f32,
    weight: i32,
    align: i32,
    fit: bool,
    wrap: bool,
}

#[repr(C)]
struct Display {
    context: Ptr,
    field: extern "C" fn(Ptr, usize, Column, &Field, bool) -> f32,
    address: Wide,
    status: Wide,
    metrics: [Wide; 3],
    count: usize,
    icon_height: f32,
    demo: bool,
    fresh: [bool; 3],
}

fn text(s: Wide) -> String {
    String::from_utf16_lossy(s.units())
}

struct Status {
    badge: &'static str,
    color: u32,
    empty: &'static str,
    ready: bool,
}

fn status(state: &str, demo: bool) -> Status {
    let (badge, empty, ready) = match state {
        "ok" => ("已连接", "收件箱暂无短信", true),
        "partial" => ("部分可用", "暂无可显示的短信", true),
        "offline" => ("未连接", "设备离线，请检查网络连接", false),
        "login" => ("待登录", "请打开管理窗口登录路由器", false),
        _ => ("连接中", "正在同步设备数据…", false),
    };
    Status {
        badge: if demo { "模拟数据" } else { badge },
        color: if demo {
            0xf4c381
        } else if ready {
            0x74ebd4
        } else {
            0xb1b7c2
        },
        empty,
        ready,
    }
}

fn border(c: &Panel, area: Area, scale: f32) {
    let [x, y, w, h] = area;
    let (r, right, bottom) = (10. * scale, x + w, y + h);
    c.round(area, r, 0x41d9d0, 0.12);
    for (stroke, alpha) in [(6., 0.065), (3., 0.14), (1.35, 0.96)] {
        let width = stroke * scale;
        for ends in [
            [x + r, y, right - r, y],
            [x + r, bottom, right - r, bottom],
            [x, y + r, x, bottom - r],
            [right, y + r, right, bottom - r],
        ] {
            c.line(ends, 0x68fae7, alpha, width);
        }
        for (cx, cy, start) in [
            (x + r, y + r, 270.),
            (right - r, y + r, 0.),
            (right - r, bottom - r, 90.),
            (x + r, bottom - r, 180.),
        ] {
            c.sector(
                [cx, cy, r - width * 0.5, r + width * 0.5],
                start,
                90.,
                0x68fae7,
                alpha,
            );
        }
    }
}

fn button(c: &Panel, b: &mut Button, w: f32, s: f32) {
    // Reserve the upper-right corner for the window's hover-close control.
    let (x, y) = (w - 89. * s, 18. * s);
    b.area = [x, y, 61. * s, 28. * s];
    let alpha = match (b.hover, b.pressed) {
        (true, true) => 0.34,
        (true, false) => 0.23,
        _ => 0.115,
    };
    c.round(b.area, 14. * s, WHITE, alpha);
    for row in [9., 15.] {
        for col in [10., 16.] {
            c.round(
                [x + col * s, y + row * s, 4.4 * s, 4.4 * s],
                1.3 * s,
                WHITE,
                0.96,
            );
        }
    }
    c.text(
        "管理",
        [x + 25. * s, y, 29. * s, 28. * s],
        12. * s,
        0.98,
        SEMIBOLD,
        CENTER,
    );
}

impl Display {
    fn metrics(&self, c: &Panel, pad: f32, body: f32, s: f32) {
        let column = body / 3.;
        for (i, (value, label)) in self
            .metrics
            .iter()
            .zip(["网络类型", "频段", "温度"])
            .enumerate()
        {
            let x = pad + i as f32 * column;
            let value = text(*value);
            let shown = if value.is_empty() { "—" } else { &value };
            let mut font = 18.5 * s;
            while font > 12. * s && c.width(shown, font, BOLD) > column - 6. * s {
                font -= 0.5 * s;
            }
            let clipped = c.fit(shown, font, BOLD, column - 5. * s, 0.);
            c.text(
                &clipped,
                [x, 58. * s, column, 25. * s],
                font,
                1.,
                BOLD,
                CENTER,
            );
            c.text(
                label,
                [x, 83. * s, column, 16. * s],
                11.5 * s,
                0.7,
                MEDIUM,
                CENTER,
            );
            if i > 0 {
                c.line([x, 65. * s, x, 93. * s], WHITE, 0.16, 0.85);
            }
        }
    }

    fn row(&self, c: &Panel, i: usize, area: Area, s: f32) {
        let [x, y, w, h] = area;
        let size = if self.icon_height == 0. {
            13.
        } else {
            self.icon_height.abs() + 1.
        };
        let line = (1.45 * size).max(19.);
        let heading = 19.;
        if i > 0 && !self.fresh[i] && !self.fresh[i - 1] {
            c.line([x, y, x + w, y], WHITE, 0.105, 0.8);
        }
        if self.fresh[i] {
            border(c, [x - 7. * s, y + 3.5 * s, w + 14. * s, h - 7. * s], s);
        }
        let field = |col, style: &Field, paint| (self.field)(self.context, i, col, style, paint);
        wide("（空短信）", |empty| {
            wide("未知发件人", |unknown| {
                let mut body = Field {
                    placeholder: empty,
                    area: [0.; 4],
                    size,
                    color: WHITE,
                    alpha: 0.82,
                    weight: NORMAL,
                    align: LEFT,
                    fit: true,
                    wrap: false,
                };
                body.wrap = h >= heading + 2. * line + 13. && field(Column::Body, &body, false) > w;
                let height = if body.wrap { 2. * line } else { line };
                let top = y + (h - heading - height) * 0.5;
                body.area = [x, top + heading, w, height];
                let mut clock = Field {
                    placeholder: Wide {
                        data: std::ptr::null(),
                        len: 0,
                    },
                    area: [0.; 4],
                    size: 11.,
                    color: WHITE,
                    alpha: 0.65,
                    weight: NORMAL,
                    align: RIGHT,
                    fit: false,
                    wrap: false,
                };
                let clock_width = (w * 0.43).min(field(Column::Time, &clock, false) + 3.);
                clock.area = [x + w - clock_width, top, clock_width, heading];
                let sender = Field {
                    placeholder: unknown,
                    area: [x, top, w - clock_width - 7., heading],
                    size: 13.,
                    color: if self.fresh[i] { 0x99ffed } else { WHITE },
                    alpha: 0.99,
                    weight: SEMIBOLD,
                    align: LEFT,
                    fit: true,
                    wrap: false,
                };
                field(Column::Sender, &sender, true);
                field(Column::Time, &clock, true);
                field(Column::Body, &body, true);
            })
        });
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_mifi_draw(c: &Panel, d: &Display, b: &mut Button, shown: bool, w: f32, h: f32) {
    let s = (w / 304.).min(h / 296.).clamp(0.82, 1.85);
    let pad = 17. * s;
    let body = w - 2. * pad;
    let (cx, cy) = (pad + 16. * s, 32. * s);
    for i in 0..3 {
        let outer = (16. - 4.1 * i as f32) * s;
        let ring = [cx, cy, outer - 2.35 * s, outer];
        c.sector(ring, 0., 360., WHITE, 0.18);
        c.sector(ring, -51., 102., WHITE, 1.);
    }
    c.ellipse([cx - 1.9 * s, cy - 1.9 * s, 3.8 * s, 3.8 * s], WHITE, 1.);
    let left = pad + 42. * s;
    let title = w - left - if shown { 92. * s } else { 29. * s };
    c.text(
        "WiFi",
        [left, 9. * s, 53. * s, 26. * s],
        19.5 * s,
        1.,
        BOLD,
        LEFT,
    );
    let state = status(&text(d.status), d.demo);
    c.ellipse([left + 54. * s, 20. * s, 5. * s, 5. * s], state.color, 1.);
    c.text(
        state.badge,
        [left + 64. * s, 12. * s, title - 65. * s, 21. * s],
        11. * s,
        0.78,
        MEDIUM,
        LEFT,
    );
    let address = text(d.address);
    let host = address
        .split_once("//")
        .map_or(address.as_str(), |(_, host)| host)
        .trim_end_matches('/');
    let host = c.fit(host, 11.5 * s, MEDIUM, title, 0.);
    c.text(
        &host,
        [left, 33. * s, title, 16. * s],
        11.5 * s,
        0.74,
        MEDIUM,
        LEFT,
    );
    if shown {
        button(c, b, w, s);
    } else {
        b.area = [0.; 4];
    }
    d.metrics(c, pad, body, s);
    c.line([pad, 108. * s, w - pad, 108. * s], WHITE, 0.20, 0.8);
    let y = 114. * s;
    let remaining = h - y - 11. * s;
    if !state.ready || d.count == 0 {
        c.text(
            state.empty,
            [pad, y, body, remaining],
            13. * s,
            0.73,
            MEDIUM,
            CENTER,
        );
        return;
    }
    let row_height = remaining / 3.;
    for i in 0..d.count.min(d.fresh.len()) {
        d.row(c, i, [pad, y + i as f32 * row_height, body, row_height], s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_keeps_utf16_pairs_whole_even_with_narrow_rows() {
        extern "C" fn measure(_: Ptr, n: usize, ellipsis: bool, split: &mut bool) -> f32 {
            // Five UTF-16 units, the second and third form one glyph.
            *split = n == 2;
            (n - usize::from(*split) + usize::from(ellipsis)) as f32
        }
        for (width, want) in [(1., 0), (2., 1), (3., 1), (4., 3), (5., 5), (9., 5)] {
            assert_eq!(
                lens_mifi_prefix(std::ptr::null_mut(), 5, width, measure),
                want
            );
        }
        assert_eq!(lens_mifi_prefix(std::ptr::null_mut(), 0, 0., measure), 0);
    }

    #[test]
    fn hit_and_pointer_capture() {
        let mut b = Button::default();
        button(&Panel::probe(), &mut b, 304., 1.);
        assert!(lens_mifi_hit(&b, true, 215., 18.));
        assert!(!lens_mifi_hit(&b, true, 276., 18.));
        assert!(!lens_mifi_hit(&b, true, 215., 46.));
        assert!(!lens_mifi_hit(&b, false, 215., 18.));
        for (event, over, reply) in [
            (0x200, true, Input::Paint),
            (0x200, true, Input::Ignore),
            (0x201, true, Input::Capture),
            (0x2a3, false, Input::Paint),
            (0x202, false, Input::Release),
            (0x202, true, Input::Ignore),
            (0x201, true, Input::Capture),
            (0x215, false, Input::Paint),
            (0x202, true, Input::Ignore),
            (0x201, false, Input::Ignore),
            (0x203, true, Input::Capture),
            (0x202, true, Input::Open),
        ] {
            assert_eq!(lens_mifi_pointer(&mut b, event, over), reply);
        }
        assert!(!b.pressed);
    }

    #[test]
    fn status_and_demo_labels() {
        for (key, label, ready) in [
            ("ok", "已连接", true),
            ("partial", "部分可用", true),
            ("login", "待登录", false),
            ("offline", "未连接", false),
            ("loading", "连接中", false),
        ] {
            assert_eq!(status(key, false).badge, label);
            assert_eq!(status(key, false).ready, ready);
            assert_eq!(status(key, true).badge, "模拟数据");
            assert_eq!(status(key, true).ready, ready);
        }
    }

    #[test]
    fn native_message_layout_keeps_three_rows_and_hides_stale_data() {
        type Fields = Vec<(usize, i32, Area, u32, bool)>;
        extern "C" fn field(context: Ptr, row: usize, col: Column, f: &Field, paint: bool) -> f32 {
            if paint {
                // SAFETY: the probe lives for the synchronous drawing call.
                unsafe { &mut *context.cast::<Fields>() }
                    .push((row, col as i32, f.area, f.color, f.wrap));
            }
            match col {
                Column::Time => 36.,
                Column::Body if row == 1 => 1000.,
                _ => 15.,
            }
        }
        let mut fields = Fields::new();
        let mut b = Button::default();
        for (state, height, rows) in [
            ("ok", 296., 3),
            ("partial", 540., 3),
            ("offline", 540., 0),
            ("login", 296., 0),
        ] {
            fields.clear();
            wide(state, |status| {
                let d = Display {
                    context: (&raw mut fields).cast(),
                    field,
                    address: status,
                    status,
                    metrics: [status; 3],
                    count: 5,
                    icon_height: -12.,
                    demo: false,
                    fresh: [false, true, false],
                };
                lens_mifi_draw(&Panel::probe(), &d, &mut b, false, 304., height);
            });
            assert_eq!(b.area, [0.; 4]);
            assert_eq!(fields.len(), rows * 3);
            for (i, f) in fields.iter().enumerate() {
                assert_eq!((f.0, f.1), (i / 3, (i % 3) as i32));
                assert!(f.2[0] >= 17. && f.2[0] + f.2[2] <= 287.);
                assert!(f.2[1] >= 114. && f.2[1] + f.2[3] < height);
                assert_eq!(f.3, if i == 3 { 0x99ffed } else { WHITE });
                assert_eq!(f.4, i == 5 && height == 540.);
            }
        }
    }
}

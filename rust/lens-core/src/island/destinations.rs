//! Drop routing, hover interpolation and device rendering share one set of
//! bounds. Only display names and the file extension cross the paint boundary.
use super::{
    Text,
    paint::*,
    timing::{Hover, lens_island_highlight},
};
const DRAG: u32 = 1;
const PICK: u32 = 2;
const QUEUED: u32 = 3;
const TRAY: u32 = 1;
const PHONES: u32 = 2;
const FIRST: i32 = 8100;
const LOCAL: i32 = 8102;
const CANCEL: i32 = 8103;
const MINT: u32 = 0x61e3c2;
const LIGHT: u32 = 0xf4f6ff;
const BLUE: u32 = 0x8dbaff;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Targets {
    tick: u64,
    from: [f32; 2],
    zone: u32,
    mode: u32,
    problem: u32,
    files: u32,
    phones: u32,
    stash: bool,
    online: [bool; 2],
}
impl Targets {
    fn tray(self) -> bool {
        self.stash && self.files > 0 && self.files <= 32 && self.problem != 4
    }
    fn send(self) -> bool {
        self.files > 0 && self.files <= 32 && self.problem != 3 && self.problem != 4
    }
    fn highlight(self, zone: u32, now: u64) -> f32 {
        let t = if self.tick != 0 && now >= self.tick {
            ((now - self.tick) as f32 / 145.).min(1.)
        } else {
            1.
        };
        let start = self.from[zone as usize - 1];
        start + (f32::from(self.zone == zone) - start) * t * t * (3. - 2. * t)
    }
    fn phone(self, w: f32, index: usize) -> Rect {
        let r = phones(w);
        if self.phones == 1 {
            rect(r.x + 5., 91., r.w - 10., 53.)
        } else {
            rect(r.x + 5., 82. + 37. * index as f32, r.w - 10., 33.)
        }
    }
}
fn local(w: f32) -> Rect {
    rect(14., 55., w * 0.5 - 23., 105.)
}
fn phones(w: f32) -> Rect {
    rect(w * 0.5 + 9., 55., w * 0.5 - 23., 105.)
}
fn cancel(w: f32, h: f32) -> Rect {
    rect(w * 0.5 - 46., h - 35., 92., 26.)
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_destination_zone(s: &Targets, x: f32, y: f32, w: f32, h: f32) -> u32 {
    if s.mode != DRAG
        || s.problem == 4
        || w < 260.
        || h < 135.
        || !rect(0., 0., w, h).contains(x, y)
        || (x - w * 0.5).abs() < 6.
    {
        return 0;
    }
    if x >= w * 0.5 {
        PHONES
    } else if s.stash {
        TRAY
    } else {
        0
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_destination_aim(s: &mut Targets, zone: u32, now: u64) -> bool {
    if s.mode != DRAG || s.zone == zone || zone > PHONES {
        return false;
    }
    s.from = [s.highlight(TRAY, now), s.highlight(PHONES, now)];
    s.zone = zone;
    s.tick = now;
    true
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_destination_hit(s: &Targets, x: f32, y: f32, w: f32, h: f32) -> i32 {
    if s.mode == PICK {
        if cancel(w, h).contains(x, y) {
            return CANCEL;
        }
        if s.tray() && local(w).contains(x, y) {
            return LOCAL;
        }
        for i in 0..s.phones.min(2) as usize {
            if s.send() && s.online[i] && s.phone(w, i).contains(x, y) {
                return FIRST + i as i32;
            }
        }
    }
    299
}

#[repr(C)]
pub struct Destination {
    targets: Targets,
    now: u64,
    filename: Text,
    extension: Text,
    recipient: Text,
    names: [Text; 2],
    hover: Hover,
    pressed: i32,
    w: f32,
    h: f32,
    fade: f32,
    en: bool,
    glass: bool,
}
const _: () = assert!(size_of::<Targets>() == 40 && size_of::<Destination>() == 168);

#[unsafe(no_mangle)]
pub extern "C" fn lens_island_destination(c: Canvas, v: &Destination) {
    let s = v.targets;
    let w = v.w;
    let h = v.h;
    let a = v.fade;
    if s.mode == 0 || a < 0.01 || w < 140. || h < 38. {
        return;
    }
    let hot = |id| lens_island_highlight(&v.hover, id);
    let tr = |zh: &str, en: &str| wide(if v.en { en } else { zh });
    let label =
        |text: &[u16], r: Rect, size: f32, color: u32, ink: f32, weight: u32, align: u32| {
            if ink > 0.005 && r.w > 0. {
                c.fitted(text, r, size, color, ink * a, weight, align);
            }
        };
    let count = if v.en {
        wide(&format!(
            "{} file{}",
            s.files,
            if s.files == 1 { "" } else { "s" }
        ))
    } else {
        wide(&format!("{} 个文件", s.files))
    };
    if v.glass {
        c.round(
            rect(2., 2., w - 4., h - 4.),
            (h * 0.45).min(22.),
            0x080a10,
            0.43 * a,
        );
    }
    if s.mode == QUEUED {
        let y = h * 0.5;
        c.ellipse(rect(20., y - 17., 34., 34.), MINT, 0.16 * a);
        c.line(30., y, 35., y + 5., MINT, a, 1.9);
        c.line(35., y + 5., 45., y - 5., MINT, a, 1.9);
        label(
            &tr("已加入发送队列", "Queued for transfer"),
            rect(66., y - 21., w - 82., 23.),
            14.,
            LIGHT,
            1.,
            SEMIBOLD,
            LEFT,
        );
        label(
            &[&count[..], &wide("  ·  "), v.recipient.view()].concat(),
            rect(66., y + 2., w - 82., 19.),
            11.,
            LIGHT,
            0.64,
            NORMAL,
            LEFT,
        );
        return;
    }
    let drag = s.mode == DRAG;
    let ext = v.extension.view();
    let tint = if matches!(
        String::from_utf16_lossy(ext).as_str(),
        "APK" | "EXE" | "MSI" | "MSIX" | "AAB" | "XAPK"
    ) {
        MINT
    } else {
        BLUE
    };
    c.round(rect(18., 13., 37., 32.), 9., tint, 0.18 * a);
    if !ext.is_empty() {
        label(
            ext,
            rect(19., 13., 35., 32.),
            if ext.len() > 3 { 9.5 } else { 11.5 },
            tint,
            1.,
            SEMIBOLD,
            CENTER,
        );
    } else {
        c.round(rect(29., 21., 12., 15.), 2., tint, 0.60 * a);
        c.round(rect(32., 24., 12., 15.), 2., tint, a);
        c.line(35., 29., 41., 29., 0x0d172a, a, 1.1);
        c.line(35., 33., 40., 33., 0x0d172a, a, 1.1);
    }
    label(
        &tr(
            if drag {
                "选择放置位置"
            } else {
                "文件去向"
            },
            "Choose a destination",
        ),
        rect(65., 9., w - 85., 21.),
        14.5,
        LIGHT,
        1.,
        SEMIBOLD,
        LEFT,
    );
    let err = s.problem != 0;
    let sub = match s.problem {
        1 => tr(
            "未能加入队列，请检查设备后重试",
            "Could not queue. Check the phone and retry.",
        ),
        2 => tr(
            "暂存空间不足，请清理后重试",
            "File tray full. Clear some items first.",
        ),
        3 => tr(
            "仅支持普通文件，文件夹请先压缩",
            "Send files only. Zip folders first.",
        ),
        4 => tr("请每次拖入 1 至 32 个文件", "Drop 1 to 32 files at a time."),
        _ if drag => count,
        _ if s.files == 1 => v.filename.view().to_vec(),
        _ => [&count[..], &wide("  ·  "), v.filename.view()].concat(),
    };
    label(
        &sub,
        rect(65., 29., w - 83., 18.),
        11.,
        if err { 0xffb86b } else { LIGHT },
        if err { 1. } else { 0.66 },
        NORMAL,
        LEFT,
    );
    if w < 228. || h < 100. {
        return;
    }
    let can_keep = if drag { s.stash && !err } else { s.tray() };
    let can_send = if drag { !err } else { s.send() };
    let ti = if !can_keep {
        0.
    } else if drag {
        s.highlight(TRAY, v.now)
    } else {
        hot(LOCAL) * if v.pressed == LOCAL { 1. } else { 0.72 }
    };
    let pi = if !can_send {
        0.
    } else if drag {
        s.highlight(PHONES, v.now)
    } else {
        0.20 + 0.57 * hot(FIRST).max(hot(FIRST + 1))
    };
    let panel = |r: Rect, rgb, amount: f32| {
        c.round(r, 14., WHITE, 0.054 * a);
        if amount >= 0.004 {
            c.round(r, 14., rgb, 0.48 * amount * a);
            c.round(
                rect(r.x + 1., r.y + 1., r.w - 2., r.h - 2.),
                13.,
                0x101317,
                0.80 * amount * a,
            );
        }
    };
    let tray = local(w);
    let phones = phones(w);
    let cx = tray.x + tray.w * 0.5;
    let cy = 94. - 2.5 * ti;
    c.line(w * 0.5, 62., w * 0.5, 153., WHITE, 0.2 * a, 1.);
    panel(tray, MINT, ti);
    panel(phones, BLUE, pi);
    let color = if can_keep { MINT } else { 0xa8aeba };
    let ink = a * if can_keep { 1. } else { 0.48 };
    c.line(cx, cy - 15., cx, cy - 2., color, ink, 1.9);
    for d in [-1., 1.] {
        c.line(cx + d * 5., cy - 7., cx, cy - 2., color, ink, 1.9);
        c.line(
            cx + d * 12.,
            cy - 1.,
            cx + d * 12.,
            cy + 7.,
            color,
            ink,
            1.8,
        );
    }
    c.line(cx - 12., cy + 7., cx + 12., cy + 7., color, ink, 1.8);
    label(
        &tr("本机暂存", "File tray"),
        rect(tray.x, 108., tray.w, 22.),
        14.,
        if ti > 0.5 { MINT } else { LIGHT },
        if can_keep { 1. } else { 0.54 },
        SEMIBOLD,
        CENTER,
    );
    let hint = if !s.stash {
        tr("暂存未开启", "Tray disabled")
    } else if drag {
        tr("松开即可暂存", "Drop to keep")
    } else {
        tr("点击暂存到本机", "Keep on this PC")
    };
    label(
        &hint,
        rect(tray.x + 3., 132., tray.w - 6., 16.),
        10.6,
        LIGHT,
        if can_keep { 0.67 } else { 0.44 },
        MEDIUM,
        CENTER,
    );
    let x = phones.x + 14.;
    c.round(rect(x, 63., 8., 13.), 2., BLUE, 0.97 * a);
    c.round(rect(x + 1.2, 64.2, 5.6, 10.6), 1., 0x14161a, a);
    c.line(x + 3., 73.2, x + 5., 73.2, BLUE, a, 1.);
    label(
        &tr("配对设备", "Devices"),
        rect(x + 15., 59., phones.w - 30., 20.),
        12.,
        if pi > 0.5 { BLUE } else { LIGHT },
        0.96,
        SEMIBOLD,
        LEFT,
    );
    if s.phones == 0 {
        let hint = tr("请在手机打开棱光互联", "Open LumaLink on your phone");
        let y = if v.en || phones.w - 14. < 115. {
            96.
        } else {
            104.
        };
        c.wrap_aligned(
            &hint,
            rect(phones.x + 7., y, phones.w - 14., 43.),
            11.1,
            LIGHT,
            0.76 * a,
            MEDIUM,
            CENTER,
        );
    }
    for i in 0..s.phones.min(2) as usize {
        let mut r = s.phone(w, i);
        let hit = FIRST + i as i32;
        let enabled = can_send && s.online[i];
        let active = if !drag && enabled { hot(hit) } else { 0. };
        let delay = i as f32 * 0.14;
        let reveal = ((a - delay) / (1. - delay)).clamp(0., 1.);
        r.y += 5. * (1. - reveal);
        c.round(
            r,
            10.,
            WHITE,
            if enabled { 0.088 } else { 0.036 } * (1. - active) * reveal,
        );
        if active > 0. {
            c.round(
                r,
                10.,
                BLUE,
                if v.pressed == hit { 0.31 } else { 0.19 } * active * reveal,
            );
        }
        let fallback = tr("安卓手机", "Android phone");
        let name = if v.names[i].size == 0 {
            &fallback[..]
        } else {
            v.names[i].view()
        };
        let status = if s.online[i] {
            tr("在线", "Online")
        } else {
            tr("离线", "Offline")
        };
        let sw = if v.en { 34. } else { 22. };
        let state = if s.online[i] { MINT } else { 0x9ea2ac };
        c.ellipse(
            rect(r.x + 8., r.y + r.h * 0.5 - 2.5, 5., 5.),
            state,
            0.9 * reveal,
        );
        label(
            name,
            rect(r.x + 18., r.y, r.w - 27. - sw, r.h),
            if r.w < 135. { 11.2 } else { 12.1 },
            LIGHT,
            if enabled { 0.98 } else { 0.56 },
            MEDIUM,
            LEFT,
        );
        label(
            &status,
            rect(r.x + r.w - sw - 8., r.y, sw + 1., r.h),
            10.,
            state,
            if s.online[i] { 0.98 } else { 0.78 },
            MEDIUM,
            RIGHT,
        );
    }
    if h < 192. {
        return;
    }
    if drag {
        let hint = match s.zone {
            TRAY if can_keep => tr("松开暂存到本机", "Release to keep on this PC"),
            PHONES => tr("松开后选择接收设备", "Release to choose a phone"),
            _ => tr("移出灵动岛取消", "Drag away to cancel"),
        };
        label(
            &hint,
            rect(12., h - 35., w - 24., 26.),
            11.,
            LIGHT,
            0.73,
            MEDIUM,
            CENTER,
        );
    } else {
        let r = cancel(w, h);
        c.round(
            r,
            13.,
            WHITE,
            (0.078 + if v.pressed == CANCEL { 0.142 } else { 0.082 } * hot(CANCEL)) * a,
        );
        label(
            &tr("取消", "Cancel"),
            r,
            11.8,
            LIGHT,
            0.82 + 0.18 * hot(CANCEL),
            MEDIUM,
            CENTER,
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn split_gutter_is_inert_and_zone_reversal_continues_midflight() {
        let mut s = Targets {
            mode: DRAG,
            files: 1,
            stash: true,
            ..Default::default()
        };
        let zone = |s: &Targets, x| lens_island_destination_zone(s, x, 88., 392., 202.);
        assert_eq!(
            (zone(&s, 190.), zone(&s, 196.), zone(&s, 202.)),
            (TRAY, 0, PHONES)
        );
        lens_island_destination_aim(&mut s, TRAY, 100);
        let before = s.highlight(TRAY, 165);
        lens_island_destination_aim(&mut s, PHONES, 165);
        assert_eq!(before, s.highlight(TRAY, 165));
        assert_eq!(s.highlight(PHONES, 310), 1.);
        s.stash = false;
        assert_eq!(zone(&s, 55.), 0);
        s.problem = 4;
        assert_eq!(zone(&s, 350.), 0);
    }
    #[test]
    fn picker_does_not_activate_offline_devices_or_send_folders() {
        let mut s = Targets {
            mode: PICK,
            phones: 2,
            online: [false, true],
            files: 1,
            stash: true,
            ..Default::default()
        };
        let hit = |s: &Targets, x, y| lens_island_destination_hit(s, x, y, 392., 202.);
        assert_eq!(hit(&s, 245., 95.), 299);
        assert_eq!(hit(&s, 245., 122.), FIRST + 1);
        s.problem = 3;
        assert_eq!(hit(&s, 245., 122.), 299);
        assert_eq!(hit(&s, 70., 95.), LOCAL);
        s.problem = 4;
        assert_eq!(hit(&s, 70., 95.), 299);
        assert_eq!(hit(&s, 196., 178.), CANCEL);
    }
}

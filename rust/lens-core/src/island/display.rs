//! A single layout codec and settings policy for persisted displays, the native
//! island and manager previews. Host callbacks provide I/O and string storage.
mod manager;
pub(super) mod readings;
use crate::pages::{decode_layout, encode_layout};
use serde_json::{Value, json};
use std::ffi::c_void;

#[repr(C)]
#[derive(Default)]
pub struct Layout {
    ids: [u32; 5],
    count: u32,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_decode_layout(code: u32) -> Layout {
    let Some(ids) = decode_layout(code) else {
        return Layout {
            count: 6,
            ..Default::default()
        };
    };
    let mut value = Layout {
        count: ids.len() as u32,
        ..Default::default()
    };
    value.ids[..ids.len()].copy_from_slice(&ids);
    value
}
/// # Safety
/// Values points to count contiguous native 32-bit ExpandedWidget IDs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_island_encode_layout(values: *const u32, count: usize) -> u32 {
    if count == 0 {
        return encode_layout(&[]);
    }
    if values.is_null() || count > 5 {
        return 11033;
    }
    encode_layout(unsafe { std::slice::from_raw_parts(values, count) })
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_snap_delay(ms: u32) -> u32 {
    (ms.clamp(100, 1000) + 25) / 50 * 50
}
const FOCUS: u32 = 2;
const COUNTDOWN: u32 = 6;
fn released(code: u32) -> u32 {
    let Some(mut ids) = decode_layout(code) else {
        return 1;
    };
    if ids.is_empty() {
        return 0;
    }
    ids.retain(|&id| id != FOCUS);
    if ids.is_empty() {
        ids.push(0);
    }
    encode_layout(&ids)
}
#[repr(C)]
#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub struct Display {
    screen: i32,
    hide_fullscreen: bool,
    topmost: bool,
    hover: bool,
    compact_time: bool,
    delay: u32,
    speed: u32,
    bounce: u32,
    auto_hide: bool,
    popup: bool,
    face: u8,
    font: u8,
    size: u32,
    material: u32,
    shape: u32,
    clock: u32,
    calendar: u32,
    date: i32,
    count_up: bool,
    reminder: bool,
    left: u32,
    right: u32,
    countdown: u32,
    colors: [u32; 3],
    alphas: [u32; 3],
}
const _: () = assert!(size_of::<Display>() == 88 && std::mem::offset_of!(Display, colors) == 64);
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_released(d: &mut Display, layout: u32) -> u32 {
    // Retired compact selections are still saved, never rendered or polled.
    d.left = 0;
    d.right = 0;
    released(layout)
}
fn compact(id: u32) -> u32 {
    if id == 18 { 0 } else { id }
}

#[repr(C)]
#[derive(Default)]
pub struct Tags {
    ready: i32,
    common: i32,
    left: i32,
    right: i32,
    screen: i32,
    delay: i32,
    layout: i32,
    calendar: i32,
    date: i32,
    countdown: i32,
    popup: i32,
    face: i32,
    font: i32,
    none: i32,
    compact: i32,
}
#[repr(u32)]
#[derive(Debug, PartialEq, Eq)]
pub enum Call {
    Ignore,
    Reject,
    Ready,
    Preview,
    Stop,
    Enable,
    Lock,
    Expand,
    Focus,
    Save,
    Screen,
    Popup,
}
#[repr(C)]
pub struct Plan {
    call: Call,
    layout: u32,
    value: bool,
    cancel: bool,
}
impl Display {
    fn appearance(&mut self, defaults: &Self) {
        self.size = defaults.size;
        self.compact_time = defaults.compact_time;
        self.face = defaults.face;
        self.font = defaults.font;
        self.material = defaults.material;
    }
    fn reset(&mut self, defaults: &Self, layout: u32) {
        self.appearance(defaults);
        self.hide_fullscreen = defaults.hide_fullscreen;
        self.topmost = defaults.topmost;
        self.hover = defaults.hover;
        self.delay = defaults.delay;
        self.speed = defaults.speed;
        self.bounce = defaults.bounce;
        self.auto_hide = defaults.auto_hide;
        self.popup = defaults.popup;
        if decode_layout(layout).is_some_and(|v| v.contains(&COUNTDOWN)) {
            let range = if self.countdown == 1 { 2..3 } else { 0..2 };
            self.colors[range.clone()].copy_from_slice(&defaults.colors[range.clone()]);
            self.alphas[range.clone()].copy_from_slice(&defaults.alphas[range]);
        }
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_display_command(
    command: i32,
    t: &Tags,
    d: &mut Display,
    defaults: &Display,
    layout: u32,
    enabled: bool,
) -> Plan {
    use Call::*;
    let mut p = Plan {
        call: Save,
        layout,
        value: false,
        cancel: false,
    };
    let offset = |first: i32, maximum: i32| {
        command
            .checked_sub(first)
            .filter(|&n| (0..=maximum).contains(&n))
            .map(|n| n as u32)
    };
    if command == t.ready {
        p.call = Ready;
    } else if let Some(id) = offset(t.common, 41) {
        match id {
            0 | 1 => {
                p.call = Enable;
                p.value = id == 0;
            }
            2 | 3 => p.call = Lock,
            4 => {
                d.reset(defaults, layout);
                p.cancel = true;
            }
            5 | 6 => {
                p.call = Expand;
                p.value = id == 5;
            }
            7 | 8 => {
                let visible = manager::lens_island_focus_visible(enabled, layout);
                p.call = if visible { Focus } else { Ignore };
                p.value = id == 7;
            }
            9 | 10 => d.hide_fullscreen = id == 9,
            11 | 12 => d.topmost = id == 11,
            13 | 14 => d.hover = id == 13,
            15 | 16 => d.auto_hide = id == 15,
            17..=19 => d.size = id - 17,
            20..=23 => d.material = id - 20,
            24 | 25 => d.shape = id - 24,
            26 => d.appearance(defaults),
            27..=32 => d.clock = id - 27,
            33..=35 => d.speed = id - 33,
            36..=38 => d.bounce = id - 36,
            39 | 40 => {
                p.call = Preview;
                p.value = id == 40;
            }
            _ => p.call = Stop,
        }
    } else if let Some(id) = offset(t.left, 30) {
        d.left = compact(id);
    } else if let Some(id) = offset(t.right, 30) {
        d.right = compact(id);
    } else if let Some(id) = offset(t.screen, 64) {
        d.screen = id as i32;
        p.call = Screen;
    } else if let Some(id) = offset(t.delay, 900) {
        d.delay = lens_island_snap_delay(100 + id);
    } else if let Some(code) = offset(t.layout, 11032) {
        match decode_layout(code) {
            None => p.call = Ignore,
            Some(ids) if ids.contains(&FOCUS) => p.call = Reject,
            Some(_) => {
                p.layout = code;
                p.cancel = true;
            }
        }
    } else if let Some(id) = offset(t.calendar, 1) {
        d.calendar = id;
    } else if let Some(day) = offset(t.date, 2_932_896) {
        d.date = day as i32;
    } else if let Some(id) = offset(t.countdown, 1) {
        d.countdown = id;
    } else if let Some(id) = offset(t.popup, 1) {
        d.popup = id == 0;
        p.call = Popup;
    } else if let Some(id) = offset(t.face, 5) {
        d.face = id as u8;
    } else if let Some(id) = offset(t.font, 5) {
        d.font = id as u8;
    } else if let Some(id) = offset(t.none, 1) {
        if id == 0 {
            d.face = 6;
        } else {
            d.font = 6;
        }
    } else if let Some(id) = offset(t.compact, 1) {
        d.compact_time = id == 0;
    } else {
        p.call = Ignore;
    }
    p
}

const SIZE: &[&str] = &["small", "standard", "large"];
const MATERIAL: &[&str] = &["none", "liquid-glass", "frosted-glass", "acrylic"];
const SHAPE: &[&str] = &["standard", "capsule"];
const CLOCK: &[&str] = &["simple", "progress", "digital", "date", "flip", "pixel"];
const CALENDAR: &[&str] = &["default", "chinese-almanac"];
const COUNTDOWN_STYLE: &[&str] = &["standard", "violet"];
const SPEED: &[&str] = &["slow", "normal", "fast"];
const BOUNCE: &[&str] = &["subtle", "normal", "bouncy"];
const COLOR_KEYS: [&str; 3] = [
    "countdownTextColor",
    "countdownBackgroundColor",
    "countdownSolidColor",
];
const ALPHA_KEYS: [&str; 3] = [
    "countdownTextAlpha",
    "countdownBackgroundAlpha",
    "countdownSolidAlpha",
];
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Bytes {
    ptr: *const u8,
    n: usize,
}
impl Bytes {
    pub(super) fn new(data: &str) -> Self {
        Self::from_bytes(data.as_bytes())
    }
    pub(super) fn from_bytes(data: &[u8]) -> Self {
        Self {
            ptr: data.as_ptr(),
            n: data.len(),
        }
    }
    pub(super) fn bytes(&self) -> &[u8] {
        if self.ptr.is_null() || self.n == 0 {
            return &[];
        }
        // The bridge lends the source buffer or an immutable compact-widget ID.
        unsafe { std::slice::from_raw_parts(self.ptr, self.n) }
    }
    pub(super) fn string(&self) -> &str {
        std::str::from_utf8(self.bytes()).unwrap_or_default()
    }
}
#[repr(C)]
pub struct Codec {
    ctx: *mut c_void,
    widget: unsafe extern "C" fn(u32) -> Bytes,
    emit: unsafe extern "C" fn(*mut c_void, Bytes, Bytes),
    layout: u32,
    last: i32,
}
impl Codec {
    fn name(&self, i: u32) -> Bytes {
        unsafe { (self.widget)(i) }
    }
    fn send(&self, a: &str, b: &str) {
        unsafe { (self.emit)(self.ctx, Bytes::new(a), Bytes::new(b)) }
    }
}
fn value(j: &Value, k: &str, max: u32) -> Option<u32> {
    j.get(k)?
        .as_u64()
        .filter(|n| *n <= u64::from(max))
        .map(|n| n as u32)
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_read_display(d: &mut Display, c: &mut Codec, input: Bytes) -> bool {
    if input.n > 8192 {
        return false;
    }
    let Ok(j) = serde_json::from_str::<Value>(input.string()) else {
        return false;
    };
    if j.get("version").and_then(Value::as_u64) != Some(1) {
        return false;
    }
    if let Some(screen @ -1..=64) = j["screen"].as_i64() {
        d.screen = screen as i32;
    }
    let identity = j["screenIdentity"]
        .as_str()
        .filter(|id| d.screen > 0 && id.len() <= 1024 && !id.contains('\0'))
        .unwrap_or_default();
    let title = j["countdownTitle"]
        .as_str()
        .filter(|s| s.len() <= 2000)
        .unwrap_or_default();
    for (k, out) in [
        ("hideFullscreen", &mut d.hide_fullscreen),
        ("topmost", &mut d.topmost),
        ("hoverExpand", &mut d.hover),
        ("autoHide", &mut d.auto_hide),
        ("autoPopupEnabled", &mut d.popup),
        ("compactTimeEnabled", &mut d.compact_time),
        ("countdownCountUp", &mut d.count_up),
        ("countdownReminder", &mut d.reminder),
    ] {
        if let Some(b) = j[k].as_bool() {
            *out = b;
        }
    }
    if let Some(n) = value(&j, "expandedLayout", 11032).filter(|n| decode_layout(*n).is_some()) {
        c.layout = n;
    }
    if let Some(n @ 100..=1000) = value(&j, "hoverDelayMs", 1000) {
        d.delay = lens_island_snap_delay(n);
    }
    if let Some(n) = value(&j, "compactFace", 6) {
        d.face = n as u8;
    }
    if let Some(n) = value(&j, "compactTimeFont", 6) {
        d.font = n as u8;
    }
    if let Some(n) = value(&j, "countdownDate", 2_932_896) {
        d.date = n as i32;
    }
    if let Some(n @ 1..) = value(&j, "lastCountdownNoticeDay", 2_932_896) {
        c.last = n as i32;
    }
    for (key, names, out) in [
        ("size", SIZE, &mut d.size),
        ("material", MATERIAL, &mut d.material),
        ("shape", SHAPE, &mut d.shape),
        ("clockStyle", CLOCK, &mut d.clock),
        ("calendarStyle", CALENDAR, &mut d.calendar),
        ("countdownStyle", COUNTDOWN_STYLE, &mut d.countdown),
        ("animationSpeed", SPEED, &mut d.speed),
        ("bounce", BOUNCE, &mut d.bounce),
    ] {
        if let Some(index) = j[key]
            .as_str()
            .and_then(|s| names.iter().position(|v| *v == s))
        {
            *out = index as u32;
        }
    }
    for (key, out) in [("leftWidget", &mut d.left), ("rightWidget", &mut d.right)] {
        if let Some(id) = j[key]
            .as_str()
            .and_then(|s| (0..31).find(|&id| c.name(id).string() == s))
        {
            *out = compact(id);
        }
    }
    for i in 0..3 {
        if let Some(n) = value(&j, COLOR_KEYS[i], 0xffffff) {
            d.colors[i] = n;
        }
        if let Some(n) = value(&j, ALPHA_KEYS[i], 255) {
            d.alphas[i] = n;
        }
    }
    c.send(identity, title);
    true
}
fn name<'a>(names: &'a [&str], index: u32) -> &'a str {
    names.get(index as usize).copied().unwrap_or(names[0])
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_write_display(
    d: &Display,
    c: &Codec,
    mode: u32,
    identity: Bytes,
    title: Bytes,
) {
    let mut j = document(d, mode, c.layout, title);
    if mode == 0 {
        if d.screen > 0 && !identity.string().is_empty() {
            j["screenIdentity"] = json!(identity.string());
        }
        j["lastCountdownNoticeDay"] = json!(c.last);
        j["leftWidget"] = json!(c.name(d.left).string());
        j["rightWidget"] = json!(c.name(d.right).string());
    }
    c.send(&j.to_string(), "");
}
fn document(d: &Display, mode: u32, layout: u32, title: Bytes) -> Value {
    let mut j = json!({
        "version":1,"size":name(SIZE,d.size),"compactTimeEnabled":d.compact_time,"compactFace":d.face,
        "compactTimeFont":d.font,"material":name(MATERIAL,d.material),"shape":name(SHAPE,d.shape),
        "clockStyle":name(CLOCK,d.clock),"calendarStyle":name(CALENDAR,d.calendar),
        "animationSpeed":name(SPEED,d.speed),"bounce":name(BOUNCE,d.bounce),
        "expandedLayout":if mode==0{layout}else{released(layout)},
    });
    if mode != 2 {
        j["hideFullscreen"] = json!(d.hide_fullscreen);
        j["topmost"] = json!(d.topmost);
        j[if mode == 0 { "hoverExpand" } else { "hover" }] = json!(d.hover);
        j["autoHide"] = json!(d.auto_hide);
        j["autoPopupEnabled"] = json!(d.popup);
        j["hoverDelayMs"] = json!(d.delay);
        j["countdownStyle"] = json!(name(COUNTDOWN_STYLE, d.countdown));
        j["countdownDate"] = json!(d.date);
        j["countdownTitle"] = json!(title.string());
        j["countdownReminder"] = json!(d.reminder);
    }
    if mode == 0 {
        j["screen"] = json!(d.screen);
        j["countdownCountUp"] = json!(d.count_up);
        for i in 0..3 {
            j[COLOR_KEYS[i]] = json!(d.colors[i]);
            j[ALPHA_KEYS[i]] = json!(d.alphas[i]);
        }
    } else {
        j["leftWidget"] = json!(d.left);
        j["rightWidget"] = json!(d.right);
    }
    j
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tags() -> Tags {
        Tags {
            ready: 1,
            common: 10,
            left: 60,
            right: 100,
            screen: 140,
            delay: 210,
            layout: 1200,
            calendar: 13000,
            countdown: 13002,
            popup: 13004,
            face: 13006,
            font: 13012,
            none: 13018,
            compact: 13020,
            date: 14000,
        }
    }
    #[test]
    fn none_and_retired_selections_never_erase_the_saved_layout() {
        let t = tags();
        let mut d = Display::default();
        let apply = |id, d: &mut Display| {
            lens_island_display_command(id, &t, d, &Display::default(), 1, true)
        };
        apply(t.none, &mut d);
        apply(t.none + 1, &mut d);
        apply(t.compact + 1, &mut d);
        assert_eq!((d.face, d.font, d.compact_time), (6, 6, false));
        assert_eq!(apply(t.layout + 3, &mut d).call, Call::Reject);
        assert_eq!(apply(t.layout + 6, &mut d).call, Call::Ignore);
        apply(t.left + 18, &mut d);
        apply(t.right + 21, &mut d);
        assert_eq!((d.left, d.right), (0, 21));
        let mut shown = d;
        assert_eq!(lens_island_released(&mut shown, 3), 1);
        assert_eq!((d.right, shown.right), (21, 0));
        assert_eq!(released(0), 0);
        assert_eq!(released(encode_layout(&[5, 2, 4])), encode_layout(&[5, 4]));
    }
    #[test]
    fn reset_only_changes_colors_for_the_active_countdown_style() {
        let t = tags();
        let defaults = Display {
            colors: [1, 2, 3],
            alphas: [33, 44, 55],
            ..Default::default()
        };
        for (layout, style, expected) in [
            (1, 0, [0, 0, 0]),
            (4424, 0, [1, 2, 0]),
            (4424, 1, [0, 0, 3]),
        ] {
            let mut d = Display {
                countdown: style,
                face: 6,
                clock: 5,
                screen: 3,
                ..Default::default()
            };
            let plan =
                lens_island_display_command(t.common + 4, &t, &mut d, &defaults, layout, true);
            assert!(plan.cancel);
            assert_eq!(d.colors, expected);
            assert_eq!((d.face, d.screen, d.clock), (0, 3, 5));
        }
    }
    #[test]
    fn malformed_options_are_ignored_and_preview_never_includes_screen_identity() {
        unsafe extern "C" fn widget(_: u32) -> Bytes {
            Bytes::new("none")
        }
        unsafe extern "C" fn emit(ctx: *mut c_void, a: Bytes, b: Bytes) {
            unsafe {
                *ctx.cast::<(String, String)>() = (a.string().to_owned(), b.string().to_owned());
            }
        }
        let mut output = (String::new(), String::new());
        let mut codec = Codec {
            ctx: (&mut output as *mut (String, String)).cast(),
            widget,
            emit,
            layout: 1,
            last: 0,
        };
        let mut d = Display {
            size: 1,
            delay: 300,
            ..Default::default()
        };
        let raw = r#"{"version":1,"hoverDelayMs":175,"size":true,"compactFace":6,"expandedLayout":6,"screen":2,"screenIdentity":"x\u0000y","countdownTitle":"示例"}"#;
        assert!(lens_island_read_display(
            &mut d,
            &mut codec,
            Bytes::new(raw)
        ));
        assert_eq!((d.size, d.delay, d.face, codec.layout), (1, 200, 6, 1));
        assert_eq!(output, ("".to_owned(), "示例".to_owned()));
        lens_island_write_display(&d, &codec, 2, Bytes::new("identity"), Bytes::new("title"));
        let v: Value = serde_json::from_str(&output.0).unwrap();
        assert!(v.get("screenIdentity").is_none() && v.get("countdownTitle").is_none());
        let original = d;
        assert!(!lens_island_read_display(
            &mut d,
            &mut codec,
            Bytes::new(r#"{"version":"1","size":"small"}"#)
        ));
        assert_eq!(d, original);
    }
}

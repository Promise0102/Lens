//! The host only measures DirectWrite text and rasterizes primitives. Rust
//! computes every foreground element, including ellipsis, icons and hit areas.
use super::*;
use crate::widgets::paint::*;
#[path = "icons.rs"]
mod icons;
#[path = "styles.rs"]
mod styles;
use icons::{draw_icon, icon};
const SUN:u32=0xffc83c;
fn temp(n: f64) -> String {
    if (-273.0..=1000.).contains(&n) {
        ((n + 0.5).floor() as i32).to_string()
    } else {
        "--".into()
    }
}
fn hour_label(t: &str) -> String {
    if minute(t, 0).is_none() {
        return "--".into();
    }
    if &t[14..] == "00" {
        let hour = &t[11..13];
        hour.strip_prefix('0').unwrap_or(hour).into()
    } else {
        t[11..].into()
    }
}
fn status(flags: &Status, data: Option<&Snapshot>) -> &'static str {
    match (flags.error, data) {
        (Error::Invalid, Some(_)) => "IP 定位失败 · 显示上次天气",
        (Error::Invalid, None) => "IP 定位失败，可重试或选择城市",
        (Error::Ok, Some(_)) if flags.loading => "正在更新 · 显示上次天气",
        (Error::Ok, _) if flags.failed => "天气已更新，本地缓存保存失败",
        (Error::Ok, Some(d)) if d.approximate_location => "IP 估算 · 可在设置中选择城市",
        (Error::Ok, _) => "",
        (_, Some(_)) => "更新失败 · 显示上次天气",
        (_, None) => "定位或天气不可用，可在设置中选择城市",
    }
}
fn tips(s: &Snapshot, mut local: impl FnMut(i64, &str) -> Option<String>, slots: &mut [String; 9]) {
    let mut time = |t| {
        local(t, &s.timezone)
            .filter(|s| minute(s, 0).is_some())
            .map(|v| v.replace('T', " "))
            .unwrap_or_else(|| "未知".into())
    };
    let location = if s.approximate_location {
        " · IP 估算"
    } else if s.city_id == "auto" {
        " · 自动定位"
    } else {
        ""
    };
    let range = if s.remaining_day {
        "今日余下时段高低温（逐小时预报估算，不含此前实测温度）"
    } else {
        "今日最高 / 最低温"
    };
    let (kind, source) = match s.source {
        Source::Met => (
            format!("预报\n数据发布 {}", time(s.source_updated_at)),
            "挪威气象局 · CC BY 4.0",
        ),
        Source::Observation => ("观测".into(), "和风天气公开页面"),
    };
    slots[0] = format!(
        "{}{location}\n{}\n{range}\n{} {kind}\n获取 {}\n{}\n{source}",
        simplify(&s.city_name),
        simplify(&s.condition),
        time(s.valid_at),
        time(s.updated_at),
        s.timezone
    );
    for (slot, h) in slots[2..8].iter_mut().zip(&s.hourly) {
        *slot = format!(
            "{} · {}",
            h.time.replace('T', " "),
            simplify(&h.condition)
        );
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_text(s: Str, out: Writer) {
    if let Some(v) = s.get().filter(|v| v.len() <= 4096) {
        out.send(&simplify(v))
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_temperature(n: f64, out: Writer) {
    out.send(&temp(n))
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_hour(s: Str, out: Writer) {
    out.send(&hour_label(s.get().unwrap_or_default()))
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_status(flags: Status, data: Option<&Data>, out: Writer) {
    out.send(status(&flags, data.and_then(Data::read).as_ref()))
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_tips(
    flags: Status,
    data: Option<&Data>,
    local: Local,
    slots: &[Writer; 9],
) {
    let labels = tip_labels(flags, data, |utc, name| local.time(utc, name));
    for (out, text) in slots.iter().zip(labels) {
        out.send(&text);
    }
}
pub fn tip_labels(
    flags: Status,
    data: Option<&Data>,
    local: impl FnMut(i64, &str) -> Option<String>,
) -> [String; 9] {
    let mut slots = std::array::from_fn(|_| String::new());
    let s = data.and_then(Data::read);
    slots[8] = status(&flags, s.as_ref()).into();
    if let Some(s) = s {
        tips(&s, local, &mut slots)
    }
    slots
}
pub fn tip_rects(w: f32, h: f32, style: i32) -> [Area; 9] {
    styles::rects(w, h, style)
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_fit(c: &Canvas, s: Wide, width: f32, out: Writer) {
    if let Ok(s) = String::from_utf16(s.units()) {
        out.send(&c.fit(&s, 10., NORMAL, width, 1.))
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_icon(code: i32, day: bool) -> u32 {
    icon(code, day)
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_draw_icon(c: &Canvas, resource: u32, area: &Area) {
    draw_icon(c, resource, *area)
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_style_valid(style: i32) -> bool {
    (1..=4).contains(&style)
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_draw(
    c: &Canvas,
    w: f32,
    h: f32,
    flags: Status,
    data: Option<&Data>,
    city: Str,
    style: i32,
) {
    let value = data.and_then(Data::read);
    styles::draw(
        c,
        w,
        h,
        &flags,
        value.as_ref(),
        city.get().unwrap_or_default(),
        style,
    )
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_tip_rects(w: f32, h: f32, style: i32, out: &mut [Area; 9]) {
    *out = tip_rects(w, h, style)
}

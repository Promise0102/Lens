//! Forecasts, provider cache, location confidence and weather widget.
//! The host supplies transport, a clock, local time conversion and drawing primitives.
use crate::productivity::Date;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

mod backend;
mod codec;
mod location;
mod places;
mod preferences;
mod provider;
mod qweather;
mod session;
mod view;
mod wire;
mod worker;

use places::{named, simplify, valid_city};
pub use view::{tip_labels, tip_rects};
pub use wire::{Data, Status};
use wire::*;

const MIN: i64 = 60_000;
const HOUR: i64 = 60 * MIN;
const DAY: i64 = 24 * HOUR;
const LAST: i64 = 253_402_300_799_999;
const MAX_BODY: usize = 512 * 1024;
const MAX_DISPLAY: usize = 128 * 1024;
const MAX_PROVIDER: usize = 8 * MAX_BODY + 16384;
const MET: &str = "https://api.met.no/weatherapi/locationforecast/2.0/compact";
const CHINA: &str = "Asia/Shanghai";
const HERE: &str = "当前位置";

#[derive(Clone, Default, Serialize, Deserialize)]
struct Location {
    latitude: f64,
    longitude: f64,
    name: String,
    timezone: String,
}
impl Location {
    fn valid(&self) -> bool {
        (-90.0..=90.0).contains(&self.latitude)
            && (-180.0..=180.0).contains(&self.longitude)
            && clean(&self.name, 240)
            && clean(&self.timezone, 128)
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ForecastHour {
    time: String,
    temperature: f64,
    weather_code: i32,
    condition: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    is_day: Option<bool>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ForecastDay {
    date: String,
    high: f64,
    low: f64,
    weather_code: i32,
    condition: String,
}
#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
enum Source {
    #[default]
    #[serde(rename = "met-norway")]
    Met,
    #[serde(rename = "qweather-page")]
    Observation,
}
impl Source {
    fn kind(&self) -> &'static str {
        match self {
            Self::Met => "forecast",
            Self::Observation => "observation",
        }
    }
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
    city_id: String,
    city_name: String,
    location: Location,
    source: Source,
    source_url: String,
    timezone: String,
    updated_at: i64,
    source_updated_at: i64,
    valid_at: i64,
    temperature: f64,
    humidity: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    apparent_temperature: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    wind_speed: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    wind_direction: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pressure: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    visibility: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    uv: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    precipitation: Option<f64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    sunrise: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    sunset: String,
    weather_code: i32,
    condition: String,
    is_day: bool,
    #[serde(skip)]
    remaining_day: bool,
    hourly: Vec<ForecastHour>,
    forecast: Vec<ForecastDay>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    approximate_location: bool,
}
fn instant(t: i64) -> bool {
    (0..=LAST).contains(&t)
}
fn clean(text: &str, max: usize) -> bool {
    text.len() <= max && !text.bytes().any(|c| c.is_ascii_control())
}
fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit())
}
fn decimal(s: &str) -> Option<f64> {
    let unsigned = s.strip_prefix('-').unwrap_or(s);
    let ok = unsigned
        .split_once('.')
        .map_or_else(|| digits(unsigned), |(a, b)| digits(a) && digits(b));
    ok.then(|| s.parse::<f64>().ok())
        .flatten()
        .filter(|n| n.is_finite())
}
fn clock(s: &str) -> bool {
    s.len() == 5
        && s.is_ascii()
        && s.as_bytes()[2] == b':'
        && digits(&s[..2])
        && digits(&s[3..])
        && &s[..2] <= "23"
        && &s[3..] <= "59"
}
fn minute(s: &str, offset: i32) -> Option<i64> {
    if s.len() != 16
        || !s.is_ascii()
        || !(-1440..=1440).contains(&offset)
        || &s[4..5] != "-"
        || &s[7..8] != "-"
        || &s[10..11] != "T"
        || !clock(&s[11..])
    {
        return None;
    }
    let int = |v: &str| digits(v).then(|| v.parse::<i32>().ok()).flatten();
    let date = Date::new(int(&s[..4])?, int(&s[5..7])?, int(&s[8..10])?);
    date.valid().then_some(
        date.epoch_days() as i64 * DAY
            + int(&s[11..13])? as i64 * HOUR
            + (int(&s[14..])? - offset) as i64 * MIN,
    )
}
fn utc(s: &str) -> Option<i64> {
    if !(20..=30).contains(&s.len())
        || !s.is_ascii()
        || !s.ends_with('Z')
        || &s[16..17] != ":"
        || !digits(&s[17..19])
        || &s[17..19] > "59"
    {
        return None;
    }
    let mut t = minute(&s[..16], 0)? + s[17..19].parse::<i64>().ok()? * 1000;
    if s.len() > 20 {
        let sub = s[19..s.len() - 1].strip_prefix('.')?;
        if !digits(sub) {
            return None;
        }
        for (c, factor) in sub.bytes().zip([100, 10, 1]) {
            t += i64::from(c - b'0') * factor;
        }
    }
    Some(t)
}
pub fn formatted(t: i64, offset: i32) -> Option<String> {
    if !(-1440..=1440).contains(&offset) {
        return None;
    }
    let local = t.checked_add(offset as i64 * MIN)?;
    let date = Date::from_epoch(local.div_euclid(DAY).try_into().ok()?)?;
    let rem = local.rem_euclid(DAY);
    Some(format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}",
        date.year,
        date.month,
        date.day,
        rem / HOUR,
        rem % HOUR / MIN
    ))
}
fn http_date(s: &str) -> Option<i64> {
    if s.len() != 29
        || !s.is_ascii()
        || &s[3..5] != ", "
        || [7, 11, 16].iter().any(|i| s.as_bytes()[*i] != b' ')
        || &s[25..] != " GMT"
    {
        return None;
    }
    let m = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ]
    .iter()
    .position(|v| *v == &s[8..11])?
        + 1;
    utc(&format!(
        "{}-{m:02}-{}T{}Z",
        &s[12..16],
        &s[5..7],
        &s[17..25]
    ))
}
fn label(code: i32) -> &'static str {
    match code {
        0 => "晴",
        1 => "晴间多云",
        2 => "多云",
        3 => "阴",
        45 => "雾",
        48 => "雾凇",
        51 => "小毛毛雨",
        53 => "毛毛雨",
        55 => "强毛毛雨",
        56 => "轻冻毛毛雨",
        57 => "冻毛毛雨",
        61 => "小雨",
        63 => "中雨",
        65 => "大雨",
        66 => "轻冻雨",
        67 => "冻雨",
        71 => "小雪",
        73 => "中雪",
        75 => "大雪",
        77 => "米雪",
        80 => "小阵雨",
        81 => "阵雨",
        82 => "强阵雨",
        85 => "小阵雪",
        86 => "强阵雪",
        95 => "雷雨",
        96 => "雷雨伴冰雹",
        99 => "强雷雨伴冰雹",
        _ => "未知天气",
    }
}
impl Snapshot {
    fn valid(&self) -> bool {
        let text = |s: &str, n| !s.is_empty() && clean(s, n);
        let code = |c| (0..=999).contains(&c);
        let temp = |t| (-100.0..=70.0).contains(&t);
        let num = |n: Option<f64>, min, max| n.is_none_or(|v| (min..=max).contains(&v));
        let url_ok = self.source_url.is_empty()
            || match self.source {
                Source::Met => self.source_url == MET,
                Source::Observation => {
                    self.source_url.len() <= 200
                        && self
                            .source_url
                            .strip_prefix("https://www.qweather.com/weather/")
                            .and_then(|s| s.strip_suffix(".html"))
                            .is_some_and(|s| {
                                !s.is_empty()
                                    && s.bytes().all(|c| {
                                        c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-'
                                    })
                            })
                }
            };
        valid_city(&self.city_id)
            && (!self.approximate_location || self.city_id == "auto")
            && self.location.valid()
            && text(&self.city_name, 240)
            && text(&self.timezone, 128)
            && url_ok
            && (self.source != Source::Observation
                || (!self.remaining_day && self.timezone == CHINA))
            && [self.updated_at, self.source_updated_at, self.valid_at]
                .into_iter()
                .all(instant)
            && temp(self.temperature)
            && (0.0..=100.0).contains(&self.humidity)
            && num(self.apparent_temperature, -120., 100.)
            && num(self.wind_speed, 0., 540.)
            && num(self.wind_direction, 0., 360.)
            && num(self.pressure, 300., 1200.)
            && num(self.visibility, 0., 200.)
            && num(self.uv, 0., 30.)
            && num(self.precipitation, 0., 100.)
            && [self.sunrise.as_str(), self.sunset.as_str()]
                .iter()
                .all(|t| t.is_empty() || clock(t))
            && code(self.weather_code)
            && text(&self.condition, 160)
            && self.hourly.len() <= 6
            && self.hourly.iter().all(|h| {
                minute(&h.time, 0).is_some()
                    && temp(h.temperature)
                    && code(h.weather_code)
                    && text(&h.condition, 160)
            })
            && (1..=3).contains(&self.forecast.len())
            && self
                .forecast
                .windows(2)
                .all(|pair| pair[0].date < pair[1].date)
            && self.forecast.iter().all(|d| {
                d.date.len() == 10
                    && minute(&format!("{}T00:00", d.date), 0).is_some()
                    && temp(d.high)
                    && temp(d.low)
                    && d.low <= d.high
                    && code(d.weather_code)
                    && text(&d.condition, 160)
            })
    }
    fn usable(&self, city: &str, now: i64) -> bool {
        self.city_id == city
            && self.valid()
            && now >= self.updated_at
            && now - self.updated_at <= DAY
    }
    fn simplified(mut self) -> Option<Self> {
        self.city_name = simplify(&self.city_name);
        self.location.name = simplify(&self.location.name);
        self.condition = simplify(&self.condition);
        for h in &mut self.hourly {
            h.condition = simplify(&h.condition)
        }
        for d in &mut self.forecast {
            d.condition = simplify(&d.condition)
        }
        self.valid().then_some(self)
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_weather_parse_time(s: Str, kind: i32, offset: i32, out: &mut i64) -> bool {
    let parsed = s.get().and_then(|s| match kind {
        0 => minute(s, offset),
        1 => utc(s),
        2 => http_date(s),
        _ => None,
    });
    parsed.is_some_and(|t| {
        *out = t;
        true
    })
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_format_time(t: i64, offset: i32, out: Sink) -> bool {
    formatted(t, offset).is_some_and(|v| out.send(&v))
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_label(code: i32, out: Sink) {
    out.send(label(code));
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_valid_location(place: &Place) -> bool {
    place.read().is_some_and(|p| p.valid())
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_valid_snapshot(value: &Data) -> bool {
    value.read().is_some_and(|s| s.valid())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cache_ranges_source_and_optional_measurements() {
        let now = utc("2026-07-01T00:00:00Z").unwrap();
        let s = Snapshot {
            city_id: "auto".into(),
            city_name: "苏州".into(),
            location: named("shanghai").unwrap(),
            source: Source::Met,
            source_url: MET.into(),
            timezone: CHINA.into(),
            updated_at: now,
            source_updated_at: now,
            valid_at: now,
            condition: "多云".into(),
            weather_code: 2,
            wind_direction: Some(0.),
            pressure: Some(1005.),
            uv: Some(4.),
            sunrise: "06:22".into(),
            precipitation: Some(10.),
            remaining_day: true,
            approximate_location: true,
            forecast: vec![ForecastDay {
                date: "2026-07-01".into(),
                high: 28.,
                low: 17.,
                weather_code: 2,
                condition: "多云".into(),
            }],
            ..Snapshot::default()
        };
        let encoded = codec::encode(&s).unwrap();
        let restored = codec::decode(&encoded, "auto", now + DAY).unwrap();
        assert!(restored.remaining_day && restored.approximate_location);
        assert_eq!(restored.wind_direction, Some(0.));
        assert_eq!(restored.precipitation, Some(10.));
        assert_eq!(restored.sunrise, "06:22");
        let mut root: Value = serde_json::from_str(&encoded).unwrap();
        for (key, value) in [
            ("sourceUrl", json!("https://invalid.example")),
            ("dataKind", json!("observation")),
            ("pressure", json!(0)),
            ("uv", Value::Null),
            ("sunrise", json!("24:00")),
            ("location", json!([1, 2, "苏州", "UTC"])),
        ] {
            let old = std::mem::replace(&mut root["snapshot"][key], value);
            assert!(
                codec::decode(&root.to_string(), "auto", now).is_none(),
                "{key}"
            );
            root["snapshot"][key] = old;
        }
    }
    #[test]
    fn malformed_dates_and_abi_layout() {
        for s in ["2026-03-01T00:00:00.1Z", "2024-02-29T23:59:59.999999999Z"] {
            let t = utc(s).unwrap();
            assert_eq!(formatted(t, 0).as_deref(), Some(&s[..16]));
        }
        for s in [
            "2001-01-01T00:00:0年",
            "2020-13-01T00:00:00Z",
            "2000-02-29T00:00:60Z",
        ] {
            assert_eq!(utc(s), None)
        }
        assert_eq!(minute("2026-02-29T12:35", 0), None);
        assert_eq!(formatted(i64::MIN, -1440), None);
        #[cfg(target_pointer_width = "64")]
        {
            assert_eq!(size_of::<Data>(), 744);
            assert_eq!(size_of::<Place>(), 48);
            assert_eq!(size_of::<preferences::Window>(), 32);
            assert_eq!(size_of::<Status>(), 8);
        }
    }
}

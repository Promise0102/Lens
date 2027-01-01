//! One snapshot supplies all 30 compact labels and the manager's preview.
//! The host samples platform data. Missing optional numbers cross as NaN.
use super::{Bytes, Value, c_void, json};
use crate::{
    island::{Text, clock::Time},
    productivity::{Date, month_length},
};
use std::fmt::Write;

#[repr(C)]
pub(super) struct Sample {
    time: Time,
    now: u64,
    sampled: u64,
    lunar: Bytes,
    condition: Text,
    sunrise: Text,
    sunset: Text,
    battery: f64,
    disk: f64,
    cpu: f64,
    memory: f64,
    download: f64,
    upload: f64,
    humidity: f64,
    wind: f64,
    direction: f64,
    uv: f64,
    pressure: f64,
    visibility: f64,
    apparent: f64,
    precipitation: f64,
    high: i32,
    low: i32,
    temperature: i32,
    files: u32,
    english: bool,
    plugged: bool,
    has_battery: bool,
    weather: bool,
    range: bool,
    metrics: bool,
}
#[derive(Default)]
struct Reading {
    text: String,
    secondary: String,
    progress: Option<f64>,
    other: Option<f64>,
    color: u32,
    available: bool,
}
const DEFAULT: u32 = 0x8abfff;
fn label(s: impl Into<String>, color: u32) -> Reading {
    Reading {
        text: s.into(),
        color,
        available: true,
        ..Default::default()
    }
}
fn missing() -> Reading {
    Reading {
        text: "—".into(),
        color: DEFAULT,
        ..Default::default()
    }
}
fn percent(value: f64, color: u32) -> Reading {
    if !value.is_finite() {
        return missing();
    }
    let n = value.clamp(0., 100.);
    Reading {
        progress: Some(n / 100.),
        ..label(format!("{}%", n.round() as i32), color)
    }
}
fn number(value: f64, suffix: &str, color: u32) -> Reading {
    if !value.is_finite() {
        return missing();
    }
    label(format!("{}{suffix}", value.round() as i32), color)
}
fn rate(value: f64) -> String {
    if value >= 1048576. {
        format!("{:.1} MB/s", value / 1048576.)
    } else {
        format!("{:.1} KB/s", value / 1024.)
    }
}
fn text(value: Text) -> String {
    String::from_utf16(value.view()).unwrap_or_default()
}
impl Sample {
    fn read(&self, kind: u32) -> Reading {
        let t = self.time;
        let day =
            (f64::from(t.hour) * 3600. + f64::from(t.minute) * 60. + f64::from(t.second)) / 86400.;
        let weekday = t.day_name(self.english);
        let (y, m, d) = (i32::from(t.year), i32::from(t.month), i32::from(t.day));
        let fresh = self.metrics && self.now.wrapping_sub(self.sampled) < 6000;
        match kind {
            1 if !self.lunar.bytes().is_empty() => label(self.lunar.string(), 0xffb875),
            2 => label(format!("{weekday} {d:02}"), DEFAULT),
            3 => label(format!("{m}/{d}"), 0xff8f9c),
            4 => label(weekday, DEFAULT),
            5 => label(format!("{:02}:{:02}", t.hour, t.minute), DEFAULT),
            6 => percent(day * 100., 0xffaf61),
            7 => percent(
                (f64::from((u32::from(t.weekday) + 6) % 7) + day) * 100. / 7.,
                0x6bdfaa,
            ),
            8 => percent(
                (f64::from(d - 1) + day) * 100. / f64::from(month_length(y, m).max(1)),
                0x75b9ff,
            ),
            9 => {
                let first = (m - 1) / 3 * 3 + 1;
                let total: i32 = (first..first + 3).map(|month| month_length(y, month)).sum();
                let passed: i32 = (first..m).map(|month| month_length(y, month)).sum();
                percent(
                    (f64::from(passed + d - 1) + day) * 100. / f64::from(total.max(1)),
                    0xffd36e,
                )
            }
            10 => {
                let date = Date::new(y, m, d);
                let passed = if date.valid() {
                    date.epoch_days() - Date::new(y, 1, 1).epoch_days()
                } else {
                    -1
                };
                let total = if month_length(y, 2) == 29 { 366. } else { 365. };
                percent((f64::from(passed) + day) * 100. / total, 0xd393ff)
            }
            11 if fresh && self.upload.is_finite() && self.download.is_finite() => Reading {
                secondary: format!("↓ {}", rate(self.download)),
                ..label(format!("↑ {}", rate(self.upload)), 0x73e4b2)
            },
            12 => label(
                match (self.plugged, self.has_battery, self.english) {
                    (true, _, true) => "AC power",
                    (true, _, false) => "接通电源",
                    (_, true, true) => "On battery",
                    (_, true, false) => "电池供电",
                    (_, _, true) => "No battery",
                    (_, _, false) => "无电池",
                },
                DEFAULT,
            ),
            13 => percent(self.battery, 0x75e5a5),
            14 if fresh => percent(self.cpu, 0x7be0a2),
            15 if fresh => percent(self.memory, 0x91b8ff),
            16 => percent(self.disk, 0xffce6b),
            17 if fresh => {
                let mut out = percent(self.cpu, 0x7be0a2);
                if self.memory.is_finite() {
                    out.other = Some(self.memory / 100.);
                    out.secondary = format!("{}%", self.memory.round() as i32);
                }
                out
            }
            18 => label(
                format!(
                    "{} {}",
                    self.files,
                    if self.english { "files" } else { "个文件" }
                ),
                DEFAULT,
            ),
            _ if !self.weather => missing(),
            19 if self.condition.size > 0 => label(text(self.condition), 0xa9dfff),
            20 if self.range => label(format!("{}°–{}°", self.low, self.high), 0xffb562),
            21 => number(self.humidity, "%", 0x70d9ed),
            22 if self.wind.is_finite() => label(format!("{:.1} m/s", self.wind / 3.6), 0x7cdbd1),
            23 if self.direction.is_finite() => {
                let names = if self.english {
                    ["N", "NE", "E", "SE", "S", "SW", "W", "NW"]
                } else {
                    [
                        "北风",
                        "东北风",
                        "东风",
                        "东南风",
                        "南风",
                        "西南风",
                        "西风",
                        "西北风",
                    ]
                };
                let i = ((self.direction + 22.5) / 45.).floor().rem_euclid(8.) as usize % 8;
                label(names[i], 0x7cdbd1)
            }
            24 => number(self.uv, "", 0xffcf66),
            25 if self.sunrise.size > 0 && self.sunset.size > 0 => Reading {
                secondary: format!("↓ {}", text(self.sunset)),
                ..label(format!("↑ {}", text(self.sunrise)), 0xffcf66)
            },
            26 => number(self.pressure, " hPa", 0xffcf66),
            27 => number(f64::from(self.temperature), "°", 0xffb562),
            28 => number(self.visibility, " km", 0x70d9ed),
            29 => number(self.apparent, "°", 0xffb562),
            30 => number(self.precipitation, "%", 0x75b9ff),
            _ => missing(),
        }
    }
    pub(super) fn values(&self) -> Value {
        Value::Array((1..=30).map(|id|{
            let r=self.read(id);
            json!({"id":id,"text":r.text,"secondary":r.secondary,"available":r.available,"progress":r.progress})
        }).collect())
    }
}
// Preserve the ASCII-only preview wire representation, including surrogate pairs.
pub(in crate::island) fn ascii(value: Value) -> String {
    let s = value.to_string();
    if s.is_ascii() {
        return s;
    }
    let mut encoded = String::with_capacity(s.len());
    let mut start = 0;
    for (i, ch) in s.char_indices() {
        if ch.is_ascii() {
            continue;
        }
        encoded.push_str(&s[start..i]);
        for unit in ch.encode_utf16(&mut [0; 2]) {
            let _ = write!(encoded, "\\u{unit:04x}");
        }
        start = i + ch.len_utf8();
    }
    encoded.push_str(&s[start..]);
    encoded
}
#[repr(C)]
struct Result {
    progress: f64,
    other: f64,
    color: u32,
    available: bool,
    has_progress: bool,
    has_other: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_read_compact(
    s: &Sample,
    kind: u32,
    ctx: *mut c_void,
    put: extern "C" fn(*mut c_void, Bytes, Bytes),
) -> Result {
    let r = s.read(kind);
    put(ctx, Bytes::new(&r.text), Bytes::new(&r.secondary));
    Result {
        progress: r.progress.unwrap_or_default(),
        other: r.other.unwrap_or_default(),
        color: r.color,
        available: r.available,
        has_progress: r.progress.is_some(),
        has_other: r.other.is_some(),
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_compact_values(
    s: &Sample,
    ctx: *mut c_void,
    put: extern "C" fn(*mut c_void, Bytes),
) {
    put(ctx, Bytes::new(&ascii(s.values())));
}
const _: () = assert!(size_of::<Sample>() == 232 && size_of::<Result>() == 24);

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Sample {
        Sample {
            time: Time {
                year: 2024,
                month: 2,
                weekday: 4,
                day: 29,
                hour: 12,
                ..Default::default()
            },
            now: 6100,
            sampled: 101,
            lunar: Bytes::new("X"),
            condition: Text::default(),
            sunrise: Text::default(),
            sunset: Text::default(),
            battery: 45.,
            disk: f64::NAN,
            cpu: 47.5,
            memory: 90.,
            upload: 1024.,
            download: 1048576.,
            humidity: 0.,
            wind: 3.6,
            direction: 337.5,
            uv: f64::NAN,
            pressure: f64::NAN,
            visibility: f64::NAN,
            apparent: -1.5,
            precipitation: f64::NAN,
            high: 5,
            low: -5,
            temperature: 1,
            files: 3,
            english: false,
            plugged: false,
            has_battery: true,
            weather: true,
            range: true,
            metrics: true,
        }
    }
    #[test]
    fn selection_and_preview_share_the_same_metrics_expiry() {
        let mut s = sample();
        assert_eq!(s.read(14).text, "48%");
        assert_eq!(s.read(11).secondary, "↓ 1.0 MB/s");
        assert_eq!(s.read(17).other, Some(0.9));
        let rows = s.values();
        assert_eq!(rows.as_array().unwrap().len(), 30);
        assert_eq!(rows[13]["text"], s.read(14).text);
        s.now += 1;
        assert!(!s.read(14).available && !s.read(17).available);
        assert_eq!(s.values()[13]["progress"], Value::Null);
        assert!(s.read(13).available);
    }
    #[test]
    fn date_and_weather_labels_match_the_selected_language() {
        let mut s = sample();
        assert_eq!(s.read(2).text, "周四 29");
        assert_eq!(s.read(9).text, "65%");
        assert_eq!(s.read(23).text, "北风");
        assert_eq!(s.read(29).text, "-2°");
        s.english = true;
        assert_eq!(s.read(23).text, "N");
        assert_eq!(s.read(18).text, "3 files");
        s.weather = false;
        assert!((19..=30).all(|i| !s.read(i).available));
        assert_eq!(ascii(json!("甲🟦")), r#""\u7532\ud83d\udfe6""#);
    }
}

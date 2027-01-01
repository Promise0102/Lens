//! Borrowed C views. The receiver copies data before returning. No allocator or
//! standard library layout is shared across the ABI. See weather_bridge.h.
use super::*;
pub(super) use crate::widgets::wire::*;
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Local {
    context: Ptr,
    convert: extern "C" fn(Ptr, i64, Str, Sink) -> bool,
}
impl Local {
    pub(super) fn time(self, t: i64, zone: &str) -> Option<String> {
        Sink::receive(|out| (self.convert)(self.context, t, Str::new(zone), out))
    }
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(super) struct Place {
    lat: f64,
    lon: f64,
    name: Str,
    zone: Str,
}
impl Place {
    pub(super) fn read(&self) -> Option<Location> {
        Some(Location {
            latitude: self.lat,
            longitude: self.lon,
            name: self.name.owned()?,
            timezone: self.zone.owned()?,
        })
    }
    pub(super) fn new(v: &Location) -> Self {
        Self {
            lat: v.latitude,
            lon: v.longitude,
            name: Str::new(&v.name),
            zone: Str::new(&v.timezone),
        }
    }
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Hour {
    time: Str,
    condition: Str,
    temperature: f64,
    code: i32,
    day: i32,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Day {
    date: Str,
    condition: Str,
    high: f64,
    low: f64,
    code: i32,
}
#[repr(C)]
#[derive(Default)]
pub struct Data {
    id: Str,
    name: Str,
    place: Place,
    url: Str,
    zone: Str,
    condition: Str,
    sunrise: Str,
    sunset: Str,
    updated: i64,
    published: i64,
    valid: i64,
    temperature: f64,
    humidity: f64,
    measurements: [f64; 7],
    present: u32,
    code: i32,
    source: i32,
    day: bool,
    remaining: bool,
    approximate: bool,
    hours: [Hour; 6],
    days: [Day; 3],
    hour_count: usize,
    day_count: usize,
}
impl Data {
    pub(super) fn read(&self) -> Option<Snapshot> {
        let measurement =
            |i: usize| ((self.present & (1u32 << i)) != 0).then_some(self.measurements[i]);
        let hourly = self
            .hours
            .get(..self.hour_count)?
            .iter()
            .map(|h| {
                Some(ForecastHour {
                    time: h.time.owned()?,
                    temperature: h.temperature,
                    weather_code: h.code,
                    condition: h.condition.owned()?,
                    is_day: (h.day >= 0).then_some(h.day != 0),
                })
            })
            .collect::<Option<Vec<_>>>()?;
        let forecast = self
            .days
            .get(..self.day_count)?
            .iter()
            .map(|d| {
                Some(ForecastDay {
                    date: d.date.owned()?,
                    high: d.high,
                    low: d.low,
                    weather_code: d.code,
                    condition: d.condition.owned()?,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Snapshot {
            city_id: self.id.owned()?,
            city_name: self.name.owned()?,
            location: self.place.read()?,
            source: match self.source {
                0 => Source::Observation,
                1 => Source::Met,
                _ => return None,
            },
            source_url: self.url.owned()?,
            timezone: self.zone.owned()?,
            updated_at: self.updated,
            source_updated_at: self.published,
            valid_at: self.valid,
            temperature: self.temperature,
            humidity: self.humidity,
            apparent_temperature: measurement(0),
            wind_speed: measurement(1),
            wind_direction: measurement(2),
            pressure: measurement(3),
            visibility: measurement(4),
            uv: measurement(5),
            precipitation: measurement(6),
            sunrise: self.sunrise.owned()?,
            sunset: self.sunset.owned()?,
            weather_code: self.code,
            condition: self.condition.owned()?,
            is_day: self.day,
            remaining_day: self.remaining,
            approximate_location: self.approximate,
            hourly,
            forecast,
        })
    }
    fn new(v: &Snapshot) -> Self {
        let mut data = Self {
            id: Str::new(&v.city_id),
            name: Str::new(&v.city_name),
            place: Place::new(&v.location),
            url: Str::new(&v.source_url),
            zone: Str::new(&v.timezone),
            condition: Str::new(&v.condition),
            sunrise: Str::new(&v.sunrise),
            sunset: Str::new(&v.sunset),
            updated: v.updated_at,
            published: v.source_updated_at,
            valid: v.valid_at,
            temperature: v.temperature,
            humidity: v.humidity,
            code: v.weather_code,
            source: i32::from(v.source == Source::Met),
            day: v.is_day,
            remaining: v.remaining_day,
            approximate: v.approximate_location,
            hour_count: v.hourly.len(),
            day_count: v.forecast.len(),
            ..Self::default()
        };
        for (i, n) in [
            v.apparent_temperature,
            v.wind_speed,
            v.wind_direction,
            v.pressure,
            v.visibility,
            v.uv,
            v.precipitation,
        ]
        .into_iter()
        .enumerate()
        {
            if let Some(n) = n {
                data.measurements[i] = n;
                data.present |= 1 << i;
            }
        }
        for (h, t) in v.hourly.iter().zip(&mut data.hours) {
            *t = Hour {
                time: Str::new(&h.time),
                condition: Str::new(&h.condition),
                temperature: h.temperature,
                code: h.weather_code,
                day: h.is_day.map_or(-1, i32::from),
            };
        }
        for (d, t) in v.forecast.iter().zip(&mut data.days) {
            *t = Day {
                date: Str::new(&d.date),
                condition: Str::new(&d.condition),
                high: d.high,
                low: d.low,
                code: d.weather_code,
            };
        }
        data
    }
}
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Output {
    context: Ptr,
    write: extern "C" fn(Ptr, &Data) -> bool,
}
impl Output {
    pub(super) fn send(self, s: Option<&Snapshot>) -> bool {
        s.is_some_and(|s| {
            s.hourly.len() <= 6
                && s.forecast.len() <= 3
                && (self.write)(self.context, &Data::new(s))
        })
    }
    pub(super) fn receive(call: impl FnOnce(Output)) -> Option<Snapshot> {
        extern "C" fn accept(ctx: Ptr, data: &Data) -> bool {
            let Some(snapshot) = data.read() else {
                return false;
            };
            // SAFETY: ctx points to the local Option below only during this invocation.
            unsafe {
                *ctx.cast::<Option<Snapshot>>() = Some(snapshot);
            }
            true
        }
        let mut value = None;
        call(Output {
            context: (&raw mut value).cast(),
            write: accept,
        });
        value
    }
}
#[repr(i32)]
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Error {
    #[default]
    Ok,
    Invalid,
    Unavailable,
    Delayed,
    Cancelled,
}
#[repr(C)]
#[derive(Default)]
pub struct Status {
    pub(super) error: Error,
    pub loading: bool,
    pub failed: bool,
}

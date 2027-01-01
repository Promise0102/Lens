//! MET Norway compact forecasts and v2 display cache.
use super::*;

// Cap input before parsing and nesting even in unknown extension fields.
pub(super) fn parse(text: &str, max: usize, depth: usize) -> Option<Value> {
    if text.is_empty() || text.len() > max {
        return None;
    }
    let mut level = 0usize;
    let (mut quoted, mut escape) = (false, false);
    for c in text.bytes() {
        if quoted && escape {
            escape = false;
            continue;
        }
        match c {
            b'"' => quoted = !quoted,
            b'\\' if quoted => escape = true,
            b'{' | b'[' if !quoted => {
                level += 1;
                if level > depth {
                    return None;
                }
            }
            b'}' | b']' if !quoted => level = level.checked_sub(1)?,
            _ => {}
        }
    }
    serde_json::from_str(text).ok()
}
fn symbol(s: &str) -> Option<(i32, &'static str, Option<bool>)> {
    let (s, day) = match s.rsplit_once('_') {
        Some((s, "day")) => (s, Some(true)),
        Some((s, "night")) => (s, Some(false)),
        Some((s, "polartwilight")) => (s, None),
        _ => (s, None),
    };
    let base = s.strip_suffix("andthunder").unwrap_or(s);
    let code = match base.replacen("lightss", "lights", 1).as_str() {
        "clearsky" => 0,
        "fair" => 1,
        "partlycloudy" => 2,
        "cloudy" => 3,
        "fog" => 45,
        "lightrain" => 61,
        "rain" => 63,
        "heavyrain" => 65,
        "lightrainshowers" => 80,
        "rainshowers" => 81,
        "heavyrainshowers" => 82,
        "lightsnow" | "lightsleet" => 71,
        "snow" | "sleet" => 73,
        "heavysnow" | "heavysleet" => 75,
        "lightsnowshowers" | "snowshowers" | "lightsleetshowers" | "sleetshowers" => 85,
        "heavysnowshowers" | "heavysleetshowers" => 86,
        _ => return None,
    };
    if s != base {
        return Some((95, "雷阵雨", day));
    }
    Some((
        code,
        if base.contains("sleet") {
            "雨夹雪"
        } else {
            label(code)
        },
        day,
    ))
}
fn number(v: &Value, lo: f64, hi: f64) -> Option<f64> {
    v.as_f64().filter(|v| (lo..=hi).contains(v))
}
pub(super) fn met(
    body: &str,
    mut location: Location,
    city: &str,
    now: i64,
    fetched: i64,
    local: Local,
) -> Option<Snapshot> {
    if !location.valid() || !valid_city(city) || !instant(now) || !(0..=now).contains(&fetched) {
        return None;
    }
    let raw = parse(body, MAX_BODY, 32)?;
    let props = &raw["properties"];
    let stamp = |s: &Value| utc(s.as_str()?).filter(|&n| instant(n));
    let published = stamp(&props["meta"]["updated_at"])?;
    if !(now - 12 * HOUR..=now + 10 * MIN).contains(&published) {
        return None;
    }
    let points = props["timeseries"].as_array()?;
    if !(6..=300).contains(&points.len()) {
        return None;
    }
    let mut times = Vec::with_capacity(points.len());
    for point in points {
        let t = stamp(&point["time"])?;
        if !point["data"].is_object() || times.last().is_some_and(|last| t <= *last) {
            return None;
        }
        times.push(t);
    }
    let start = times.partition_point(|&t| t <= now).saturating_sub(1);
    if times.len() - start < 6 || (times[start] - now).abs() > HOUR {
        return None;
    }
    if location.timezone.is_empty() {
        location.timezone = if city == "auto" { "UTC" } else { CHINA }.into()
    }
    let mut hourly = Vec::with_capacity(6);
    let mut forecast: Vec<ForecastDay> = Vec::with_capacity(3);
    for (i, (&t, point)) in times[start..].iter().zip(&points[start..]).enumerate() {
        let time = local.time(t, &location.timezone)?;
        minute(&time, 0)?;
        let date = &time[..10];
        let full = forecast.len() == 3;
        let existing = forecast.iter_mut().find(|d| d.date == date);
        if existing.is_none() && i >= 6 && full {
            break;
        }
        let data = &point["data"];
        let temperature = number(&data["instant"]["details"]["air_temperature"], -100., 70.)?;
        if i < 6 {
            if t != times[start] + i as i64 * HOUR {
                return None;
            }
            let (weather_code, name, is_day) =
                symbol(data["next_1_hours"]["summary"]["symbol_code"].as_str()?)?;
            hourly.push(ForecastHour {
                time: time.clone(),
                temperature,
                weather_code,
                condition: name.into(),
                is_day,
            });
        }
        if let Some(d) = existing {
            d.high = d.high.max(temperature);
            d.low = d.low.min(temperature)
        } else if forecast.len() < 3 {
            let period = ["next_1_hours", "next_6_hours", "next_12_hours"]
                .into_iter()
                .find_map(|k| data.get(k))?;
            let (weather_code, name, _) = symbol(period["summary"]["symbol_code"].as_str()?)?;
            forecast.push(ForecastDay {
                date: date.into(),
                high: temperature,
                low: temperature,
                weather_code,
                condition: name.into(),
            })
        }
    }
    let data = &points[start]["data"];
    let details = &data["instant"]["details"];
    let first = hourly.first()?;
    let hour = &first.time[11..13];
    let result = Snapshot {
        city_id: city.into(),
        city_name: if location.name.is_empty() {
            HERE.into()
        } else {
            location.name.clone()
        },
        timezone: location.timezone.clone(),
        location,
        source: Source::Met,
        source_url: MET.into(),
        updated_at: fetched,
        source_updated_at: published,
        valid_at: times[start],
        temperature: first.temperature,
        humidity: number(&details["relative_humidity"], 0., 100.)?,
        wind_speed: Some(number(&details["wind_speed"], 0., 150.)? * 3.6),
        wind_direction: number(&details["wind_from_direction"], 0., 360.),
        pressure: number(&details["air_pressure_at_sea_level"], 300., 1200.),
        uv: number(&details["ultraviolet_index_clear_sky"], 0., 30.),
        precipitation: number(
            &data["next_1_hours"]["details"]["probability_of_precipitation"],
            0.,
            100.,
        ),
        weather_code: first.weather_code,
        condition: first.condition.clone(),
        is_day: first.is_day.unwrap_or(("06".."18").contains(&hour)),
        remaining_day: true,
        hourly,
        forecast,
        ..Snapshot::default()
    };
    result.valid().then_some(result)
}
pub(super) fn encode(s: &Snapshot) -> Option<String> {
    if !s.valid() {
        return None;
    }
    let mut value = serde_json::to_value(s).ok()?;
    value["dataKind"] = json!(s.source.kind());
    if s.remaining_day {
        value["forecastRange"] = json!("remaining-day")
    }
    let text = json!({"version":2,"city":s.city_id,"snapshot":value}).to_string();
    (text.len() <= MAX_DISPLAY).then_some(text)
}
pub(super) fn decode(text: &str, city: &str, now: i64) -> Option<Snapshot> {
    if !valid_city(city) || !instant(now) {
        return None;
    }
    let root = parse(text, MAX_DISPLAY, 32)?;
    if root["version"] != 2 || root["city"] != city {
        return None;
    }
    let input = &root["snapshot"];
    if (city != "auto" && input.get("approximateLocation").is_some())
        || [
            "apparentTemperature",
            "windSpeed",
            "windDirection",
            "pressure",
            "visibility",
            "uv",
            "precipitation",
        ]
        .iter()
        .any(|key| input.get(*key).is_some_and(Value::is_null))
    {
        return None;
    }
    let hours = input["hourly"].as_array()?;
    let days = input["forecast"].as_array()?;
    if !input["location"].is_object() || !days.iter().chain(hours).all(Value::is_object) {
        return None;
    }
    if hours.len() > 6
        || hours
            .iter()
            .any(|v| v.get("isDay").is_some_and(Value::is_null))
        || !(1..=3).contains(&days.len())
    {
        return None;
    }
    let mut s = Snapshot::deserialize(input).ok()?;
    if input["dataKind"] != s.source.kind() {
        return None;
    }
    if let Some(range) = input.get("forecastRange") {
        if range != "remaining-day" {
            return None;
        }
        s.remaining_day = true;
    }
    s.usable(city, now).then_some(s)
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_met(
    body: Str,
    p: &Place,
    id: Str,
    now: i64,
    fetched: i64,
    local: Local,
    out: Output,
) {
    let result = (|| met(body.get()?, p.read()?, id.get()?, now, fetched, local))();
    out.send(result.as_ref());
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_encode(d: &Data, out: Sink) -> bool {
    d.read()
        .and_then(|s| encode(&s))
        .is_some_and(|s| out.send(&s))
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_decode(input: Str, id: Str, now: i64, out: Output) {
    let result = (|| decode(input.get()?, id.get()?, now))();
    out.send(result.as_ref());
}

//! Location agreement, persistence and freshness. Callback results are
//! copied immediately. Only direct IP requests bypass the system proxy.
use super::*;
use provider::Service;

const PENDING_TTL: i64 = 30 * MIN;
#[repr(C)]
#[derive(Default)]
struct Fix {
    place: Place,
    source: i32,
    accuracy: f64,
    sampled: i64,
}
impl Fix {
    fn reliable(&self, now: i64) -> bool {
        matches!(self.source, 1..=3)
            && self.accuracy > 0.
            && self.accuracy <= 10000.
            && self.sampled > 0
            && self.sampled <= now
            && now - self.sampled <= 15 * MIN
            && self.place.read().is_some_and(|p| p.valid())
    }
}
#[repr(C)]
pub(super) struct Geo {
    ctx: Ptr,
    device: extern "C" fn(Ptr, i64, &mut Fix) -> bool,
    normalize: extern "C" fn(Ptr, Str, Sink) -> bool,
    country: extern "C" fn(Ptr, Str) -> i32,
    local: extern "C" fn(Ptr, i64, Sink) -> bool,
    zone: extern "C" fn(Ptr, Sink) -> bool,
    load: extern "C" fn(Ptr, Sink) -> bool,
    save: extern "C" fn(Ptr, Str),
}
fn name(text: &str) -> String {
    let mut units = 0;
    text.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
        .chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= 60
        })
        .collect()
}
fn chinese(text: &str) -> Option<String> {
    let text = name(text);
    text.chars()
        .any(|c| ('\u{3400}'..='\u{9fff}').contains(&c))
        .then_some(text)
}
fn field<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}
fn near(a: &Location, b: &Location) -> bool {
    let lat = (b.latitude - a.latitude).to_radians();
    let lon = (b.longitude - a.longitude).to_radians();
    let h = (lat / 2.).sin().powi(2)
        + a.latitude.to_radians().cos() * b.latitude.to_radians().cos() * (lon / 2.).sin().powi(2);
    12742. * h.min(1.).sqrt().asin() <= 50.
}
fn reverse(io: &Service, p: &Location) -> Option<String> {
    let (lat, lon) = (p.latitude, p.longitude);
    let url = format!(
        "https://api-bdc.io/data/reverse-geocode-client?latitude={lat}&longitude={lon}&localityLanguage=zh"
    );
    if let Some(raw) = io.geo(&url, false) {
        if let Some(city) = ["locality", "city", "principalSubdivision"]
            .iter()
            .find_map(|k| chinese(field(&raw, k)))
        {
            return Some(city);
        }
    }
    let url = format!(
        "https://nominatim.openstreetmap.org/reverse?format=jsonv2&lat={lat}&lon={lon}&zoom=10&accept-language=zh-CN"
    );
    let raw = io.geo(&url, false)?;
    ["city", "town", "county", "municipality", "village", "state"]
        .iter()
        .find_map(|k| chinese(field(&raw["address"], k)))
}
impl Geo {
    fn finish(&self, io: &Service, mut p: Location, now: i64, device: bool) -> Location {
        if device && p.timezone.is_empty() {
            p.timezone = Sink::receive(|out| (self.zone)(self.ctx, out)).unwrap_or_default()
        }
        if p.timezone.is_empty()
            || !clean(&p.timezone, 128)
            || io.local.time(now, &p.timezone).is_none()
        {
            p.timezone = "UTC".into()
        }
        let city = chinese(&p.name)
            .or_else(|| reverse(io, &p))
            .unwrap_or_else(|| HERE.into());
        p.name = Sink::receive(|out| (self.normalize)(self.ctx, Str::new(&city), out))
            .filter(|s| !s.is_empty() && clean(s, 240))
            .unwrap_or_else(|| HERE.into());
        p
    }
    fn candidate(&self, io: &Service, now: i64, raw: &Value) -> Option<(Location, bool)> {
        let failed = match &raw["error"] {
            Value::Null => false,
            Value::Bool(b) => *b,
            Value::Number(n) => n.as_f64() != Some(0.),
            Value::String(s) => !s.is_empty(),
            _ => true,
        };
        if failed || raw["success"] == false {
            return None;
        }
        let coords = field(raw, "loc")
            .split_once(',')
            .and_then(|(lat, lon)| Some((decimal(lat)?, decimal(lon)?)));
        let latitude = if raw["latitude"].is_null() {
            coords?.0
        } else {
            raw["latitude"].as_f64()?
        };
        let longitude = if raw["longitude"].is_null() {
            coords?.1
        } else {
            raw["longitude"].as_f64()?
        };
        let place = Location {
            latitude,
            longitude,
            name: name(field(raw, "city")),
            timezone: field(raw, "timezone").into(),
        };
        if !place.valid() || (latitude == 0. && longitude == 0.) {
            return None;
        }
        let country = field(raw, "country_code");
        let country = if country.is_empty() {
            field(raw, "country")
        } else {
            country
        }
        .to_ascii_uppercase();
        let country_match = if country.len() == 2 {
            (self.country)(self.ctx, Str::new(&country))
        } else {
            0
        };
        if country_match < 0 {
            return None;
        }
        let mut offset_matches = false;
        if !place.timezone.is_empty() {
            let there = io
                .local
                .time(now, &place.timezone)
                .and_then(|v| minute(&v, 0));
            let here =
                Sink::receive(|out| (self.local)(self.ctx, now, out)).and_then(|v| minute(&v, 0));
            if let (Some(a), Some(b)) = (there, here) {
                if (a - b).abs() >= 30 * MIN {
                    return None;
                }
                offset_matches = true;
            }
        }
        Some((place, country_match == 1 && offset_matches))
    }
}
#[derive(Serialize)]
struct Sample {
    #[serde(flatten)]
    place: Location,
    at: i64,
}
impl Sample {
    fn load(v: &Value, now: i64) -> Option<Self> {
        let at = v["at"].as_i64()?;
        let place = Location {
            latitude: v["latitude"].as_f64()?,
            longitude: v["longitude"].as_f64()?,
            name: name(field(v, "name")),
            timezone: field(v, "timezone").into(),
        };
        (place.valid() && at > 0 && at <= now).then_some(Self { place, at })
    }
}
#[derive(Default)]
pub(super) struct Resolver {
    trusted: Option<Sample>,
    device: bool,
    pending: Option<Sample>,
    checked: i64,
    pub until: i64,
    restored: bool,
}
type Resolution = Result<(Location, bool), Error>;
impl Resolver {
    fn restore(&mut self, geo: &Geo, now: i64) -> Option<()> {
        self.restored = true;
        let text = Sink::receive(|out| (geo.load)(geo.ctx, out))?;
        let v = codec::parse(&text, 4096, 16)?;
        if !matches!(v["version"].as_i64(), Some(1 | 2))
            || !matches!(field(&v, "origin"), "device" | "ip")
        {
            return None;
        }
        let s = Sample::load(&v, now)?;
        if s.place.name.is_empty() || s.place.timezone.is_empty() || now - s.at >= DAY {
            return None;
        }
        self.trusted = Some(s);
        self.device = v["version"] == 2 && v["origin"] == "device";
        if v["version"] == 2 {
            self.pending = Sample::load(&v["pending"], now).filter(|s| now - s.at <= PENDING_TTL)
        }
        Some(())
    }
    fn persist(&self, geo: &Geo) {
        if let Some(s) = &self.trusted {
            let mut value = json!(s);
            value["version"] = json!(2);
            value["origin"] = json!(if self.device { "device" } else { "ip" });
            if let Some(pending) = &self.pending {
                value["pending"] = json!(pending)
            }
            (geo.save)(geo.ctx, Str::new(&value.to_string()))
        }
    }
    fn accept(&mut self, geo: &Geo, location: Location, device: bool, now: i64) -> Resolution {
        self.trusted = Some(Sample {
            place: location.clone(),
            at: now,
        });
        self.pending = None;
        self.checked = now;
        self.until = now.saturating_add(if device { 15 * MIN } else { 30 * MIN });
        self.device = device;
        self.persist(geo);
        Ok((location, false))
    }
    fn keep(&mut self, now: i64) -> Resolution {
        self.checked = now;
        self.until = now + 10 * MIN;
        self.trusted
            .as_ref()
            .map(|s| (s.place.clone(), false))
            .ok_or(Error::Unavailable)
    }
    pub(super) fn resolve(&mut self, io: &Service, geo: &Geo, city: &str) -> Resolution {
        let check = || {
            if io.stopped() {
                Err(Error::Cancelled)
            } else {
                Ok(())
            }
        };
        check()?;
        if city != "auto" {
            return named(city).map(|p| (p, false)).ok_or(Error::Invalid);
        }
        let now = io.now();
        if !instant(now) {
            return Err(Error::Unavailable);
        }
        if !self.restored {
            self.restore(geo, now);
        }
        if self
            .trusted
            .as_ref()
            .is_some_and(|s| now < s.at || now - s.at >= DAY)
        {
            self.trusted = None;
            self.pending = None;
            self.until = 0
        }
        if self
            .pending
            .as_ref()
            .is_some_and(|s| now < s.at || now - s.at > PENDING_TTL)
        {
            self.pending = None;
        }
        if let Some(s) = &self.trusted {
            if now >= self.checked && now < self.until {
                return Ok((s.place.clone(), false));
            }
        }
        let mut fix = Fix::default();
        let observed = (geo.device)(geo.ctx, now, &mut fix);
        check()?;
        if observed && fix.reliable(io.now()) {
            let p = geo.finish(io, fix.place.read().ok_or(Error::Invalid)?, now, true);
            check()?;
            return self.accept(geo, p, true, io.now());
        }
        if self.device && self.trusted.as_ref().is_some_and(|s| now - s.at < 2 * HOUR) {
            return self.keep(now);
        }
        let mut candidates = Vec::with_capacity(2);
        for url in ["https://api.ip.sb/geoip", "https://ipinfo.io/json"] {
            if let Some(raw) = io.geo(url, true) {
                if let Some(c) = geo.candidate(io, now, &raw) {
                    candidates.push(c)
                }
            }
            check()?;
        }
        // Unnamed coarse coordinates neither veto nor corroborate a named city.
        if candidates.iter().any(|(p, _)| !p.name.is_empty()) {
            candidates.retain(|(p, _)| !p.name.is_empty())
        }
        let Some((first, _)) = candidates.first() else {
            self.pending = None;
            self.persist(geo);
            return self.keep(now);
        };
        let agreement = candidates
            .get(1)
            .is_some_and(|(other, _)| near(first, other));
        let mut candidate = first;
        if candidates.len() == 2 && !agreement {
            if let Some((p, _)) = candidates
                .iter()
                .find(|(p, _)| self.trusted.as_ref().is_some_and(|s| near(&s.place, p)))
            {
                candidate = p
            } else {
                self.pending = None;
                self.persist(geo);
                // An estimate without agreement is never made a trusted anchor.
                if self.trusted.is_none() {
                    if let Some((p, _)) = candidates.iter().find(|(_, verified)| *verified) {
                        let p = geo.finish(io, p.clone(), now, false);
                        check()?;
                        return Ok((p, true));
                    }
                }
                return self.keep(now);
            }
        }
        if !agreement
            && self
                .trusted
                .as_ref()
                .is_some_and(|s| !near(&s.place, candidate))
        {
            if self
                .pending
                .as_ref()
                .is_none_or(|s| !near(&s.place, candidate))
            {
                self.pending = Some(Sample {
                    place: candidate.clone(),
                    at: now,
                });
                self.persist(geo);
                return self.keep(now);
            }
            if self.pending.as_ref().is_some_and(|s| now - s.at < MIN) {
                return self.keep(now);
            }
        }
        let p = geo.finish(io, candidate.clone(), now, false);
        check()?;
        self.accept(geo, p, false, io.now())
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_reliable(fix: &Fix, now: i64) -> bool {
    fix.reliable(now)
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_resolver_new() -> *mut Resolver {
    Box::into_raw(Box::default())
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_weather_resolver_free(p: *mut Resolver) {
    // SAFETY: uniquely owned by the WeatherLocation adapter.
    unsafe { drop(Box::from_raw(p)) }
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_invalidate(p: &mut Resolver) {
    p.until = 0
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_resolve(
    p: &mut Resolver,
    io: &Service,
    geo: &Geo,
    city: Str,
    ctx: Ptr,
    send: extern "C" fn(Ptr, &Place) -> bool,
    approximate: &mut bool,
) -> Error {
    match p.resolve(io, geo, city.get().unwrap_or_default()) {
        Ok((place, estimate)) if send(ctx, &Place::new(&place)) => {
            *approximate = estimate;
            Error::Ok
        }
        Ok(_) => Error::Unavailable,
        Err(error) => error,
    }
}

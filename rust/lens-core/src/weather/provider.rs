//! A worker owns one provider and its bounded raw cache. Only MET may be
//! contacted for forecasts. Legacy public page entries are kept for migration.
use super::*;
const TTL: i64 = 10 * MIN;
pub(super) const GEO_LIMIT: usize = 64 * 1024;
#[repr(C)]
struct Header {
    key: Str,
    value: Str,
}
#[repr(C)]
struct Request {
    url: Str,
    headers: *const Header,
    count: usize,
    max_bytes: usize,
    timeout: u32,
    direct: bool,
}
#[repr(C)]
#[derive(Default)]
struct Response {
    status: i32,
    body: Str,
    retry: Str,
    expires: Str,
    modified: Str,
}
#[repr(C)]
pub(super) struct Service {
    context: Ptr,
    clock: extern "C" fn(Ptr) -> i64,
    cancelled: extern "C" fn(Ptr) -> bool,
    request: extern "C" fn(Ptr, &Request, &mut Response) -> bool,
    pub local: Local,
    forecast_agent: Str,
    location_agent: Str,
}
impl Service {
    pub(super) fn now(&self) -> i64 {
        (self.clock)(self.context)
    }
    pub(super) fn stopped(&self) -> bool {
        (self.cancelled)(self.context)
    }
    fn get(&self, url: &str, geo: bool, direct: bool, modified: &str) -> Response {
        if self.stopped() {
            return Response::default();
        }
        let agent = if geo {
            self.location_agent
        } else {
            self.forecast_agent
        };
        let header = |k: &str, v: &str| Header {
            key: Str::new(k),
            value: Str::new(v),
        };
        let headers = [
            Header {
                key: Str::new("User-Agent"),
                value: agent,
            },
            header("Accept", "application/json"),
            header("Accept-Encoding", "gzip, deflate"),
            header("If-Modified-Since", modified),
        ];
        let request = Request {
            url: Str::new(url),
            headers: headers.as_ptr(),
            count: if geo {
                2
            } else {
                3 + usize::from(!modified.is_empty() && clean(modified, 128))
            },
            max_bytes: if geo { GEO_LIMIT } else { MAX_BODY },
            timeout: if direct {
                4000
            } else if geo {
                6000
            } else {
                12000
            },
            direct,
        };
        let mut response = Response::default();
        if !(self.request)(self.context, &request, &mut response)
            || self.stopped()
            || response
                .body
                .get()
                .is_none_or(|s| s.len() > request.max_bytes)
        {
            return Response::default();
        }
        response
    }
    pub(super) fn geo(&self, url: &str, direct: bool) -> Option<Value> {
        let reply = self.get(url, true, direct, "");
        if reply.status != 200 {
            return None;
        }
        codec::parse(reply.body.get()?, GEO_LIMIT, 16).filter(Value::is_object)
    }
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    key: String,
    body: String,
    fetched_at: i64,
    #[serde(flatten)]
    extra: Details,
}
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Details {
    Forecast { modified: String, expires: i64 },
    Legacy { slug: String },
}
impl Entry {
    fn valid(&self, now: i64, legacy: bool) -> bool {
        if self.body.is_empty()
            || self.body.len() > MAX_BODY
            || self.key.is_empty()
            || self.key.len() > 32
            || !self
                .key
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'-' | b','))
            || !instant(self.fetched_at)
            || self.fetched_at > now
        {
            return false;
        }
        match &self.extra {
            Details::Forecast { modified, expires } => {
                !legacy
                    && clean(modified, 128)
                    && instant(*expires)
                    && *expires <= now + DAY
                    && now - self.fetched_at <= DAY
            }
            Details::Legacy { slug } => {
                legacy
                    && now - self.fetched_at < TTL
                    && slug.len() <= 160
                    && slug.rsplit_once('-').is_some_and(|(name, id)| {
                        id.len() == 9
                            && id.starts_with("101")
                            && digits(id)
                            && name.split('-').all(|part| {
                                !part.is_empty()
                                    && part
                                        .bytes()
                                        .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase())
                            })
                    })
            }
        }
    }
}
fn store(entries: &mut Vec<Entry>, entry: Entry) {
    if let Some(v) = entries.iter_mut().find(|v| v.key == entry.key) {
        *v = entry
    } else {
        if entries.len() >= 4 {
            entries.remove(0);
        }
        entries.push(entry);
    }
}
fn retry_delay(value: &str, now: i64) -> i64 {
    if value.len() <= 16 && digits(value) {
        return value
            .parse::<i64>()
            .unwrap_or(LAST)
            .saturating_mul(1000)
            .min(LAST);
    }
    http_date(value).map_or(TTL, |date| (date - now).max(0))
}
#[derive(Default)]
pub(super) struct Provider {
    pages: Vec<Entry>,
    forecasts: Vec<Entry>,
    retry_at: i64,
    previous: i64,
}
pub(super) type Result = std::result::Result<Snapshot, (Error, i64)>;
impl Provider {
    pub(super) fn restore(&mut self, now: i64, text: &str) -> Option<()> {
        if !instant(now) {
            return None;
        }
        let raw = codec::parse(text, MAX_PROVIDER, 32)?;
        if raw["version"] != 1 {
            return None;
        }
        let read = |key: &str, legacy| -> Option<Vec<Entry>> {
            let list = raw[key].as_array()?;
            let mut values = Vec::new();
            for v in list.iter().skip(list.len().saturating_sub(4)) {
                if let Ok(entry) = Entry::deserialize(v) {
                    if entry.valid(now, legacy) {
                        store(&mut values, entry)
                    }
                }
            }
            Some(values)
        };
        let pages = read("public", true)?;
        self.forecasts = read("met", false)?;
        self.pages = pages;
        Some(())
    }
    pub(super) fn save(&self) -> Option<String> {
        let text = json!({"version":1,"public":self.pages,"met":self.forecasts}).to_string();
        (text.len() <= MAX_PROVIDER).then_some(text)
    }
    pub(super) fn fetch(&mut self, io: &Service, city: &str, p: Location) -> Result {
        if io.stopped() {
            return Err((Error::Cancelled, 0));
        }
        if !valid_city(city) || !p.valid() {
            return Err((Error::Invalid, 0));
        }
        let now = io.now();
        if !instant(now) {
            return Err((Error::Unavailable, 0));
        }
        if now < self.previous {
            self.retry_at = 0
        }
        self.previous = now;
        let lat = format!("{:.4}", p.latitude);
        let lon = format!("{:.4}", p.longitude);
        let key = format!("{lat},{lon}");
        if let Some(i) = self.forecasts.iter().position(|v| v.key == key) {
            let entry = &self.forecasts[i];
            let fresh = matches!(entry.extra,Details::Forecast{expires,..} if expires>now);
            if entry.fetched_at > now {
                self.forecasts.remove(i);
            } else if fresh {
                if let Some(value) = codec::met(
                    &entry.body,
                    p.clone(),
                    city,
                    now,
                    entry.fetched_at,
                    io.local,
                ) {
                    return Ok(value);
                }
                self.forecasts.remove(i);
            }
        }
        if now < self.retry_at {
            return Err((Error::Delayed, self.retry_at));
        }
        let cached = self.forecasts.iter().find(|v| v.key == key);
        let previous = cached
            .and_then(|v| match &v.extra {
                Details::Forecast { modified, .. } => Some(modified.as_str()),
                _ => None,
            })
            .unwrap_or_default();
        let response = io.get(
            &format!("{MET}?lat={lat}&lon={lon}"),
            false,
            false,
            previous,
        );
        if io.stopped() {
            return Err((Error::Cancelled, 0));
        }
        let now = io.now();
        if !instant(now) {
            return Err((Error::Unavailable, 0));
        }
        let body = match response.status {
            200 | 203 => response.body.get(),
            304 => cached.map(|v| v.body.as_str()),
            _ => None,
        };
        let result = body.and_then(|s| codec::met(s, p, city, now, now, io.local));
        if io.stopped() {
            return Err((Error::Cancelled, 0));
        }
        if let (Some(snapshot), Some(body)) = (result, body) {
            let expires = response
                .expires
                .get()
                .and_then(http_date)
                .filter(|&n| n > now)
                .map_or((now + TTL).min(LAST), |n| n.min(now + DAY));
            let modified = response
                .modified
                .get()
                .filter(|v| !v.is_empty() && clean(v, 128))
                .unwrap_or(previous)
                .to_owned();
            let entry = Entry {
                key,
                body: body.into(),
                fetched_at: now,
                extra: Details::Forecast { modified, expires },
            };
            store(&mut self.forecasts, entry);
            self.retry_at = 0;
            Ok(snapshot)
        } else {
            let delay = if matches!(response.status, 0 | 200 | 203 | 304) {
                MIN
            } else {
                retry_delay(response.retry.get().unwrap_or_default(), now).max(MIN)
            };
            self.retry_at = (now + delay).min(LAST);
            Err((Error::Unavailable, self.retry_at))
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_provider_new() -> *mut Provider {
    Box::into_raw(Box::default())
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_weather_provider_free(p: *mut Provider) {
    // SAFETY: unique handle returned by lens_weather_provider_new.
    unsafe { drop(Box::from_raw(p)) }
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_provider_save(p: &Provider, out: Sink) -> bool {
    p.save().is_some_and(|s| out.send(&s))
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_provider_restore(p: &mut Provider, now: i64, s: Str) {
    if let Some(s) = s.get() {
        p.restore(now, s);
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_provider_size(p: &Provider, bytes: bool) -> usize {
    if bytes {
        p.pages
            .iter()
            .chain(&p.forecasts)
            .map(|e| e.body.len())
            .sum()
    } else {
        p.pages.len() + p.forecasts.len()
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_fetch(
    p: &mut Provider,
    io: &Service,
    id: Str,
    place: &Place,
    out: Output,
    retry: &mut i64,
) -> Error {
    let (Some(id), Some(location)) = (id.get(), place.read()) else {
        return Error::Invalid;
    };
    match p.fetch(io, id, location) {
        Ok(data) if out.send(Some(&data)) => Error::Ok,
        Ok(_) => Error::Unavailable,
        Err((e, t)) => {
            *retry = t;
            e
        }
    }
}

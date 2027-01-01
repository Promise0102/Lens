//! Coordinates resolution, forecasting, display provenance and disk cache.
use super::*;
use location::{Geo, Resolver};
use provider::{Provider, Service};
#[repr(C)]
struct Cache {
    ctx: Ptr,
    read: extern "C" fn(Ptr, i32, Sink) -> bool,
    write: extern "C" fn(Ptr, i32, Str) -> bool,
    writable: bool,
}
impl Cache {
    fn load(&self, kind: i32) -> Option<String> {
        Sink::receive(|out| (self.read)(self.ctx, kind, out))
    }
    fn save(&self, kind: i32, data: Option<String>) -> bool {
        data.is_some_and(|s| (self.write)(self.ctx, kind, Str::new(&s)))
    }
}
#[derive(Default)]
struct Backend {
    resolver: Resolver,
    provider: Provider,
}
impl Backend {
    fn load(&self, cache: &Cache, city: &str, now: i64) -> Option<Snapshot> {
        if !valid_city(city) {
            return None;
        }
        let mut value = codec::decode(&cache.load(0)?, city, now)?;
        if let Some(place) = named(city) {
            value.city_name = place.name.clone();
            value.location.name = place.name;
        }
        value.simplified()
    }
    fn fetch(
        &mut self,
        io: &Service,
        geo: &Geo,
        cache: &Cache,
        city: &str,
        failed: &mut bool,
    ) -> provider::Result {
        let (place, approximate) = self.resolver.resolve(io, geo, city).map_err(|e| {
            if e == Error::Cancelled {
                (e, 0)
            } else {
                (
                    Error::Invalid,
                    if city == "auto" {
                        io.now().saturating_add(MIN)
                    } else {
                        0
                    },
                )
            }
        })?;
        let result = self.provider.fetch(io, city, place).and_then(|mut v| {
            v.approximate_location = approximate;
            v.simplified().ok_or((Error::Unavailable, 0))
        });
        if io.stopped() {
            return Err((Error::Cancelled, 0));
        }
        if cache.writable {
            if let Ok(v) = &result {
                *failed = !cache.save(0, codec::encode(v));
            }
            if !io.stopped() {
                *failed |= !cache.save(1, self.provider.save());
            }
        }
        result
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_backend_new(cache: &Cache, now: i64) -> *mut Backend {
    let mut backend = Box::<Backend>::default();
    if let Some(text) = cache.load(1) {
        backend.provider.restore(now, &text);
    }
    Box::into_raw(backend)
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_weather_backend_free(p: *mut Backend) {
    // SAFETY: native backend gives back its unique handle on the owning worker.
    unsafe { drop(Box::from_raw(p)) }
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_backend_invalidate(b: &mut Backend) {
    b.resolver.until = 0;
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_backend_load(
    b: &Backend,
    cache: &Cache,
    city: Str,
    now: i64,
    out: Output,
) {
    out.send(city.get().and_then(|s| b.load(cache, s, now)).as_ref());
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_backend_fetch(
    b: &mut Backend,
    io: &Service,
    geo: &Geo,
    cache: &Cache,
    city: Str,
    out: Output,
    retry: &mut i64,
    failed: &mut bool,
) -> Error {
    match b.fetch(io, geo, cache, city.get().unwrap_or_default(), failed) {
        Ok(s) if out.send(Some(&s)) => Error::Ok,
        Ok(_) => Error::Unavailable,
        Err((e, t)) => {
            *retry = t;
            e
        }
    }
}

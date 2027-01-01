#pragma once
#include "core/weather/weather_location.h"
#include "core/weather/weather_service.h"
namespace lume::weather::bridge {
struct Fix { Place place; DeviceLocationSource source; double accuracy; Millis sampled; };
inline Fix Borrow(const DeviceFix& f) { return {Borrow(f.location),f.source,f.accuracyMeters,f.sampledAt}; }
struct GeoContext {
    const Cancellation& cancel;
    const DeviceLocation& device;
    const PlaceNormalizer& normalize;
    const LocationEnvironment& environment;
    const LocationStore& store;
    std::optional<DeviceFix> sample{};
};
struct Geo {
    GeoContext* ctx;
    bool (*device)(GeoContext*,Millis,Fix*);
    bool (*normalize)(GeoContext*,Str,Sink);
    int (*country)(GeoContext*,Str);
    bool (*local)(GeoContext*,Millis,Sink);
    bool (*zone)(GeoContext*,Sink);
    bool (*load)(GeoContext*,Sink);
    void (*save)(GeoContext*,Str);
};
inline Geo GeoPorts(GeoContext& context) {
    return {&context,
        [](GeoContext* c,Millis now,Fix* out) noexcept {
            try {
                if(!c->device) return false;
                c->sample=c->device(now,c->cancel);
                if(!c->sample) return false;
                *out=Borrow(*c->sample);
                return true;
            } catch (...) {return false;}
        },
        [](GeoContext* c,Str text,Sink out) noexcept {
            try { return c->normalize?out.Send(c->normalize(text.View())):out.Send(text.View()); }
            catch (...) {return false;}
        },
        [](GeoContext* c,Str country) noexcept {
            const auto& list=c->environment.countries;
            if(list.empty()) return 0;
            return std::find(list.begin(),list.end(),country.View())!=list.end()?1:-1;
        },
        [](GeoContext* c,Millis now,Sink out) noexcept {
            try {
                if(!c->environment.localTime)return false;
                const auto s=c->environment.localTime(now);
                return s && out.Send(*s);
            } catch (...) {return false;}
        },
        [](GeoContext* c,Sink out) noexcept {
            try { return c->environment.timezone && out.Send(c->environment.timezone()); }
            catch (...) {return false;}
        },
        [](GeoContext* c,Sink out) noexcept {
            try {
                if(!c->store.load)return false;
                const auto s=c->store.load();
                return s && out.Send(*s);
            } catch (...) {return false;}
        },
        [](GeoContext* c,Str text) noexcept {
            try { if(c->store.save)c->store.save(text.View()); } catch (...) {}
        }};
}
}

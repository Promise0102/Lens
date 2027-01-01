#pragma once
#include "core/widget/widget_bridge.h"
#include "core/weather/weather.h"
#include <algorithm>
#include <utility>

namespace lume::weather::bridge {
using widget::bridge::Str;
using widget::bridge::Sink;
using widget::bridge::Text;
using widget::bridge::To;
struct Local { const LocalTime* context; bool (*convert)(const LocalTime*, Millis, Str, Sink); };
inline Local Port(const LocalTime& local) {
    return {&local, [](const LocalTime* fn, Millis utc, Str zone, Sink out) noexcept {
        try {
            if (!*fn) return false;
            const auto text = (*fn)(utc, zone.View());
            return text && out.Send(*text);
        } catch (...) { return false; }
    }};
}
struct Place {
    double latitude, longitude;
    Str name, zone;
    Location Copy() const { return {latitude, longitude, name.Copy(), zone.Copy()}; }
};
inline Place Borrow(const Location& p) { return {p.latitude, p.longitude, Text(p.name), Text(p.timezone)}; }
using PlaceSink = bool(*)(void*, const Place*);
inline bool CopyPlace(void* context, const Place* place) noexcept {
    try { *static_cast<std::optional<Location>*>(context) = place->Copy(); return true; }
    catch (...) { return false; }
}
struct HourRow { Str time, condition; double temperature; int code, day; };
struct DayRow { Str date, condition; double high, low; int code; };
struct Data {
    Str id, name;
    Place place;
    Str url, zone, condition, sunrise, sunset;
    Millis updated, published, valid;
    double temperature, humidity, measurements[7];
    unsigned present;
    int code, source;
    bool day, remaining, approximate;
    HourRow hours[6];
    DayRow days[3];
    std::size_t hourCount, dayCount;
};
Data Borrow(const Snapshot&);
struct Output { void* context; bool (*write)(void*, const Data*); };
Output To(std::optional<Snapshot>&);
static_assert(sizeof(Str)==16 && sizeof(Place)==48 && sizeof(Data)==744);
}

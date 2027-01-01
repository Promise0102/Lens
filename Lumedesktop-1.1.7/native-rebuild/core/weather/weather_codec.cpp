#include "core/weather/weather_bridge.h"
namespace lume::weather::bridge {
Data Borrow(const Snapshot& s) {
    Data v{};
    v.id=Text(s.cityId); v.name=Text(s.cityName); v.place=Borrow(s.location);
    v.url=Text(s.sourceUrl); v.zone=Text(s.timezone); v.condition=Text(s.condition);
    v.sunrise=Text(s.sunrise); v.sunset=Text(s.sunset);
    v.updated=s.updatedAt; v.published=s.sourceUpdatedAt; v.valid=s.validAt;
    v.temperature=s.temperature; v.humidity=s.humidity;
    v.code=s.weatherCode; v.source=static_cast<int>(s.source); v.day=s.isDay;
    v.remaining=s.remainingDay; v.approximate=s.approximateLocation;
    const std::optional<double> measurements[]{s.apparentTemperature,s.windSpeed,s.windDirection,
        s.pressure,s.visibility,s.uv,s.precipitation};
    for (unsigned i=0;i<7;++i) if(measurements[i]) {
        v.present |= 1u<<i;
        v.measurements[i]=*measurements[i];
    }
    v.hourCount=s.hourly.size(); v.dayCount=s.forecast.size();
    for (std::size_t i=0;i<std::min(v.hourCount,std::size(v.hours));++i) {
        const auto& h=s.hourly[i];
        v.hours[i]={Text(h.time),Text(h.condition),h.temperature,h.weatherCode,h.isDay?int(*h.isDay):-1};
    }
    for (std::size_t i=0;i<std::min(v.dayCount,std::size(v.days));++i) {
        const auto& d=s.forecast[i];
        v.days[i]={Text(d.date),Text(d.condition),d.high,d.low,d.weatherCode};
    }
    return v;
}
Output To(std::optional<Snapshot>& out) {
    return {&out, [](void* context,const Data* value) noexcept {
        try {
            const auto& v=*value;
            Snapshot s;
            s.cityId=v.id.View(); s.cityName=v.name.View(); s.location=v.place.Copy();
            s.sourceUrl=v.url.View(); s.timezone=v.zone.View(); s.condition=v.condition.View();
            s.sunrise=v.sunrise.View(); s.sunset=v.sunset.View();
            s.updatedAt=v.updated; s.sourceUpdatedAt=v.published; s.validAt=v.valid;
            s.temperature=v.temperature; s.humidity=v.humidity;
            s.weatherCode=v.code; s.source=static_cast<Source>(v.source); s.isDay=v.day;
            s.remainingDay=v.remaining; s.approximateLocation=v.approximate;
            std::optional<double>* measurements[]{&s.apparentTemperature,&s.windSpeed,&s.windDirection,
                &s.pressure,&s.visibility,&s.uv,&s.precipitation};
            for (unsigned i=0;i<7;++i) if(v.present&(1u<<i)) *measurements[i]=v.measurements[i];
            s.hourly.reserve(v.hourCount); s.forecast.reserve(v.dayCount);
            for (std::size_t i=0;i<v.hourCount;++i) {
                const auto& h=v.hours[i];
                s.hourly.push_back({h.time.Copy(),h.temperature,h.code,h.condition.Copy(),
                    h.day<0?std::nullopt:std::optional{h.day!=0}});
            }
            for (std::size_t i=0;i<v.dayCount;++i) {
                const auto& d=v.days[i];
                s.forecast.push_back({d.date.Copy(),d.high,d.low,d.code,d.condition.Copy()});
            }
            *static_cast<std::optional<Snapshot>*>(context)=std::move(s);
            return true;
        } catch (...) { return false; }
    }};
}
}
namespace lume::weather {
using namespace bridge;
extern "C" {
void lens_weather_met(Str,const Place*,Str,Millis,Millis,Local,Output);
bool lens_weather_encode(const Data*,Sink);
void lens_weather_decode(Str,Str,Millis,Output);
}
std::optional<Snapshot> ParseMet(std::string_view body,const Location& p,std::string_view city,
        Millis now,Millis fetched,const LocalTime& local) {
    std::optional<Snapshot> result;
    const auto place=Borrow(p);
    lens_weather_met(Text(body),&place,Text(city),now,fetched,Port(local),To(result));
    return result;
}
std::optional<std::string> EncodeCache(const Snapshot& s) {
    std::string result;
    const auto view=Borrow(s);
    if (!lens_weather_encode(&view,To(result))) return {};
    return result;
}
std::optional<Snapshot> DecodeCache(std::string_view s,std::string_view city,Millis now) {
    std::optional<Snapshot> result;
    lens_weather_decode(Text(s),Text(city),now,To(result));
    return result;
}
}

#include "core/weather/weather_bridge.h"
namespace lume::weather {
using namespace bridge;
extern "C" void lens_weather_observation(Str,const Place*,Str,Millis,Millis,Str,Output);
std::optional<Snapshot> ParseQweather(std::string_view html,const Location& p,std::string_view city,
        Millis now,Millis fetched,std::string_view slug) {
    std::optional<Snapshot> result;
    const auto place=Borrow(p);
    lens_weather_observation(Text(html),&place,Text(city),now,fetched,Text(slug),To(result));
    return result;
}
}

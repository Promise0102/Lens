#include "core/weather/weather_places.h"
#include "core/weather/weather_bridge.h"
namespace lume::weather {
extern "C" void lens_weather_simplify(bridge::Str, bridge::Sink);
std::string SimplifyWeatherPlaceName(std::string_view name) {
    std::string result;
    lens_weather_simplify(bridge::Text(name), bridge::To(result));
    return result;
}
}

#include "platform/windows/weather/weather_timezone.h"
#include "core/widget/widget_bridge.h"

namespace lume::platform::windows {
using namespace widget::bridge;
extern "C" {
void* lens_weather_zone_new();
void lens_weather_zone_free(void*);
bool lens_weather_zone_system(const void*, Sink);
bool lens_weather_zone_local(void*, weather::Millis, Str, Sink);
}
struct WeatherTimezone::State {
    void* zone = lens_weather_zone_new();
    ~State() { lens_weather_zone_free(zone); }
};
WeatherTimezone::WeatherTimezone() : state_(std::make_unique<State>()) {}
WeatherTimezone::~WeatherTimezone() = default;
std::string WeatherTimezone::SystemZone() {
    std::string value;
    lens_weather_zone_system(state_->zone, To(value));
    return value;
}
std::optional<std::string> WeatherTimezone::Local(weather::Millis utc, std::string_view zone) {
    std::string value;
    if (!lens_weather_zone_local(state_->zone, utc, Text(zone), To(value))) return {};
    return value;
}
}

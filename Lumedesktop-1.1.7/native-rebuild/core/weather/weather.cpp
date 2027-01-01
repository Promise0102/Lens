#include "core/weather/weather_bridge.h"
namespace lume::weather {
using namespace bridge;
extern "C" {
void lens_weather_cities(City*);
std::size_t lens_weather_city_index(Str);
bool lens_weather_city_id(std::size_t, Sink);
bool lens_weather_valid_city(Str);
bool lens_weather_named(Str, void*, PlaceSink);
bool lens_weather_valid_location(const Place*);
bool lens_weather_valid_snapshot(const Data*);
bool lens_weather_parse_time(Str, int, int, Millis*);
bool lens_weather_format_time(Millis, int, Sink);
void lens_weather_label(int, Sink);
}
const std::array<City,9>& Cities() {
    static const auto cities = [] {
        std::array<City,9> values{};
        lens_weather_cities(values.data());
        return values;
    }();
    return cities;
}
std::optional<std::size_t> SearchCityIndex(std::string_view id) noexcept {
    const auto index = lens_weather_city_index(Text(id));
    return index < SearchCityCapacity ? std::optional{index} : std::nullopt;
}
std::optional<std::string> SearchCityId(std::size_t index) {
    std::string s;
    if (!lens_weather_city_id(index, To(s))) return {};
    return s;
}
bool ValidCity(std::string_view id) { return lens_weather_valid_city(Text(id)); }
std::optional<Location> NamedLocation(std::string_view id) {
    std::optional<Location> out;
    lens_weather_named(Text(id), &out, CopyPlace);
    return out;
}
bool ValidLocation(const Location& value) {
    const auto view = Borrow(value);
    return lens_weather_valid_location(&view);
}
bool ValidSnapshot(const Snapshot& value) {
    const auto view = Borrow(value);
    return lens_weather_valid_snapshot(&view);
}
static std::optional<Millis> ParseTime(std::string_view s, int kind, int offset = 0) {
    Millis value = 0;
    if (!lens_weather_parse_time(Text(s), kind, offset, &value)) return {};
    return value;
}
std::optional<Millis> ParseLocalMinute(std::string_view s, int offset) { return ParseTime(s, 0, offset); }
std::optional<Millis> ParseUtc(std::string_view s) { return ParseTime(s, 1); }
std::optional<Millis> ParseHttpDate(std::string_view s) { return ParseTime(s, 2); }
std::optional<std::string> FormatOffset(Millis t, int offset) {
    std::string s;
    if (!lens_weather_format_time(t, offset, To(s))) return {};
    return s;
}
std::string ConditionLabel(int code) {
    std::string label;
    lens_weather_label(code, To(label));
    return label;
}
}

#pragma once
#include <array>
#include <string_view>
#include <utility>
#include <vector>

namespace lume::dynamic_island {
enum class ExpandedWidget { Music, CalendarWeather, Focus, System, Todos, Clock, Countdown };
inline constexpr std::array<std::string_view,7> ExpandedWidgetIds{"music","calendar-weather","focus","system","todos","clock","countdown"};
inline constexpr unsigned ExpandedLayoutLegacyMaximum=1295; // Four base-6 digits; saved values never change.
inline constexpr unsigned ExpandedLayoutClockOffset=ExpandedLayoutLegacyMaximum+1;
inline constexpr unsigned ExpandedLayoutClockMaximum=ExpandedLayoutClockOffset+2400; // Four base-7 digits for layouts containing Clock.
inline constexpr unsigned ExpandedLayoutFiveOffset=ExpandedLayoutClockMaximum+1;
inline constexpr unsigned ExpandedLayoutCountdownOffset=ExpandedLayoutFiveOffset+720;
inline constexpr unsigned ExpandedLayoutCountdownMaximum=ExpandedLayoutCountdownOffset+4095; // Four base-8 digits, including Countdown.
inline constexpr unsigned ExpandedLayoutCountdownFiveOffset=ExpandedLayoutCountdownMaximum+1;
inline constexpr unsigned ExpandedLayoutMaximum=ExpandedLayoutCountdownFiveOffset+2519; // 7P5 ordered, distinct five-widget layouts.
// One wire codec for settings, the Rust manager and the native bridge.
struct ExpandedLayout {std::array<ExpandedWidget,5> ids;unsigned count;};
static_assert(sizeof(ExpandedLayout)==24);
extern "C" ExpandedLayout lens_island_decode_layout(unsigned code) noexcept;
extern "C" unsigned lens_island_encode_layout(const ExpandedWidget* values,std::size_t count) noexcept;
inline bool DecodeExpandedLayout(unsigned code,std::vector<ExpandedWidget>& output) {
    const auto layout=lens_island_decode_layout(code);
    if(layout.count>layout.ids.size())return false;
    output.assign(layout.ids.begin(),layout.ids.begin()+layout.count);
    return true;
}
inline unsigned EncodeExpandedLayout(const std::vector<ExpandedWidget>& values) {
    return lens_island_encode_layout(values.data(),values.size());
}
inline bool HasExpandedWidget(const std::vector<ExpandedWidget>& values,ExpandedWidget value) {
    for(const auto item:values)if(item==value)return true;return false;
}
}

#include "core/calendar/lunar_calendar.h"

#include <cstdint>
#include <iterator>

namespace lume::calendar {
namespace {
#include "core/calendar/lunar_data.inc"

std::string_view String(std::uint16_t index) noexcept {
    return kStringPool + kStringOffsets[index];
}
}  // namespace

bool LunarDateMatches(int index, const char* value, std::size_t size) noexcept {
    return index >= 0 && static_cast<std::size_t>(index) < std::size(kDays) &&
        String(kDetails[kDays[index]].lunarDate) == std::string_view(value, size);
}

LunarDetails LookupLunar(Date date) {
    const int index = lens_lunar_index(date);
    if (index < 0) return {};
    const auto& packed = kDetails[kDays[index]];
    LunarDetails result;
    result.label = String(packed.label);
    result.lunarDate = String(packed.lunarDate);
    result.solarTerm = String(packed.solarTerm);
    const auto& festivals = kFestivalLists[packed.festivals];
    result.festivals.reserve(festivals.count);
    for (std::uint16_t i = 0; i < festivals.count; ++i) {
        result.festivals.push_back(String(kFestivalItems[festivals.offset + i]));
    }
    if (packed.holiday != 0) {
        const auto& holiday = kHolidays[packed.holiday];
        result.holiday = LunarHoliday{String(holiday.name), holiday.work != 0};
    }
    return result;
}
}  // namespace lume::calendar

#include "core/calendar/calendar_preferences_codec.h"

namespace lume::calendar {
extern "C" bool lens_calendar_decode(const char*, std::size_t, Preferences*);
extern "C" std::size_t lens_calendar_encode(const Preferences*, char*);

bool CalendarPreferencesCodec::Decode(const std::string& text, Preferences& out) const {
    Preferences candidate;
    if (!lens_calendar_decode(text.data(), text.size(), &candidate)) return false;
    out = candidate;
    return true;
}
bool CalendarPreferencesCodec::Encode(const Preferences& value, std::string& out) const {
    char buffer[8192]{};
    const auto count = lens_calendar_encode(&value, buffer);
    if (!count) return false;
    out.assign(buffer, count);
    return true;
}
} // namespace lume::calendar

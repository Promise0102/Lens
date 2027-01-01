#pragma once
#include "core/calendar/calendar_date.h"
#include "core/calendar/lunar_calendar.h"
#include <optional>
#include <string>
#include <string_view>

// One day to count down to (or up from): a holiday that comes round by
// itself, or a title and a date of the user's own. Pure date arithmetic.
namespace lume::countdown {
// Custom is the user's own title and date; the others find their next date.
enum class Preset { Custom, NewYear, SpringFestival, LabourDay, DragonBoat, MidAutumn, NationalDay, Christmas };
inline constexpr int kPresetCount = 8;
constexpr bool ValidPreset(int value) { return value >= 0 && value < kPresetCount; }
extern "C" const char* lens_countdown_tag(Preset,bool);
struct PresetText {const char* data;std::size_t size;};
extern "C" int lens_countdown_parse(PresetText);
extern "C" bool lens_countdown_valid(Preset,int,std::size_t);
inline std::string_view PresetName(Preset preset){return lens_countdown_tag(preset,false);}
inline const char* PresetTitle(Preset preset){return lens_countdown_tag(preset,true);}
inline std::optional<Preset> ParsePreset(std::string_view name){
    const auto id=lens_countdown_parse({name.data(),name.size()});
    if(id<0)return {};
    return static_cast<Preset>(id);
}
struct Event {
    // Spring Festival by default: the next one, found again every year.
    Preset preset = Preset::SpringFestival;
    std::string title;   // Custom only; UTF-8, at most kTitleLimit bytes.
    int date = 0;        // Custom only: days since 1970-01-01, 0 when unset.
    bool yearly = false; // Custom only: the same month and day every year.
    // Custom only: count the days since the date instead (an anniversary,
    // "已经 N 天"). The date is then taken as it is, never moved to next year.
    bool countUp = false;
};
inline constexpr std::size_t kTitleLimit = 120;
inline constexpr int kLatestDate = 2932896;  // 9999-12-31.
struct Metrics {
    calendar::Date target{};
    bool set = false;
    int days = 0;
    double progress = 0;
    bool countUp = false;
    int milestone = 0, toMilestone = 0;
};
static_assert(sizeof(Metrics) == 48);
struct Reading : Metrics {
    std::string title;
};
extern "C" bool lens_countdown(Preset, int, bool, bool, calendar::Date,
    decltype(&calendar::LunarDateMatches), Metrics*);
inline Reading Read(const Event& event, calendar::Date today) {
    Reading reading;
    reading.title = event.preset == Preset::Custom && !event.title.empty() ? event.title : PresetTitle(event.preset);
    lens_countdown(event.preset, event.date, event.yearly, event.countUp, today, calendar::LunarDateMatches, &reading);
    if (!reading.set) reading.target = {};
    return reading;
}
inline std::optional<calendar::Date> Target(const Event& event, calendar::Date today) {
    Metrics metrics;
    if (lens_countdown(event.preset, event.date, event.yearly, event.countUp, today, calendar::LunarDateMatches, &metrics))
        return metrics.target;
    return std::nullopt;
}
inline bool Valid(const Event& event) {
    return lens_countdown_valid(event.preset,event.date,event.title.size());
}
}  // namespace lume::countdown

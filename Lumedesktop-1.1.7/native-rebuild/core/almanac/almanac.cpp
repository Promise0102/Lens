#include "core/almanac/almanac.h"
#include "core/calendar/lunar_calendar.h"
#include "core/widget/widget_bridge.h"
#include <cstdint>
#include <array>
namespace lume::almanac {
namespace {
#include "core/almanac/almanac_data.inc"
#include "core/almanac/almanac_directions.inc"
using namespace widget::bridge;
template<class T>struct Slice{const T* data;std::size_t len;};
template<class T,std::size_t N>constexpr Slice<T> Span(const T(&a)[N]){return {a,N};}
struct Direction {Str stem;Str positions[4];};
struct Tables {
    Slice<char> strings;Slice<std::uint32_t> offsets;
    Slice<std::uint16_t> years,cycles,items;Slice<ListSpan> lists;
    Slice<std::uint8_t> dayCycles;Slice<std::uint16_t> dayLists;Slice<Direction> directions;
};
struct Output {Str year;Sink cycle;Str positions[4];Day* ctx;bool (*push)(Day*,std::size_t,Str);};
extern "C" bool lens_almanac_lookup(const Tables*,int,calendar::Date,Output*);
}
std::optional<Day> Lookup(calendar::Date date){
    static const auto dirs=[]{
        std::array<Direction,std::size(kDirections)> values{};
        for(std::size_t i=0;i<values.size();++i){
            const auto& p=kDirections[i].positions;
            values[i]={Text(kDirections[i].stem),{Text(p.wealth),Text(p.joy),Text(p.fortune),Text(p.yangNoble)}};
        }
        return values;
    }();
    static const Tables tables{Span(kStrings),Span(kOffsets),Span(kYears),Span(kCycles),Span(kItems),
        Span(kLists),Span(kDayCycles),Span(kDayLists),{dirs.data(),dirs.size()}};
    Day day;
    Output out{{},To(day.cycle),{},&day,[](Day* d,std::size_t slot,Str text) noexcept {
        try{(slot?d->ji:d->yi).push_back(text.View());return true;}catch(...){return false;}
    }};
    if(!lens_almanac_lookup(&tables,calendar::lens_lunar_index(date),date,&out))return {};
    day.lunarDate=calendar::LookupLunar(date).lunarDate;
    day.year=out.year.View();
    day.directions={out.positions[0].View(),out.positions[1].View(),out.positions[2].View(),out.positions[3].View()};
    return day;
}
}

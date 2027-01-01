#pragma once
#include "core/almanac/almanac.h"
#include "platform/windows/text_util.h"
#include "platform/windows/dynamic_island/island_paint.h"
#include <algorithm>
#include <array>

namespace lume::platform::windows {
inline constexpr float IslandAlmanacWidth=208,IslandAlmanacHeight=208;
struct IslandAlmanacReading {
    calendar::Date date{};
    std::wstring year,lunar;
    std::array<std::wstring,4> yi{},ji{},directions{};
    bool available=false;
};
inline IslandAlmanacReading ReadIslandAlmanac(calendar::Date date){
    IslandAlmanacReading out;out.date=date;
    if(const auto day=almanac::Lookup(date)){
        const auto wide=[](std::string_view text){return lume::text::Wide(std::string(text));};
        out.available=true;out.year=wide(day->year);out.lunar=wide(day->lunarDate);
        if(const auto at=out.year.find(L'(');at!=std::wstring::npos)out.year.resize(at);
        for(std::size_t i=0;i<4;++i){
            if(i<day->yi.size())out.yi[i]=wide(day->yi[i]);
            if(i<day->ji.size())out.ji[i]=wide(day->ji[i]);
        }
        out.directions={wide(day->directions.wealth),wide(day->directions.joy),
                        wide(day->directions.fortune),wide(day->directions.yangNoble)};
    }
    return out;
}
namespace island_paint {
struct Almanac {
    int year,month,day,weekday;
    Text yearLabel,lunar,yi[4],ji[4],directions[4],sunrise,sunset;
    bool available,english;
};
static_assert(sizeof(Almanac)==280);
extern "C" void lens_island_almanac(Canvas,WidgetRect,const Almanac*,float alpha) noexcept;
}
inline void DrawIslandAlmanacCard(WidgetCanvas& c,WidgetRect card,const IslandAlmanacReading& day,
                                 const std::wstring& sunrise,const std::wstring& sunset,bool english,float alpha){
    if(alpha<=.01f)return;
    const auto date=day.date;
    island_paint::Almanac state{date.year,date.month,date.day,calendar::IsValidDate(date)?calendar::Weekday(date):0,
        island_paint::View(day.year),island_paint::View(day.lunar),{},{},{},island_paint::View(sunrise),
        island_paint::View(sunset),day.available,english};
    for(std::size_t i=0;i<4;++i){
        state.yi[i]=island_paint::View(day.yi[i]);
        state.ji[i]=island_paint::View(day.ji[i]);
        state.directions[i]=island_paint::View(day.directions[i]);
    }
    island_paint::lens_island_almanac(island_paint::Paint(c),card,&state,alpha);
}
}

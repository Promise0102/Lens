#pragma once
#include "platform/windows/dynamic_island/island_window.h"
#include "platform/windows/text_util.h"
#include "platform/windows/dynamic_island/island_paint.h"

namespace lume::platform::windows {
struct IslandCountdownReading {
    std::wstring number=L"—",unit,date;
};

namespace island_paint {
struct Event { int year,month,day,weekday,delta; bool up,english; };
struct ReadingText { wchar_t number[16],unit[8],date[48]; };
struct Countdown {
    Text title,number,unit,date;
    unsigned text,background,solid,textAlpha,backgroundAlpha,solidAlpha;
    bool violet;
};
static_assert(sizeof(Event)==24 && sizeof(ReadingText)==144 && sizeof(Countdown)==96);
extern "C" ReadingText lens_island_countdown_read(Event) noexcept;
extern "C" void lens_island_countdown(Canvas,WidgetRect,const Countdown*,float alpha) noexcept;
}
inline IslandCountdownReading ReadIslandCountdown(const IslandDisplay& display,calendar::Date today,bool english){
    const auto target=display.countdownDate>0?calendar::AddDays({1970,1,1},display.countdownDate):std::nullopt;
    const auto result=island_paint::lens_island_countdown_read({
        target?target->year:0,target?target->month:0,target?target->day:0,target?calendar::Weekday(*target):0,
        target?display.countdownDate-calendar::DaysSinceUnixEpoch(today):0,display.countdownCountUp,english
    });
    return {result.number,result.unit,result.date};
}
inline void DrawIslandCountdownCard(WidgetCanvas& c,WidgetRect card,const IslandDisplay& display,
                                    calendar::Date today,bool english,float alpha=1.f){
    if(alpha<=.01f)return;
    const auto reading=ReadIslandCountdown(display,today,english);
    const auto title=display.countdownTitle.empty()?std::wstring(english?L"Countdown":L"倒数日"):
        text::Wide(display.countdownTitle);
    const island_paint::Countdown state{
        island_paint::View(title),island_paint::View(reading.number),island_paint::View(reading.unit),island_paint::View(reading.date),
        display.countdownTextColor,display.countdownBackgroundColor,display.countdownSolidColor,
        display.countdownTextAlpha,display.countdownBackgroundAlpha,display.countdownSolidAlpha,
        display.countdownStyle==IslandCountdownStyle::Violet
    };
    island_paint::lens_island_countdown(island_paint::Paint(c),card,&state,alpha);
}
}

#pragma once
#include "platform/windows/dynamic_island/island_window.h"
#include "platform/windows/text_util.h"
#include "platform/windows/widget_ui/text_fit.h"

namespace lume::platform::windows {
struct IslandCountdownReading {
    std::wstring number=L"—",unit,date;
};

inline IslandCountdownReading ReadIslandCountdown(const IslandDisplay& display,calendar::Date today,bool english){
    IslandCountdownReading out;
    const bool up=display.countdownCountUp;
    const auto target=display.countdownDate>0?calendar::AddDays({1970,1,1},display.countdownDate):std::nullopt;
    if(!target){
        out.date=up?(english?L"Start date not set":L"未设置起始日"):(english?L"Target date not set":L"未设置目标日");
        return out;
    }
    const int delta=display.countdownDate-calendar::DaysSinceUnixEpoch(today);
    const int days=up&&delta<0?-delta:std::max(0,delta);
    out.number=std::to_wstring(days);
    out.unit=english?(days==1?L"day":L"days"):L"天";
    const auto two=[](int n){return (n<10?L"0":L"")+std::to_wstring(n);};
    const auto date=std::to_wstring(target->year)+L"."+two(target->month)+L"."+two(target->day);
    static constexpr const wchar_t* zh[]{L"周日",L"周一",L"周二",L"周三",L"周四",L"周五",L"周六"};
    static constexpr const wchar_t* en[]{L"Sun",L"Mon",L"Tue",L"Wed",L"Thu",L"Fri",L"Sat"};
    if(delta==0)out.date=(english?L"Today  ·  ":L"今天  ·  ")+date;
    else if(up&&delta<0)out.date=(english?L"Since  ":L"开始于  ")+date;
    else if(up)out.date=(english?L"Starts  ":L"将开始于  ")+date;
    else if(delta<0)out.date=(english?L"Ended  ":L"已结束  ·  ")+date;
    else out.date=date+L"  ·  "+(english?en:zh)[calendar::Weekday(*target)];
    return out;
}

// The two persisted style names share one layout. Keep the user's custom
// heading colors as accents without applying a bright fill to the island.
inline void DrawIslandCountdownCard(WidgetCanvas& c,WidgetRect card,const IslandDisplay& display,
                                    calendar::Date today,bool english,float alpha=1.f){
    if(alpha<=.01f||!c.PushClip(card))return;
    const auto reading=ReadIslandCountdown(display,today,english);
    const auto title=display.countdownTitle.empty()?std::wstring(english?L"Countdown":L"倒数日"):
        text::Wide(display.countdownTitle);
    const bool solid=display.countdownStyle==IslandCountdownStyle::Violet;
    const auto saved=solid?display.countdownSolidColor:display.countdownBackgroundColor;
    const auto accent=saved==(solid?0x8264a5u:0x2183c0u)?0xff7868u:saved;
    const auto ink=!solid&&display.countdownTextColor!=0x262626?display.countdownTextColor:accent;
    const float tint=alpha*(solid?display.countdownSolidAlpha:display.countdownBackgroundAlpha)/255.f;
    const float x=card.x,y=card.y,w=card.width;
    constexpr auto medium=WidgetTextWeight::Semibold,bold=WidgetTextWeight::Bold;
    const auto heading=FitWeightedText(c,title,w-33,16,medium);
    const float tx=x+(w-c.MeasureText(heading,16,medium)-22)/2;
    // Small calendar mark aligned to the title's cap height.
    c.Rounded({tx,y+17,15,14},3,accent,tint);
    c.Rounded({tx+3,y+15,2,4},1,accent,tint);
    c.Rounded({tx+10,y+15,2,4},1,accent,tint);
    c.Rounded({tx+2,y+21,11,8},1.3f,0x101012,tint);
    c.Rounded({tx+4,y+23,3,3},.6f,accent,tint);
    c.Text(heading,{tx+22,y+10,w-22,26},16,ink,solid?tint:alpha*display.countdownTextAlpha/255.f,medium);
    const float unitWidth=reading.unit.empty()?0.f:c.MeasureText(reading.unit,16,medium)+6;
    const float measured=c.MeasureText(reading.number,64,bold);
    const float size=64*std::min(1.f,(w-18-unitWidth)/std::max(1.f,measured));
    const float digits=c.MeasureText(reading.number,size,bold);
    const float left=x+(w-digits-unitWidth)/2;
    c.Text(reading.number,{left-3,y+33,digits+6,76},size,0xffffff,alpha,bold,WidgetTextAlign::Center);
    if(!reading.unit.empty())
        c.Text(reading.unit,{left+digits+6,y+59+size*.28f,unitWidth,23},16,0xffffff,.8f*alpha,medium);
    c.Text(reading.date,{x+4,y+107,w-8,24},13,0xffffff,.62f*alpha,WidgetTextWeight::Medium,WidgetTextAlign::Center);
    c.PopClip();
}
}

#pragma once
#include <cmath>
#include <cstdint>
#include <vector>

namespace lume::platform::windows {
extern "C" {
void lens_calendar_shadow(std::uint32_t*,int,int,int,float) noexcept;
void lens_calendar_composite(std::uint32_t*,const std::uint32_t*,unsigned,unsigned,float,float,bool) noexcept;
}
struct CalendarCssShadow {
    int width=0,height=0,padding=0;
    std::vector<std::uint32_t> pixels;
};
inline int CalendarShadowPadding(float scale) {
    return static_cast<int>(std::ceil(36.f*scale))+static_cast<int>(std::ceil(8.f*scale))+1;
}
inline CalendarCssShadow MakeCalendarCssShadow(int width,int height,float scale) {
    CalendarCssShadow result;
    result.padding=CalendarShadowPadding(scale);
    result.width=width+2*result.padding;
    result.height=height+2*result.padding;
    result.pixels.resize(static_cast<std::size_t>(result.width)*result.height);
    lens_calendar_shadow(result.pixels.data(),result.width,result.height,result.padding,scale);
    return result;
}
}

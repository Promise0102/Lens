#pragma once
#include "platform/windows/dynamic_island/island_window.h"
#include "platform/windows/dynamic_island/island_paint.h"
#include <algorithm>
#include <cmath>

namespace lume::platform::windows {
struct IslandClockProgress {
    double day=0,week=0;
    unsigned weekday=1;
};
static_assert(sizeof(SYSTEMTIME)==16 && sizeof(IslandClockProgress)==24);
extern "C" {
IslandClockProgress lens_island_clock_progress(SYSTEMTIME) noexcept;
void lens_island_clock(island_paint::Canvas,WidgetRect,SYSTEMTIME,bool,unsigned,float,SYSTEMTIME,float) noexcept;
void lens_island_pixel_number(island_paint::Canvas,wchar_t,float,float,float,unsigned,float) noexcept;
}
inline IslandClockProgress ReadIslandClockProgress(const SYSTEMTIME& now) {
    return lens_island_clock_progress(now);
}

struct IslandClockFlipState;
extern "C" {
bool lens_island_observe_flip(IslandClockFlipState*,SYSTEMTIME,std::uint64_t minute,std::uint64_t now,bool animate) noexcept;
float lens_island_flip(const IslandClockFlipState*,std::uint64_t now) noexcept;
}
struct IslandClockFlipState {
    SYSTEMTIME previous{},current{};
    std::uint64_t minute=0,observedAt=0,startedAt=0;
    bool initialized=false,running=false;
    static std::uint64_t Minute(const SYSTEMTIME& time){
        auto value=time;value.wSecond=value.wMilliseconds=0;FILETIME file{};
        if(!SystemTimeToFileTime(&value,&file))return 0;
        return ((static_cast<std::uint64_t>(file.dwHighDateTime)<<32)|file.dwLowDateTime)/600000000ULL;
    }
    bool Observe(const SYSTEMTIME& time,std::uint64_t now,bool animate){
        return lens_island_observe_flip(this,time,Minute(time),now,animate);
    }
    bool Active(std::uint64_t now)const{return Progress(now)<1;}
    float Progress(std::uint64_t now)const{return lens_island_flip(this,now);}
    void Stop(){running=false;}
};
static_assert(sizeof(IslandClockFlipState)==64);

inline constexpr float IslandPixelFill=3.35f/4.f;
inline void DrawIslandPixelNumber(WidgetCanvas& c,wchar_t value,float x,float top,float pitch,unsigned color,float alpha) {
    lens_island_pixel_number(island_paint::Paint(c),value,x,top,pitch,color,alpha);
}
inline void DrawIslandClockCard(WidgetCanvas& c,WidgetRect card,const SYSTEMTIME& now,
    bool english,IslandClockStyle style,float alpha=1.f,const SYSTEMTIME* previous=nullptr,float flipPhase=1.f) {
    lens_island_clock(island_paint::Paint(c),card,now,english,static_cast<unsigned>(style),alpha,
        previous?*previous:now,previous?flipPhase:1.f);
}
}

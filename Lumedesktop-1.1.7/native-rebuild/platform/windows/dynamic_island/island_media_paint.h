#pragma once
#include "platform/windows/dynamic_island/island_paint.h"
#include <windows.h>
#include <array>

namespace lume::platform::windows::island_paint {
struct Controls {
    int liked,repeat;
    bool available,preview,local,canControl;
    bool previous,toggle,next,canRepeat;
    bool canSeek,handler,known,duration,estimated,identifiedCaption;
};
struct Media {
    Text title,artist;
    const void *cover,*icon;
    std::uint64_t now;
    double position,duration;
    std::array<float,16> spectrum;
    float energy,track,art,play;
    unsigned accent;
    bool available,playing,steady,pane,english;
};
struct Music {
    Text app;
    dynamic_island::ffi::Source rows;
    Controls controls;
    std::array<float,9> hot;
    float focus;
    bool dragging,waiting,missing,captionOnly;
};
struct Lyrics {
    Text text,previous,next;
    double start,end,now;
    std::uint64_t elapsed;
    const dynamic_island::ffi::Span* words;
    std::size_t count;
    const void *ink,*sung;
    float pixelWidth,pixelHeight,scale;
    unsigned bitmapWidth,bitmapHeight;
    float size,track,progress,fromProgress,phase;
    unsigned bounce;
    bool compact,centered,captionOnly,playing,live,motion,lift;
};
struct Ink { float progress; bool moving,drawn; };
struct Hit { WidgetRect area; int id; };
struct Card { Ink ink; Hit hits[4]; unsigned count; };
struct Compact {
    SYSTEMTIME time;
    std::uint64_t blinkStart;
    float w,h,alpha,shape,clock,media,style;
    unsigned char face,font;
    bool motion,idle,row,left,right,mediaLane,resume;
};
struct Lane {
    WidgetRect area,left,right;
    float alpha,title,widgetAlpha;
    bool single,widgets;
    WidgetRect resume;
};
struct Reading {
    SYSTEMTIME time;
    Text text,secondary;
    const void* icon;
    double progress,secondProgress;
    unsigned kind,color,files;
    bool available;
};
static_assert(sizeof(Controls)==24 && sizeof(Media)==168 && sizeof(Music)==112 && sizeof(Lyrics)==168);
static_assert(sizeof(Ink)==8 && sizeof(Card)==92 && sizeof(Compact)==64 && sizeof(Lane)==80 && sizeof(Reading)==88);

extern "C" {
float lens_island_roll_duration(unsigned speed,bool compact) noexcept;
double lens_island_position(double position,double duration,std::uint64_t elapsed,bool playing,bool known,bool local) noexcept;
bool lens_island_music_enabled(Controls,int id) noexcept;
int lens_island_music_hit(Controls,float x,float y,float w) noexcept;
float lens_island_scrub(float x,float slide,float width) noexcept;
void lens_island_music_header(Canvas,Text time,Text app,float width,float alpha,float hot,bool gearOnly) noexcept;
Ink lens_island_music_page(Canvas,const Media*,const Music*,const Lyrics*,float width,float alpha) noexcept;
Card lens_island_music_card(Canvas,const Media*,const Music*,const Lyrics*,WidgetRect,float alpha) noexcept;
Hit lens_island_focus_card(Canvas,WidgetRect,float alpha,unsigned remaining,bool focusing,bool finished,bool english,float hot) noexcept;
bool lens_island_widgets_fit(float width,float reserve,bool media) noexcept;
Lane lens_island_compact(Canvas,const Media*,Compact) noexcept;
Ink lens_island_lane(Canvas,const Media*,const Lyrics*,Lane,float appear) noexcept;
void lens_island_reading(Canvas,const Reading*,WidgetRect,float alpha,bool right) noexcept;
}
} // namespace lume::platform::windows::island_paint

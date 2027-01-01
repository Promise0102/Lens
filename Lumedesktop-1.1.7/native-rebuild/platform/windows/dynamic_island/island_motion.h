#pragma once
#include "platform/windows/material/material_api.h"
#include <cmath>
#include <cstdint>

namespace lume::platform::windows::island_motion {
struct Spring {
    float x=0, v=0, target=0;
    void Snap(float value) { x=target=value; v=0; }
    bool Settled() const { return std::abs(x-target)<.05f && std::abs(v)<.05f; }
};
struct Style { unsigned speed,bounce; };
struct Size { float width,height; };
struct Layout {
    unsigned page;
    float available,reserve;
    Size workspaceSize,linkSize,historySize,radarSize;
    bool expanded,hover,attached,suppressed;
    bool link,copy,notice,detail,message;
    bool workspace,explicitHome,reminders,media,playing;
    bool mediaLane,lyrics,showClock,face,time;
    bool row,closing,wantsRow,idle,keepMedia;
};
struct Target {
    unsigned page;
    float width,height,presence,tuck,shape;
    bool row,closing;
};
struct Reveal { float compact, workspace, content, slide, navigation; };
struct Monitor { int center,workTop,top; unsigned canvasDpi,dpi; float scale; };
struct Placement { int x,y,width,height; unsigned char opacity; };
struct Track;
struct Timeline {
    const LumeMaterialKeyframe* keys;
    const float* shapes;
    std::int64_t start;
    unsigned count;
    float step;
};
static_assert(sizeof(Spring)==12 && sizeof(Layout)==68 && sizeof(Target)==28);
static_assert(sizeof(LumeMaterialKeyframe)==208 && sizeof(Timeline)==32 && sizeof(Placement)==20);

struct Axes { Spring width,height,presence,tuck,pageFade,shape; };
enum class Action : unsigned { Appear,Advance,Settle };
struct Drive {
    std::int64_t at,frequency;
    Style style;
    Action action;
    bool transition;
};
struct Measure {
    Size surface,workspace,link,history,radar;
    unsigned page;
    float available;
    unsigned dpi;
    bool expanded,detail,linking,cards,row,closing,draw;
};
struct Drawing {
    Size surface;
    float width,height,expansion,maskWidth,maskHeight,maskRadius,maskMix,scale;
    bool closing;
};
struct Anchor { int left,top; bool valid,running; };
static_assert(sizeof(Axes)==72&&offsetof(Axes,pageFade)==48&&sizeof(Drive)==32);
static_assert(sizeof(Measure)==60&&sizeof(Drawing)==44&&sizeof(Anchor)==12);
static_assert(sizeof(LumeMaterialParameters)==360&&offsetof(LumeMaterialParameters,timeline)==312&&
    offsetof(LumeMaterialParameters,islandShape)==336&&offsetof(LumeMaterialParameters,studioScope)==352);

struct Blink { std::uint64_t start,last; };
struct Pulse {
    double remaining;
    bool shown,expanded,overlay,notice,voice,captioned;
    bool clock,face,widgets,motion,idle;
    bool playing,available,captions,musicPage,compactCaption;
    bool rolling,ink;
};
struct Schedule { unsigned interval; bool finished; };
enum class Curve : unsigned { Linear,Smooth,Cubic };
static_assert(sizeof(Pulse)==32 && sizeof(Blink)==16 && sizeof(Schedule)==8);

extern "C" {
Schedule lens_island_pulse(Blink*,Pulse,std::uint64_t now,bool tick) noexcept;
double lens_island_duration(unsigned speed,double seconds) noexcept;
float lens_island_feedback(unsigned speed,double now,double start,double seconds,Curve curve) noexcept;
std::int64_t lens_island_next_refresh(std::int64_t now,std::int64_t period,std::int64_t vblank) noexcept;
Track* lens_island_track_new() noexcept;
void lens_island_track_drop(Track*) noexcept;
void lens_island_track_clear(Track*) noexcept;
bool lens_island_advance(Track*,Spring (*state)[6],std::int64_t at,std::int64_t frequency,Style,Timeline*) noexcept;
bool lens_island_preview(Spring (*state)[4],float seconds,Style) noexcept;
Target lens_island_target(Layout) noexcept;
Reveal lens_island_reveal(float expansion,float tuck,float page,int direction,float previous,bool workspace,bool expanded) noexcept;
Placement lens_island_place(Monitor,float width,float height,float shape,float tuck,float presence) noexcept;
float lens_island_radius(float height) noexcept;
bool lens_island_drive(Track*,Axes*,Drive,Timeline*) noexcept;
Drawing lens_island_measure(const Axes*,Measure) noexcept;
bool lens_island_glass(Track*,const Axes*,Timeline*,Monitor,Anchor,
                       const LumeMaterialParameters*,LumeMaterialParameters*) noexcept;
}
} // namespace lume::platform::windows::island_motion

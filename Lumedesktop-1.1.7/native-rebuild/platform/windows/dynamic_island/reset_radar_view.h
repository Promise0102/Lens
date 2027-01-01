#pragma once
#include "platform/windows/dynamic_island/island_hover.h"
#include "platform/windows/dynamic_island/reset_radar.h"
#include "platform/windows/widget_ui/widget_canvas.h"
#include "platform/windows/dynamic_island/island_paint.h"
#include <algorithm>
#include <ctime>
#include <string>

namespace lume::platform::windows::radar {
inline constexpr int Tab=155, FirstRow=156, FirstChoice=158;
inline constexpr int RefreshHit=FirstChoice+static_cast<int>(Intervals.size());
inline constexpr float Width=480.f,Height=350.f;
struct Geometry {float refresh,left,step;};
struct Token {const char* data;std::size_t size;};
inline Token Field(const std::string& s){return {s.data(),s.size()};}
struct Product {
    Token day,status,clock,precision;
    std::int64_t start,end,estimateFrom,estimateThrough,fetched;
    int count;
    bool inferred,announced,pending,lastCredit,credit,failed,degraded;
};
struct Scene {
    Product products[2];
    std::int64_t now;
    std::array<int,6> intervals;
    int interval,previous;
    IslandHover hover;
    float width,alpha,selection;
    bool english,loading,limited,saveFailed;
};
static_assert(sizeof(Product)==120&&sizeof(Scene)==320&&offsetof(Scene,hover)==280);
extern "C" {
Geometry lens_island_radar_layout(float width) noexcept;
int lens_island_radar_hit(float x,float y,float w,bool disabled) noexcept;
void lens_island_radar(island_paint::Canvas,const Scene*) noexcept;
}
inline float RefreshWidth(float w){return lens_island_radar_layout(w).refresh;}
inline float IntervalLeft(float w){return lens_island_radar_layout(w).left;}
inline float IntervalStep(float w){return lens_island_radar_layout(w).step;}
inline bool Interactive(int hit){return hit>=Tab&&hit<=RefreshHit;}
inline int Hit(float x,float y,float w){
    const int hit=lens_island_radar_hit(x,y,w,false);
    if(hit!=RefreshHit)return hit;
    const auto state=Read();
    return state.loading||state.rateLimited?299:hit;
}
inline void DrawSnapshot(WidgetCanvas& c,float w,float alpha,const IslandHover& hover,bool en,const Snapshot& state,
                         std::int64_t now,int previousInterval=0,float selection=1.f){
    if(alpha<=.01f||w<265)return;
    Scene scene{{},now,Intervals,state.interval,previousInterval,hover,w,alpha,selection,en,state.loading,state.rateLimited,state.saveFailed};
    for(int i=0;i<2;++i){
        const auto& s=state.products[i];
        const auto& clock=s.status=="observed"&&!s.observed.empty()?s.observed:s.eventTime;
        scene.products[i]={Field(s.day),Field(s.status),Field(clock),Field(s.precision),
            s.nextFrom,s.nextThrough,s.estimateFrom,s.estimateThrough,state.fetched[i],s.count,
            s.inferred,!s.next.empty(),s.pendingConfirmation,s.kind=="credit",s.nextKind=="credit",state.failed[i],s.degraded};
    }
    lens_island_radar(island_paint::Paint(c),&scene);
}
inline void Draw(WidgetCanvas& c,float w,float alpha,const IslandHover& hover,bool en,int previousInterval,float selection){
    if(alpha<=.01f||w<265)return;
    DrawSnapshot(c,w,alpha,hover,en,Read(),static_cast<std::int64_t>(std::time(nullptr)),previousInterval,selection);
}
} // namespace lume::platform::windows::radar

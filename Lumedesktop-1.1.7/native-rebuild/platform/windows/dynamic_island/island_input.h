#pragma once
#include "platform/windows/dynamic_island/island_paint.h"

namespace lume::platform::windows::island_input {
using island_paint::Tabs;
inline constexpr int Link=-2,Page=-3,Resume=9;
struct Pointer {
    Tabs tabs;
    float w,h,shape,expansion,fade,reserve;
    bool link,copy,notice,expanded,message,activate,media,left,right,detail;
    WidgetRect resume;
};
struct Expansion {
    Tabs tabs;
    bool window,expanded,open,hover,detail,transient,activate,message,copy,home;
};
enum class Action : unsigned { Ignore,Dismiss,Detail,Apply };
struct Change { Action action; unsigned page; bool home,hovered,clear,clipboard; };
struct Hover {
    unsigned delay;
    bool enabled,inside,expanded,byHover,suppressed,menu,transient,link,search;
};
struct Delays { unsigned open,close; bool mayOpen,mayClose; };
struct Wheel {
    Tabs tabs;
    float x,y,w,h;
    int hover,delta;
    bool link,horizontal,expanded,detail,transient,activate,message,dragging,workspace,todos,overflow;
};
enum class Scroll : unsigned { Ignore,Detail,OpenDetail,History,Tools,Todos,Calendar,Expand,Page };
struct Route { Scroll action; unsigned page; int step; };
static_assert(sizeof(Pointer)==60 && sizeof(Expansion)==20 && sizeof(Change)==12);
static_assert(sizeof(Hover)==16 && sizeof(Delays)==12 && sizeof(Wheel)==44 && sizeof(Route)==12);
extern "C" {
int lens_island_pointer(const Pointer*,float x,float y) noexcept;
Change lens_island_change(Expansion) noexcept;
Delays lens_island_hover(Hover) noexcept;
Route lens_island_wheel(const Wheel*) noexcept;
}
} // namespace lume::platform::windows::island_input

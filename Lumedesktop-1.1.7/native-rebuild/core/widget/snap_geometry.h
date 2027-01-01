#pragma once
#include <cstddef>
#include <type_traits>
#include <vector>

namespace lume::widget {
// Physical screen coordinates, including monitors left of or above the primary.
struct SnapMatch {
    bool active=false;
    float origin=0,delta=0,gap=0,center=0;
    int priority=0;
    unsigned edge=0;
    int target=-1;
    unsigned targetEdge=0;
};
struct SnapState { SnapMatch horizontal,vertical; };
struct SnapRect { float x,y,width,height; };
struct SnapLimits { float minW,minH,maxW,maxH; };
static_assert(sizeof(SnapMatch)==36 && sizeof(SnapState)==72);
extern "C" {
float lens_widget_spacing(unsigned) noexcept;
SnapRect lens_widget_snap(SnapRect,unsigned,const void*,std::size_t,SnapRect,SnapState*,float,bool,SnapLimits,bool) noexcept;
SnapState lens_widget_detect(SnapRect,unsigned,const void*,std::size_t,float) noexcept;
}
inline float SnapSpacing(unsigned dpi) { return lens_widget_spacing(dpi); }
namespace snap_detail {
template<class Rect> SnapRect Geometry(const Rect& r) {
    static_assert(std::is_standard_layout_v<Rect> && sizeof(Rect)==sizeof(SnapRect) &&
                  alignof(Rect)==alignof(SnapRect) && offsetof(Rect,x)==0 && offsetof(Rect,y)==4 &&
                  offsetof(Rect,width)==8 && offsetof(Rect,height)==12);
    return {r.x,r.y,r.width,r.height};
}
}
template<class Rect>
Rect ResolveWidgetMove(Rect source,const std::vector<Rect>& targets,Rect workArea,SnapState& state,float spacing=8,bool final=false) {
    const auto r=lens_widget_snap(snap_detail::Geometry(source),15,targets.data(),targets.size(),
        snap_detail::Geometry(workArea),&state,spacing,false,{},final);
    return {r.x,r.y,r.width,r.height};
}
template<class Rect>
Rect ResolveWidgetResize(Rect source,unsigned edges,const std::vector<Rect>& targets,Rect workArea,
                         SnapState& state,float spacing,float minW,float minH,float maxW,float maxH,bool final=false) {
    const auto r=lens_widget_snap(snap_detail::Geometry(source),edges,targets.data(),targets.size(),
        snap_detail::Geometry(workArea),&state,spacing,true,{minW,minH,maxW,maxH},final);
    return {r.x,r.y,r.width,r.height};
}
template<class Rect>
SnapState DetectWidgetResize(Rect source,unsigned edges,const std::vector<Rect>& targets,float spacing=8) {
    return lens_widget_detect(snap_detail::Geometry(source),edges,targets.data(),targets.size(),spacing);
}
}

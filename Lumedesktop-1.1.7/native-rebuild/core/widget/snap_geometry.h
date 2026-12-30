#pragma once
#include <algorithm>
#include <cmath>
#include <tuple>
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
// Spacing kept between two snapped widgets: 8 DIP in the pixels of the
// widget's display, so that widget sizes add up the same at every scale.
inline float SnapSpacing(unsigned dpi) { return std::round(8.0f*static_cast<float>(dpi?dpi:96)/96.0f); }
namespace snap_detail {
inline float Gap(float a,float b,float c,float d) { return std::max(0.f,std::max(c-b,a-d)); }
template<class Rect>
float Separation(Rect a,Rect b) {
    return std::max({a.x-b.x-b.width,b.x-a.x-a.width,a.y-b.y-b.height,b.y-a.y-a.height});
}

struct Choice {
    SnapMatch match;
    float coordinate=0;
    bool held=false;
    auto Score()const{
        return std::make_tuple(held?-1.f:match.delta,match.priority,match.gap,match.center,coordinate,match.edge);
    }
};
// Only a handful of physically distinct guides can be useful within a few DIP.
// Same-coordinate guides at different distances are interchangeable; publish
// the nearest one. The cap also bounds work when many shelves overlap.
struct Choices {
    Choice values[9]{};
    unsigned count=0;
    void Insert(Choice choice) {
        auto* first=values;
        auto* end=first+count;
        for(auto* it=first;it!=end;++it){
            if(it->match.edge==choice.match.edge&&it->coordinate==choice.coordinate){
                if(!(choice.Score()<it->Score()))return;
                std::move(it+1,end,it);--count;--end;break;
            }
        }
        auto* slot=std::lower_bound(first,end,choice,[](const auto& a,const auto& b){return a.Score()<b.Score();});
        if(slot==first+8)return;
        if(count<8)++count;
        std::move_backward(slot,first+count-1,first+count);
        *slot=choice;
    }
};
template<class Rect>
Choices Guides(Rect source,const std::vector<Rect>& targets,Rect area,bool horizontal,unsigned edges,
               const SnapMatch& previous,float spacing,bool final,bool resize,float minimum,float maximum) {
    Choices choices;
    const auto origin=horizontal?source.x:source.y,length=horizontal?source.width:source.height;
    const auto cross=horizontal?source.y:source.x,span=horizontal?source.height:source.width;
    const auto low=horizontal?area.x:area.y,high=low+(horizontal?area.width:area.height);
    const unsigned first=horizontal?1u:4u,second=horizontal?2u:8u;
    const float unit=std::max(1.f,spacing)/8.f;
    // Live entry 10 DIP, release 12 DIP. On drop prefer the actual closest
    // guide within 24 DIP, even after the cursor has left the magnetic zone.
    const float band=(final?24.f:10.f)*unit;
    const float across=spacing+(final?band:2.f*unit);
    auto consider=[&](float at,unsigned edge,int priority,int which,unsigned remote,float gap,float center) {
        if(!(edges&edge))return;
        const bool trailing=edge==second;
        const float distance=std::abs((trailing?origin+length:origin)-at);
        const bool held=!final&&previous.active&&previous.edge==edge&&previous.target==which&&
            previous.targetEdge==remote&&distance<=12.f*unit;
        if(!held&&distance>band)return;
        const auto start=trailing?(resize?origin:at-length):at;
        const auto finish=trailing?at:resize?origin+length:at+length;
        if(resize&&(finish-start<minimum||finish-start>maximum))return;
        // A snap may bring a straddling window back in, never push it farther out.
        if(high>low&&(start<std::min(origin,low)||finish>std::max(origin+length,high)))return;
        choices.Insert({{true,start,distance,gap,center,priority,edge,which,remote},at,held});
    };
    if(!(edges&(first|second)))return choices;
    for(std::size_t i=0;i<targets.size();++i){
        const auto& t=targets[i];
        if(t.width<=0||t.height<=0)continue;
        if(area.width>0&&area.height>0&&Separation(area,t)>=0)continue;
        const auto other=horizontal?t.y:t.x,otherSpan=horizontal?t.height:t.width;
        const float gap=Gap(cross,cross+span,other,other+otherSpan);
        if(gap>across)continue;
        const float center=std::abs(cross+span/2-other-otherSpan/2);
        const auto begin=horizontal?t.x:t.y,end=begin+(horizontal?t.width:t.height);
        const int index=static_cast<int>(i);
        consider(begin,first,0,index,first,gap,center);
        consider(end,second,0,index,second,gap,center);
        consider(end+spacing,first,1,index,second,gap,center);
        consider(begin-spacing,second,1,index,first,gap,center);
    }
    if(high>low){
        consider(low,first,2,-1,0,0,0);
        consider(high,second,2,-1,0,0,0);
    }
    return choices;
}
template<class Rect>
Rect Resolve(Rect source,unsigned edges,const std::vector<Rect>& targets,Rect area,SnapState& state,
             float spacing,bool resize,float minW,float minH,float maxW,float maxH,bool final) {
    const auto x=Guides(source,targets,area,true,edges,state.horizontal,spacing,final,resize,minW,maxW);
    const auto y=Guides(source,targets,area,false,edges,state.vertical,spacing,final,resize,minH,maxH);
    state={};
    Rect best=source;
    float bestCost=1e9f;
    const float maximum=(final?24.f:12.f)*std::max(1.f,spacing)/8.f;
    const auto cost=[&](const Choice& c){
        return !c.match.active?maximum+1.f:c.held?-1.f:c.match.delta;
    };
    // Check the two axes together. A same-edge guide is useful only if the
    // tiles remain separate; their perpendicular gap may itself need snapping.
    for(unsigned i=0;i<=x.count;++i)for(unsigned j=0;j<=y.count;++j){
        if(i==x.count&&j==y.count)continue;
        const auto& a=x.values[i];const auto& b=y.values[j];
        const float dx=cost(a),dy=cost(b);
        const float rank=std::min(dx,dy)*(maximum+4.f)+std::max(dx,dy);
        if(rank>=bestCost)continue;
        Rect next=source;
        if(a.match.active){
            if(resize)next.width=a.match.edge==1?source.x+source.width-a.coordinate:a.coordinate-source.x;
            next.x=a.match.origin;
        }
        if(b.match.active){
            if(resize)next.height=b.match.edge==4?source.y+source.height-b.coordinate:b.coordinate-source.y;
            next.y=b.match.origin;
        }
        bool valid=true;
        for(std::size_t k=0;k<targets.size();++k){
            const auto& t=targets[k];
            if(t.width<=0||t.height<=0)continue;
            const float after=Separation(next,t);
            if(after>=spacing)continue;
            // Unrelated pre-existing overlaps (for example a background
            // visualizer) must not make all snapping impossible.
            if(static_cast<int>(k)==a.match.target||static_cast<int>(k)==b.match.target||
               after<Separation(source,t)){valid=false;break;}
        }
        if(!valid)continue;
        bestCost=rank;best=next;state={a.match,b.match};
    }
    return best;
}
template<class Rect>
SnapMatch Match(Rect source,const std::vector<Rect>& targets,const Rect* area,
                bool horizontal,unsigned edges,float threshold,float spacing) {
    SnapMatch best;
    const float origin=horizontal?source.x:source.y,length=horizontal?source.width:source.height;
    const unsigned first=horizontal?1u:4u,second=horizontal?2u:8u;
    auto consider=[&](float coordinate,bool trailing,int priority,Rect other,unsigned edge,int target,unsigned targetEdge) {
        const float a=horizontal?source.y:source.x,b=horizontal?source.height:source.width;
        const float c=horizontal?other.y:other.x,d=horizontal?other.height:other.width;
        SnapMatch match{true,coordinate-(trailing?length:0),std::abs(origin+(trailing?length:0)-coordinate),
            Gap(a,a+b,c,c+d),std::abs(a+b/2-c-d/2),priority,edge,target,targetEdge};
        if(match.delta>threshold||(priority!=2&&match.gap>spacing+2))return;
        if(!best.active||std::tie(match.delta,match.priority,match.gap,match.center)<
                          std::tie(best.delta,best.priority,best.gap,best.center))best=match;
    };
    for(const auto edge:{first,second}) {
        if(!(edges&edge))continue;
        const bool trailing=edge==second;
        for(std::size_t index=0;index<targets.size();++index) {
            const auto& target=targets[index];
            const float other=horizontal?target.x:target.y,lengthOther=horizontal?target.width:target.height;
            consider(other+(trailing?lengthOther:0),trailing,0,target,edge,static_cast<int>(index),edge);
            consider(trailing?other-spacing:other+lengthOther+spacing,trailing,1,target,edge,static_cast<int>(index),trailing?first:second);
        }
        if(area)consider((horizontal?area->x:area->y)+(trailing?(horizontal?area->width:area->height):0),
                         trailing,2,source,edge,-1,0);
    }
    return best;
}
}
template<class Rect>
Rect ResolveWidgetMove(Rect source,const std::vector<Rect>& targets,Rect workArea,SnapState& state,float spacing=8,bool final=false) {
    return snap_detail::Resolve(source,15,targets,workArea,state,spacing,false,0,0,0,0,final);
}
template<class Rect>
Rect ResolveWidgetResize(Rect source,unsigned edges,const std::vector<Rect>& targets,Rect workArea,
                         SnapState& state,float spacing,float minW,float minH,float maxW,float maxH,bool final=false) {
    return snap_detail::Resolve(source,edges,targets,workArea,state,spacing,true,minW,minH,maxW,maxH,final);
}
template<class Rect>
SnapState DetectWidgetResize(Rect source,unsigned edges,const std::vector<Rect>& targets,float spacing=8) {
    return {snap_detail::Match(source,targets,static_cast<const Rect*>(nullptr),true,edges,2,spacing),
            snap_detail::Match(source,targets,static_cast<const Rect*>(nullptr),false,edges,2,spacing)};
}
}

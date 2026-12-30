#pragma once
#include "platform/windows/dynamic_island/reset_radar.h"
#include "platform/windows/widget_ui/widget_canvas.h"
#include "platform/windows/widget_ui/text_fit.h"
#include "platform/windows/text_util.h"
#include <algorithm>
#include <ctime>
#include <string>

namespace lume::platform::windows::radar {
inline constexpr int Tab=155, FirstRow=156, FirstChoice=158;
inline constexpr float Width=460.f,Height=252.f;
inline bool Interactive(int hit){
    return hit>=Tab&&hit<FirstChoice+static_cast<int>(Intervals.size());
}
inline float IntervalLeft(float w){return w<345?67.f:90.f;}
inline float IntervalStep(float w){return (w-18-IntervalLeft(w))/static_cast<float>(Intervals.size());}
inline int Hit(float x,float y,float w){
    for(int i=0;i<2;++i){
        const float top=62+68.f*i;
        if(x>=16&&x<w-16&&y>=top&&y<top+62)return FirstRow+i;
    }
    if(y>=205&&y<233&&x>=IntervalLeft(w)&&x<w-18)
        return FirstChoice+std::clamp(static_cast<int>((x-IntervalLeft(w))/IntervalStep(w)),0,5);
    return 299;
}
inline void Icon(WidgetCanvas& c,float x,float y,float a,bool selected){
    constexpr std::uint32_t white=0xffffff;
    c.AnnularSector(x,y,6.8f,8,0,360,white,a);
    c.AnnularSector(x,y,3.65f,4.8f,61,291,white,a*.85f);
    c.AnnularSector(x,y,0.f,6.9f,0,44,white,(selected?.24f:.15f)*a);
    c.Line(x,y,x+5.35f,y-5.35f,white,a,1.35f);
    c.Ellipse({x-1.24f,y-1.24f,2.48f,2.48f},white,a);
    c.Ellipse({x-5.3f,y-3.1f,2.7f,2.7f},selected?0x67f2c9:white,a);
}
inline std::wstring TimeLabel(std::int64_t epoch){
    if(epoch<=0)return {};
    std::time_t beijing=static_cast<std::time_t>(epoch+8*3600);
    std::tm date{};if(gmtime_s(&date,&beijing))return {};
    wchar_t label[32]{};
    std::wcsftime(label,32,L"%m/%d %H:%M",&date);
    return label;
}
inline std::wstring Recent(const Summary& s,bool en){
    if(s.status=="none"||s.day.size()!=10)return en?L"No reset reported":L"暂无重置记录";
    std::wstring date=text::Wide(s.day.substr(5,2)+"/"+s.day.substr(8,2));
    if(s.kind=="credit")return date+(en?L"  Reset credits":L"  发放重置卡");
    if(s.status=="observed"&&!s.observed.empty())return date+(en?L"  Seen ":L"  实测 ")+text::Wide(s.observed);
    if(s.status=="started")return date+(en?L"  Rollout started":L"  已开始重置");
    if(s.status=="mostly")return date+(en?L"  Mostly complete":L"  大部分完成");
    if(s.status=="received")return date+(en?L"  Receipt reported":L"  部分已到账");
    if(s.status=="completed")return date+(en?L"  Completed":L"  已确认完成");
    return date+(en?L"  Reported":L"  有重置消息");
}
inline void ProductGlyph(WidgetCanvas& c,int index,float x,float y,std::uint32_t rgb,float a){
    c.Rounded({x,y,33,33},10,rgb,.12f*a);
    if(index==0){
        c.Line(x+8.5f,y+11.5f,x+14,y+16.5f,rgb,a,2.05f);
        c.Line(x+14,y+16.5f,x+8.5f,y+21.5f,rgb,a,2.05f);
        c.Rounded({x+15.5f,y+20.5f,9,2},1,rgb,a);
    }else{
        // A rising arc for Antigravity.
        c.Polygon({x+5.5f,y+22,x+10,y+17.5f,x+14.5f,y+9,x+18.5f,y+9,
                   x+23,y+17.5f,x+27.5f,y+22,x+24,y+23,x+19.5f,y+19,
                   x+16.5f,y+14,x+13.5f,y+19,x+9,y+23},rgb,a,.65f);
    }
}
inline void Draw(WidgetCanvas& c,float w,float alpha,int hover,bool en){
    if(alpha<=.01f||w<265)return;
    const auto state=Read();
    const bool small=w<378;
    const auto draw=[&](const std::wstring& label,float x,float y,float width,float h,float size,
                         std::uint32_t color,float opacity,bool bold=false,WidgetTextAlign align=WidgetTextAlign::Left){
        const auto weight=bold?WidgetTextWeight::Semibold:WidgetTextWeight::Normal;
        c.Text(FitWeightedText(c,label,width,size,weight),{x,y,width,h},size,color,opacity*alpha,weight,align);
    };
    auto stamp=std::max(state.fetched[0],state.fetched[1]);
    const bool failed=state.failed[0]||state.failed[1];
    const bool stale=failed||state.products[0].degraded||state.products[1].degraded;
    draw(en?L"Reset radar":L"重置雷达",19,30,111,26,15,0xffffff,.97f,true);
    std::wstring badge=small?L"AIHOT · UTC+8":en?L"AIHOT · UTC+8":L"AIHOT · 北京时间";
    if(state.saveFailed)badge=en?L"Could not save interval":L"刷新间隔未能保存";
    else if(state.loading)badge+=en?L"  Updating":L"  更新中";
    else if(stale)badge+=(failed?(en?L"  Offline":L"  更新失败"):(en?L"  Delayed":L"  核验延迟"));
    else if(stamp)badge+=L"  "+TimeLabel(stamp).substr(small?6:0)+(en||small?L"":L" 更新");
    draw(badge,124,31,w-143,25,10.5f,stale||state.saveFailed?0xffc680:0xb8bcc7,.95f,false,WidgetTextAlign::Right);
    for(int i=0;i<2;++i){
        const auto& s=state.products[i];
        const float top=62+68.f*i;
        const auto tint=i?0x9ebcffu:0x65e5c3u;
        const bool hot=hover==FirstRow+i;
        c.Rounded({16,top,w-32,62},13,0xffffff,(hot?.13f:.075f)*alpha);
        if(!small)ProductGlyph(c,i,28,top+14.5f,tint,alpha);
        else c.Rounded({22,top+14,2,34},1,tint,.8f*alpha);
        const float left=small?30.f:73.f;
        const float leftW=small?88.f:116.f;
        const float right=w-(small?25.f:39.f);
        const float split=left+leftW+3;
        draw(i?L"Antigravity":L"Codex",left,top+8,leftW,23,small?12.f:14.f,0xffffff,1,true);
        const bool ready=state.fetched[i]>0;
        std::wstring hint=ready?(en?L"90d · ":L"90 天自动 ")+std::to_wstring(s.count)+(en?L" resets":L" 次"):
            (en?L"Public feed":L"公开动态");
        if(ready&&state.failed[i])hint=(en?L"Saved ":L"缓存 ")+TimeLabel(state.fetched[i]);
        draw(hint,left,top+32,leftW,19,small?9.5f:10.5f,state.failed[i]?0xf2bd73:0xb1b4c0,.95f);
        const std::wstring recent=ready?Recent(s,en):state.failed[i]?(en?L"Unavailable":L"获取失败"):
            (en?L"Updating…":L"正在获取…");
        auto info=ready?(en?L"Next  ":L"下一轮  ")+(s.next.empty()?std::wstring(en?L"Unannounced":L"暂无预告"):text::Wide(s.next)):
            std::wstring(en?L"View source":L"查看来源");
        draw(recent,split,top+9,right-split,22,small?10.25f:12.f,state.failed[i]?0xf3c87a:tint,1,true,WidgetTextAlign::Right);
        draw(info,split,top+32,right-split,19,small?9.5f:11.f,0xc8cad3,.94f,false,WidgetTextAlign::Right);
        if(!small){
            const float x=w-29,y=top+31;
            c.Line(x-2,y-3,x+1,y,0xffffff,(hot?.98f:.4f)*alpha,1.25f);
            c.Line(x+1,y,x-2,y+3,0xffffff,(hot?.98f:.4f)*alpha,1.25f);
        }
    }
    const float left=IntervalLeft(w),step=IntervalStep(w);
    draw(small?(en?L"Every":L"间隔"):(en?L"Refresh":L"刷新间隔"),20,205,left-23,28,11,0xbcbfca,1);
    c.Rounded({left,205,w-18-left,28},9,0xffffff,.075f*alpha);
    for(int i=0;i<6;++i){
        const int value=Intervals[i];
        const bool active=value==state.interval;
        const float x=left+i*step;
        if(active||hover==FirstChoice+i)c.Rounded({x+2,207,step-4,24},7,0xffffff,(active?.21f:.11f)*alpha);
        const bool compact=en||w<395;
        const auto label=std::to_wstring(value<60?value:value/60)+
            (value<60?(compact?L"m":L"分钟"):(compact?L"h":L"小时"));
        draw(label,x+1,205,step-2,28,w<345?10.f:11.f,0xffffff,active?1.f:.70f,active,WidgetTextAlign::Center);
    }
}
} // namespace lume::platform::windows::radar

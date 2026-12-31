#pragma once
#include "platform/windows/dynamic_island/island_hover.h"
#include "platform/windows/dynamic_island/reset_radar.h"
#include "platform/windows/widget_ui/widget_canvas.h"
#include "platform/windows/widget_ui/text_fit.h"
#include "platform/windows/text_util.h"
#include <algorithm>
#include <ctime>
#include <string>

namespace lume::platform::windows::radar {
inline constexpr int Tab=155, FirstRow=156, FirstChoice=158;
inline constexpr int RefreshHit=FirstChoice+static_cast<int>(Intervals.size());
inline float RefreshWidth(float w){return w<378?28.f:66.f;}
inline constexpr float Width=480.f,Height=350.f;
inline constexpr float CardsTop=60.f,CardHeight=115.f,Pitch=123.f,IntervalTop=306.f;
inline bool Interactive(int hit){
    return hit>=Tab&&hit<=RefreshHit;
}
inline float IntervalLeft(float w){return w<345?63.f:87.f;}
inline float IntervalStep(float w){return (w-18-IntervalLeft(w))/static_cast<float>(Intervals.size());}
inline int Hit(float x,float y,float w){
    if(w<265)return 299;
    if(y>=30&&y<57&&x>=w-16-RefreshWidth(w)&&x<w-16){
        const auto state=Read();
        return state.loading||state.rateLimited?299:RefreshHit;
    }
    for(int i=0;i<2;++i){
        const float top=CardsTop+Pitch*i;
        if(x>=16&&x<w-16&&y>=top&&y<top+CardHeight)return FirstRow+i;
    }
    if(y>=IntervalTop&&y<IntervalTop+28&&x>=IntervalLeft(w)&&x<w-18)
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
// The feed is UTC Unix time. Format dates and compare day boundaries in the
// same fixed +08:00 zone regardless of the current Windows user locale.
namespace schedule_view {
inline std::wstring Date(std::int64_t epoch){
    if(epoch<=0||epoch>7309756799LL)return {};
    const auto t=static_cast<std::time_t>(epoch+8*3600);
    std::tm local{};
    if(gmtime_s(&local,&t))return {};
    wchar_t label[40]{};
    return std::wcsftime(label,40,L"%Y/%m/%d %H:%M",&local)?label:L"";
}
inline std::wstring Range(std::int64_t begin,std::int64_t end){
    if(begin<=0||end<begin)return {};
    const auto start=Date(begin),finish=Date(end);
    if(start.empty()||finish.empty())return {};
    if(start==finish)return start;
    const auto cut=start.compare(0,10,finish,0,10)==0?11u:start.compare(0,4,finish,0,4)==0?5u:0u;
    return start+L" – "+finish.substr(cut);
}
inline std::wstring Remaining(std::int64_t seconds,bool en){
    if(seconds<60)return en?L"<1m":L"不足 1 分钟";
    const auto minutes=(seconds+59)/60;
    const auto unit=[en](std::int64_t n,const wchar_t* cn,const wchar_t* english){
        return std::to_wstring(n)+(en?english:cn);
    };
    if(minutes>=1440){
        auto days=unit(minutes/1440,L"天",L"d");
        if(minutes%1440>=60)days+=L" "+unit(minutes%1440/60,L"小时",L"h");
        return days;
    }
    if(minutes<60)return unit(minutes,L"分钟",L"m");
    auto hours=unit(minutes/60,L"小时",L"h");
    if(minutes%60)hours+=L" "+unit(minutes%60,L"分",L"m");
    return hours;
}
enum class Phase {Missing,Untimed,Planned,Window,Pending};
struct Forecast {
    Phase phase=Phase::Missing;
    std::wstring headline,state,estimate;
};
inline Forecast Describe(const Summary& s,std::int64_t now,bool en){
    Forecast f;
    // Estimates never supply a start, a timer or a confirmation.
    if(s.estimateFrom>0&&s.estimateThrough>=now&&s.estimateFrom<=s.estimateThrough)
        f.estimate=Range(s.estimateFrom,s.estimateThrough);
    else if(!s.estimateFrom&&s.estimateThrough>=now&&!Date(s.estimateThrough).empty())
        f.estimate=en?L"By "+Date(s.estimateThrough):Date(s.estimateThrough)+L" 前";
    else if(!s.estimateThrough&&s.estimateFrom>=now&&!Date(s.estimateFrom).empty())
        f.estimate=en?L"From "+Date(s.estimateFrom):Date(s.estimateFrom)+L" 起";
    const auto begin=s.nextFrom,end=s.nextThrough;
    const auto start=Date(begin),finish=Date(end);
    const bool valid=!s.inferred&&(!start.empty()||!finish.empty())&&!(begin&&end&&begin>end);
    if(!valid){
        f.phase=s.next.empty()||s.inferred?Phase::Missing:Phase::Untimed;
        if(!f.estimate.empty()){
            f.phase=Phase::Untimed;
            f.headline=en?L"No announced time":L"具体时间未公布";
            f.state=en?L"Estimate only":L"仅有推算";
        }else if(f.phase==Phase::Missing){
            f.headline=en?L"No reset announced":L"暂无重置预告";
            f.state=en?L"Not scheduled":L"尚未公布";
        }else{
            f.headline=en?L"Time not yet announced":L"具体时间待公布";
            f.state=en?L"Announced":L"已有预告";
        }
        return f;
    }
    const bool deadline=s.precision=="deadline"||!begin;
    const bool singleDay=!start.empty()&&(finish.empty()||start.compare(0,10,finish,0,10)==0);
    const bool dateOnly=s.precision=="date"&&!start.empty()&&
        (singleDay||(start.substr(11)==L"00:00"&&finish.substr(11)==L"23:59"));
    const auto until=end?end:begin;
    const auto first=deadline?until:begin;
    const bool range=!deadline&&end>begin;
    if(deadline)f.headline=en?L"By "+Date(until):Date(until)+L" 前";
    else if(dateOnly)f.headline=start.substr(0,10)+(singleDay?L"":L" – "+finish.substr(0,10));
    else if(range)f.headline=Range(begin,end);
    else f.headline=start;
    if(s.precision=="approximate")f.headline=(en?L"Around ":L"约 ")+f.headline;
    else if(!deadline&&!range&&!dateOnly&&s.precision!="exact")
        f.headline=en?L"From "+f.headline:f.headline+L" 起";
    if(s.pendingConfirmation||now>=until){
        f.phase=Phase::Pending;
        f.state=en?L"Awaiting confirmation":range?L"窗口结束 · 待确认":L"已到时间 · 待确认";
        f.estimate.clear();
    }else if(dateOnly){
        f.phase=Phase::Untimed;
        f.state=en?L"Date only":L"仅公布日期";
    }else if(range&&now>=first){
        f.phase=Phase::Window;
        f.state=en?L"Within window":L"预告窗口内";
    }else{
        f.phase=Phase::Planned;
        const auto prefix=en?(deadline?L"Due in ":range?L"Opens in ":L"In "):
            (deadline?L"距截止 ":range?L"距窗口开启 ":L"距预告时间 ");
        f.state=prefix+Remaining(first-now,en);
    }
    return f;
}
inline std::wstring Last(const Summary& s,bool en,bool narrow){
    if(s.status=="none"||s.day.size()!=10)return en?L"No reports yet":L"暂无历史记录";
    const auto day=text::Wide(s.day.substr(5,2)+"/"+s.day.substr(8,2));
    const auto clock=s.status=="observed"&&!s.observed.empty()?s.observed:s.eventTime;
    const auto what=en?(
        s.kind=="credit"?L"Credits":s.status=="observed"?L"Observed":s.status=="started"?L"Started":
        s.status=="mostly"?L"Mostly done":s.status=="received"?L"Reported":s.status=="completed"?L"Confirmed":L"Latest"
    ):(
        s.kind=="credit"?L"发卡":s.status=="observed"?L"实测":s.status=="started"?L"开始重置":
        s.status=="mostly"?L"大部分完成":s.status=="received"?L"部分到账":s.status=="completed"?L"完成":L"动态"
    );
    const auto prefix=en||narrow?std::wstring{}:std::wstring(L"上次");
    return prefix+what+L"  "+day+(clock.empty()?L"":L" "+text::Wide(clock));
}
} // namespace schedule_view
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
inline void DrawSnapshot(WidgetCanvas& c,float w,float alpha,const IslandHover& hover,bool en,const Snapshot& state,
                         std::int64_t now,int previousInterval=0,float selection=1.f){
    if(alpha<=.01f||w<265)return;
    using namespace schedule_view;
    using Align=WidgetTextAlign;
    using Weight=WidgetTextWeight;
    constexpr auto right=Align::Right,middle=Align::Center;
    constexpr auto bold=Weight::Semibold;
    constexpr unsigned white=0xf6f7fc,muted=0xb6bcc8,amber=0xffc980;
    const bool narrow=w<378;
    const auto draw=[&](const std::wstring& label,float x,float y,float width,float h,float maxSize,
                        unsigned color,float opacity,bool heavy=false,Align align=Align::Left){
        if(label.empty()||width<1)return;
        const auto weight=heavy?bold:Weight::Normal;
        // Full time windows fit as a unit, including across December/January.
        // Only secondary text is allowed to elide as the panel opens.
        const float natural=c.MeasureText(label,maxSize,weight);
        const float size=natural>width-1?std::max(9.f,(width-1)*maxSize/natural):maxSize;
        c.Text(FitWeightedText(c,label,width,size,weight),{x,y,width,h},size,color,opacity*alpha,weight,align);
    };
    const auto stamp=Date(std::max(state.fetched[0],state.fetched[1]));
    const bool failed=state.failed[0]||state.failed[1];
    const bool stale=failed||state.products[0].degraded||state.products[1].degraded;
    draw(en?L"Reset forecast":L"重置预告",19,30,en?114.f:88.f,26,15,white,1,true);
    const float buttonW=RefreshWidth(w),buttonX=w-16-buttonW;
    std::wstring badge=w<345?L"UTC+8":narrow||en?L"AIHOT · UTC+8":L"AIHOT · 北京时间";
    if(state.loading)badge+=en?L"  Updating…":L"  更新中…";
    else if(state.rateLimited)badge=en?L"Try again later":L"请求受限，稍后再试";
    else if(state.saveFailed)badge=en?L"Could not save interval":L"刷新间隔未能保存";
    else if(stale)badge+=(failed?(en?L"  Offline":L"  更新失败"):(en?L"  Delayed":L"  核验延迟"));
    else if(stamp.size()==16)badge+=L"  "+stamp.substr(narrow?11:5)+(en||narrow?L"":L" 更新");
    const float badgeLeft=en?134.f:104.f;
    const bool disabled=state.loading||state.rateLimited;
    draw(badge,badgeLeft,31,buttonX-badgeLeft-8,25,10.5f,
         state.loading?0x65e5c3:stale||state.saveFailed||state.rateLimited?0xffc680:0xb8bcc7,.95f,false,WidgetTextAlign::Right);
    const float hotRefresh=disabled?0.f:hover(RefreshHit);
    const float opacity=disabled?.42f:.88f+.12f*hotRefresh;
    c.Rounded({buttonX,30,buttonW,27},9,0xffffff,(.09f+.10f*hotRefresh)*alpha);
    const float cx=buttonX+(narrow?14.f:13.f),cy=43.5f;
    c.AnnularSector(cx,cy,4.6f,6.f,92,325,0xffffff,opacity*alpha);
    c.Line(cx+5,cy-2,cx+5,cy-6,0xffffff,opacity*alpha,1.4f);
    c.Line(cx+5,cy-2,cx+1,cy-2,0xffffff,opacity*alpha,1.4f);
    if(!narrow)draw(en?L"Refresh":L"刷新",buttonX+22,30,buttonW-26,27,en?10.f:11.f,0xffffff,opacity,true,WidgetTextAlign::Center);
    for(int i=0;i<2;++i){
        const auto& s=state.products[i];
        const float top=CardsTop+Pitch*i;
        const auto tint=i?0x9ebcffu:0x65e5c3u;
        const bool ready=state.fetched[i]>0;
        auto forecast=Describe(s,now,en);
        if(!ready){
            forecast={};
            forecast.headline=state.failed[i]?(en?L"Forecast unavailable":L"预告获取失败"):(en?L"Loading forecast…":L"正在获取预告…");
            forecast.state=state.failed[i]?(en?L"Offline":L"更新失败"):L"";
        }
        const bool pending=forecast.phase==Phase::Pending;
        const bool dated=forecast.phase==Phase::Planned||forecast.phase==Phase::Window;
        const float hot=hover(FirstRow+i);
        const bool hasEstimate=!forecast.estimate.empty();
        const float left=narrow?26.f:30.f;
        const float innerRight=w-left;
        const float span=innerRight-left;
        const float titleStart=left+40;
        const auto visibleColor=state.failed[i]||pending?amber:dated?tint:muted;
        c.Rounded({16,top,w-32,CardHeight},15,0xffffff,(.078f+.057f*hot)*alpha);
        if(dated)c.Rounded({16,top,w-32,CardHeight},15,tint,.04f*alpha);
        ProductGlyph(c,i,left,top+4,tint,alpha);
        std::wstring title=i?L"Antigravity":L"Codex";
        if(ready&&s.nextKind=="credit"&&forecast.phase!=Phase::Missing)title+=en?L" · Credits":L" · 发卡";
        const auto titleSize=narrow?12.5f:14.f;
        const auto titleSpan=std::min(c.MeasureText(title,titleSize,bold)+3,span*(narrow?.43f:.46f));
        draw(title,titleStart,top+8,titleSpan,24,titleSize,white,1,true);
        const auto rightEdge=innerRight-(narrow?0.f:14.f);
        if(!forecast.state.empty()){
            const float badgeW=std::min(rightEdge-titleStart-titleSpan-5,c.MeasureText(forecast.state,11,bold)+18);
            if(badgeW>14){
                c.Rounded({rightEdge-badgeW,top+9,badgeW,22},11,visibleColor,.115f*alpha);
                draw(forecast.state,rightEdge-badgeW+5,top+9,badgeW-10,22,11,visibleColor,1,true,middle);
            }
        }
        if(!narrow){
            c.Line(innerRight-5,top+17,innerRight-2,top+20,white,(.55f+.45f*hot)*alpha,1.2f);
            c.Line(innerRight-2,top+20,innerRight-5,top+23,white,(.55f+.45f*hot)*alpha,1.2f);
        }
        const float mainSize=narrow?15.5f:dated?18.5f:16.f;
        const bool hasLine=hasEstimate||pending||forecast.phase==Phase::Window;
        draw(forecast.headline,left,top+(hasLine?37.f:45.f),span,25,mainSize,
             dated?tint:pending?white:0xd5d8e0,1,true);
        if(hasEstimate){
            const auto hint=en?L"AIHOT estimate":L"AIHOT 推算";
            const float hintSize=narrow?10.f:11.f;
            const auto hintW=c.MeasureText(hint,hintSize,bold)+2;
            const auto all=c.MeasureText(forecast.estimate,hintSize,Weight::Normal)+hintW+8;
            if(narrow&&all>span){
                // Reserve the start and end of a cross-year estimate. A second
                // line is preferable to omitting the end date or source.
                draw(hint,left,top+61,span,12,9.5f,amber,.98f,true);
                draw(forecast.estimate,left,top+73,span,13,10.5f,amber,.98f);
            }else{
                draw(hint,left,top+62,hintW,19,hintSize,amber,.98f,true);
                draw(forecast.estimate,left+hintW+8,top+62,span-hintW-8,19,narrow?10.5f:12.f,amber,.98f);
            }
        }else if(pending||forecast.phase==Phase::Window){
            draw(pending?(en?L"Awaiting a new report":L"等待来源确认结果"):
                  (en?L"No confirmed reset yet":L"尚未确认实际重置时间"),left,top+62,span,19,11,muted,.9f);
        }
        c.Line(left,top+87,innerRight,top+87,0xffffff,.085f*alpha);
        if(ready){
            const std::wstring counter=(en?L"90d · ":narrow?L"90天 ":L"90 天自动重置 ")+std::to_wstring(s.count)+
                (en?L" resets":L" 次");
            const auto size=narrow?10.f:11.f;
            const float countW=std::min(span*.39f,c.MeasureText(counter,size,Weight::Normal)+2);
            const auto cache=Date(state.fetched[i]);
            const bool delayed=state.failed[i]||s.degraded;
            auto last=Last(s,en,narrow);
            if(delayed&&cache.size()==16)last+=(en?L"  ·  Saved ":L"  ·  缓存 ")+cache.substr(narrow?11:5);
            draw(last,left,top+89,span-countW-6,22,size,delayed?amber:muted,.94f);
            draw(counter,innerRight-countW,top+89,countW,22,size,muted,.94f,false,right);
        }else draw(en?L"View source on AIHOT":L"点按查看 AIHOT 来源",left,top+89,span,22,11,muted,.9f);
    }
    const float left=IntervalLeft(w),step=IntervalStep(w);
    draw(w<345?(en?L"Every":L"间隔"):(en?L"Refresh":L"刷新间隔"),20,IntervalTop,left-23,28,11,muted,1);
    c.Rounded({left,IntervalTop,w-18-left,28},9,white,.075f*alpha);
    for(int i=0;i<static_cast<int>(Intervals.size());++i){
        const int value=Intervals[i];
        const bool active=value==state.interval;
        const float x=left+i*step;
        if(active){
            const auto prior=std::find(Intervals.begin(),Intervals.end(),previousInterval);
            const float shift=prior==Intervals.end()?0.f:static_cast<float>((prior-Intervals.begin())-i)*step*(1-selection);
            c.Rounded({x+2+shift,IntervalTop+2,step-4,24},7,0xffffff,.21f*alpha);
        }else if(hover(FirstChoice+i)>0)c.Rounded({x+2,IntervalTop+2,step-4,24},7,0xffffff,.11f*hover(FirstChoice+i)*alpha);
        const bool compact=en||w<395;
        const auto label=std::to_wstring(value<60?value:value/60)+
            (value<60?(compact?L"m":L"分钟"):(compact?L"h":L"小时"));
        draw(label,x+1,IntervalTop,step-2,28,w<345?10.f:11.f,white,active?1.f:.70f,active,middle);
    }
}
inline void Draw(WidgetCanvas& c,float w,float alpha,const IslandHover& hover,bool en,int previousInterval,float selection){
    if(alpha<=.01f||w<265)return;
    DrawSnapshot(c,w,alpha,hover,en,Read(),static_cast<std::int64_t>(std::time(nullptr)),previousInterval,selection);
}
} // namespace lume::platform::windows::radar

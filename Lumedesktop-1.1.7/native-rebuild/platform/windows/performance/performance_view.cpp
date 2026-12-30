#include "platform/windows/performance/performance_view.h"
#include <algorithm>
#include <cmath>
#include <iomanip>
#include <sstream>
namespace lume::platform::windows {
namespace {
std::wstring Fixed(double value,unsigned digits){
    std::wostringstream out;out.imbue(std::locale::classic());out<<std::fixed<<std::setprecision(digits)<<value;return out.str();
}
}
std::wstring PerformancePercent(std::optional<double> value){
    return value&&std::isfinite(*value)?std::to_wstring(static_cast<int>(std::round(std::clamp(*value,0.,100.))))+L"%":L"--";
}
std::wstring PerformanceSpeed(std::optional<double> value){
    if(!value||!std::isfinite(*value))return L"--";
    auto amount=std::max(0.,*value);unsigned unit=0;
    while(amount>=1024&&unit<3){amount/=1024;++unit;}
    const wchar_t* units[]={L"B/s",L"KB/s",L"MB/s",L"GB/s"};
    return Fixed(amount,amount<10&&unit?1:0)+L" "+units[unit];
}
std::wstring PerformanceMemory(const performance::Snapshot& s){
    if(!s.totalMemory)return L"--";
    constexpr double gib=1024.*1024*1024;
    return Fixed(s.usedMemory/gib,1)+L" / "+Fixed(s.totalMemory/gib,1)+L" GB";
}
namespace {
// Three ring gauges (CPU, memory, GPU) with the network rates on a line below.
// Laid out on the 400x190 strip and enlarged, centred, on a bigger window.
void DrawGauges(WidgetCanvas& c,float width,float height,const performance::Snapshot& s,const PerformanceLook& look,float alpha){
    const float k=std::clamp(std::min(width/320,height/152),.45f,3.f);
    const float left=(width-320*k)/2,top=(height-152*k)/2;
    const auto rgb=static_cast<std::uint32_t>(look.color);
    const float ink=alpha*static_cast<float>(look.alpha)/255;
    const float radius=36*k,stroke=5*k,inner=radius-stroke,middle=radius-stroke/2;
    const auto gauge=[&](int index,const wchar_t* label,std::optional<double> value,const std::wstring& caption){
        const float cx=left+(58+index*102)*k,cy=top+56*k;
        // The ring opens at the bottom: from half past seven round to half past four.
        constexpr float start=225,sweep=270,pi=3.14159265358979323846f;
        const auto cap=[&](float degrees,float opacity){
            const float angle=degrees*pi/180;
            c.Ellipse({cx+std::sin(angle)*middle-stroke/2,cy-std::cos(angle)*middle-stroke/2,stroke,stroke},rgb,opacity);
        };
        c.AnnularSector(cx,cy,inner,radius,start,sweep,rgb,.18f*ink);
        const bool valid=value&&std::isfinite(*value);
        const float part=valid?static_cast<float>(std::clamp(*value,0.,100.))/100:0;
        if(part>.004f){
            c.AnnularSector(cx,cy,inner,radius,start,sweep*part,rgb,ink);
            cap(start,ink);cap(start+sweep*part,ink);
        }
        c.Text(PerformancePercent(value),{cx-radius,cy-13*k,2*radius,22*k},17*k,0xffffff,alpha,true,WidgetTextAlign::Center);
        c.Text(label,{cx-radius,cy+9*k,2*radius,13*k},9.5f*k,0xffffff,.86f*alpha,true,WidgetTextAlign::Center);
        if(!caption.empty())c.Text(caption,{cx-50*k,cy+radius+3*k,100*k,13*k},9*k,0xffffff,.62f*alpha,false,WidgetTextAlign::Center);
    };
    gauge(0,L"CPU",s.cpu,L"");
    gauge(1,L"内存",s.memory,PerformanceMemory(s));
    gauge(2,L"GPU",s.gpu,L"");
    c.Text(L"↓ "+PerformanceSpeed(s.download)+L"    ↑ "+PerformanceSpeed(s.upload),{left+16*k,top+125*k,288*k,15*k},10.5f*k,0xffffff,.82f*alpha,
        false,WidgetTextAlign::Center);
}
// Style 3 uses a single shared sample. Divide the existing surface in two so
// previously positioned widgets keep their size, even in a 152 DIP square.
void DrawRings(WidgetCanvas& c,float width,float height,const performance::Snapshot& s,const PerformanceLook& look,float alpha){
    const float k=std::clamp(std::min(width,height)/152,.5f,4.f);
    const float mid=width/2,side=std::min(mid,142.f*k);
    const float top=(height-152*k)/2;
    const auto rgb=static_cast<std::uint32_t>(look.color);
    const float ink=alpha*static_cast<float>(look.alpha)/255;
    const float cx=mid-side/2+2*k,cy=top+46*k;
    const float radius=std::min(36.f*k,side/2-9.f*k),stroke=radius*(6.5f/38.f);
    c.Line(mid,top+18*k,mid,top+134*k,rgb,.18f*ink,std::max(1.f,.75f*k));
    constexpr float pi=3.14159265358979323846f;
    const auto ring=[&](int index,std::optional<double> value){
        const float outer=radius*(1-.25f*index),inner=outer-stroke,middle=outer-stroke/2;
        c.AnnularSector(cx,cy,inner,outer,0,360,rgb,.16f*ink);
        if(!value||!std::isfinite(*value))return;
        const float part=static_cast<float>(std::clamp(*value,0.,100.))/100;
        if(part<=.004f)return;
        const auto cap=[&](float degrees){
            const float angle=degrees*pi/180;
            c.Ellipse({cx+std::sin(angle)*middle-stroke/2,cy-std::cos(angle)*middle-stroke/2,stroke,stroke},rgb,ink);
        };
        c.AnnularSector(cx,cy,inner,outer,0,360*part,rgb,ink);
        if(part<.996f){cap(0);cap(360*part);}
    };
    const auto row=[&](int index,const wchar_t* label,std::optional<double> value){
        const float y=top+(88+index*16.f)*k;
        const float number=11.5f*k,name=9.5f*k;
        c.Text(PerformancePercent(value),{cx-32*k,y,33*k,16*k},number,rgb,ink,true,WidgetTextAlign::Right);
        c.Text(label,{cx+6*k,y+.5f*k,25*k,15*k},name,rgb,.82f*ink,WidgetTextWeight::Medium);
    };
    ring(0,s.cpu);ring(1,s.memory);ring(2,s.gpu);
    row(0,L"CPU",s.cpu);row(1,L"内存",s.memory);row(2,L"GPU",s.gpu);

    // A separate direction label keeps the value legible when units change.
    // For squares, stack units; wider windows have room for a single baseline.
    const auto speed=[&](bool down,std::optional<double> bytes){
        const float center=mid+side/2-2*k;
        const float usable=side-18*k;
        const bool wide=side>=102*k;
        const float y=top+(down?17.f:83.f)*k+(wide?5*k:0);
        const auto label=down?L"下载":L"上传";
        const float labelSize=10.f*k;
        const float labelWidth=c.MeasureText(label,labelSize,WidgetTextWeight::Medium);
        const float iconWidth=12*k;
        const float x=center-(labelWidth+iconWidth+3*k)/2;
        const float dir=down?1.f:-1.f;
        const float ax=x+6*k,ay=y+7*k,pen=1.25f*k;
        c.Line(ax,ay-dir*5*k,ax,ay+dir*2*k,rgb,.96f*ink,pen);
        for(float sign:{-1.f,1.f}){
            c.Line(ax+sign*3*k,ay-dir*.8f*k,ax,ay+dir*2.5f*k,rgb,.96f*ink,pen);
        }
        c.Rounded({ax-4*k,ay+dir*5*k-pen/2,8*k,pen},pen/2,rgb,.92f*ink);
        c.Text(label,{x+iconWidth+3*k,y,labelWidth+2*k,14*k},labelSize,rgb,.86f*ink,WidgetTextWeight::Medium);
        const auto rate=PerformanceSpeed(bytes);
        const auto space=rate.find(L' ');
        auto digits=rate.substr(0,space);
        if(digits.size()>5)digits=L"9999+";
        const auto unit=space==rate.npos?std::wstring{}:rate.substr(space+1);
        const float unitSize=10*k,unitWidth=c.MeasureText(unit,unitSize);
        const float suffix=wide&&!unit.empty()?unitWidth+4*k:0.f;
        float size=(wide?18.f:17.f)*k;
        const float measured=c.MeasureText(digits,size,true);
        if(measured>usable-suffix&&measured>0)size*=(usable-suffix)/measured;
        if(wide){
            const float length=c.MeasureText(digits,size,true);
            const float start=center-(length+suffix)/2;
            c.Text(digits,{start,y+15*k,length+2*k,24*k},size,rgb,ink,true);
            c.Text(unit,{start+length+4*k,y+21*k,unitWidth+2*k,17*k},unitSize,rgb,.74f*ink);
        }else{
            c.Text(digits,{center-usable/2,y+14*k,usable,22*k},size,rgb,ink,true,WidgetTextAlign::Center);
            c.Text(unit,{center-usable/2,y+35*k,usable,15*k},unitSize,rgb,.74f*ink,false,WidgetTextAlign::Center);
        }
    };
    speed(true,s.download);speed(false,s.upload);
}
}
void DrawPerformance(WidgetCanvas& c,float width,float height,const std::optional<performance::Snapshot>& snapshot,bool failed,float alpha,
                     const PerformanceLook& look){
    if(alpha<=.01f)return;
    const auto s=snapshot.value_or(performance::Snapshot{});
    if(look.style==2){DrawGauges(c,width,height,s,look,alpha);return;}
    if(look.style==3){DrawRings(c,width,height,s,look,alpha);return;}
    if(height<196){
        // The 400x190 strip every rectangular widget starts with: the same four
        // readings in two rows, each a label, its value, a meter and a caption.
        const float pad=18,gap=22,column=(width-2*pad-gap)/2,top=13,title=18,rowGap=8;
        const float first=top+title+7,row=(height-first-12-rowGap)/2;
        c.Text(L"性能",{pad,top,column,title},12,0xffffff,alpha,true);
        c.Text(failed?L"暂不可用":snapshot?L"实时":L"采样中",{width-pad-84,top,84,title},10,0xffffff,.64f*alpha,false,WidgetTextAlign::Right);
        const float statusWidth=failed?40.f:snapshot?20.f:30.f;
        c.Rounded({width-pad-statusWidth-9,top+7,4,4},2,failed?0xffb875:0x79e6b3,alpha);
        const auto metric=[&](const wchar_t* label,std::optional<double> value,const std::wstring& detail,float x,float y,std::uint32_t color){
            y+=std::max(0.f,(row-42)/2);
            c.Text(label,{x,y+4,column,15},11,0xffffff,.82f*alpha);
            c.Text(PerformancePercent(value),{x,y,column,20},17,0xffffff,alpha,true,WidgetTextAlign::Right);
            const bool valid=value&&std::isfinite(*value);
            c.Rounded({x,y+24,column,4},2,0xffffff,(valid?.16f:.064f)*alpha);
            if(valid)c.Rounded({x,y+24,column*static_cast<float>(std::clamp(*value,0.,100.))/100,4},2,color,alpha);
            c.Text(detail,{x,y+31,column,11},9,0xffffff,.65f*alpha);
        };
        const float x2=pad+column+gap,y2=first+row+rowGap;
        metric(L"CPU",s.cpu,L"处理器使用率",pad,first,0x58b3ff);
        metric(L"GPU",s.gpu,L"显卡使用率",x2,first,0xffb488);
        metric(L"内存",s.memory,PerformanceMemory(s),pad,y2,0x79e6b3);
        const float networkY=y2+std::max(0.f,(row-42)/2);
        constexpr auto weight=static_cast<WidgetTextWeight>(550);
        c.Text(L"网络",{x2,networkY,column,14},11,0xffffff,.82f*alpha);
        c.Text(L"↓",{x2,networkY+15,column,13},10,0x8bcaff,alpha);
        c.Text(PerformanceSpeed(s.download),{x2+12,networkY+15,column-12,13},11,0xffffff,alpha,weight,WidgetTextAlign::Right);
        c.Text(L"↑",{x2,networkY+29,column,13},10,0x9be5cb,alpha);
        c.Text(PerformanceSpeed(s.upload),{x2+12,networkY+29,column-12,13},11,0xffffff,alpha,weight,WidgetTextAlign::Right);
        return;
    }
    // The original #widget keeps its 1 DIP transparent border in native-glass mode.
    const float gap=30,column=(width-42-gap)/2,row=(height-38-20-16-16)/2;
    c.Text(L"性能",{21,19,column,20},13,0xffffff,alpha,true);
    c.Text(failed?L"暂不可用":snapshot?L"实时":L"采样中",{width-105,19,84,20},10,0xffffff,.64f*alpha,false,WidgetTextAlign::Right);
    const float statusWidth=failed?40.f:snapshot?20.f:30.f;
    c.Rounded({width-21-statusWidth-9,27,4,4},2,failed?0xffb875:0x79e6b3,alpha);
    const auto metric=[&](const wchar_t* label,std::optional<double> value,const std::wstring& detail,float x,float y,std::uint32_t color){
        // CSS content: 23.1px label, 7px gap, 4px meter, 7px gap, 12px detail.
        y+=std::max(0.f,(row-53.1f)/2);
        // CSS baseline alignment places the small label below the large percentage.
        c.Text(label,{x,y+6.1f,column,16},12,0xffffff,.82f*alpha);
        c.Text(PerformancePercent(value),{x,y,column,23.1f},21,0xffffff,alpha,true,WidgetTextAlign::Right);
        const bool valid=value&&std::isfinite(*value);
        c.Rounded({x,y+30.1f,column,4},2,0xffffff,(valid?.16f:.064f)*alpha);
        if(valid)c.Rounded({x,y+30.1f,column*static_cast<float>(std::clamp(*value,0.,100.))/100,4},2,color,alpha);
        c.Text(detail,{x,y+41.1f,column,12},10,0xffffff,.65f*alpha);
    };
    const float x2=21+column+gap,y2=55+row+16;
    metric(L"CPU",s.cpu,L"处理器使用率",21,55,0x58b3ff);
    metric(L"GPU",s.gpu,L"显卡使用率",x2,55,0xffb488);
    metric(L"内存",s.memory,PerformanceMemory(s),21,y2,0x79e6b3);
    const float networkY=y2+std::max(0.f,(row-55.8f)/2);
    constexpr auto rateWeight=static_cast<WidgetTextWeight>(550);
    c.Text(L"网络",{x2,networkY,column,16},12,0xffffff,.82f*alpha);
    c.Text(L"↓",{x2,networkY+22,column,14.4f},11,0x8bcaff,alpha);
    c.Text(PerformanceSpeed(s.download),{x2+12,networkY+22,column-12,14.4f},12,0xffffff,alpha,rateWeight,WidgetTextAlign::Right);
    c.Text(L"↑",{x2,networkY+41.4f,column,14.4f},11,0x9be5cb,alpha);
    c.Text(PerformanceSpeed(s.upload),{x2+12,networkY+41.4f,column-12,14.4f},12,0xffffff,alpha,rateWeight,WidgetTextAlign::Right);
}
}

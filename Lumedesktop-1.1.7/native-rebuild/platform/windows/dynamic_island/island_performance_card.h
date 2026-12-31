#pragma once
#include "platform/windows/dynamic_island/compact_widgets.h"
#include "platform/windows/dynamic_island/island_batteries.h"
#include "platform/windows/widget_ui/text_fit.h"
#include <algorithm>
#include <cmath>

namespace lume::platform::windows {
inline void DrawIslandAccessoryGlyph(WidgetCanvas& c,IslandBattery::Kind kind,float cx,float cy,float s,float alpha){
    const auto stroke=[&](float x1,float y1,float x2,float y2,float thick=1.6f){
        c.Line(cx+x1*s,cy+y1*s,cx+x2*s,cy+y2*s,0xffffff,alpha,thick*s);
    };
    if(kind==IslandBattery::Kind::Mouse){
        c.AnnularSector(cx,cy-3*s,5.8f*s,7.3f*s,270,180,0xffffff,alpha);
        c.AnnularSector(cx,cy+3*s,5.8f*s,7.3f*s,90,180,0xffffff,alpha);
        stroke(-6.55f,-3,-6.55f,3);stroke(6.55f,-3,6.55f,3);stroke(0,-6,0,-2,2);
    }else if(kind==IslandBattery::Kind::Keyboard){
        stroke(-11,-7,11,-7);stroke(11,-7,11,7);stroke(-11,7,11,7);stroke(-11,-7,-11,7);
        for(int i=-2;i<=2;++i)for(int j=0;j<2;++j)
            c.Rounded({cx+(3.7f*static_cast<float>(i)-.9f)*s,cy+(3.25f*static_cast<float>(j)-4.5f)*s,1.8f*s,1.8f*s},
                      .4f*s,0xffffff,alpha);
        stroke(-5,3.5f,5,3.5f);
    }else{
        stroke(-5,-5,5,5,2);stroke(5,5,0,10,2);stroke(0,10,0,-10,2);stroke(0,-10,5,-5,2);stroke(5,-5,-5,5,2);
    }
}

// Draws only supplied readings. Unknown counters remain unknown; the caller
// owns the existing shared performance sampler and accessory snapshot.
inline void DrawIslandPerformanceCard(WidgetCanvas& canvas,WidgetRect card,
    const std::optional<performance::Snapshot>& snapshot,const IslandBatteries& batteries,bool english,float alpha=1.f) {
    if(alpha<=.01f||card.width<=0||card.height<=0)return;
    const auto reading=[](std::optional<double> value)->std::optional<double>{
        if(!value||!std::isfinite(*value))return std::nullopt;
        return std::clamp(*value,0.,100.);
    };
    const std::optional<double> values[]{reading(snapshot?snapshot->cpu:std::nullopt),
        reading(snapshot?snapshot->gpu:std::nullopt),reading(snapshot?snapshot->memory:std::nullopt)};
    const wchar_t* labels[]{L"CPU",L"GPU",L"MEM"};
    const std::uint32_t colors[]{0x36b9ef,0xd46df5,0xffb66e};
    const float scale=std::min({1.f,card.width/276.f,card.height/144.f});
    const float groupWidth=276*scale,left=card.x+(card.width-groupWidth)/2;
    const float groupHeight=144.f*scale;
    const float top=card.y+(card.height-groupHeight)/2;
    canvas.PushClip(card);
    const auto ring=[&](float cx,float cy,std::optional<double> percent,std::uint32_t color,bool charging=false){
        canvas.AnnularSector(cx,cy,16.5f*scale,23*scale,0,360,0xffffff,.12f*alpha);
        if(percent&&*percent>0){
            const float sweep=static_cast<float>(*percent)*3.6f;
            canvas.AnnularSector(cx,cy,16.5f*scale,23*scale,0,sweep,color,alpha);
            if(sweep<360){
                const float angle=sweep*3.14159265358979323846f/180.f;
                const float endX=cx+std::sin(angle)*19.75f*scale,endY=cy-std::cos(angle)*19.75f*scale;
                canvas.Ellipse({cx-3.25f*scale,cy-23*scale,6.5f*scale,6.5f*scale},color,alpha);
                canvas.Ellipse({endX-3.25f*scale,endY-3.25f*scale,6.5f*scale,6.5f*scale},color,alpha);
            }
        }
        if(charging){
            const float bx=cx+(percent?31.f:0.f)*scale;
            const float s=(percent?1.f:1.45f)*scale;
            canvas.Polygon({bx+1*s,cy-6*s,bx-4*s,cy+s,bx-s,cy+s,bx-2*s,cy+6*s,
                            bx+4*s,cy-s,bx+s,cy-s},0x6fe3b0,alpha);
            if(!percent)return;
        }
        const auto value=percent?std::to_wstring(static_cast<unsigned>(std::lround(*percent)))+L"%":L"—";
        canvas.Text(value,{cx-25*scale,cy-16*scale,50*scale,32*scale},(value.size()==4?10.5f:13.f)*scale,0xffffff,alpha,
            WidgetTextWeight::Bold,WidgetTextAlign::Center);
    };
    for(unsigned index=0;index<3;++index){
        const float cx=left+(45+93*static_cast<float>(index))*scale,cy=top+39*scale;
        canvas.Text(labels[index],{cx-37*scale,top,74*scale,14*scale},10.5f*scale,0xffffff,.62f*alpha,
            WidgetTextWeight::Semibold,WidgetTextAlign::Center);
        ring(cx,cy,values[index],colors[index]);
    }
    const float mid=top+107*scale;
    canvas.Rounded({left,top+71*scale,groupWidth,72*scale},12*scale,0xffffff,.065f*alpha);
    const auto rows=std::min<std::size_t>(3,batteries.devices.size());
    if(!rows){
        const auto status=batteries.pending?(english?L"Checking batteries…":L"正在读取外设电量…"):
            (english?L"No accessory battery data":L"暂无外设电量");
        const float width=canvas.MeasureText(status,12*scale,WidgetTextWeight::Medium);
        const float x=left+(groupWidth-width-24*scale)/2;
        DrawIslandAccessoryGlyph(canvas,IslandBattery::Kind::Bluetooth,x+7*scale,mid,.85f*scale,.55f*alpha);
        canvas.Text(status,{x+24*scale,mid-12*scale,width+2*scale,24*scale},12*scale,0xffffff,.62f*alpha,WidgetTextWeight::Medium);
    }
    // Mirror the upper meters; leave enough room below each for the device
    // glyph and a single-line name, even when three accessories are present.
    constexpr std::uint32_t palette[]{0x60e3b1,0xff7996,0x9993ff,0x5ddcdf,0xf6d46e};
    bool used[3]{};
    std::size_t extra=3;
    constexpr auto weight=WidgetTextWeight::Medium;
    const float width=(rows==1?228.f:rows==2?115.f:70.f)*scale;
    float size=10.5f*scale;
    for(std::size_t i=0;i<rows;++i){
        if(canvas.MeasureText(batteries.devices[i].name,size,weight)>width){
            size=9.5f*scale;
            break;
        }
    }
    for(std::size_t i=0;i<rows;++i){
        const auto& device=batteries.devices[i];
        const float gap=rows==2?138.f:93.f;
        const float cx=left+(138+(static_cast<float>(i)-.5f*static_cast<float>(rows-1))*gap)*scale;
        const auto kind=static_cast<std::size_t>(device.kind);
        const auto color=palette[used[kind]?extra++:kind];
        used[kind]=true;
        const bool known=device.percent>=0&&device.percent<=100;
        ring(cx,top+99*scale,known?std::optional<double>(device.percent):std::nullopt,color,device.charging);
        // Omit the product family only when all three columns are occupied.
        const auto& name=device.name;
        const auto label=FitWeightedText(canvas,rows==3&&name==L"VGN DragonFly F2 Ultra+"?
            L"VGN F2 Ultra+":name,width,size,weight);
        const float nameWidth=canvas.MeasureText(label,size,weight);
        const float x=cx-(nameWidth+17*scale)/2;
        DrawIslandAccessoryGlyph(canvas,device.kind,x+6.5f*scale,top+132*scale,.56f*scale,.82f*alpha);
        canvas.Text(label,{x+17*scale,top+123*scale,nameWidth+scale,18*scale},size,0xffffff,.91f*alpha,weight);
    }
    canvas.PopClip();
}
}

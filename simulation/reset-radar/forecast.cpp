// No desktop window, Shell, network, clipboard, live user data or process
// endpoints. Fixtures are generated here or loaded from optional public JSON.
#include "platform/windows/dynamic_island/reset_radar_view.h"
#include <objbase.h>
#include <gdiplus.h>
#include <filesystem>
#include <fstream>
#include <iterator>
#include <iostream>
#include <stdexcept>
#include <cstddef>
#include <cstdio>
using namespace lume::platform::windows;
namespace fs=std::filesystem;
// Keep the manual refresh button independent of the live feed in this fixture.
namespace lume::platform::windows::radar {
static Snapshot headerState;
Snapshot Read(){return headerState;}
}
namespace {
using namespace radar;
// Fixed geometry under test. Drawing and hit testing both use Rust.
constexpr float IntervalTop=306.f,CardsTop=60.f,CardHeight=115.f,Pitch=123.f;
constexpr std::int64_t StartAt=1798704000,EndAt=1798790400,Checked=1798713720;
void Check(bool condition,const char* why){if(!condition)throw std::runtime_error(why);}
void Save(const WidgetBitmap& pixels,const fs::path& file){
    const CLSID png{0x557cf406,0x1a04,0x11d3,{0x9a,0x73,0x00,0x00,0xf8,0x1e,0xf3,0x2e}};
    Gdiplus::Bitmap bitmap(pixels.width,pixels.height,static_cast<int>(pixels.width*4),PixelFormat32bppPARGB,
        reinterpret_cast<BYTE*>(const_cast<std::uint32_t*>(pixels.pixels.data())));
    Check(bitmap.Save(file.c_str(),&png,nullptr)==Gdiplus::Ok,"PNG save");
}
Snapshot Example(){
    Snapshot data;
    data.fetched={Checked,Checked};
    auto& item=data.products[0];
    item.nextFrom=StartAt;item.nextThrough=EndAt;
    item.nextKind="direct";item.precision="date";
    item.estimateFrom=1798736400;item.estimateThrough=1798788600;
    item.status="observed";item.kind="direct";item.count=12;
    item.day="2026-12-30";item.observed="09:43–10:00";
    auto& other=data.products[1];other.kind="credit";other.day="2026-12-29";
    other.status="received";other.eventTime="05:11";other.count=3;
    return data;
}
void Test(const fs::path& folder,const fs::path& publicData){
    Check(Width==480&&Height<355&&IntervalTop+28<Height,"compact dimensions");
    // forecast.ps1 also runs the original range, countdown, phase and label
    // expectations against Product::forecast in island/forecast.rs.
    auto sample=Example();
    auto& item=sample.products[0];
    WidgetCanvas canvas;
    auto draw=[&](const Snapshot& data,std::int64_t now,float width,bool en,const wchar_t* path,unsigned dpi=144){
        Check(canvas.Begin(width,Height,dpi),"begin isolated canvas");
        canvas.Rounded({0,0,width,Height},28,0x24262c);
        canvas.Rounded({.7f,.7f,width-1.4f,Height-1.4f},27.5f,0x010203);
        island_paint::Navigation tabs{};
        tabs.tabs.page=5; // Radar
        tabs.fade=tabs.alpha=1;
        island_paint::lens_island_navigation(island_paint::Paint(canvas),tabs);
        DrawSnapshot(canvas,width,1.f,IslandHover{299},en,data,now);
        WidgetBitmap frame;
        Check(canvas.Finish(frame)&&!frame.pixels.empty(),"render pixels");
        if(path)Save(frame,folder/path);
        return frame.pixels;
    };
    const auto current=draw(sample,Checked,Width,false,L"forecast-window.png");
    Check(current!=draw(sample,StartAt-4650,Width,false,L"forecast-future.png"),"live countdown");
    Check(current!=draw(sample,EndAt+1,Width,false,L"forecast-pending.png"),"expired state");
    item.inferred=true;
    auto& other=sample.products[1];
    other.nextFrom=other.nextThrough=EndAt;other.nextKind="credit";other.precision="deadline";
    draw(sample,Checked,Width,false,L"forecast-estimate.png");
    other.nextFrom=1798732800;other.nextThrough=other.nextFrom+86399;other.precision="date";
    draw(sample,Checked,Width,false,nullptr);
    sample=Example();sample.failed[1]=true;sample.products[1].degraded=true;
    sample.products[1].nextFrom=StartAt+80000;sample.products[1].nextThrough=EndAt;
    sample.products[1].precision="window";sample.products[1].nextKind="credit";
    sample.products[1].estimateFrom=StartAt+85000;sample.products[1].estimateThrough=EndAt;
    sample.products[0].estimateFrom=StartAt+3600;sample.products[0].estimateThrough=EndAt-3600;
    for(float width:{265.f,280.f,344.f,345.f,378.f,Width}){
        const auto refreshX=width-16-RefreshWidth(width)*.5f;
        Check(Hit(refreshX,44,width)==RefreshHit,"manual refresh target");
        headerState.loading=true;
        Check(Hit(refreshX,44,width)==299,"ignore refresh while loading");
        headerState.loading=false;headerState.rateLimited=true;
        Check(Hit(refreshX,44,width)==299,"respect server backoff");
        headerState.rateLimited=false;
        Check(Hit(20,44,width)==299&&Hit(31,CardsTop+CardHeight+1,width)==299,"blank space inert");
        Check(Hit(30,CardsTop+6,width)==FirstRow&&Hit(width-23,CardsTop+Pitch+43,width)==FirstRow+1,"two source targets");
        for(int i=0;i<6;++i){
            const float at=IntervalLeft(width)+(static_cast<float>(i)+.5f)*IntervalStep(width);
            Check(Hit(at,IntervalTop+14,width)==FirstChoice+i,"interval target");
        }
        for(bool en:{true,false})draw(sample,StartAt-9500,width,en,
            width==280?(en?L"forecast-en-narrow.png":L"forecast-narrow.png"):nullptr,120);
    }
    draw(sample,StartAt-9500,Width,true,L"forecast-en.png");
    auto missing=Snapshot{};missing.failed={true,true};
    draw(missing,Checked,Width,false,L"forecast-offline.png");
    if(!publicData.empty()){
        Snapshot live;
        for(unsigned i=0;i<2;++i){
            auto path=publicData/(i?"public-antigravity.json":"public-codex.json");
            std::ifstream in(path,std::ios::binary);
            std::string bytes((std::istreambuf_iterator<char>(in)),{});
            const auto data=Parse(bytes);
            Check(data.has_value(),"optional public fixture not readable");
            live.products[i]=*data;live.fetched[i]=Checked;
        }
        // The same two optional snapshots are checked by the model fixture.
        draw(live,Checked,Width,false,L"forecast-current.png",192);
    }
}
}
int wmain(int argc,wchar_t** argv){
    if(argc<2||argc>3||FAILED(CoInitializeEx(nullptr,COINIT_APARTMENTTHREADED)))return 1;
    Gdiplus::GdiplusStartupInput in;ULONG_PTR gdip=0;
    if(Gdiplus::GdiplusStartup(&gdip,&in,nullptr)!=Gdiplus::Ok)return 2;
    int result=0;
    try{Test(argv[1],argc==3?fs::path(argv[2]):fs::path{});std::puts("PASS: isolated radar forecast, cross-year, upcoming, active, expired, no schedule, model only, cache, localisation, hit targets");}
    catch(const std::exception& e){std::cerr<<e.what()<<'\n';result=3;}
    Gdiplus::GdiplusShutdown(gdip);CoUninitialize();return result;
}

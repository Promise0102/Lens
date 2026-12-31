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
using namespace schedule_view;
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
    Check(Range(StartAt,EndAt)==L"2026/12/31 16:00 – 2027/01/01 16:00","Beijing year transition");
    Check(Range(1798736400,1798788600)==L"2027/01/01 01:00 – 15:30","same date short form");
    Check(Range(EndAt,StartAt).empty()&&Date(-1).empty(),"invalid date bounds");
    auto sample=Example();
    auto& item=sample.products[0];
    Check(Describe(item,StartAt-59,false).state==L"距窗口开启 不足 1 分钟","sub-minute label");
    Check(Describe(item,StartAt-5400,true).state==L"Opens in 1h 30m","countdown in English");
    Check(Describe(item,StartAt,false).phase==Phase::Window,"start included");
    Check(Describe(item,EndAt,false).phase==Phase::Pending&&Describe(item,EndAt,false).estimate.empty(),"ended, no inferred success");
    Check(Describe(sample.products[1],Checked,false).phase==Phase::Missing,"no automatic expectation");
    Check(Last(sample.products[1],false,false).find(L"05:11")!=std::wstring::npos,"credit time");
    WidgetCanvas canvas;
    auto draw=[&](const Snapshot& data,std::int64_t now,float width,bool en,const wchar_t* path,unsigned dpi=144){
        Check(canvas.Begin(width,Height,dpi),"begin isolated canvas");
        canvas.Rounded({0,0,width,Height},28,0x24262c);
        canvas.Rounded({.7f,.7f,width-1.4f,Height-1.4f},27.5f,0x010203);
        Icon(canvas,25,15,1,true);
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
    auto est=Describe(item,Checked,false);
    Check(est.phase==Phase::Untimed&&est.headline.find(L"16:00")==std::wstring::npos&&!est.estimate.empty(),"estimate never starts countdown");
    auto& other=sample.products[1];
    other.nextFrom=other.nextThrough=EndAt;other.nextKind="credit";other.precision="deadline";
    Check(Describe(other,Checked,true).headline==L"By 2027/01/01 16:00","deadline");
    draw(sample,Checked,Width,false,L"forecast-estimate.png");
    other.nextFrom=1798732800;other.nextThrough=other.nextFrom+86399;other.precision="date";
    Check(Describe(other,Checked,false).headline==L"2027/01/01","single date must not invent midnight");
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
        const auto f=Describe(live.products[0],Checked,false);
        Check(f.phase==Phase::Window&&f.headline==Range(StartAt,EndAt)&&!f.estimate.empty(),"real cross-year source");
        Check(Describe(live.products[1],Checked,false).phase==Phase::Missing,"real historical source");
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

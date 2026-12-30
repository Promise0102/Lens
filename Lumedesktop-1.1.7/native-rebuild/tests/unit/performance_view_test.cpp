#include "platform/windows/performance/performance_view.h"
#include <windows.h>
#include <objbase.h>
#include <gdiplus.h>
#include <filesystem>
#include <utility>
#pragma comment(lib,"gdiplus")
#include <limits>
#include <cstdlib>
#include <iostream>
using namespace lume::platform::windows;
void Expect(bool ok,const char* message){if(!ok){std::cerr<<message<<'\n';std::exit(1);}}
namespace {
using Sample=lume::performance::Snapshot;
WidgetBitmap Paint(int width,int height,unsigned dpi,const Sample& sample,bool preview=false){
    WidgetCanvas canvas;WidgetBitmap out;
    const float w=static_cast<float>(width),h=static_cast<float>(height);
    Expect(canvas.Begin(w,h,dpi),"begin ring canvas");
    if(preview){
        canvas.Rounded({0,0,w,h},22,0x777f89);
        canvas.Rounded({1,1,w-2,h-2},21,0x12151c);
    }
    DrawPerformance(canvas,w,h,sample,false,1.f,PerformanceLook{3});
    Expect(canvas.Finish(out),"finish ring canvas");
    return out;
}
void Save(const WidgetBitmap& pixels,const std::filesystem::path& file){
    const CLSID png={0x557cf406,0x1a04,0x11d3,{0x9a,0x73,0x00,0x00,0xf8,0x1e,0xf3,0x2e}};
    Gdiplus::Bitmap bitmap(pixels.width,pixels.height,4*static_cast<INT>(pixels.width),PixelFormat32bppPARGB,
        reinterpret_cast<BYTE*>(const_cast<std::uint32_t*>(pixels.pixels.data())));
    Expect(bitmap.Save(file.c_str(),&png,nullptr)==Gdiplus::Ok,"write simulated performance preview");
}
void VerifyRings(const std::filesystem::path& captures){
    const Sample live{25.,52.,17.,8.4*1024*1024,386.*1024};
    Sample upload=live,download=live,hardware=live;
    upload.upload=1023.*1024*1024*1024;
    download.download=0.;
    hardware.cpu=100.;hardware.memory=100.;hardware.gpu=100.;
    for(auto size:{std::pair{152,152},std::pair{190,190},std::pair{280,190},std::pair{400,190},std::pair{152,340},
                   std::pair{720,152},std::pair{205,152},std::pair{720,720}}){
        const auto [w,h]=size;
        for(auto dpi:{96u,144u,192u}){
            const auto base=Paint(w,h,dpi,live);
            const auto check=[&](const Sample& change,int location){
                const auto now=Paint(w,h,dpi,change);
                unsigned delta=0;
                for(unsigned y=0;y<base.height;++y)for(unsigned x=0;x<base.width;++x){
                    const auto at=static_cast<std::size_t>(y)*base.width+x;
                    if(x<3||y<3||x+3>=base.width||y+3>=base.height)
                        Expect(!(now.pixels[at]>>24),"transparent padding around both columns");
                    if(now.pixels[at]==base.pixels[at])continue;
                    ++delta;
                    const auto actual=x<base.width/2?0:y<base.height/2?1:2;
                    Expect(actual==location,"independent metrics cannot overlap another region");
                }
                Expect(delta>12,"changing a metric repaints its column");
            };
            check(hardware,0);check(download,1);check(upload,2);
        }
    }
    if(!captures.empty()){
        ULONG_PTR token=0;Gdiplus::GdiplusStartupInput input;
        Expect(Gdiplus::GdiplusStartup(&token,&input,nullptr)==Gdiplus::Ok,"start PNG encoder");
        Save(Paint(190,190,96,live,true),captures/L"performance.png");
        Save(Paint(190,190,192,live,true),captures/L"performance-2x.png");
        Save(Paint(152,152,96,hardware,true),captures/L"performance-min.png");
        Save(Paint(300,190,144,live,true),captures/L"performance-wide.png");
        Gdiplus::GdiplusShutdown(token);
    }
}
}
int wmain(int argc,wchar_t** argv){
    Expect(PerformancePercent({})==L"--","unavailable percentage");
    Expect(PerformancePercent(25.5)==L"26%"&&PerformancePercent(110)==L"100%","original rounded clamped percent");
    Expect(PerformancePercent(std::numeric_limits<double>::quiet_NaN())==L"--","invalid percentage");
    Expect(PerformanceSpeed(1024)==L"1.0 KB/s"&&PerformanceSpeed(10240)==L"10 KB/s","source speed precision");
    Expect(PerformanceSpeed(0)==L"0 B/s"&&PerformanceSpeed({})==L"--","zero and unavailable are distinct");
    lume::performance::Snapshot s;s.usedMemory=12ull<<30;s.totalMemory=16ull<<30;s.memory=75;
    Expect(PerformanceMemory(s)==L"12.0 / 16.0 GB","source memory precision");
    Expect(SUCCEEDED(CoInitializeEx(nullptr,COINIT_APARTMENTTHREADED)),"COM");
    {
        WidgetCanvas canvas;WidgetBitmap bitmap;
        Expect(canvas.Begin(340,216,96),"canvas");s.cpu=50;s.gpu=25;s.download=1024;s.upload=0;
        DrawPerformance(canvas,340,216,s,false);
        Expect(canvas.Finish(bitmap),"performance foreground");
        unsigned visible=0;for(auto pixel:bitmap.pixels)if(pixel>>24)++visible;
        Expect(visible>2000&&visible<18000,"content present without opaque glass replacement");
        Expect(bitmap.pixels[0]==0,"outer corner remains transparent");
    }
    VerifyRings(argc==2?std::filesystem::path(argv[1]):std::filesystem::path{});
    CoUninitialize();std::cout<<"performance source formatting and render passed\n";
}

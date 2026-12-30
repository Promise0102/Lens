// Pure offscreen test. No windows, screen capture, device input or user files.
#include "platform/windows/widget_ui/layered_surface.h"
#include <objbase.h>
#include <psapi.h>
#include <array>
#include <cstdio>
#include <cstdlib>
#include <string>
using namespace lume::platform::windows;
namespace {
void Check(bool ok, const char* text) {
    if (!ok) { std::fprintf(stderr,"FAIL %s\n",text);std::exit(1); }
}
struct Stage {
    WidgetCanvas canvas;
    WidgetBitmap bitmap;
    LayeredSurface surface;
    bool Finish(bool direct) {
        if (direct) return canvas.Finish(surface);
        return canvas.Finish(bitmap) && surface.Upload(bitmap);
    }
    void Paint(float w, float h, unsigned dpi, bool direct) {
        Check(canvas.Begin(w,h,dpi),"Begin");
        canvas.Rounded({0,0,w,h},17,0x245286,.55f);
        canvas.Line(30,24,w-30,h-24,0x11bca1,.9f,3);
        canvas.AnnularSector(w/2,h/2,13,16,73,217,0xefefa4,.9f);
        canvas.Text(L"模拟面板 15:46",{24,20,w-48,45},16,0xffffff,.8f,true);
        Check(Finish(direct),"Finish");
    }
};
void Compare() {
    Stage old,next;
    for(const auto dpi:{96u,120u,144u,192u}) {
        for (const auto w:{345.25f,875.5f,270.f}) {
            old.Paint(w,181.75f,dpi,false);
            next.Paint(w,181.75f,dpi,true);
            const auto generation=next.canvas.SurfaceGeneration();
            WidgetBitmap check;
            next.surface.Snapshot(check);
            Check(old.bitmap.width==check.width && old.bitmap.height==check.height &&
                  old.bitmap.pixels==check.pixels,"PBGRA equality");
            next.Paint(w,181.75f,dpi,true);
            Check(next.canvas.SurfaceGeneration()==generation,"same-size surface reuse");
            next.canvas.ReleaseSurface();
            next.surface.Snapshot(check);
            Check(check.pixels==old.bitmap.pixels,"uncover uses last presented pixels");
            next.Paint(w,181.75f,dpi,true);
            Check(next.canvas.SurfaceGeneration()==generation+1,"raster re-created once");
            next.surface.Snapshot(check);
            Check(check.pixels==old.bitmap.pixels,"redraw unchanged");
        }
    }
    std::puts("PASS exact premultiplied pixel output, 12 DPI/size combinations, redraw and restore");

    BITMAPINFO desc{};
    desc.bmiHeader.biSize=sizeof(BITMAPINFOHEADER);
    desc.bmiHeader.biWidth=static_cast<LONG>(old.bitmap.width);
    desc.bmiHeader.biHeight=-static_cast<LONG>(old.bitmap.height);
    desc.bmiHeader.biPlanes=1;desc.bmiHeader.biBitCount=32;
    void* pixels=nullptr;
    const HDC dc=CreateCompatibleDC(nullptr);
    const HBITMAP dst=CreateDIBSection(nullptr,&desc,DIB_RGB_COLORS,&pixels,nullptr,0);
    Check(dc&&dst&&pixels,"print test target");
    const auto before=SelectObject(dc,dst);
    next.surface.PrintClient(dc);
    GdiFlush();
    Check(std::equal(old.bitmap.pixels.begin(),old.bitmap.pixels.end(),static_cast<std::uint32_t*>(pixels)),
          "WM_PRINTCLIENT pixels");
    SelectObject(dc,before);DeleteObject(dst);DeleteDC(dc);
    std::puts("PASS WM_PRINTCLIENT raw BGRA in a memory-only DC");
    const auto originalObjects=GetGuiResources(GetCurrentProcess(),GR_GDIOBJECTS);
    LayeredSurface hit;
    for(unsigned i=0;i!=64;++i){
        Check(hit.Fill(211+i,109,0x01000000u),"hit mask fill");
        WidgetBitmap test;
        hit.Snapshot(test);
        Check(test.pixels.size()==(211+i)*109 &&
            std::all_of(test.pixels.begin(),test.pixels.end(),[](auto p){return p==0x01000000u;}),"hit mask alpha");
        hit.Release();
        Check(!hit.Width()&&!hit.Height(),"released dimensions");
    }
    Check(originalObjects==GetGuiResources(GetCurrentProcess(),GR_GDIOBJECTS),"GDI leak");
    std::puts("PASS 64 variable-size hit masks with exact alpha and balanced GDI handles");
}
void Sample(const char* label) {
    PROCESS_MEMORY_COUNTERS_EX memory{};
    Check(GetProcessMemoryInfo(GetCurrentProcess(), reinterpret_cast<PROCESS_MEMORY_COUNTERS*>(&memory),sizeof(memory))!=FALSE,"memory counters");
    std::printf("%s private_KiB=%zu working_set_KiB=%zu peak_commit_KiB=%zu\n",label,
        memory.PrivateUsage/1024,memory.WorkingSetSize/1024,memory.PeakPagefileUsage/1024);
}
void Measure(bool direct) {
    std::array<Stage,6> stages;
    std::printf("path=%s\n",direct?"direct":"legacy");
    // Four widgets plus the icon layer and backing bar at 150% scale.
    for(int i=0;i<4;++i)stages[i].Paint(400,300,144,direct);
    stages[4].Paint(1400,269,144,direct);
    stages[5].Paint(1400,100,144,direct);
    if(direct)stages[5].canvas.ReleaseSurface();
    std::size_t kept=0;
    for(const auto& stage:stages)kept+=stage.bitmap.pixels.capacity()*4;
    std::printf("retained intermediate vectors %zu bytes\n",kept);
    Sample("widgets+dock");
    for(int i=0;i<4;++i)if(direct)stages[i].canvas.ReleaseSurface();
    Sample("covered-widgets");

    // A closing launchpad can retain its last two image layers in the
    // canvas until the target is retired. These are in-memory solid colors.
    Stage pad;
    std::weak_ptr<WidgetBitmap> refs[2];
    Check(pad.canvas.Begin(1920,1080,96),"panel begin");
    for(int i=0;i<2;++i) {
        auto frame=std::make_shared<WidgetBitmap>();
        frame->width=1920;frame->height=1080;
        frame->pixels.assign(1920*1080,i?0xff0693d1u:0xff82328au);
        refs[i]=frame;
        Check(pad.canvas.ImageFrame(frame,{0,0,1920,1080},.5f,true),"image layer");
    }
    Check(pad.Finish(false),"panel frame");
    Check(!refs[0].expired()&&!refs[1].expired(),"initial image references");
    Sample("visible-launchpad");
    pad.bitmap={};pad.surface.Release();
    if(direct)pad.canvas.ReleaseSurface();
    Check(refs[0].expired()==direct && refs[1].expired()==direct,"last frame references on hide");
    Sample("hidden-launchpad");
    pad.Paint(1920,1080,96,false);
    Check(refs[0].expired()&&refs[1].expired(),"reopen drops stale images");
}
}
int main(int argc,char** argv){
    Check(SUCCEEDED(CoInitializeEx(nullptr,COINIT_MULTITHREADED)),"COM");
    if(argc==1)Compare();
    else Measure(std::string(argv[1])=="direct");
    CoUninitialize();
}

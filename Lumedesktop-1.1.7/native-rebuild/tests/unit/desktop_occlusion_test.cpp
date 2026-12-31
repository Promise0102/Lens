#include "platform/windows/widget_ui/window_layer_policy.h"
#include <cstdio>
#include <thread>

namespace {
using namespace lume::platform::windows::window_layer;
void Require(bool ok,const char* reason) {
    if(!ok)throw reason;
}
struct Fixture {
    std::vector<HWND> handles;
    Fixture(){Start();}
    ~Fixture(){
        Stop();
        for(auto i=handles.rbegin();i!=handles.rend();++i)DestroyWindow(*i);
    }
    HWND Make(int x,int width,DWORD style=0) {
        HWND h=CreateWindowExW(WS_EX_NOACTIVATE|style,L"STATIC",L"",WS_POPUP|WS_VISIBLE,
            x,40,width,150,nullptr,nullptr,GetModuleHandleW(nullptr),nullptr);
        Require(h!=nullptr,"create fixture window");
        handles.push_back(h);
        return h;
    }
    HWND Widget(int x) {
        HWND h=Make(x,200);
        Require(Register(h,Kind::Desktop),"register desktop component");
        return h;
    }
};
void Place(HWND h,int x,HWND after=HWND_TOP) {
    Require(SetWindowPos(h,after,x,40,0,0,SWP_NOACTIVATE|SWP_NOSIZE)!=FALSE,"position fixture window");
}
void Check(HWND widget,bool covered,const char* why) {
    Require(IsWindowVisible(widget)&&!Suppressed(widget),"coverage must not hide the component");
    Require(ContentOccluded(widget)==covered&&ContentVisible(widget)==!covered&&
        (GetPropW(widget,lume::window_ids::ContentOccludedProp)!=nullptr)==covered,why);
}
void Test() {
    Fixture f;
    Require(!allDesktopCovered,"no components");
    HWND first=f.Widget(40);
    HWND left=f.Make(40,100),right=f.Make(140,100);
    Refresh();
    Check(first,true,"two half-width windows cover a component");
    Require(allDesktopCovered,"one fully covered component");
    Place(right,141);
    Refresh();
    Check(first,false,"one-pixel gap must keep rendering");
    Require(!allDesktopCovered,"a gap clears the global flag");
    Place(right,140);
    HWND second=f.Widget(300);
    Refresh();
    Check(first,true,"first covered independently");
    Check(second,false,"second visible independently");
    Require(!allDesktopCovered,"one component still visible");
    HWND cover=f.Make(300,200);
    Refresh();
    Check(second,true,"second component covered");
    Require(allDesktopCovered,"both covered");
    Place(cover,300,HWND_BOTTOM);
    Refresh();
    Check(second,false,"opaque window behind a component");
    Require(!allDesktopCovered,"Z-order change restores rendering");

    f.Make(300,200,WS_EX_TRANSPARENT);
    HWND layered=f.Make(300,200,WS_EX_LAYERED);
    Require(SetLayeredWindowAttributes(layered,0,100,LWA_ALPHA)!=FALSE,"set partial opacity");
    Refresh();
    Check(second,false,"transparent and layered windows do not obscure");
    HWND companion=f.Make(300,200);
    Require(SetPropW(companion,lume::window_ids::GlassSurfaceOwnerProp,second)!=FALSE,"attach glass");
    Refresh();
    Check(second,false,"ignore glass companion");
    RemovePropW(companion,lume::window_ids::GlassSurfaceOwnerProp);
    Require(SetPropW(companion,lume::window_ids::DesktopCompanionOwnerProp,second)!=FALSE,"attach companion");
    Refresh();
    Check(second,false,"ignore display companion");

    Place(cover,300);
    HRGN half=CreateRectRgn(0,0,100,150);
    Require(half!=nullptr,"create custom region");
    if(!SetWindowRgn(cover,half,FALSE)){DeleteObject(half);throw "set custom region";}
    Refresh();
    Check(second,false,"nonrectangular window bounds must not mask uncovered pixels");
    Require(SetWindowRgn(cover,nullptr,FALSE)!=0,"restore rectangular bounds");
    Refresh();
    Check(second,true,"restore full coverage");
    Require(allDesktopCovered,"all components covered again");
    Place(left,550);Place(right,550);Place(cover,550);
    Refresh();
    Check(first,false,"first resumed after moving windows away");
    Check(second,false,"second resumed after moving windows away");
    Require(!allDesktopCovered,"moving windows away clears global flag");
}
}
int main() {
    // Never switch the input desktop. Only the worker thread uses this desktop.
    wchar_t name[80]{};
    swprintf_s(name,L"LensOcclusionTest-%lu",GetCurrentProcessId());
    HDESK desktop=CreateDesktopW(name,nullptr,nullptr,0,GENERIC_ALL,nullptr);
    if(!desktop)return 2;
    int result=0;
    std::thread worker([&]{
        try {
            Require(SetThreadDesktop(desktop)!=FALSE,"attach private desktop");
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            Test();
        } catch(const char* why){std::fprintf(stderr,"FAIL: %s\n",why);result=1;}
    });
    worker.join();
    CloseDesktop(desktop);
    if(!result)std::puts("PASS private desktop coverage: union, gap, Z order, independent widgets, transparency, companions, regions, resume");
    return result;
}

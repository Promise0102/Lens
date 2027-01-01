// The local app and network service are never started. All HWNDs belong to
// this test process on a private desktop, with clipboard collection disabled.
#include "platform/windows/dynamic_island/island_window.h"
#include "platform/windows/dynamic_island/reset_radar_view.h"
#include "platform/windows/dynamic_island/island_tools_data.h"
#include "platform/windows/widget_ui/window_layer_policy.h"
#include <objbase.h>
#include <gdiplus.h>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <filesystem>
#include <iostream>
#include <stdexcept>
#include <thread>
#include <utility>
#pragma comment(lib,"gdiplus")
using namespace lume;
using namespace lume::platform::windows;
namespace {
void Check(bool ok,const char* message){if(!ok)throw std::runtime_error(message);}
using Status=radar::Snapshot;
std::optional<Status> cached;
std::int64_t Now(){
    return std::chrono::duration_cast<std::chrono::seconds>(
        std::chrono::system_clock::now().time_since_epoch()).count();
}
Status Sample(){
    Status sample;
    const auto now=Now();
    SYSTEMTIME time{};GetLocalTime(&time);char date[16]{};
    sprintf_s(date,"%04d-%02d-%02d",time.wYear,time.wMonth,time.wDay);
    for(unsigned i=0;i<2;++i){
        auto& item=sample.products[i];
        item.day=date;item.kind="direct";
        item.status=i?"started":"observed";
        item.observed=i?"":u8"08:30–09:00";
        if(!i){
            item.nextFrom=now+5400;item.nextThrough=now+12600;
            item.next="16:00–18:00";item.precision="window";
            item.estimateFrom=now+7200;item.estimateThrough=now+9000;
        }
        item.checked=std::string(date)+"T06:30:00Z";
        item.count=i?4:18;
        item.degraded=false;
        sample.fetched[i]=now-12;
    }
    sample.interval=120;
    return sample;
}
int Pixel(HWND window,float dip,float scale){
    const auto dpi=std::lround(static_cast<float>(GetDpiForWindow(window))*scale);
    return static_cast<int>(std::lround(dip*static_cast<float>(dpi)/96.f));
}
// Independent fixture coordinates in DIPs. The Rust renderer owns the
// live card bounds, so a geometry regression should fail this assertion.
constexpr float ChoiceY = 320.f;
void Click(IslandWindow& window,float x,float y,float scale,bool settle=true){
    // The two rows are external links. Do not click them, even in simulation.
    Check(y<50||y>=306.f,"only navigation, inert header or interval targets permitted");
    const auto h=window.Handle();
    const auto pos=MAKELPARAM(Pixel(h,x,scale),Pixel(h,y,scale));
    SendMessageW(h,WM_LBUTTONDOWN,MK_LBUTTON,pos);
    SendMessageW(h,WM_LBUTTONUP,0,pos);
    if(settle)window.Settle();
}
void Wheel(IslandWindow& window,float x,float y,float scale,int delta,bool horizontal=false){
    const auto h=window.Handle();
    POINT p{Pixel(h,x,scale),Pixel(h,y,scale)};
    Check(ClientToScreen(h,&p)!=FALSE,"wheel screen conversion");
    SendMessageW(h,horizontal?WM_MOUSEHWHEEL:WM_MOUSEWHEEL,MAKEWPARAM(0,static_cast<WORD>(delta)),MAKELPARAM(p.x,p.y));
    window.Settle();
}
void Save(const IslandWindow& island,const std::filesystem::path& file){
    const auto frame=island.Frame();
    RECT rect{};Check(GetWindowRect(island.Handle(),&rect)!=FALSE,"capture extent");
    const int w=rect.right-rect.left,h=rect.bottom-rect.top;
    Check(w>0&&h>0&&static_cast<unsigned>(w)<=frame.width&&static_cast<unsigned>(h)<=frame.height,"native crop");
    Check(frame.pixels.size()>=static_cast<std::size_t>(frame.width)*frame.height,"pixel count");
    const CLSID png{0x557cf406,0x1a04,0x11d3,{0x9a,0x73,0x00,0x00,0xf8,0x1e,0xf3,0x2e}};
    Gdiplus::Bitmap image(w,h,static_cast<INT>(frame.width*4),PixelFormat32bppPARGB,
                          reinterpret_cast<BYTE*>(const_cast<std::uint32_t*>(frame.pixels.data())));
    Check(image.Save(file.c_str(),&png,nullptr)==Gdiplus::Ok,"save radar frame");
}
struct IsolatedInputs {
    Status snapshot=Sample();
    IsolatedInputs(){
        radar::SetTestSnapshot(&snapshot);
        window_layer::contextReader=[](){return window_layer::Context{};};
        window_layer::Start();
    }
    ~IsolatedInputs(){
        window_layer::Stop();window_layer::contextReader={};radar::SetTestSnapshot(nullptr);
    }
    void Simulate(IslandWindow& island,Status value){
        snapshot=std::move(value);
        radar::SetTestSnapshot(&snapshot);
        SendMessageW(island.Handle(),WM_TIMER,1,0);
        island.Settle();
    }
};
void Verify(const std::filesystem::path& dir,IslandSize size,float scale,bool toolsAndHistory,bool english){
    IsolatedInputs inputs;
    Check(radar::Read().products[0].count==18,"no live feed, require test data");
    // Pure layout checks for narrow screens. Never dispatch a click to either
    // external source link, only test where each rectangle begins and ends.
    for(float w:{280.f,344.f,345.f,378.f,460.f}){
        Check(radar::Hit(30,44,w)==299&&radar::Hit(30,177.f,w)==299,"blank areas are inert");
        Check(radar::Hit(30,66,w)==radar::FirstRow&&radar::Hit(w-20,187.f,w)==radar::FirstRow+1,
              "two distinct source rows");
        Check(radar::Hit(w-24.f,43,w)==radar::RefreshHit&&
              radar::lens_island_radar_hit(w-24.f,43,w,true)==299,"refresh while enabled only");
        Check(radar::Hit(15,65,w)==299&&radar::Hit(w-15,131,w)==299,"edges are inert");
        for(int i=0;i<6;++i){
            const float x=radar::IntervalLeft(w)+(i+.5f)*radar::IntervalStep(w);
            Check(radar::Hit(x,ChoiceY,w)==radar::FirstChoice+i,"responsive interval targets");
        }
    }
    IslandWindow island(GetModuleHandleW(nullptr),{});
    auto tools=std::make_shared<IslandToolsData>();
    tools->clipboardEnabled=false;
    tools->stashEnabled=toolsAndHistory;
    island.SetToolsData(tools);
    if(toolsAndHistory)island.SetHistorySource(std::make_shared<const std::vector<IslandHistoryEntry>>());
    const RECT screen{0,0,1600,960};
    island.SetMonitor({L"Isolated screen",screen,screen,true});
    widget::Preferences prefs;prefs.enabled=true;
    IslandDisplay display;display.autoPopupEnabled=false;display.autoHide=false;display.size=size;
    Check(island.Start(prefs,display),"cannot create isolated island");
    IslandPresentation view;view.english=english;
    island.Update(view);island.Expand(true);island.Settle();
    Check(island.Expanded()&&island.Page()==IslandPage::Music,"default home");
    const float target=toolsAndHistory?110.f:54.f;
    if(toolsAndHistory){
        Click(island,54,14,scale);Check(island.Page()==IslandPage::Files,"file tab retained");
        Click(island,82,14,scale);Check(island.Page()==IslandPage::History,"history tab retained");
    }
    Click(island,target,14,scale);
    Check(island.Expanded()&&island.Page()==IslandPage::Radar,"radar tab hit and activation");
    RECT bounds{};Check(GetWindowRect(island.Handle(),&bounds)!=FALSE,"read dimensions");
    Check(std::abs((bounds.right-bounds.left)-Pixel(island.Handle(),radar::Width,scale))<=2&&
          std::abs((bounds.bottom-bounds.top)-Pixel(island.Handle(),radar::Height,scale))<=2,"radar geometry");
    const auto ready=island.Frame();
    Save(island,dir/(english?L"radar-en.png":size==IslandSize::Small?L"radar-small.png":L"radar.png"));
    Click(island,30,44,scale);
    Check(island.Page()==IslandPage::Radar&&island.Expanded(),"inert header keeps the page visible");
    for(std::size_t index=0;index<radar::Intervals.size();++index){
        const float x=radar::IntervalLeft(radar::Width)+(static_cast<float>(index)+.5f)*radar::IntervalStep(radar::Width);
        Click(island,x,ChoiceY,scale);
        Check(radar::Read().interval==radar::Intervals[index]&&island.Page()==IslandPage::Radar,
              "all six interval targets select their own values");
    }
    if(size==IslandSize::Standard){
        if(cached){
            inputs.Simulate(island,*cached);
            Save(island,dir/L"radar-current.png");
        }
        Status empty;empty.loading=true;
        inputs.Simulate(island,empty);Save(island,dir/L"radar-loading.png");
        Check(island.Frame().pixels!=ready.pixels,"loading frame differs");
        empty.loading=false;empty.failed={true,true};
        inputs.Simulate(island,empty);Save(island,dir/L"radar-unavailable.png");
        auto partial=Sample();partial.failed[1]=true;partial.products[1].degraded=true;
        partial.fetched[1]=Now()-3600;
        inputs.Simulate(island,partial);Save(island,dir/L"radar-stale.png");
        inputs.Simulate(island,Sample());
    }
    Wheel(island,target,14,scale,WHEEL_DELTA);
    Check(island.Page()==(toolsAndHistory?IslandPage::History:IslandPage::Music),"wheel back from radar");
    Wheel(island,target,14,scale,WHEEL_DELTA,true);
    Check(island.Page()==IslandPage::Radar,"horizontal wheel forward to radar");
    Click(island,26,14,scale);Check(island.Page()==IslandPage::Music,"logo returns home");
    // The forecast is taller than Music. Its stationary navigation stays
    // usable before the height spring has finished expanding.
    Click(island,target,14,scale,false);
    Check(island.Page()==IslandPage::Radar,"begin forecast transition");
    Click(island,26,14,scale);
    Check(island.Expanded()&&island.Page()==IslandPage::Music,"rapid return keeps island open");
    Click(island,target,14,scale);island.Expand(false);island.Settle();
    Check(!island.Expanded()&&island.Page()==IslandPage::Music,"collapse clears radar selection");
    island.Stop();
}
}
int wmain(int argc,wchar_t** argv){
    if(argc!=2&&argc!=3)return 2;
    if(argc==3){
        const auto file=std::filesystem::path(argv[2]);
        if(file.filename()!=L"reset-radar.json"||!std::filesystem::is_regular_file(file))return 3;
        radar::Start(file.u8string(),false);
        cached=radar::Read();
        radar::Stop();
        if(!cached->fetched[0]||!cached->fetched[1])return 4;
    }
    const auto dir=std::filesystem::absolute(argv[1]);
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    const auto name=L"LensPrivateRadar-"+std::to_wstring(GetCurrentProcessId())+L"-"+std::to_wstring(GetTickCount64());
    const auto desktop=CreateDesktopW(name.c_str(),nullptr,nullptr,0,GENERIC_ALL,nullptr);
    if(!desktop)return 3;
    std::string failure;
    std::thread thread([&]{
        try{
            Check(SetThreadDesktop(desktop)!=FALSE,"isolated test desktop");
            BOOL input=TRUE;DWORD size=0;
            Check(GetUserObjectInformationW(GetThreadDesktop(GetCurrentThreadId()),UOI_IO,&input,sizeof(input),&size)&&!input,"refuse real desktop");
            Check(SUCCEEDED(CoInitializeEx(nullptr,COINIT_APARTMENTTHREADED)),"COM");
            Gdiplus::GdiplusStartupInput startup;ULONG_PTR token=0;
            Check(Gdiplus::GdiplusStartup(&token,&startup,nullptr)==Gdiplus::Ok,"GDI+");
            Verify(dir,IslandSize::Standard,1.2f,true,false);
            Verify(dir,IslandSize::Small,.86f,false,false);
            Verify(dir,IslandSize::Large,1.4f,true,true);
            Gdiplus::GdiplusShutdown(token);CoUninitialize();
        }catch(const std::exception& e){failure=e.what();}
    });
    thread.join();CloseDesktop(desktop);
    if(!failure.empty()){std::cerr<<"FAIL: "<<failure<<'\n';return 1;}
    std::cout<<"PASS: isolated native radar, six intervals, wheel, loading, failure, stale data, 3 sizes and 2 locales.\n";
}

// No real files, windows, hooks or connections.
#include <windows.h>
#include <wincodec.h>
#include <wrl/client.h>
#include <algorithm>
#include <iostream>
#include <stdexcept>
#include "platform/windows/dynamic_island/island_link_view.h"
using namespace lume::platform::windows;
using Microsoft::WRL::ComPtr;
namespace lume::platform::windows {void RefreshIslandLink(){}}
namespace {
#include "wic.inl"
using Sheet=island_link::Sheet;
struct Rig {
    struct Tools {bool stashEnabled=true; std::vector<std::wstring> files;} data;
    Tools* tools=&data;
    struct {bool english=false;}view;
    struct {float target=1,x=1;void Snap(float v){target=x=v;}}pageFade;
    struct Axis{float x;};Axis width{392},height{202};
    float expansion=1.f;
    unsigned dpi=96;
    unsigned CanvasDpi()const{return dpi;}
    float Expansion()const{return expansion;}
    Sheet linkSheet;
    bool expanded=false,draggingFile=false,suppressed=false,linkEnabled=false;
    int pressed=-1,hoverHit=-1;
    std::string pressedPhone;
    HWND hwnd=reinterpret_cast<HWND>(this);
    enum {LinkExpiryTimer=16};
    void KillTimer(HWND,int){}
    void SetTimer(HWND,int,int,void*){}
    void SyncNoticeLayer(){}
    void RefreshTools(bool){linkEnabled=IslandLinkAvailable();}
    bool IsWindow(HWND window)const{return window==hwnd;}
    LONG_PTR GetWindowLongPtrW(HWND,int){return reinterpret_cast<LONG_PTR>(this);}
    DWORD GetFileAttributesW(const wchar_t* path)const{return wcsstr(path,L"folder")?FILE_ATTRIBUTE_DIRECTORY:FILE_ATTRIBUTE_NORMAL;}
    void Place(){}
    void Animate(){}
    void OpenLink(bool=false){expanded=true;}
    void Expand(bool value){expanded=value;}
    bool StageFiles(const std::vector<std::wstring>& paths){if(!tools->stashEnabled)return false;tools->files=paths;return true;}
    struct window_layer{static bool Suppressed(HWND){return false;}};
    using Impl=Rig;
    #include "actions.inl"
};
void Draw(const Sheet& s,const wchar_t* file,float w=392,unsigned dpi=144,bool english=false,float fade=1){
    WidgetCanvas c;const float h=s.Height();
    Check(c.Begin(w,h,dpi),"canvas");c.Rounded({0,0,w,h},24,0x28292d);c.Rounded({1,1,w-2,h-2},23,0x000000);
    s.Draw(c,w,h,fade,english,IslandHover{Sheet::FirstPhone},-1,false);
    WidgetBitmap out;Check(c.Finish(out)&&out.width>100,"render");if(file)SavePng(file,std::move(out));
}
void Tester(){
    Rig r;auto& s=r.linkSheet;
    bool enabled=true,accept=true;int sends=0;std::string selected;
    std::vector<LinkPhone> rows={{"a",L"OPPO Find N2",true},{"b",L"小米 14",true}};
    const std::vector<std::wstring> apk={L"X:\\mock\\棱光互联-安卓端.apk"},exe={L"X:\\mock\\setup.EXE"};
    ConfigureIslandLink([&]{return rows;},[&](const auto& id,const auto&){++sends;selected=id;return accept;},[&]{return enabled;});
    r.UpdateLinkTargets();Check(r.linkEnabled,"can accept a drop");
    s.Drag(1,true);Draw(s,L"drag.png",s.Width());
    Check(s.TracksDevices()&&s.paired&&s.devices.size()==2&&s.paths.empty(),"drag previews both phones without paths");
    Check(!s.CanSend()&&!s.CanStage()&&s.Hit(60,75,s.Width(),s.Height())==Sheet::Blank,"drag is read only");
    r.ClickLink(Sheet::FirstPhone);r.ClickLink(Sheet::Local);
    Check(!sends&&r.tools->files.empty(),"drag has no side effects");
    using Zone=Sheet::Zone;
    const auto a=GetTickCount64();
    s.Aim(Zone::Tray,a);
    // Switching halfway samples the live Rust interpolation. Neither the
    // C++ fixture nor the contact list computes the easing curve.
    auto reversed=s.State();
    Check(s.Transition(a+45)&&!s.Transition(a+145)&&
          island_link::lens_island_destination_aim(&reversed,static_cast<unsigned>(Zone::Phones),a+45)&&
          reversed.from[0]>.01f&&reversed.from[0]<1.f&&reversed.from[1]==0.f,"brief left animation");
    s.zoneTick=0;
    Draw(s,L"drag-left.png");
    Check(r.LinkZone({30,75})==Zone::Tray&&r.LinkZone({194,80})==Zone::None&&r.LinkZone({310,80})==Zone::Phones,"drag halves");
    Check(r.LinkZone({-10,85})==Zone::None&&r.LinkZone({300,223})==Zone::None,"out of bounds");
    r.expansion=.8f;Check(r.LinkZone({30,75})==Zone::None,"collapsed guard");r.expansion=1.f;
    Check(r.DropFiles(apk,r.LinkZone({50,80}))&&r.tools->files==apk&&!s.Active()&&!sends,"release on left");
    r.tools->files.clear();s.Drag(1,true);s.Aim(Zone::Tray,0);
    Check(r.DropFiles(apk,Zone::Phones)&&s.mode==Sheet::Mode::Pick&&r.tools->files.empty()&&!sends,"last-moment crossing guard");
    r.CloseLink();s.Drag(1,true);s.Aim(Zone::Tray,0);
    Check(r.DropFiles(apk,Zone::None)&&s.mode==Sheet::Mode::Pick&&r.tools->files.empty()&&!sends,"no action on gutter");
    r.CloseLink();s.Drag(1,true);s.Aim(Zone::Tray,0);
    r.tools->files.assign(32,L"held");Check(r.DropFiles(apk,Zone::Tray)&&s.problem==Sheet::Problem::Stash&&r.tools->files.size()==32,"capacity");
    r.tools->files.clear();r.CloseLink();s.Drag(1,true);
    s.Aim(Zone::Phones,0);Draw(s,L"drag-right.png");
    const auto saved=rows;
    rows[0].online=false;r.UpdateLinkTargets();
    Check(s.devices.size()==2&&!s.devices[0].online&&s.devices[1].id=="b","stable mixed rows");
    rows[1].online=false;r.UpdateLinkTargets();Draw(s,L"drag-offline.png");
    Check(s.devices.size()==2&&!s.devices[1].online&&s.paired,"all paired devices offline");
    rows.clear();r.UpdateLinkTargets();Draw(s,L"drag-unpaired.png");
    Check(s.devices.empty()&&!s.paired,"unpaired is distinct");
    rows=saved;r.UpdateLinkTargets();Draw(s,L"drag-en.png",280,120,true);
    Check(s.devices.size()==2&&!sends&&s.mode==Sheet::Mode::Drag,"reconnect while dragging");
    for(const unsigned scale:{96u,120u,144u,192u}){
        r.dpi=scale;
        Check(r.LinkZone({static_cast<LONG>(scale),static_cast<LONG>(scale)})==Zone::Tray,"scale left");
        Check(r.LinkZone({3*static_cast<LONG>(scale),static_cast<LONG>(scale)})==Zone::Phones,"scale right");
    }
    r.dpi=96;
    Check(r.DropFiles(apk,r.LinkZone({320,85}))&&s.mode==Sheet::Mode::Pick&&s.devices.size()==2&&s.extension==L"APK","right selects");
    Check(s.paths==apk&&s.filename==L"棱光互联-安卓端.apk"&&!sends&&r.tools->files.empty(),"no transfer or stash without a click");
    Check(!r.DropFiles(exe)&&s.paths==apk,"second drop cannot replace first");
    Draw(s,L"picker.png");
    for(float w:{280.f,320.f,360.f})for(unsigned dpi:{96u,120u,144u,192u}){
        Draw(s,nullptr,w,dpi);
        Check(s.Hit(w*.75f,97,w,s.Height())==Sheet::FirstPhone,"target A");
        Check(s.Hit(w*.75f,133,w,s.Height())==Sheet::FirstPhone+1,"target B");
        Check(s.Hit(60,100,w,s.Height())==Sheet::Local,"local");
        Check(s.Hit(w*.5f,s.Height()-24,w,s.Height())==Sheet::Cancel,"cancel");
    }
    for(int i=0;i<=10;++i)Draw(s,nullptr,360,120,false,i*.1f);
    r.ClickLink(Sheet::FirstPhone+1);
    Check(s.mode==Sheet::Mode::Queued&&s.paths.empty()&&sends==1&&selected=="b","select b exactly once");
    Draw(s,L"queued.png",s.Width());r.ClickLink(Sheet::FirstPhone);Check(sends==1,"no duplicate");
    r.CloseLink();rows[1].online=false;
    Check(r.DropFiles(exe)&&s.extension==L"EXE","exe label");
    Draw(s,L"offline.png");
    Check(s.devices.size()==2&&s.DeviceAt(Sheet::FirstPhone+1).empty()&&
          s.Hit(310,130,s.Width(),s.Height())==Sheet::Blank,"offline visible but blocked");
    r.ClickLink(Sheet::FirstPhone+1);Check(sends==1,"offline blocked");
    rows[0].online=false;r.ClickLink(Sheet::FirstPhone);Check(sends==1&&s.problem==Sheet::Problem::Send,"stale blocked");
    rows[0].online=true;accept=false;r.UpdateLinkTargets();r.ClickLink(Sheet::FirstPhone);
    Check(sends==2&&s.paths==exe&&s.mode==Sheet::Mode::Pick,"retryable");
    r.ClickLink(Sheet::Local);Check(r.tools->files==exe&&!s.Active()&&sends==2,"explicit stash");
    rows.resize(1);rows.front().name=std::wstring(100,L'宽');
    r.DropFiles(apk);Draw(s,L"small.png",280,144,true);
    r.ClickLink(Sheet::Cancel);Check(!s.Active()&&s.paths.empty()&&!r.expanded&&sends==2,"cancel");
    rows.clear();r.DropFiles(apk);Draw(s,L"no-phone.png");Check(s.devices.empty()&&s.CanStage(),"pair first");
    rows.push_back({"c",L"Android",true});r.pressed=Sheet::FirstPhone;r.UpdateLinkTargets();
    Check(r.pressed==-1&&s.DeviceAt(Sheet::FirstPhone)=="c","replacement cancels click");
    enabled=false;r.UpdateLinkTargets();Check(!s.Active()&&!r.linkEnabled,"disable");
    Check(r.DropFiles(apk)&&r.tools->files==apk&&sends==2,"original tray");
    enabled=true;r.tools->stashEnabled=false;r.UpdateLinkTargets();
    r.tools->files.clear();s.Drag(1,false);
    Check(r.LinkZone({30,110})==Zone::None&&r.DropFiles(exe,Zone::Tray)&&!s.CanStage()&&s.CanSend()&&r.tools->files.empty(),"standalone link");
    Draw(s,L"disabled.png");
    r.ClickLink(Sheet::Cancel);r.DropFiles({L"X:\\mock\\folder"});Check(!s.CanSend(),"folders");r.CloseLink();
    r.DropFiles(std::vector<std::wstring>(33,L"X:\\mock\\item"));Check(!s.CanSend()&&s.paths.empty(),"limits");r.CloseLink();
    ConfigureIslandLink();Check(!IslandLinkAvailable()&&LinkTargets().empty(),"cleanup");
    std::puts("PASS synthetic split drag preview, link dispatch, identity gates, offline, cancel, stash, queue, 12 DPI sizes, animation frames");
}
}
int main(){
    if(FAILED(CoInitializeEx(nullptr,COINIT_APARTMENTTHREADED)))return 2;
    try{Tester();}catch(const std::exception& e){std::cerr<<e.what()<<"\n";CoUninitialize();return 1;}
    CoUninitialize();return 0;
}

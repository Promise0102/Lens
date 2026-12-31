// Memory-only test using the real layout, clip and scheduling policy.
// No real windows, input, screenshots, process queries or system hooks.
#include "platform/windows/taskbar/taskbar_backing.h"
#include <cassert>
#include <cstdio>
using namespace lume;
using namespace lume::platform::windows::taskbar_backing;
namespace {
HWND Id(unsigned i){return reinterpret_cast<HWND>(static_cast<UINT_PTR>(i));}
const wchar_t* const Bridge=L"Windows.UI.Composition.DesktopWindowContentBridge";
Layout Sample(LONG left,LONG top,bool shown,bool realList=false){
    const auto find=[](HWND owner,const wchar_t* name)->HWND{
        if(owner==Id(4)&&!wcscmp(name,L"MSTaskSwWClass"))return Id(5);
        if(owner==Id(5)&&!wcscmp(name,L"MSTaskListWClass"))return Id(6);
        return nullptr;
    };
    const auto visible=[realList](HWND window){return window==Id(5)||(realList&&window==Id(6));};
    const auto empty=EmptyLegacyBand(Id(4),L"ReBarWindow32",find,visible);
    assert(empty==!realList);
    assert(!EmptyLegacyBand(Id(7),L"ReBarWindow32",find,visible));
    assert(!EmptyLegacyBand(Id(4),L"TrayNotifyWnd",find,visible));
    Layout result;result.tray={left,top,left+1920,top+48};
    assert(result.Child(Id(1),Bridge,result.tray,true,shown,false));
    assert(result.Child(Id(2),L"Windows.UI.Core.CoreWindow",{left,top,left+65535,top+65535},true,false,false));
    assert(result.Child(Id(3),L"Start",{left,top,left+45,top+48},true,false,false));
    assert(result.Child(Id(4),L"ReBarWindow32",{left+807,top,left+983,top+48},true,true,empty));
    assert(result.Child(Id(7),L"TrayNotifyWnd",{left+1566,top,left+1920,top+48},true,true,false));
    assert(result.Child(Id(8),L"TrayDummySearchControl",{0,0,0,0},true,true,false));
    return result;
}
void ScheduleCases(){
    taskbar::Status state;
    state.active=state.running=state.preferences.enabled=true;
    state.mode=taskbar::Mode::Windows11X64;
    state.effectiveAutoHide=state.preferences.autoHideTaskbar=true;
    taskbar::TransparencyStatus report{"applied","xaml","effect-applied",0,1,1,1};
    Schedule schedule;
    assert(schedule.Take(state,report,0)&&schedule.Event());
    assert(schedule.NextPass()==65&&!schedule.Take(state,report,30));
    assert(schedule.Take(state,report,65)&&schedule.Event());
    assert(!schedule.Take(state,report,800)&&schedule.NextPass()==0);
    // An ordinary health readback, with no intervening shell event.
    assert(schedule.Take(state,report,1065)&&!schedule.Event());
    for(int i=0;i<60;++i)schedule.Changed();
    assert(!schedule.Take(state,report,1070));
    assert(schedule.NextPass()==1130&&schedule.Take(state,report,1130)&&schedule.Event());
    assert(schedule.Take(state,report,1250)&&schedule.Event());
    assert(!schedule.Take(state,report,1300));
    // The taskbar can slide in after several quiet seconds. Don't defer
    // the first event until the next idle tick.
    assert(schedule.Take(state,report,2350)&&!schedule.Event());
    schedule.Changed();
    assert(schedule.Take(state,report,2440)&&schedule.Event());
    state.fullyHidden=true;assert(!schedule.Take(state,report,2600));
    state.fullyHidden=false;assert(schedule.Take(state,report,2610));
    state.active=false;assert(!Eligible(state,report));state.active=true;
    state.error=taskbar::Error::CoreFailure;assert(!Eligible(state,report));state.error=taskbar::Error::None;
    report.taskbarType="mixed";assert(!Eligible(state,report));
    report.taskbarType="xaml";report.effectStatus="pending";assert(!Eligible(state,report));
    report.effectStatus="applied";report.registeredTaskbars=2;assert(!Eligible(state,report));
    report.appliedTaskbars=report.backgrounds=2;assert(Eligible(state,report));
    report.hresult=-1;assert(!Eligible(state,report));report.hresult=0;
    state.mode=taskbar::Mode::Classic;assert(!Eligible(state,report));
    state.mode=taskbar::Mode::Windows11Arm64;assert(Eligible(state,report));
    state.preferences.transparentTaskbar=false;assert(!Eligible(state,report));
}
}
int main(){
    ScheduleCases();
    const auto hidden=Sample(0,1078,false);
    const auto revealed=Sample(0,1032,false);
    const auto secondary=Sample(-1920,1032,true);
    assert(!Exposed(hidden.tray,{0,0,1920,1080}));
    assert(Exposed(revealed.tray,{0,0,1920,1080}));
    assert(Exposed(secondary.tray,{-1920,0,0,1080}));
    assert(hidden.bridges==1&&hidden.hiddenBridges==1&&hidden.legacyHosts==1&&hidden.count==1);
    assert(secondary.hiddenBridges==0&&secondary.band.left==807&&secondary.native[0].left==1566);
    // An unrelated first bridge, a forged wrong-process witness, a real
    // hidden bridge, and finally a narrower one.
    Layout multi;multi.tray=hidden.tray;
    assert(multi.Child(Id(11),Bridge,{0,1078,96,1126},true,true,false));
    assert(multi.Child(Id(12),Bridge,multi.tray,false,false,false));
    assert(!multi.bridge);
    assert(multi.Child(Id(13),Bridge,multi.tray,true,false,false));
    assert(multi.Child(Id(14),Bridge,{0,1078,1200,1126},true,true,false));
    assert(multi.bridge==Id(13)&&multi.bridges==2&&multi.hiddenBridges==1);
    HDC dc=CreateCompatibleDC(nullptr);
    BITMAPINFO bi{};bi.bmiHeader.biSize=sizeof(BITMAPINFOHEADER);
    bi.bmiHeader.biWidth=1920;bi.bmiHeader.biHeight=-48;bi.bmiHeader.biPlanes=1;
    bi.bmiHeader.biBitCount=32;
    void* mem=nullptr;
    auto bmp=CreateDIBSection(dc,&bi,DIB_RGB_COLORS,&mem,nullptr,0);assert(bmp&&mem);
    auto old=SelectObject(dc,bmp);
    auto pixels=static_cast<unsigned*>(mem);
    const RECT client{0,0,1920,48};
    for(const auto& layout:{hidden,revealed,secondary}){
        for(unsigned round=0;round!=3;++round){
            // Recreate the white residue even after the initial double pass.
            std::fill_n(pixels,1920*48,0u);
            for(int y=0;y<48;y++)std::fill(pixels+1920*y+807,pixels+1920*y+983,0xffffffffu);
            pixels[1920*24+1810]=0xff123456u;
            assert(layout.Paint(dc,client));GdiFlush();
            assert(pixels[1920*24+1810]==0xff123456u);
            for(int y=0;y<48;y++)for(int x=807;x<983;x++)assert(!pixels[1920*y+x]);
        }
    }
    const auto native=Sample(0,1032,true,true);
    pixels[1920*24+875]=0xff193728u;
    assert(native.Paint(dc,client));GdiFlush();
    assert(pixels[1920*24+875]==0xff193728u);
    assert(!Layout{}.Paint(dc,client));
    assert(ExcludeClipRect(dc,807,0,983,48)!=ERROR);
    assert(!revealed.Paint(dc,client)); // .21 no-op case, not a counted pass.
    assert(ExcludeClipRect(dc,0,0,1920,48)==NULLREGION);
    assert(!Clear(dc,client));
    SelectObject(dc,old);DeleteObject(bmp);DeleteDC(dc);
    std::puts("PASS: hidden bridge at y=1078, reveal at 1032, 176x48 ReBar, visible native list, tray, multi-bridge, secondary screen, empty clip and throttling.");
}

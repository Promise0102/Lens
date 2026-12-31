// End-to-end presentation fixture. All HWNDs live on a newly created desktop
// that is never switched to, and all rendering input is synthetic.
#include <windows.h>
#include <shellscalingapi.h>
#include <oleacc.h>
#include <uiautomation.h>
#include <wrl/client.h>
#include <cstdio>
#include <cstdlib>
#include <cstdint>
#include <cwchar>
#include <iterator>
#include <stdexcept>
#include <thread>
#include "platform/windows/material/acrylic_background.h"
#include "platform/windows/material/widget_material_runtime.h"
#include "platform/windows/silent_privacy.h"

namespace fixture {
thread_local HWND front=nullptr;
thread_local HWND popup=nullptr;
thread_local unsigned frames=0;
thread_local SIZE size{};
thread_local POINT position{};
thread_local std::uint64_t signature=0;
constexpr RECT Work{0,0,1280,720};
void Require(bool result,const char* reason){
    if(!result)throw std::runtime_error(reason);
}
[[noreturn]] void Forbidden(){
    std::fputs("Unexpected input, accessibility or material call.\n",stderr);
    std::abort();
}
HMONITOR Monitor(HWND hwnd,DWORD){
    if(hwnd!=front||!hwnd)Forbidden();
    return reinterpret_cast<HMONITOR>(static_cast<UINT_PTR>(1));
}
BOOL MonitorInfo(HMONITOR,LPMONITORINFO mi){
    mi->rcMonitor=mi->rcWork=Work;
    return TRUE;
}
HRESULT Dpi(HMONITOR,MONITOR_DPI_TYPE,UINT* x,UINT* y){*x=*y=96;return S_OK;}
BOOL NoProbe(PTP_SIMPLE_CALLBACK,void*,PTP_CALLBACK_ENVIRON){Forbidden();}
BOOL NoCursor(LPPOINT){Forbidden();}
BOOL Animations(UINT action,UINT,void* output,UINT){
    if(action!=SPI_GETCLIENTAREAANIMATION)Forbidden();
    *static_cast<BOOL*>(output)=TRUE;
    return TRUE;
}
// Inspect only the software surface supplied by this fixture's own
// LayeredSurface::PresentCurrent. No screen DC or pixel capture is used.
BOOL Present(HWND h,HDC dest,POINT* at,SIZE* dims,HDC source,
             POINT* offset,COLORREF key,BLENDFUNCTION* blend,DWORD flags){
    if(GetWindowThreadProcessId(h,nullptr)!=GetCurrentThreadId()||h==front||dest||!at||
       !dims||!source||!offset||!blend||flags!=ULW_ALPHA||blend->AlphaFormat!=AC_SRC_ALPHA||
       blend->SourceConstantAlpha!=255||GetObjectType(source)!=OBJ_MEMDC)Forbidden();
    DIBSECTION dib{};
    if(GetObjectW(GetCurrentObject(source,OBJ_BITMAP),sizeof(dib),&dib)!=sizeof(dib)||
       !dib.dsBm.bmBits||dib.dsBm.bmBitsPixel!=32||dib.dsBm.bmHeight!=dims->cy||
       dib.dsBm.bmWidth!=dims->cx||dims->cx<=0||dims->cy<=0)Forbidden();
    const auto* pixels=static_cast<const std::uint32_t*>(dib.dsBm.bmBits);
    const auto length=static_cast<std::size_t>(dims->cx)*dims->cy;
    std::uint64_t stamp=0;
    for(std::size_t i=0;i<length;++i)stamp=stamp*131+pixels[i];
    if(!stamp||!(pixels[length/2+dims->cx/2]>>24))Forbidden();
    if(!::UpdateLayeredWindow(h,dest,at,dims,source,offset,key,blend,flags))return FALSE;
    ++frames;popup=h;size=*dims;position=*at;signature=stamp;
    return TRUE;
}
}

// Do not link the capture or acrylic backends. A non-solid path must fail
// in the fixture even if the production implementation changes later.
namespace lume::platform::windows {
void WidgetMaterialRuntime::Detach(){}
bool WidgetMaterialRuntime::Attach(const LumeMaterialParameters&){fixture::Forbidden();}
LumeMaterialStatus WidgetMaterialRuntime::Status()const{fixture::Forbidden();}
void PaintAcrylic(WidgetCanvas&,HWND,std::uint32_t,WidgetRect,float,const POINT*,float,unsigned,unsigned){fixture::Forbidden();}
void ForgetAcrylicWindow(HWND){fixture::Forbidden();}
}

#define SystemParametersInfoW fixture::Animations
#define GetForegroundWindow() (fixture::front)
#define GetCursorPos fixture::NoCursor
#define TrySubmitThreadpoolCallback fixture::NoProbe
#define MonitorFromWindow fixture::Monitor
#define GetMonitorInfoW fixture::MonitorInfo
#define GetDpiForMonitor fixture::Dpi
#define UpdateLayeredWindow fixture::Present
#include "platform/windows/paste_popup.cpp"
#undef UpdateLayeredWindow
#undef GetDpiForMonitor
#undef GetMonitorInfoW
#undef MonitorFromWindow
#undef TrySubmitThreadpoolCallback
#undef GetCursorPos
#undef GetForegroundWindow
#undef SystemParametersInfoW

namespace fixture {
using namespace lume::platform::windows;
void VerifyVisible(unsigned before,int expectedWidth=316){
    Require(frames==before+1&&popup&&IsWindowVisible(popup),"popup not presented");
    RECT actual{};
    Require(GetWindowRect(popup,&actual)&&actual.left==position.x&&actual.top==position.y&&
        actual.right-actual.left==size.cx&&actual.bottom-actual.top==size.cy,"popup rectangle mismatch");
    Require(size.cx==expectedWidth&&size.cy>0&&size.cy<=Work.bottom&&
        position.x==(Work.right-size.cx)/2&&position.y==(Work.bottom-size.cy)/2,"center placement");
    constexpr LONG_PTR flags=WS_EX_NOACTIVATE|WS_EX_TOOLWINDOW|WS_EX_TOPMOST|WS_EX_LAYERED;
    Require((GetWindowLongPtrW(popup,GWL_EXSTYLE)&flags)==flags,"z-order or active flags");
    Require(!GetActiveWindow()&&!GetFocus(),"popup took activation or focus");
}
void Run(HDESK desk,const wchar_t* expected){
    Require(SetThreadDesktop(desk)!=FALSE,"cannot attach private desktop");
    wchar_t name[100]{};DWORD bytes=0;
    Require(GetUserObjectInformationW(GetThreadDesktop(GetCurrentThreadId()),UOI_NAME,name,sizeof(name),&bytes)
            &&!std::wcscmp(name,expected),"wrong thread desktop");
    Require(SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)!=nullptr,"DPI setup");
    Require(SUCCEEDED(CoInitializeEx(nullptr,COINIT_APARTMENTTHREADED)),"COM init");
    struct Com {~Com(){CoUninitialize();}} com;
    front=CreateWindowExW(WS_EX_NOACTIVATE|WS_EX_TOOLWINDOW,L"STATIC",L"",WS_POPUP,
                          40,40,600,300,nullptr,nullptr,GetModuleHandleW(nullptr),nullptr);
    Require(front!=nullptr,"create simulated owner");
    struct Close {~Close(){DestroyWindow(front);front=nullptr;}} close;
    const auto field=CreateWindowExW(WS_EX_NOACTIVATE,L"EDIT",L"",WS_CHILD,0,0,100,20,front,
                                      nullptr,GetModuleHandleW(nullptr),nullptr);
    Require(field&&!IsWindowVisible(front)&&!GetActiveWindow()&&!GetFocus(),"fixture must never activate");
    const std::vector<std::wstring> five{L"测试一",L"Item Two",L"三",L"Four",L"第五项"};
    const PasteAppearance look{2,0,0,0};
    {
        PastePopup picker;
        const auto show=[&](const std::vector<std::wstring>& items,std::size_t selected){
            const auto initial=frames;
            Require(picker.Show(front,field,items,selected,look),"Show returned false");
            VerifyVisible(initial);
        };
        show(five,0);
        const auto selectedFrame=signature;
        Require(size.cy==235,"five-row height");
        show(five,4);
        Require(signature!=selectedFrame,"moving selection must repaint");
        picker.Hide();
        Require(!IsWindowVisible(popup)&&!GetActiveWindow()&&!GetFocus(),"failed to hide");
        show({},0);
        Require(size.cy<235,"empty prompt should fit a short pane");
        picker.Hide();
        Require(!IsWindowVisible(popup),"failed to hide empty state");
        show(five,five.size());
        Require(signature!=selectedFrame&&size.cy==235,"no-selection frame must be distinct");
        show(five,0);
        Require(signature==selectedFrame,"same focus and repeated Show should redraw the first row");
        std::vector<std::wstring> many;
        for(int i=0;i<50;++i)many.push_back(L"演示记录 "+std::to_wstring(i+1));
        show(many,0);
        const auto startFrame=signature;
        for(std::size_t i=1;i<many.size();++i){
            const auto previous=signature;
            show(many,i);
            Require(size.cy==235&&signature!=previous,"50-item selection advances without growing");
        }
        show(many,0);
        Require(signature==startFrame,"wrap starts again at most recent text");
        show(many,many.size());
        Require(signature!=startFrame,"no auto selection after protected clipboard data");
        show(many,3);
        const auto before=frames;
        SendMessageW(popup,WM_TIMER,paste_view::ScrollTimer,0);
        VerifyVisible(before);
        picker.Hide();
        const auto hiddenAt=frames;
        SendMessageW(popup,WM_TIMER,paste_view::ScrollTimer,0);
        Require(frames==hiddenAt&&!IsWindowVisible(popup),"queued animation cannot reopen hidden popup");
        for(auto custom:{PasteAppearance{2,0,0,0,0,11,260,20,0xffffff},
                         PasteAppearance{2,0,0,0,28,18,480,100,0x000000}}){
            const auto beforeStyle=frames;
            Require(picker.Show(front,field,many,49,custom),"extreme style values");
            VerifyVisible(beforeStyle,custom.width);
            Require(size.cy==70+5*(custom.fontSize+20),"height follows font within five-row viewport");
        }
        const auto owner=front;
        front=nullptr;
        const bool accepted=picker.Show(owner,field,five,0,look);
        front=owner;
        Require(!accepted&&!IsWindowVisible(popup),"focus loss should dismiss the popup");
        show(five,2);
    }
    Require(!IsWindow(popup)&&!GetActiveWindow()&&!GetFocus(),"window lifetime or focus leak");
    std::puts("PASS: private desktop popup Show/Present/Hide, 50 items in 5 rows, scroll timer, styles, topmost, focus loss, no activation");
}
}
int main(){
    wchar_t name[100]{};
    swprintf_s(name,L"LensPasteFixture-%lu-%llu",GetCurrentProcessId(),GetTickCount64());
    // No DESKTOP_SWITCHDESKTOP permission, no input desktop queries.
    SetLastError(0);
    const HDESK desk=CreateDesktopW(name,nullptr,nullptr,0,
        DESKTOP_CREATEWINDOW|DESKTOP_READOBJECTS|DESKTOP_WRITEOBJECTS|DESKTOP_CREATEMENU,nullptr);
    if(!desk||GetLastError()==ERROR_ALREADY_EXISTS){if(desk)CloseDesktop(desk);return 2;}
    int result=0;
    std::thread worker([&]{
        try{fixture::Run(desk,name);}
        catch(const std::exception& e){std::fprintf(stderr,"FAIL: %s (%lu)\n",e.what(),GetLastError());result=1;}
    });
    worker.join();
    CloseDesktop(desk);
    return result;
}

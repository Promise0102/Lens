// Run the actual Rust manager on a fresh, non-input desktop. No engine,
// global hotkeys, system clipboard, live preferences or network services.
#include "platform/windows/manager_window.h"
#include "apps/shell/desktop_ffi.h"
#include <commctrl.h>
#include <cstdlib>
#include <psapi.h>
#include <iostream>
#include <thread>

// The Rust static library contains WinMain too. This fixture must never
// initialize the real desktop services, even if its entry point changes.
extern "C" LensOwnedDesktop lens_native_create_desktop(HINSTANCE,LensStartup) noexcept {
    std::abort();
}

namespace {
using namespace lume;
using platform::windows::ManagerWindow;
thread_local ManagerWindow* current=nullptr;
thread_local ULONGLONG started=0,readyAt=0;
thread_local int stage=0;
thread_local bool failed=false;
void Check(bool ok,const char* label) {
    if(!ok){std::cerr<<"failed: "<<label<<"\n";failed=true;}
}
void Sample(const char* stageName){
    PROCESS_MEMORY_COUNTERS_EX info{};
    info.cb=sizeof(info);
    if(GetProcessMemoryInfo(GetCurrentProcess(),reinterpret_cast<PROCESS_MEMORY_COUNTERS*>(&info),sizeof(info))){
        std::cout<<stageName<<" privateKiB="<<info.PrivateUsage/1024<<" workingSetKiB="<<info.WorkingSetSize/1024<<"\n";
    }
}
// This subclass only lives on our test-thread HWND during a synchronous
// geometry check. Force an ordinary client hit so the application's own
// HTTRANSPARENT reply cannot hide a broken (opaque) corner in the DIB.
LRESULT CALLBACK ClientHit(HWND hwnd,UINT message,WPARAM w,LPARAM l,UINT_PTR,DWORD_PTR){
    if(message==WM_NCHITTEST)return HTCLIENT;
    return DefSubclassProc(hwnd,message,w,l);
}
// Exercise the surface that Windows actually created. A DIB-only snapshot
// cannot catch a frame submitted via the opaque HWND/BitBlt path. These
// checks never acquire a desktop DC or read any pixels from the monitor.
void CheckPresentation(HWND hwnd){
    DWORD pid=0;
    if(GetWindowThreadProcessId(hwnd,&pid)!=GetCurrentThreadId()||pid!=GetCurrentProcessId()){
        Check(false,"test must own the manager window");
        return;
    }
    Check((GetWindowLongPtrW(hwnd,GWL_EXSTYLE)&WS_EX_LAYERED)!=0,"per-pixel layered manager surface");
    BYTE opacity=0;DWORD mode=0;COLORREF key=0;
    Check(!GetLayeredWindowAttributes(hwnd,&key,&opacity,&mode),
          "no color key or whole-window opacity in place of per-pixel alpha");
    Check(GetClassLongPtrW(hwnd,GCLP_HBRBACKGROUND)==0,"no opaque class background at the corners");
    Check(SendMessageW(hwnd,WM_ERASEBKGND,0,0)!=0,"no default white client erase");
    RECT bounds{};
    if(!GetClientRect(hwnd,&bounds)||bounds.right<100||bounds.bottom<100){
        Check(false,"valid client size");
        return;
    }
    const auto point=[&](LONG x,LONG y){
        POINT pt{x,y};
        Check(ClientToScreen(hwnd,&pt)!=FALSE,"convert test coordinates");
        return pt;
    };
    const auto hit=[&](LONG x,LONG y){
        const auto pt=point(x,y);
        return SendMessageW(hwnd,WM_NCHITTEST,0,MAKELPARAM(pt.x,pt.y));
    };
    const LONG w=bounds.right,h=bounds.bottom;
    for(const auto x:{1L,w-2})for(const auto y:{1L,h-2})
        Check(hit(x,y)==HTTRANSPARENT,"rounded corner cutout must not resize the window");
    Check(hit(w/2,h/2)==HTCLIENT,"interior remains interactive");
    Check(hit(1,h/2)==HTLEFT&&hit(w-2,h/2)==HTRIGHT&&
          hit(w/2,1)==HTTOP&&hit(w/2,h-2)==HTBOTTOM,"interior side grips still resize");

    // A fully clipped paint used to mark an otherwise healthy renderer
    // permanently failed. PageReady alone cannot detect that state. A clock
    // tick is handled only by a live, visible renderer, with no user input.
    constexpr UINT_PTR managerClock=21; // rust/lens-shell/src/manager.rs
    Check(ValidateRect(hwnd,nullptr)!=FALSE,"empty the update region");
    SendMessageW(hwnd,WM_PAINT,0,0);
    SendMessageW(hwnd,WM_TIMER,managerClock,0);
    Check(GetUpdateRect(hwnd,nullptr,FALSE)!=0,"empty clip permits subsequent repaint");
    UpdateWindow(hwnd);
    Check(!GetUpdateRect(hwnd,nullptr,FALSE),"normal paint consumed the dirty region");
    if(!SetWindowSubclass(hwnd,ClientHit,1,0)){
        Check(false,"install isolated alpha probe");
        return;
    }
    Check(hit(1,1)==HTCLIENT,"test overrides the geometric hit mask");
    // USER32 tests the submitted surface before sending WM_NCHITTEST.
    // Query only known points of this synthetic non-input desktop window.
    for(const auto x:{1L,w-2})for(const auto y:{1L,h-2})
        Check(WindowFromPoint(point(x,y))!=hwnd,"transparent outer pixels in submitted frame");
    Check(WindowFromPoint(point(w/2,12))==hwnd,"empty title area keeps a draggable alpha floor");
    Check(WindowFromPoint(point(w/2,h/2))==hwnd,"middle of submitted frame remains interactive");
    Check(RemoveWindowSubclass(hwnd,ClientHit,1)!=FALSE,"remove isolated alpha probe");
}
void CALLBACK Tick(HWND,UINT,UINT_PTR,DWORD) {
    if(!current)return;
    if(GetTickCount64()-started>10000){
        Check(false,"native manager readiness");
        if(current->Handle())current->RequestClose();else PostQuitMessage(1);
        return;
    }
    const auto hwnd=current->Handle();
    if(!hwnd||!readyAt||GetTickCount64()-readyAt<200)return;
    Check(current->PageReady(),"native manager ready");
    Check(!GetModuleHandleW(L"WebView2Loader.dll")&&!GetModuleHandleW(L"EmbeddedBrowserWebView.dll"),"no browser DLL");
    if(stage==0){
        Sample("ready");
        Check(IsWindowVisible(hwnd)!=FALSE,"visible first frame");
        CheckPresentation(hwnd);
        current->Post(LR"({"version":1,"type":"clipboard-count","count":3})");
        current->SetGameCovered(true);
    }else if(stage==1){
        current->SetGameCovered(false);
        Check(current->SetInterfaceScale(70),"DPI layout");
        current->Present();
    }else if(stage==2){
        CheckPresentation(hwnd);
        Check(current->SetInterfaceScale(75),"restore scale");
    }else if(stage==3){
        CheckPresentation(hwnd);
        current->RequestClose();
    }
    ++stage;
}
bool Run(){
    ManagerWindow panel;
    current=&panel;
    // Supply only the UI's synthesized snapshots. Never start the actual
    // desktop material capture service, even at maximum transparency.
    constexpr const wchar_t* scenes[]={
        LR"({"version":1,"type":"home-backdrop-state","material":"liquid-glass","transparency":50,"error":""})",
        LR"({"version":1,"type":"home-backdrop-state","material":"none","transparency":100,"error":""})",
        LR"({"version":1,"type":"home-backdrop-state","material":"acrylic","transparency":0,"error":""})",
    };
    for(int round=0;round!=3;++round){
        stage=0;readyAt=0;started=GetTickCount64();
        const auto timer=SetTimer(nullptr,0,60,Tick);
        if(!timer)return false;
        int ready=0;
        const auto result=panel.Run(GetModuleHandleW(nullptr),[&](ui::PageCommand command){
            if(command==ui::PageCommand::Ready){
                ++ready;readyAt=GetTickCount64();
                std::cout<<"native-ready-ms="<<readyAt-started<<"\n";
                return std::wstring{scenes[round]};
            }
            return std::wstring{};
        });
        KillTimer(nullptr,timer);
        Check(result==0&&ready==1&&stage>=4,"one ready per successful run");
        Check(!panel.Handle()&&!panel.PageReady(),"closed native host");
        Sample("closed");
        if(failed)return false;
    }
    current=nullptr;
    return true;
}
}
int main(){
    auto name=L"LensNativeManagerTest-"+std::to_wstring(GetCurrentProcessId())+L"-"+std::to_wstring(GetTickCount64());
    HDESK desk=CreateDesktopW(name.c_str(),nullptr,nullptr,0,GENERIC_ALL,nullptr);
    if(!desk)return 2;
    bool passed=false;
    std::thread isolated([&]{
        BOOL input=TRUE;DWORD bytes=0;
        if(!SetThreadDesktop(desk)||!GetUserObjectInformationW(GetThreadDesktop(GetCurrentThreadId()),UOI_IO,&input,sizeof(input),&bytes)||input)return;
        passed=Run();
    });
    isolated.join();
    CloseDesktop(desk);
    if(!passed)return 1;
    std::cout<<"PASS isolated Rust manager: per-pixel HWND, rounded hit tests, empty clip, scale, cover, restore, close and reopen without WebView2\n";
}

// Run the actual Rust manager on a fresh, non-input desktop. No engine,
// global hotkeys, system clipboard, live preferences or network services.
#include "platform/windows/manager_window.h"
#include "apps/shell/desktop_ffi.h"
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
        current->Post(LR"({"version":1,"type":"clipboard-count","count":3})");
        current->SetGameCovered(true);
    }else if(stage==1){
        current->SetGameCovered(false);
        Check(current->SetInterfaceScale(70),"DPI layout");
        current->Present();
    }else if(stage==2){
        Check(current->SetInterfaceScale(75),"restore scale");
        current->RequestClose();
    }
    ++stage;
}
bool Run(){
    ManagerWindow panel;
    current=&panel;
    for(int round=0;round!=3;++round){
        stage=0;readyAt=0;started=GetTickCount64();
        const auto timer=SetTimer(nullptr,0,60,Tick);
        if(!timer)return false;
        int ready=0;
        const auto result=panel.Run(GetModuleHandleW(nullptr),[&](ui::PageCommand command){
            if(command==ui::PageCommand::Ready){
                ++ready;readyAt=GetTickCount64();
                std::cout<<"native-ready-ms="<<readyAt-started<<"\n";
            }
            return std::wstring{};
        });
        KillTimer(nullptr,timer);
        Check(result==0&&ready==1&&stage>=3,"one ready per successful run");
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
    std::cout<<"PASS isolated Rust manager: ready, scale, cover, restore, close and reopen without WebView2\n";
}

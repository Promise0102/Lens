// Explicit fake Win32 surface. No system windows, hooks or DWM changes.
#include <windows.h>
#include <dwmapi.h>
#include <array>
#include <cassert>
#include <cstdio>
#include <cwchar>
#include <string>
#include <vector>
#include "apps/shell/system_backdrop.h"

namespace fake {
struct Window {
    const wchar_t* cls;
    const wchar_t* image;
    DWORD pid;
    int backdrop = 0;
    bool visible = true, cloaked = false, denyRead = false, denyWrite = false, discard = false;
    HWND owner = nullptr, content = nullptr;
    RECT rect{20,20,530,740};
    LONG_PTR style = WS_OVERLAPPEDWINDOW | WS_VISIBLE, exStyle = 0;
    int assignments = 0;
};
using Hook = HWINEVENTHOOK;
std::vector<Window> windows;
WINEVENTPROC callback = nullptr;
int hooks=0, writes=0;
bool highContrast=false, failHook=false;
HWND WindowId(unsigned i) { return reinterpret_cast<HWND>(static_cast<UINT_PTR>(i+1)); }
Window& Data(HWND hwnd) { return windows.at(reinterpret_cast<UINT_PTR>(hwnd)-1); }
Hook HookId(unsigned i) { return reinterpret_cast<Hook>(static_cast<UINT_PTR>(i)); }
HANDLE Open(DWORD,BOOL,DWORD pid) { return reinterpret_cast<HANDLE>(static_cast<UINT_PTR>(pid)); }
BOOL Path(HANDLE p,DWORD,wchar_t* out,DWORD* n) {
    for (const auto& w: windows) if(w.pid == reinterpret_cast<UINT_PTR>(p)) {
        *n=static_cast<DWORD>(wcslen(w.image)); wcscpy_s(out,1024,w.image); return TRUE;
    }
    return FALSE;
}
BOOL Close(HANDLE) {return TRUE;}
UINT Directory(wchar_t* out,UINT n){wcscpy_s(out,n,L"C:\\Windows");return 10;}
HWND Root(HWND w,UINT){return Data(w).owner?Data(w).owner:w;}
int Class(HWND hwnd,wchar_t* out,int n){wcscpy_s(out,n,Data(hwnd).cls);return static_cast<int>(wcslen(out));}
DWORD Owner(HWND w,DWORD* pid){*pid=Data(w).pid;return *pid+1;}
DWORD Ours(){return 900;}
HWND Child(HWND w,HWND,const wchar_t*,const wchar_t*){return Data(w).content;}
LONG_PTR Style(HWND hwnd,int index) {
    assert(index==GWL_STYLE||index==GWL_EXSTYLE);
    return index==GWL_STYLE?Data(hwnd).style:Data(hwnd).exStyle;
}
BOOL Rect(HWND hwnd,RECT* out){*out=Data(hwnd).rect;return TRUE;}
BOOL Monitor(HMONITOR,MONITORINFO* info){info->rcMonitor={0,0,1920,1080};return TRUE;}
HMONITOR From(HWND, DWORD){return nullptr;}
HRESULT Read(HWND w,DWORD key,LPVOID data,DWORD n) {
    assert(n==4);
    if (key==DWMWA_CLOAKED) { *static_cast<DWORD*>(data)=Data(w).cloaked;return S_OK; }
    assert(key==DWMWA_SYSTEMBACKDROP_TYPE);
    if (Data(w).denyRead)return E_ACCESSDENIED;
    *static_cast<DWM_SYSTEMBACKDROP_TYPE*>(data)=static_cast<DWM_SYSTEMBACKDROP_TYPE>(Data(w).backdrop);
    return S_OK;
}
HRESULT Set(HWND w,DWORD key,LPCVOID data,DWORD n) {
    assert(key==DWMWA_SYSTEMBACKDROP_TYPE && n==4);
    ++writes; ++Data(w).assignments;
    if(Data(w).denyWrite)return E_ACCESSDENIED;
    if(!Data(w).discard)Data(w).backdrop=*static_cast<const DWM_SYSTEMBACKDROP_TYPE*>(data);
    return S_OK;
}
BOOL Contrast(UINT action,UINT,LPVOID p,UINT) {
    assert(action==SPI_GETHIGHCONTRAST);
    static_cast<HIGHCONTRASTW*>(p)->dwFlags=highContrast?HCF_HIGHCONTRASTON:0;
    return TRUE;
}
BOOL Visible(HWND hwnd) {return Data(hwnd).visible;}
BOOL Minimized(HWND) {return FALSE;}
Hook Register(DWORD first,DWORD last,HMODULE mod,WINEVENTPROC f,DWORD pid,DWORD tid,DWORD flags) {
    assert(!mod&&!pid&&!tid&&flags==(WINEVENT_OUTOFCONTEXT|WINEVENT_SKIPOWNPROCESS));
    if(failHook && first==EVENT_OBJECT_DESTROY)return nullptr;
    callback=f; ++hooks;
    assert((first==EVENT_SYSTEM_FOREGROUND&&first==last)||(first==EVENT_OBJECT_DESTROY&&last==EVENT_OBJECT_HIDE));
    return HookId(first);
}
BOOL Unregister(Hook){--hooks;return TRUE;}
BOOL Enumerate(WNDENUMPROC f,LPARAM p) {
    for(unsigned i=0;i<windows.size();++i) if(!f(WindowId(i),p))return FALSE;
    return TRUE;
}
void Event(unsigned i,DWORD type){
    callback(HookId(type==EVENT_SYSTEM_FOREGROUND?EVENT_SYSTEM_FOREGROUND:EVENT_OBJECT_DESTROY),
             type,WindowId(i),OBJID_WINDOW,CHILDID_SELF,0,0);
}
}
#define OpenProcess fake::Open
#define QueryFullProcessImageNameW fake::Path
#define CloseHandle fake::Close
#define GetSystemWindowsDirectoryW fake::Directory
#define GetAncestor fake::Root
#define GetClassNameW fake::Class
#define GetWindowThreadProcessId fake::Owner
#define GetCurrentProcessId fake::Ours
#define FindWindowExW fake::Child
#define GetWindowLongPtrW fake::Style
#define GetWindowRect fake::Rect
#define GetMonitorInfoW fake::Monitor
#define MonitorFromWindow fake::From
#define DwmGetWindowAttribute fake::Read
#define DwmSetWindowAttribute fake::Set
#define SystemParametersInfoW fake::Contrast
#define IsWindowVisible fake::Visible
#define IsIconic fake::Minimized
#define SetWinEventHook fake::Register
#define UnhookWinEvent fake::Unregister
#define EnumWindows fake::Enumerate
#include "apps/shell/system_backdrop.cpp"
int main() {
    using namespace fake;
    lume::shell::SystemBackdrop service;
    assert(!hooks && !writes);
    service.Configure(15);
    assert(hooks==2 && !service.AppliedMask() && service.UnavailableMask()==5);
    constexpr auto core=L"Windows.UI.Core.CoreWindow";
    constexpr auto explorer=L"C:\\Windows\\Explorer.exe";
    constexpr auto frame=L"C:\\Windows\\System32\\ApplicationFrameHost.exe";
    windows={
      {core,L"C:\\Windows\\SystemApps\\Microsoft.Windows.StartMenuExperienceHost_cw5n1h2txyewy\\StartMenuExperienceHost.exe",1,0},
      {L"CabinetWClass",explorer,2,1},
      {L"ControlCenterWindow",L"C:\\Windows\\System32\\ShellHost.exe",3,2},
      {L"ApplicationFrameWindow",frame,4,4},
      {core,L"C:\\Windows\\ImmersiveControlPanel\\SystemSettings.exe",5},
      {L"ApplicationFrameWindow",frame,4},
      {core,L"C:\\ThirdParty\\SystemSettings.exe",6},
      {L"CabinetWClass",L"C:\\Game\\Explorer.exe",7},
      {L"Other",explorer,2},
      {L"ApplicationFrameWindow",L"C:\\WindowsFault\\System32\\ApplicationFrameHost.exe",8},
      {core,L"C:\\Windows\\SystemApps\\MicrosoftWindows.Client.CBS_cw5n1h2txyewy\\SearchHost.exe",9,1},
      {core,L"C:\\Windows\\SystemApps\\ShellExperienceHost_cw5n1h2txyewy\\ShellExperienceHost.exe",10,1}
    };
    windows[3].content=WindowId(4); windows[4].owner=WindowId(3);
    windows[5].content=WindowId(6); windows[6].owner=WindowId(5);
    // A compact panel appears near the bottom of a full-height transparent
    // host. Its width is small enough to defeat the previous area heuristic.
    windows[2].rect={1524,0,1908,1032};
    windows[10].visible=false; windows[11].cloaked=true;
    windows.push_back({core,L"C:\\Windows\\System32\\ShellHost.exe",3,0});
    windows.push_back({core,L"C:\\Windows\\SystemApps\\Microsoft.Windows.Search_cw5n1h2txyewy\\SearchApp.exe",11,1});
    windows[12].rect={-1920,0,-1536,1032};
    const auto untouched=[&]{
        for(unsigned i: {0u,2u,10u,11u,12u,13u})assert(windows[i].assignments==0);
    };
    for(unsigned i=0;i<windows.size();++i)Event(i,EVENT_OBJECT_SHOW);
    assert(writes==2 && service.AppliedMask()==10 && service.UnavailableMask()==5);
    assert(windows[0].backdrop==0 && windows[1].backdrop==3 && windows[2].backdrop==2 && windows[3].backdrop==3);
    for(int i=4;i<10;++i)assert(windows[i].backdrop==0);
    assert(windows[10].backdrop==1&&windows[11].backdrop==1);
    windows[10].visible=true; windows[11].cloaked=false;
    windows[11].rect={0,0,1920,1080};
    for(unsigned index:{0u,1u,2u,10u,11u,12u,13u}) {
        for(int i=0;i<100;++i)Event(index,EVENT_SYSTEM_FOREGROUND);
        Event(index,EVENT_OBJECT_SHOW);
    }
    untouched();
    assert(writes==2);
    service.Configure(14,4);
    assert(service.UnavailableMask()==4 && service.AppliedMask()==10);
    assert(windows[0].backdrop==0&&windows[1].backdrop==4&&windows[2].backdrop==2);
    windows[1].backdrop=2; // Another app changed a previously styled window.
    Event(1,EVENT_SYSTEM_FOREGROUND);
    assert(windows[1].backdrop==2&&service.UnavailableMask()==6&&service.AppliedMask()==8);
    windows[2].visible=false; Event(2,EVENT_OBJECT_HIDE);
    assert(windows[2].backdrop==2&&service.AppliedMask()==8);
    service.Shutdown();
    assert(!hooks&&windows[1].backdrop==2&&windows[3].backdrop==4);
    untouched();
    windows[2].visible=true;
    windows[3].content=WindowId(6); // Unrelated UWP app, not Settings.
    for(unsigned mask:{1u,4u,5u}){
        service.Configure(mask,3);
        assert(!hooks && !service.AppliedMask() && service.UnavailableMask()==mask);
    }
    windows[1].denyRead=true;
    service.Configure(15,4);
    assert(service.UnavailableMask()==7 && service.AppliedMask()==0);
    service.Shutdown(); windows[1].denyRead=false;
    windows[1].denyWrite=true; service.Configure(15,3);
    assert(service.UnavailableMask()==7 && service.AppliedMask()==0);
    service.Shutdown(); windows[1].denyWrite=false;
    windows[1].discard=true; service.Configure(15,4);
    assert(service.UnavailableMask()==7 && service.AppliedMask()==0);
    service.Shutdown(); windows[1].discard=false;
    windows[1].cloaked=true;service.Configure(2,4);
    assert(!service.AppliedMask()&&!service.UnavailableMask());
    windows[1].cloaked=false;Event(1,EVENT_OBJECT_SHOW);
    assert(windows[1].backdrop==4&&service.AppliedMask()==2);
    // Removing ordinary targets in a legacy configuration restores exactly
    // their own backgrounds and doesn't register observers for flyouts.
    service.Configure(5);
    assert(!hooks && windows[1].backdrop==2 && service.UnavailableMask()==5);
    untouched();

    auto before=windows[1].assignments;
    for(auto flags:std::array<LONG_PTR,3>{WS_EX_LAYERED,WS_EX_TRANSPARENT,WS_EX_TOOLWINDOW}){
        windows[1].exStyle=flags;
        service.Configure(2,3);
        assert(service.UnavailableMask()==2&&!service.AppliedMask());
        service.Shutdown();
    }
    windows[1].exStyle=0;
    windows[1].style=WS_POPUP|WS_VISIBLE;
    service.Configure(2,3);
    assert(service.UnavailableMask()==2&&!service.AppliedMask());
    service.Shutdown();
    assert(before==windows[1].assignments);
    windows[1].style=WS_OVERLAPPEDWINDOW|WS_VISIBLE;
    service.Configure(2,3);
    assert(windows[1].backdrop==3);
    windows[1].exStyle=WS_EX_TRANSPARENT;
    Event(1,EVENT_SYSTEM_FOREGROUND);
    assert(windows[1].backdrop==2 && !service.AppliedMask());
    service.Shutdown();
    windows[1].exStyle=0;
    service.Configure(2,3);
    windows[1].pid=999;windows[1].image=L"C:\\Game\\Explorer.exe";
    service.Configure(0);
    assert(!hooks&&windows[1].backdrop==3); // Never write a recycled HWND.
    failHook=true;
    service.Configure(15);
    assert(!hooks && service.UnavailableMask()==15);
    failHook=false;highContrast=true;
    service.Configure(2);
    assert(!hooks && service.UnavailableMask()==2);
    service.Shutdown();
    assert(!service.AppliedMask()&&!service.UnavailableMask());
    untouched();
    std::puts("PASS: no flyout writes including 384x1032 host, legacy mask, transparent windows, strict owner matching, Explorer and Settings restore, external changes, high contrast, hook cleanup.");
}

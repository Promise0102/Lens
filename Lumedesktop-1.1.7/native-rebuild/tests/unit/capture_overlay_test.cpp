// Run Capture and SampleDesktopCoverage with synthetic HWND metadata only.
// No desktop windows, clipboard, screen contents or running apps are queried.
#include <windows.h>
#include <commctrl.h>
#include <dwmapi.h>
#include <shellapi.h>
#include <algorithm>
#include <cstdio>
#include <cwchar>
#include <filesystem>
#include <functional>
#include <unordered_map>
#include <vector>

namespace mock {
struct Window {
    DWORD pid;
    const wchar_t* cls;
    DWORD style, ex;
    RECT rect;
    HWND handle(){return reinterpret_cast<HWND>(this);}
};
constexpr RECT screen{0,0,1920,1080};
Window widget{1,L"LensWidget",WS_POPUP,0,{10,10,220,160}};
Window app{2,L"Game",WS_POPUP,0,screen};
Window selector{3,L"QtWindow",WS_POPUP,WS_EX_TOPMOST|WS_EX_TOOLWINDOW,screen};
Window shell{4,L"Progman",0,0,screen};
const wchar_t* exe=L"Weixin.exe";
HWND foreground=selector.handle();
std::vector<HWND> stack;
QUERY_USER_NOTIFICATION_STATE notification=QUNS_RUNNING_D3D_FULL_SCREEN;
unsigned reads=0;
inline Window& Meta(HWND hwnd){return *reinterpret_cast<Window*>(hwnd);}
inline DWORD Owner(HWND hwnd,DWORD* pid){if(pid)*pid=Meta(hwnd).pid;return 1;}
inline LONG_PTR Style(HWND hwnd,int field){return field==GWL_STYLE?Meta(hwnd).style:Meta(hwnd).ex;}
inline BOOL Enumerate(WNDENUMPROC proc,LPARAM data){
    for(auto hwnd:stack)if(!proc(hwnd,data))break;
    return TRUE;
}
inline BOOL Path(HANDLE process,wchar_t* name,DWORD* size){
    ++reads;
    const wchar_t* image=reinterpret_cast<ULONG_PTR>(process)==app.pid?L"Game.exe":exe;
    return !wcscpy_s(name,*size,image);
}
inline BOOL Rect(HWND hwnd,RECT* r){*r=Meta(hwnd).rect;return TRUE;}
inline HRESULT Dwm(HWND,DWORD,void*,DWORD){return E_FAIL;}
inline int Region(HWND,HRGN){return ERROR;}
inline HANDLE Prop(HWND,LPCWSTR){return nullptr;}
inline BOOL Display(HMONITOR,MONITORINFO* info){info->rcMonitor=screen;return TRUE;}
inline BOOL Displays(HDC,LPRECT,MONITORENUMPROC proc,LPARAM data){
    return proc(nullptr,nullptr,nullptr,data);
}
}

#define GetForegroundWindow() mock::foreground
#define GetShellWindow() mock::shell.handle()
#define GetWindowThreadProcessId(h,p) mock::Owner(h,p)
#define GetCurrentProcessId() 1u
#define GetAncestor(h,kind) (h)
#define GetClassNameW(h,n,s) wcsncpy_s(n,s,mock::Meta(h).cls,_TRUNCATE)
#define OpenProcess(rights,inherit,pid) reinterpret_cast<HANDLE>(static_cast<ULONG_PTR>(pid))
#define QueryFullProcessImageNameW(p,f,n,s) mock::Path(p,n,s)
#define CloseHandle(h) static_cast<void>(h)
#define GetTickCount64() 1000ULL
#undef GetWindowLongPtrW
#define GetWindowLongPtrW(h,k) mock::Style(h,k)
#define GetWindowRect(h,r) mock::Rect(h,r)
#define GetWindowRgn mock::Region
#define GetPropW mock::Prop
#define EnumWindows mock::Enumerate
#define IsWindowVisible(h) ((h)!=nullptr)
#define IsIconic(h) FALSE
#define IsZoomed(h) FALSE
#define DwmGetWindowAttribute mock::Dwm
#define SHQueryUserNotificationState(out) (*(out)=mock::notification,S_OK)
#define EnumDisplayMonitors mock::Displays
#define GetMonitorInfoW mock::Display
#include "apps/shell/balanced_game_policy.h"

namespace {
using namespace lume::platform::windows;
int failures=0;
void Check(bool actual,const char* name){
    if(!actual){++failures;std::fprintf(stderr,"FAIL: %s\n",name);}
}
void Test(){
    using namespace window_layer;
    using capture_overlay::Image;
    using capture_overlay::Matches;
    using mock::selector;
    constexpr DWORD hints=WS_EX_TOOLWINDOW|WS_EX_TOPMOST;
    for(const wchar_t* process:{L"C:/Windows/ScreenClippingHost.exe",L"SnippingTool.exe",
          L"ScreenSketch.exe",L"Snipaste.exe",L"pixpin.EXE",L"QQScreenShot.exe",L"ShareX.exe",
          L"WeChat.exe",L"Weixin.exe",L"QQ.exe",L"TIM.exe",L"flameshot.exe"})
        Check(Matches(Image(process),WS_POPUP,hints,L"Overlay"),"supported capture popup");
    for(const auto name:{L"snow_shot.exe",L"Snow Shot.exe",L"SNOWSHOT.EXE",L"snow-shot-mini.exe",L"snow_shot_mini.exe"}){
        const auto source=Image(name);
        Check(Matches(source,WS_POPUP,hints,L"Qt6QWindowToolSaveBits"),"Qt Snow Shot selector");
        Check(Matches(source,WS_POPUP|WS_CAPTION,hints|WS_EX_NOACTIVATE,L"Qt6QWindowIcon"),"Snow Shot frame bits");
        Check(!Matches(source,WS_OVERLAPPEDWINDOW,WS_EX_APPWINDOW,L"Qt6QWindowIcon"),"normal Snow Shot settings");
    }
    Check(!Matches(Image(L"other-snow_shot.exe"),WS_POPUP,hints,L"Other"),"strict Snow Shot filename");
    Check(Matches(Image(nullptr),WS_POPUP,0,L"LumeScreenshotEditor"),"native Lens capture");
    Check(Matches(Image(nullptr),WS_POPUP,0,L"WeChatScreenShotWnd"),"explicit class if image unavailable");
    Check(!Matches(Image(L"Game.exe"),WS_POPUP,hints,L"Game"),"borderless game not exempted");
    Check(!Matches(Image(L"NotSnipaste.exe"),WS_POPUP,hints,L"Other"),"no executable substring match");
    Check(!Matches(Image(L"Weixin.exe"),WS_POPUP,WS_EX_APPWINDOW,L"QtWindow"),"normal chat");
    Check(!Matches(Image(L"QQ.exe"),WS_POPUP,0,L"Player"),"chat fullscreen video");
    Check(!Matches(Image(L"PixPin.exe"),WS_OVERLAPPEDWINDOW,WS_EX_TOPMOST,L"Options"),"framed editor");
    Check(!Matches(Image(L"Snipaste.exe"),WS_CHILD,hints,L"ScreenShotWnd"),"child window");

    lume::shell::BalancedGamePolicy policy;
    mock::foreground=mock::app.handle();
    const auto game=Capture();
    Check(game.exclusive&&Protected(mock::screen,game)&&policy.Observe(game,200),"ordinary game enters idle");
    Check(policy.Observe({},350),"Alt+Tab delay retained");
    mock::foreground=selector.handle();
    const auto crop=Capture();
    Check(crop.captureOverlay&&!crop.foreignForeground&&crop.fullscreen.empty()&&!crop.exclusive&&
          !Protected(mock::screen,crop)&&!policy.Observe(crop,400)&&!policy.InFront(),"capture clears stale game suppression");
    mock::notification=QUNS_BUSY;
    mock::foreground=mock::app.handle();
    Check(policy.Observe(Capture(),410)&&policy.InFront(),"game resumes immediately");

    const auto widget=mock::widget.handle();
    windows.emplace(widget,Entry{Kind::Desktop,nullptr,true,false});
    mock::stack={selector.handle(),widget};
    mock::foreground=mock::shell.handle();
    const auto reads=mock::reads;
    SampleDesktopCoverage();
    Check(!windows.at(widget).covered&&!allDesktopCovered,"inactive capture selector cannot cover a widget");
    Check(reads==mock::reads,"foreground and coverage share the bounded image cache");
    mock::stack={selector.handle(),mock::app.handle(),widget};
    SampleDesktopCoverage();
    Check(windows.at(widget).covered&&allDesktopCovered,"ordinary window under a selector still counts");
    mock::stack={selector.handle(),widget};
    selector.ex=WS_EX_APPWINDOW;
    SampleDesktopCoverage();
    Check(windows.at(widget).covered,"chat window restored to a regular app");
    selector.ex=hints;
    selector.pid=7;mock::exe=L"SnippingTool.exe";
    SampleDesktopCoverage();
    Check(!windows.at(widget).covered,"Windows selector excluded from multi-window mask");
    windows.clear();

    // Reproduction: a normal opaque app keeps focus, Qt puts up a full-screen
    // non-activating tool, and the shell announces a D3D session globally.
    selector.pid=8;mock::exe=L"snow_shot.exe";selector.style=WS_POPUP;
    selector.ex=WS_EX_NOACTIVATE|WS_EX_TOPMOST|WS_EX_TOOLWINDOW|WS_EX_LAYERED;
    mock::foreground=mock::app.handle();
    mock::app.rect={310,230,1040,720};
    mock::app.style=WS_OVERLAPPEDWINDOW;
    mock::notification=QUNS_RUNNING_D3D_FULL_SCREEN;
    mock::stack={selector.handle(),mock::app.handle()};
    auto signal=Capture();
    Check(signal.foreignForeground&&signal.exclusive&&signal.fullscreen.empty()&&
        !IsRectEmpty(&signal.foregroundBounds),"reproduces stale QUNS on ordinary foreground");
    ULONGLONG now=100;
    balancedPolicy=[&](const Context& current){return policy.Observe(current,now);};
    Start(false);
    Check(context.captureOverlay&&!balancedIdle&&!balancedPolicyIdle&&
          !context.exclusive&&context.fullscreen.empty(),"non-activating selection cancels global idle");
    for(auto k:{Kind::Desktop,Kind::Island,Kind::Popup}){
        Entry resident{k,nullptr,true,false};
        Check(!Blocked(widget,resident,context),"Dock, component and island stay unblocked");
    }
    // Notification lingers as the selector closes. There is no fullscreen app.
    mock::stack={mock::app.handle()};now+=10;
    Refresh();
    Check(!context.captureOverlay&&!balancedIdle&&!context.exclusive,"stale exclusive signal on dismissal");
    mock::app.rect=mock::screen;mock::app.style=WS_POPUP;now+=100;
    Refresh();Check(balancedIdle,"actual opaque game still parks the desktop");
    selector.rect={500,420,980,580};mock::stack={selector.handle(),mock::app.handle()};
    now+=10;Refresh();Check(balancedIdle&&!context.captureOverlay,"floating toolbar is not a capture session");
    selector.rect={-1920,0,1920,1080};
    now+=10;Refresh();Check(!balancedIdle&&context.captureOverlay,"selector spanning screens cancels game hold");
    mock::foreground=selector.handle();selector.ex=WS_EX_TOOLWINDOW|WS_EX_TOPMOST;
    now+=10;Refresh();Check(!balancedIdle&&context.captureOverlay,"opaque active capture bypasses policy");
    mock::foreground=mock::app.handle();mock::stack={mock::app.handle()};now+=1;
    Refresh();Check(balancedIdle&&!context.captureOverlay,"game protection restored");
    pauseFullscreen=false;policy.Configure(false,{});Refresh();
    Check(!balancedIdle&&!balancedPolicyIdle&&ResumeDrawing(context),"performance setting keeps drawing");
    pauseFullscreen=true;policy.Configure(true,{});Refresh();
    Check(balancedIdle&&!ResumeDrawing(context),"performance setting can re-enable pause");
    Stop();
}
}
int main(){
    Test();
    if(!failures)std::puts("PASS: simulated screenshot selection, coverage, game idle and recovery.");
    return failures?1:0;
}

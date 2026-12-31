// A scripted Windows message pump for the actual paste worker. All HWNDs,
// virtual key state, clipboard formats, focus, timers and actions are fakes.
// No native listener, desktop, COM server, credentials, or clipboard access.
#include "platform/windows/paste_history.h"
#include "platform/windows/paste_popup.h"
#include "core/paste_selection.h"
#include <windows.h>
#include <wtsapi32.h>
#include <objbase.h>
#include <uiautomation.h>
#include <wrl/client.h>
#include <array>
#include <atomic>
#include <chrono>
#include <cstdio>
#include <cwchar>
#include <deque>
#include <future>
#include <iterator>
#include <mutex>
#include <set>
#include <thread>
#include <utility>

namespace fake {
template<class T> T token(UINT_PTR n){return reinterpret_cast<T>(n);}
const HWND owner=token<HWND>(0x250),front=token<HWND>(0x300),editor=token<HWND>(0x301);
HWND focus=editor,window=front;
WNDPROC procedure=nullptr;
HOOKPROC keyboard=nullptr,mouse=nullptr;
int attached=0,removed=0,countChanges=0;
lume::platform::windows::PasteHistory* history=nullptr;
std::deque<MSG> posted;
std::set<UINT_PTR> timers;
ULONGLONG now=1;
std::array<bool,256> keys{};
bool locked=false,available=true,password=false,secret=false,visible=false,defer=false;
PTP_SIMPLE_CALLBACK deferred=nullptr;
void* deferredArg=nullptr;
int element=125,failures=0,attempts=0,delivered=0,native=0,textRequests=0,shows=0;
std::vector<std::wstring> rows;
std::size_t selected=0;
std::wstring text=L"not loaded at startup",typed;
enum class Kind {Text,Image,Excluded,Disallowed,Files};
Kind kind=Kind::Text;
DWORD seq=1,deny=0;
std::promise<void> start,done;
void Test();
void Check(bool pass,const char* label){
    if(!pass){++failures;std::fprintf(stderr,"FAIL %s\n",label);}
}
SHORT Async(int code){return code>=0&&code<256&&keys[code]?static_cast<SHORT>(-32768):0;}
BOOL DesktopName(HANDLE,int,void* p,DWORD n,DWORD* size){
    *size=16;return !wcscpy_s(static_cast<wchar_t*>(p),n/sizeof(wchar_t),locked?L"Winlogon":L"Default");
}
DWORD Thread(HWND hwnd,DWORD* pid){if(pid)*pid=3;return hwnd?7:0;}
BOOL Gui(DWORD,GUITHREADINFO* info){info->hwndFocus=focus;info->hwndActive=front;return TRUE;}
int Name(HWND,LPWSTR p,int length){return wcscpy_s(p,length,L"Edit")?0:4;}
UINT Format(LPCWSTR name){
    if(!wcscmp(name,L"ExcludeClipboardContentFromMonitorProcessing"))return 60001;
    if(!wcscmp(name,L"CanIncludeInClipboardHistory"))return 60002;
    return 60003;
}
BOOL Has(UINT f){
    return (f==CF_UNICODETEXT&&kind!=Kind::Image&&kind!=Kind::Files)||
        (f==CF_DIB&&kind==Kind::Image)||(f==CF_HDROP&&kind==Kind::Files)||
        (f==60001&&kind==Kind::Excluded)||(f==60002&&kind==Kind::Disallowed);
}
HANDLE Data(UINT f){
    if(f==60002)return &deny;
    ++textRequests;return const_cast<wchar_t*>(text.c_str());
}
SIZE_T Size(void* h){return h==&deny?sizeof(DWORD):(text.size()+1)*sizeof(wchar_t);}
UINT Input(UINT n,INPUT* events,int){
    ++attempts;
    bool ctrl=keys[VK_CONTROL];
    for(UINT i=0;i<n;++i){
        const auto& event=events[i].ki;
        if(event.wVk==VK_CONTROL){ctrl=(event.dwFlags&KEYEVENTF_KEYUP)==0;continue;}
        if(event.dwFlags&KEYEVENTF_KEYUP)continue;
        if(event.dwFlags&KEYEVENTF_UNICODE){
            Check(!ctrl&&!keys['V'],"historical insert waits for both releases");
            typed+=static_cast<wchar_t>(event.wScan);
        }else if(event.wVk=='V'){
            Check(ctrl,"native paste carries Ctrl");
            ++native;
        }
    }
    return n;
}
BOOL Post(HWND h,UINT msg,WPARAM wp,LPARAM lp){
    MSG m{};m.hwnd=h;m.message=msg;m.wParam=wp;m.lParam=lp;posted.push_back(m);return TRUE;
}
UINT_PTR Arm(HWND,UINT_PTR id,UINT,TIMERPROC){timers.insert(id);return id;}
BOOL Kill(HWND,UINT_PTR id){return timers.erase(id)?TRUE:FALSE;}
ATOM Register(const WNDCLASSW* cls){procedure=cls->lpfnWndProc;return 1;}
HHOOK Hook(int kindId,HOOKPROC proc,HINSTANCE,DWORD){
    if(kindId==WH_MOUSE_LL){
        Check(visible&&!mouse,"mouse subscription only on visible picker");
        ++attached;mouse=proc;
        return token<HHOOK>(2);
    }
    Check(kindId==WH_KEYBOARD_LL,"keyboard registration");keyboard=proc;
    return token<HHOOK>(1);
}
BOOL Unhook(HHOOK h){
    if(h==token<HHOOK>(2)){
        Check(mouse!=nullptr,"wheel listener detached exactly once");
        ++removed;mouse=nullptr;
    }else Check(h==token<HHOOK>(1),"keyboard handle");
    return TRUE;
}
BOOL Work(PTP_SIMPLE_CALLBACK fn,void* arg,PTP_CALLBACK_ENVIRON){
    if(!defer)fn(nullptr,arg);
    else{Check(!deferred,"at most one field lookup at a time");deferred=fn;deferredArg=arg;}
    return TRUE;
}
void Resume(){
    defer=false;
    Check(deferred!=nullptr,"deferred check scheduled");
    if(deferred)std::exchange(deferred,nullptr)(nullptr,std::exchange(deferredArg,nullptr));
}
HRESULT Com(void*,DWORD){return S_OK;}
BOOL Next(MSG*,HWND,UINT,UINT){start.get_future().wait();Test();done.set_value();return FALSE;}
void Pump(){
    for(int i=0;i<100&&!posted.empty();++i){
        const auto m=posted.front();posted.pop_front();procedure(m.hwnd,m.message,m.wParam,m.lParam);
    }
    Check(posted.empty(),"message queue drained");
}
void Tick(unsigned ms){
    while(ms){
        const auto step=std::min(25u,ms);
        now+=step;ms-=step;
        const auto current=timers;
        for(auto id:current)if(timers.count(id))procedure(owner,WM_TIMER,id,0);
        Pump();
    }
}
bool Key(DWORD key,bool press){
    KBDLLHOOKSTRUCT k{};k.vkCode=key;k.time=static_cast<DWORD>(now);
    const bool handled=keyboard(HC_ACTION,press?WM_KEYDOWN:WM_KEYUP,reinterpret_cast<LPARAM>(&k))!=0;
    // WH_KEYBOARD_LL runs *before* Windows publishes the new physical state.
    if(!handled){
        if(key=='V'&&press&&keys[VK_CONTROL])++delivered;
        keys[key]=press;
        if(key==VK_LCONTROL)keys[VK_CONTROL]=press;
    }
    Pump();return handled;
}
bool Wheel(int delta,UINT message=WM_MOUSEWHEEL,DWORD flags=0){
    if(!mouse)return false;
    MSLLHOOKSTRUCT m{};
    m.mouseData=static_cast<DWORD>(static_cast<WORD>(delta))<<16;m.flags=flags;
    const bool consumed=mouse(HC_ACTION,message,reinterpret_cast<LPARAM>(&m))!=0;
    Pump();return consumed;
}
void Copy(std::wstring value,Kind type=Kind::Text){
    text=std::move(value);kind=type;++seq;procedure(owner,WM_CLIPBOARDUPDATE,0,0);Pump();
}
void Press(){Key(VK_LCONTROL,true);Key('V',true);}
void Hold(){Press();Tick(450);}
void Again(){Key('V',false);Key('V',true);Tick(35);}
void Release(bool ctrlFirst=false){
    if(ctrlFirst){Key(VK_LCONTROL,false);Key('V',false);}
    else{Key('V',false);Key(VK_LCONTROL,false);}
    Tick(100);
}
void Quiet(){attempts=delivered=native=shows=0;typed.clear();rows.clear();}
}

namespace lume::platform::windows {
struct PastePopup::Impl{};
PastePopup::PastePopup() noexcept=default;
PastePopup::~PastePopup()=default;
bool PastePopup::Show(HWND fg,HWND field,const std::vector<std::wstring>& list,
                      std::size_t index,const PasteAppearance&){
    fake::Check(fg==fake::front&&(!fake::focus||field==fake::focus),"popup target");
    fake::visible=true;fake::rows=list;fake::selected=index;++fake::shows;return true;
}
void PastePopup::Hide(){fake::visible=false;}
}

#undef GetWindowLongPtrW
#define GetWindowLongPtrW(h,style) (fake::password?ES_PASSWORD:0)
#define GetForegroundWindow() fake::window
#define GetGUIThreadInfo fake::Gui
#define GetClassNameW fake::Name
#define GetWindowThreadProcessId fake::Thread
#define IsWindowVisible(h) ((h)!=nullptr)
#define IsWindowEnabled(h) ((h)!=nullptr)
#define OpenInputDesktop(a,b,c) fake::token<HDESK>(1)
#define CloseDesktop(h) static_cast<void>(h)
#define GetUserObjectInformationW fake::DesktopName
#define GetAsyncKeyState fake::Async
#define GetTickCount64() fake::now
#define RegisterClipboardFormatW fake::Format
#define IsClipboardFormatAvailable fake::Has
#define OpenClipboard(h) (fake::available)
#define CloseClipboard() static_cast<void>(0)
#define GetClipboardData fake::Data
#define GetClipboardSequenceNumber() fake::seq
#define GlobalSize fake::Size
#define GlobalLock(ptr) static_cast<void*>(ptr)
#define GlobalUnlock(ptr) static_cast<void>(ptr)
#define SendInput fake::Input
#define SetTimer fake::Arm
#define KillTimer fake::Kill
#define PostMessageW fake::Post
#define CallNextHookEx(a,b,c,d) 0
#define RegisterClassW fake::Register
#define GetModuleHandleW(x) fake::token<HINSTANCE>(1)
#define CreateWindowExW(...) fake::owner
#define WTSRegisterSessionNotification(...) TRUE
#define WTSUnRegisterSessionNotification(x) static_cast<void>(x)
#define AddClipboardFormatListener(x) TRUE
#define RemoveClipboardFormatListener(x) static_cast<void>(x)
#define SetWindowsHookExW fake::Hook
#define GetMessageW fake::Next
#define UnhookWindowsHookEx fake::Unhook
#define TranslateMessage(x) static_cast<void>(x)
#define DispatchMessageW(x) static_cast<void>(x)
#define PostQuitMessage(x) static_cast<void>(0)
#define DestroyWindow(x) static_cast<void>(x)
#define UnregisterClassW(c,m) static_cast<void>(m)
#define DefWindowProcW(h,m,w,l) 0
#define CoInitializeEx fake::Com
#define CoUninitialize() static_cast<void>(0)
#define TrySubmitThreadpoolCallback fake::Work
#include "worker-port.inl"

namespace fake {
void TestWheel(){
    Quiet();Check(!mouse&&!Wheel(120)&&attached==removed,"idle does not subscribe to mouse events");
    Press();Tick(175);Check(!mouse&&!Wheel(-120),"no listener before hold threshold");
    Tick(280);Check(mouse&&visible&&selected==0,"long press attaches wheel listener");
    Check(!Wheel(120,WM_MOUSEHWHEEL)&&!Wheel(120,WM_MOUSEMOVE)&&!Wheel(120,WM_MOUSEWHEEL,LLMHF_INJECTED),
          "nonvertical and synthetic input stays native");
    const auto first=shows;
    Check(Wheel(-30)&&Wheel(-30)&&Wheel(-59)&&selected==0&&shows==first,"partial motion consumed without repaint");
    Check(Wheel(-1)&&selected==1&&shows==first+1,"precise delta threshold");
    Key('V',false);
    Check(visible&&Wheel(240)&&selected==4,"hold only Ctrl, multi-notch wrap");
    Check(Wheel(-120)&&selected==0,"next wraps to newest");
    Key('V',true);Check(selected==1,"V and wheel share one selection");
    Check(Wheel(-240)&&selected==3,"wheel while V held");
    const auto value=rows[selected];
    Key(VK_LCONTROL,false);Check(!Wheel(-120)&&!attempts,"no scroll interception after Ctrl-up");
    Key('V',false);Tick(100);
    Check(!visible&&!mouse&&!native&&typed==value&&removed==attached,"both keys up insert once and detach");
    Quiet();Hold();Wheel(-120);Key(VK_ESCAPE,true);Key(VK_ESCAPE,false);Release();
    Check(!mouse&&!visible&&!attempts,"escape cancels wheel selection");
    Quiet();Hold();window=token<HWND>(0x353);
    Check(!Wheel(-120),"changed foreground does not consume");
    Tick(75);Release();window=front;
    Check(!mouse&&!visible&&!attempts,"target change cancels and detaches");
    Quiet();Copy(L"unreadable",Kind::Excluded);Hold();
    Check(mouse&&selected==rows.size()&&Wheel(-120)&&selected==0,"explicit wheel selects safe history");
    const auto newest=rows.front();Release();
    Check(typed==newest&&!native&&!mouse,"excluded live data never inserted by wheel");
}
void TestLimits(){
    Quiet();Check(history->Count()==5,"default capacity");
    int before=countChanges;
    history->SetLimit(60);
    for(int i=0;i<60;++i)Copy(std::to_wstring(i));
    Check(history->Count()==50&&countChanges==before+45,"only count changes wake the UI");
    Hold();
    Check(visible&&rows.size()==50&&rows[0]==L"59"&&rows[49]==L"10","restore newest 50");
    Check(Wheel(120)&&selected==49,"full global index past visible rows");
    Release();Check(typed==L"10"&&!mouse,"oldest selection can be committed");
    Quiet();Hold();Wheel(120);before=countChanges;
    history->SetLimit(3);
    Check(history->Count()==3&&countChanges==before+1,"shrink is synchronous");
    Release();Check(!visible&&!mouse&&!attempts,"shrinking cancels stale gesture");
    Hold();
    Check(rows.size()==3&&rows[0]==L"59"&&rows.back()==L"57","shrink retains newest values");
    history->Clear();
    Check(history->Count()==0&&countChanges==before+2,"clear publishes zero immediately");
    Pump();Release();Check(!visible&&!mouse&&!attempts,"clear cancels an active choice");
    const auto original=textRequests;
    procedure(owner,WM_CLIPBOARDUPDATE,0,0);Hold();
    Check(rows.empty()&&mouse&&Wheel(120)&&textRequests==original,"clear leaves system clipboard alone");
    Release();
    history->SetLimit(-5);Pump();Copy(L"one");Copy(L"two");Hold();
    Check(rows.size()==1&&rows.front()==L"two"&&Wheel(-120)&&selected==0,"minimum limit");
    Release();history->SetLimit(5);history->Clear();Pump();
    available=false;Copy(L"stale");history->Clear();available=true;
    Tick(200);Hold();Check(rows.empty()&&history->Count()==0,"clear suppresses a pending retry");Release();
    Copy(L"next");Hold();Check(rows.size()==1&&rows.front()==L"next","new copy after clear");Release();
}
void Test(){
    Check(procedure&&keyboard&&!textRequests,"startup avoids reading clipboard");
    Hold();Check(visible&&rows.empty()&&textRequests==0,"hold immediately after restart shows empty state");
    Release();Check(typed.empty()&&!native&&!delivered,"empty state inserts nothing");
    Quiet();Press();Tick(75);Release();
    Check(native+delivered==1&&!shows,"short paste without history");
    for(const auto* str:{L"old",L"two",L"three",L"four",L"five",L"six",L"five"})Copy(str);
    Quiet();Hold();Check(visible&&rows.size()==5&&rows[0]==L"five"&&rows[1]==L"six"&&selected==0,"five unique newest");
    Key('V',true);Tick(100);Check(selected==0,"ignore auto-repeat");
    Again();Check(selected==1&&visible,"second V selects previous text");
    Key(VK_LCONTROL,false);Tick(35);Check(typed.empty()&&visible,"do not submit until both are released");
    Key('V',false);Tick(100);Check(!visible&&typed==L"six"&&!native&&!delivered,"selected text delivered once");
    Quiet();Hold();Release();Check(native==1&&!delivered&&typed.empty(),"current selection uses native paste");
    Quiet();Press();Tick(120);Release();Check(native==1&&!delivered&&!shows,"short normal text paste");
    Quiet();Press();Tick(55);Release(true);Check(native==1&&!delivered&&!shows,"short paste also works releasing Ctrl first");
    Quiet();Key(VK_SHIFT,true);Hold();Release();Key(VK_SHIFT,false);
    Check(delivered==1&&!shows&&!attempts,"Ctrl+Shift+V stays native");
    Quiet();Key(VK_LCONTROL,true);KBDLLHOOKSTRUCT injected{};injected.vkCode='V';injected.flags=LLKHF_INJECTED;
    Check(keyboard(HC_ACTION,WM_KEYDOWN,reinterpret_cast<LPARAM>(&injected))==0,"ignore injected key");
    Tick(450);Key(VK_LCONTROL,false);Check(!shows&&!attempts,"no feedback loop on simulated input");
    for(const auto type:{Kind::Image,Kind::Files,Kind::Excluded,Kind::Disallowed}){
        Quiet();const int before=textRequests;
        Copy(L"never-read",type);Hold();
        Check(textRequests==before&&visible&&rows.size()==5&&rows.front()==L"five"&&selected==rows.size(),
              "non-current clipboard can browse without implicit selection");
        Release();Check(typed.empty()&&!native&&!delivered,"do not paste stale entry implicitly");
        Quiet();Hold();Again();Check(visible&&selected==0,"first explicit V picks newest safe text");
        Release();Check(!native&&!delivered&&typed==L"five","history-only explicit insertion");
        Quiet();Press();Tick(50);Release();Check(!shows&&native+delivered==1,"short non-text/sensitive paste passthrough");
    }
    Quiet();Copy(L"changed");Hold();Check(visible,"opened for clipboard mutation");
    Copy(L"different");Release();Check(!visible&&!attempts,"clipboard changed cancels selection");
    Quiet();Hold();focus=token<HWND>(0x302);Tick(50);Release();focus=editor;
    Check(!visible&&!attempts,"focus change cancels selection");
    Quiet();Hold();window=token<HWND>(0x400);Tick(50);Release();window=front;
    Check(!visible&&!attempts,"app change cancels selection");
    Quiet();Hold();Again();Key(VK_ESCAPE,true);Key(VK_ESCAPE,false);Release();
    Check(!visible&&!attempts,"Escape cancels selection");
    Quiet();secret=true;Hold();Release();secret=false;Check(!visible&&!shows&&typed.empty(),"UIA password privacy");
    Quiet();password=true;Hold();Release();password=false;Check(!visible&&!shows&&typed.empty(),"native password privacy");
    Quiet();Hold();element++;Release();Check(!visible&&!attempts,"UIA identity change cancels commit");
    Quiet();defer=true;Hold();
    Check(visible&&rows.empty()&&!attempts,"slow field check shows a content-free placeholder");
    Resume();Tick(50);Check(visible&&rows.size()==5,"ready field check shows history");Release();
    Quiet();defer=true;Hold();secret=true;Resume();Tick(50);Release();secret=false;
    Check(!visible&&rows.empty()&&!attempts,"late password result never exposes history");
    Quiet();defer=true;Hold();Release();Resume();Tick(100);
    Check(!visible&&rows.empty()&&!attempts,"late field result cannot paste or reopen a released gesture");
    Quiet();kind=Kind::Text;text=L"queued-copy";++seq;Press();Tick(50);
    procedure(owner,WM_CLIPBOARDUPDATE,0,0);Tick(400);
    Check(visible&&rows.size()==5&&rows.front()==text&&selected==0,"clipboard change message may trail V-down");
    Release();
    Quiet();available=false;Copy(L"retry");Tick(45);available=true;Tick(90);
    Hold();Check(visible&&!rows.empty()&&rows[0]==L"retry","busy clipboard retries");Release();
    Quiet();locked=true;procedure(owner,WM_WTSSESSION_CHANGE,WTS_SESSION_LOCK,0);
    const int before=textRequests;
    Copy(L"private");locked=false;procedure(owner,WM_WTSSESSION_CHANGE,WTS_SESSION_UNLOCK,0);
    Hold();Check(visible&&rows.empty()&&textRequests==before,"locked data never recorded; unlock starts empty");Release();
    Quiet();Copy(L"simulated");focus=nullptr;Hold();Check(visible,"temporarily missing child focus");Release();focus=editor;
    for(int j=0;j<5;++j)Copy(std::to_wstring(j));
    TestWheel();TestLimits();
    Check(!mouse&&attached==removed,"all mouse listeners detached");
}
}
int main(){
    lume::platform::windows::PasteHistory history;
    fake::history=&history;
    history.SetChanged([]{++fake::countChanges;});
    history.SetLimit(5);
    if(!history.Enable())return 2;
    fake::start.set_value();
    if(fake::done.get_future().wait_for(std::chrono::seconds(6))!=std::future_status::ready)return 3;
    history.Disable();fake::Check(history.Count()==0,"disabled count");
    if(fake::failures)return 1;
    std::puts("PASS isolated worker: gated wheel lifecycle, fractional scroll, V cycling, 50 entries, limit/clear callbacks, privacy, focus and lock.");
    return 0;
}

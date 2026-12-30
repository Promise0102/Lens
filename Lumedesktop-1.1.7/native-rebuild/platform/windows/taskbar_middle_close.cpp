#include "platform/windows/taskbar_middle_close.h"
#include <windows.h>
#include <appmodel.h>
#include <dwmapi.h>
#include <ole2.h>
#include <shellapi.h>
#include <shlobj.h>
#include <shobjidl.h>
#include <propkey.h>
#include <uiautomation.h>
#include <wrl/client.h>
#include <atomic>
#include <chrono>
#include <condition_variable>
#include <cstdint>
#include <cwctype>
#include <future>
#include <mutex>
#include <string>
#include <string_view>
#include <thread>
#include <utility>
#include <vector>

namespace lume::platform::windows {
namespace taskbar_middle {
using namespace std::chrono_literals;
using Microsoft::WRL::ComPtr;
using View=std::wstring_view;

bool Same(View a,View b){
    return !a.empty()&&a.size()==b.size()&&a.size()<4096&&
        CompareStringOrdinal(a.data(),static_cast<int>(a.size()),b.data(),static_cast<int>(b.size()),TRUE)==CSTR_EQUAL;
}
View Trim(View s){
    while(!s.empty()&&iswspace(s.front()))s.remove_prefix(1);
    while(!s.empty()&&iswspace(s.back()))s.remove_suffix(1);
    return s;
}
bool Prefix(View s,View prefix){return s.size()>=prefix.size()&&Same(s.substr(0,prefix.size()),prefix);}
HWND HandleOf(View value){
    if(!Prefix(value,L"Window:"))return nullptr;
    const auto token=Trim(value.substr(7));
    if(!Prefix(token,L"0x")||token.size()<3||token.size()>2+sizeof(UINT_PTR)*2)return nullptr;
    UINT_PTR result=0;
    for(auto c:token.substr(2)){
        if(c>=L'0'&&c<=L'9')result=result*16+c-L'0';
        else if(c>=L'a'&&c<=L'f')result=result*16+c-L'a'+10;
        else if(c>=L'A'&&c<=L'F')result=result*16+c-L'A'+10;
        else return nullptr;
    }
    return reinterpret_cast<HWND>(result);
}
// Never infer a running program from a pinned shortcut's name. Group labels
// must explicitly describe one running window. Other locales fail open.
View SingleLabel(View name) {
    auto i=name.rfind(L" - ");
    if(i==View::npos)return {};
    auto suffix=Trim(name.substr(i+3));
    if(suffix.empty()||suffix.front()!=L'1')return {};
    std::wstring normalized;
    for(auto c:suffix)if(!iswspace(c)&&c!=0xa0&&c!=0x202f&&c!=0x3000)normalized+=c;
    for(View tail:{L"pinned",L"已固定",L"已釘選",L"已固定到任务栏",L"已釘選到工作列"}){
        if(normalized.size()>tail.size()&&Same(View(normalized).substr(normalized.size()-tail.size()),tail)){
            normalized.resize(normalized.size()-tail.size());
            while(!normalized.empty()&&(normalized.back()==L','||normalized.back()==L'，'||normalized.back()==L'-'))normalized.pop_back();
            break;
        }
    }
    for(View kind:{L"1runningwindow",L"1个正在运行的窗口",L"1个运行的窗口",L"1个运行中窗口",L"1个运行中的窗口",
         L"1个正在运行窗口",L"1个运行窗口",L"1个打开的窗口",L"1個執行中的視窗",L"1個正在執行的視窗",
         L"1個執行中視窗",L"1個正在運行的視窗",L"1個開啟的視窗"})
        if(Same(kind,normalized))return Trim(name.substr(0,i));
    return {};
}
struct Target {
    HWND window=nullptr;
    DWORD pid=0;
    HWND bar=nullptr;
    RECT bounds{};
    std::wstring id;
    explicit operator bool()const{return window&&pid&&bar;}
    bool SameAs(const Target& other)const{
        return *this&&other&&window==other.window&&pid==other.pid&&bar==other.bar&&id==other.id&&EqualRect(&bounds,&other.bounds);
    }
};
bool Click(POINT origin,POINT release,const RECT& bounds,DWORD elapsed,bool modified,int limitX,int limitY){
    return !modified&&elapsed<650&&PtInRect(&bounds,origin)&&PtInRect(&bounds,release)&&
        std::abs(release.x-origin.x)<=limitX&&std::abs(release.y-origin.y)<=limitY;
}
DWORD Owner(HWND w){DWORD pid=0;if(w)GetWindowThreadProcessId(w,&pid);return pid;}
HWND SystemBar(POINT point){
    const auto root=GetAncestor(WindowFromPoint(point),GA_ROOT);
    wchar_t cls[64]{};
    if(!root||!GetClassNameW(root,cls,ARRAYSIZE(cls))||
       (!Same(cls,L"Shell_TrayWnd")&&!Same(cls,L"Shell_SecondaryTrayWnd")))return nullptr;
    const DWORD owner=Owner(root);
    return owner&&owner==Owner(GetShellWindow())?root:nullptr;
}
bool Eligible(HWND window,DWORD pid){
    if(!window||!pid||pid==GetCurrentProcessId()||Owner(window)!=pid||!IsWindowVisible(window)||
       !IsWindowEnabled(window)||GetAncestor(window,GA_ROOT)!=window||!GetWindowTextLengthW(window))return false;
    const auto ex=GetWindowLongPtrW(window,GWL_EXSTYLE);
    if(!(ex&WS_EX_APPWINDOW)&&(GetWindow(window,GW_OWNER)||(ex&(WS_EX_TOOLWINDOW|WS_EX_NOACTIVATE))))return false;
    DWORD cloaked=0;
    if(SUCCEEDED(DwmGetWindowAttribute(window,DWMWA_CLOAKED,&cloaked,sizeof(cloaked)))&&cloaked)return false;
    wchar_t cls[96]{};
    if(!GetClassNameW(window,cls,ARRAYSIZE(cls)))return false;
    if(pid==Owner(GetShellWindow()))return Same(cls,L"CabinetWClass")||Same(cls,L"ExploreWClass");
    for(View skip:{L"Shell_TrayWnd",L"Shell_SecondaryTrayWnd",L"Progman",L"WorkerW",L"Windows.UI.Core.CoreWindow"})
        if(Same(cls,skip))return false;
    return true;
}
struct AppWindow {
    HWND window=nullptr;
    DWORD pid=0;
    std::wstring app,image;
};
std::wstring WindowAppId(HWND window) {
    std::wstring app;
    ComPtr<IPropertyStore> props;
    if(SUCCEEDED(SHGetPropertyStoreForWindow(window,IID_PPV_ARGS(&props)))&&props){
        PROPVARIANT id{};
        if(SUCCEEDED(props->GetValue(PKEY_AppUserModel_ID,&id))&&id.vt==VT_LPWSTR&&id.pwszVal)app=id.pwszVal;
        PropVariantClear(&id);
    }
    return app;
}
AppWindow Identify(HWND window,DWORD pid){
    AppWindow entry{window,pid,WindowAppId(window),{}};
    if(entry.app.empty()&&pid==Owner(GetShellWindow()))entry.app=L"Microsoft.Windows.Explorer";
    if(HANDLE process=OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,FALSE,pid)){
        wchar_t path[2048]{},identity[512]{};
        DWORD count=ARRAYSIZE(path);UINT32 n=ARRAYSIZE(identity);
        const BOOL read=QueryFullProcessImageNameW(process,0,path,&count);
        const auto id=GetApplicationUserModelId(process,&n,identity);
        CloseHandle(process);
        if(read)entry.image.assign(path,count);
        if(entry.app.empty()&&id==ERROR_SUCCESS&&n>1)entry.app=identity;
    }
    return entry;
}
bool AppMatches(const AppWindow& app,View id,View label) {
    if(!app.app.empty())return Same(app.app,id);
    if(app.image.empty())return false;
    if(Same(app.image,id))return true;
    // A shell-generated ID can contain a known-folder GUID followed by
    // the actual relative path. Require both a filename match and a
    // matching executable stem; never use caption substrings.
    const auto file=View(app.image).substr(app.image.find_last_of(L"\\/")+1);
    const auto stem=file.substr(0,file.find_last_of(L'.'));
    if(!Same(stem,label))return false;
    if(Same(file,id)||Same(stem,id))return true;
    if(id.size()>39&&id.front()==L'{'&&id[37]==L'}'&&id[38]==L'\\'){
        const auto suffix=id.substr(38);
        return suffix.size()<app.image.size()&&Same(View(app.image).substr(app.image.size()-suffix.size()),suffix);
    }
    return false;
}
AppWindow SingleApp(const std::vector<AppWindow>& apps,View id,View label){
    AppWindow only;
    if(id.empty()||label.empty())return {};
    for(const auto& item:apps){
        if(!AppMatches(item,id,label))continue;
        if(only.window)return {};
        only=item;
    }
    return only;
}
AppWindow Resolve(View id,View name){
    if(auto window=HandleOf(id)){
        auto pid=Owner(window);
        if(Eligible(window,pid))return {window,pid,{},{}};
        return {};
    }
    if(!Prefix(id,L"Appid:"))return {};
    const auto app=Trim(id.substr(6));
    const auto label=SingleLabel(name);
    if(app.empty()||app.size()>1024||label.empty())return {};
    std::vector<AppWindow> windows;
    const auto collected=EnumWindows([](HWND w,LPARAM data)->BOOL{
        auto& items=*reinterpret_cast<std::vector<AppWindow>*>(data);
        const DWORD pid=Owner(w);
        if(!Eligible(w,pid))return TRUE;
        try{
            if(items.size()>=128)return FALSE;
            items.push_back(Identify(w,pid));
        }catch(...){return FALSE;}
        return TRUE;
    },reinterpret_cast<LPARAM>(&windows));
    if(!collected)return {};
    return SingleApp(windows,app,label);
}
struct Text {
    BSTR data=nullptr;
    ~Text(){SysFreeString(data);}
    View Get()const{return data?View(data,SysStringLen(data)):View{};}
};
struct TaskbarReader{
    ComPtr<IUIAutomation> api;
    ComPtr<IUIAutomationCacheRequest> cache;
    ComPtr<IUIAutomationTreeWalker> walker;
    bool Initialize(){
        if(FAILED(CoCreateInstance(__uuidof(CUIAutomation8),nullptr,CLSCTX_INPROC_SERVER,IID_PPV_ARGS(&api)))||!api)return false;
        ComPtr<IUIAutomation2> limited;
        if(SUCCEEDED(api.As(&limited))&&limited){
            limited->put_ConnectionTimeout(180);limited->put_TransactionTimeout(180);
        }
        if(FAILED(api->get_RawViewWalker(&walker))||!walker||FAILED(api->CreateCacheRequest(&cache))||!cache)return false;
        for(auto prop:{UIA_ClassNamePropertyId,UIA_AutomationIdPropertyId,UIA_NamePropertyId,UIA_ProcessIdPropertyId,
                       UIA_BoundingRectanglePropertyId,UIA_IsEnabledPropertyId,UIA_IsOffscreenPropertyId})
            if(FAILED(cache->AddProperty(prop)))return false;
        return true;
    }
    Target Read(POINT pt,HWND bar){
        const DWORD shell=Owner(bar);
        if(!shell||SystemBar(pt)!=bar)return {};
        ComPtr<IUIAutomationElement> item;
        if(FAILED(api->ElementFromPointBuildCache(pt,cache.Get(),&item)))return {};
        for(int level=0;level<5&&item;++level){
            Text cls;
            int process=0;
            if(FAILED(item->get_CachedProcessId(&process))||static_cast<DWORD>(process)!=shell||
               FAILED(item->get_CachedClassName(&cls.data)))return {};
            if(Same(cls.Get(),L"Taskbar.TaskListButtonAutomationPeer")||Same(cls.Get(),L"Taskbar.TaskListButton")){
                Text id,name;
                BOOL offscreen=TRUE,enabled=FALSE;
                RECT box{};
                if(FAILED(item->get_CachedIsEnabled(&enabled))||!enabled||FAILED(item->get_CachedIsOffscreen(&offscreen))||offscreen||
                   FAILED(item->get_CachedBoundingRectangle(&box))||!PtInRect(&box,pt)||
                   FAILED(item->get_CachedAutomationId(&id.data))||FAILED(item->get_CachedName(&name.data))||
                   id.Get().size()>1100||name.Get().size()>1200)return {};
                const auto target=Resolve(id.Get(),name.Get());
                if(!target.window||SystemBar(pt)!=bar)return {};
                return {target.window,target.pid,bar,box,std::wstring(id.Get())};
            }
            ComPtr<IUIAutomationElement> parent;
            if(FAILED(walker->GetParentElementBuildCache(item.Get(),cache.Get(),&parent)))return {};
            item=std::move(parent);
        }
        return {};
    }
};
bool Modified(){
    for(auto key:{VK_SHIFT,VK_CONTROL,VK_MENU,VK_LWIN,VK_RWIN,VK_LBUTTON,VK_RBUTTON,VK_XBUTTON1,VK_XBUTTON2})
        if(GetAsyncKeyState(key)<0)return true;
    return false;
}
} // namespace taskbar_middle

struct TaskbarMiddleClose::Worker {
    using Target=taskbar_middle::Target;
    struct Request{
        POINT point{};
        HWND bar=nullptr;
        Target expected;
        std::promise<Target> answer;
        ULONGLONG started=0;
    };
    std::atomic<bool> stopping{false},running{false};
    std::atomic<DWORD> listenerId{0};
    std::thread listener,reader;
    std::mutex lock;
    std::condition_variable signal;
    std::shared_ptr<Request> queued;
    HANDLE readerDone=CreateEventW(nullptr,TRUE,FALSE,nullptr);
    HANDLE readerReady=CreateEventW(nullptr,TRUE,FALSE,nullptr);
    HANDLE ready=CreateEventW(nullptr,TRUE,FALSE,nullptr);
    ~Worker(){
        if(readerDone)CloseHandle(readerDone);
        if(readerReady)CloseHandle(readerReady);
        if(ready)CloseHandle(ready);
    }
    // Plain middle button only. UI Automation stays on an independent MTA
    // thread. Overloaded providers never delay ordinary pointer movement.
    static inline thread_local Worker* current=nullptr;
    Target held;
    POINT start{};
    DWORD downAt=0;

    bool Queue(const std::shared_ptr<Request>& request){
        std::lock_guard guard(lock);
        if(stopping||queued)return false;
        queued=request;
        signal.notify_one();
        return true;
    }
    bool Process(WPARAM message,const MSLLHOOKSTRUCT& mouse){
        using namespace taskbar_middle;
        if(mouse.flags&LLMHF_INJECTED)return false;
        if(message==WM_MBUTTONDOWN){
            held={};
            const HWND bar=SystemBar(mouse.pt);
            if(!bar||Modified())return false;
            auto query=std::make_shared<Request>();
            query->bar=bar;query->point=mouse.pt;query->started=GetTickCount64();
            auto reply=query->answer.get_future();
            // Only an identified, running and unambiguous task button can
            // consume this press. Slow UIA and empty space both fail open.
            if(!Queue(query)||reply.wait_for(45ms)!=std::future_status::ready||stopping)return false;
            held=reply.get();
            if(!held)return false;
            start=mouse.pt;downAt=mouse.time;
            return true;
        }
        if(!held)return false;
        auto target=std::exchange(held,Target{});
        if(Click(start,mouse.pt,target.bounds,mouse.time-downAt,Modified(),
                 GetSystemMetrics(SM_CXDRAG),GetSystemMetrics(SM_CYDRAG))&&SystemBar(mouse.pt)==target.bar){
            auto release=std::make_shared<Request>();
            release->point=mouse.pt;release->bar=target.bar;release->expected=std::move(target);
            release->started=GetTickCount64();
            Queue(release);
        }
        return true; // Paired down was consumed. A drag or long press cancels it.
    }
    static LRESULT CALLBACK Mouse(int code,WPARAM msg,LPARAM data)noexcept{
        if(code==HC_ACTION&&current&&!current->stopping&&(msg==WM_MBUTTONDOWN||msg==WM_MBUTTONUP)){
            try{if(current->Process(msg,*reinterpret_cast<const MSLLHOOKSTRUCT*>(data)))return 1;}
            catch(...){current->held={};}
        }
        return CallNextHookEx(nullptr,code,msg,data);
    }
    void Listen(){
        MSG msg{};PeekMessageW(&msg,nullptr,0,0,PM_NOREMOVE);
        listenerId=GetCurrentThreadId();
        if(stopping){SetEvent(ready);return;}
        current=this;
        const auto hook=SetWindowsHookExW(WH_MOUSE_LL,Mouse,GetModuleHandleW(nullptr),0);
        running=hook!=nullptr;
        SetEvent(ready);
        if(hook){
            while(!stopping&&GetMessageW(&msg,nullptr,0,0)>0){
                TranslateMessage(&msg);DispatchMessageW(&msg);
            }
            UnhookWindowsHookEx(hook);
        }
        running=false;current=nullptr;listenerId=0;
    }
    void ResolveRequests(){
        using namespace taskbar_middle;
        const HRESULT init=CoInitializeEx(nullptr,COINIT_MULTITHREADED);
        {
            TaskbarReader ui;
            const bool canRead=SUCCEEDED(init)&&ui.Initialize();
            if(!canRead)stopping=true;
            SetEvent(readerReady);
            while(!stopping){
                std::shared_ptr<Request> job;
                {
                    std::unique_lock guard(lock);
                    signal.wait(guard,[&]{return stopping||queued;});
                    if(stopping)break;
                    job=std::move(queued);
                }
                try{
                    const auto result=ui.Read(job->point,job->bar);
                    if(!job->expected){
                        job->answer.set_value(result);
                    }else if(result.SameAs(job->expected)&&GetTickCount64()-job->started<=250&&
                             Eligible(result.window,result.pid)&&!stopping){
                        PostMessageW(result.window,WM_CLOSE,0,0);
                    }
                }catch(...){try{job->answer.set_value({});}catch(...){}}
            }
        }
        if(SUCCEEDED(init))CoUninitialize();
        SetEvent(readerDone);
    }
    void End(){
        {
            std::lock_guard guard(lock);
            stopping=true;queued.reset();signal.notify_one();
        }
        if(const auto id=listenerId.load())PostThreadMessageW(id,WM_QUIT,0,0);
        if(listener.joinable())listener.join();
        if(reader.joinable()){
            // A faulty third-party accessibility provider cannot block
            // application shutdown. The reader retains only this stopped state.
            if(WaitForSingleObject(readerDone,250)==WAIT_OBJECT_0)reader.join();
            else reader.detach();
        }
    }
};
TaskbarMiddleClose::TaskbarMiddleClose()=default;
TaskbarMiddleClose::~TaskbarMiddleClose(){Stop();}
bool TaskbarMiddleClose::Running()const{return worker_&&worker_->running&&!worker_->stopping;}
bool TaskbarMiddleClose::Start(){
    if(Running())return true;
    Stop();
    try{
        auto state=std::make_shared<Worker>();
        if(!state->readerDone||!state->readerReady||!state->ready)return false;
        worker_=state;
        state->reader=std::thread([state]{state->ResolveRequests();});
        if(WaitForSingleObject(state->readerReady,240)==WAIT_OBJECT_0&&!state->stopping){
            state->listener=std::thread([state]{state->Listen();});
            if(WaitForSingleObject(state->ready,150)==WAIT_OBJECT_0&&Running())return true;
        }
    }catch(...){}
    Stop();return false;
}
void TaskbarMiddleClose::Stop(){
    if(worker_)worker_->End();
    worker_.reset();
}
} // namespace lume::platform::windows

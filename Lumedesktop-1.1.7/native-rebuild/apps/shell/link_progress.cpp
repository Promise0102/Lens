#include "apps/shell/link_progress.h"
#include "platform/windows/text_util.h"
#include <windows.h>
#include <objbase.h>
#include <oleauto.h>
#include <uiautomation.h>
#include <winrt/base.h>
#include <algorithm>
#include <array>
#include <chrono>
#include <cmath>
#include <condition_variable>
#include <cstdint>
#include <mutex>
#include <optional>
#include <thread>
#include <utility>

namespace lume::shell {
bool LinkProgramName(const std::string& app){
    if(app.empty()||app.size()>64||app.front()=='.'||app.front()==' '||app.back()==' '||
       app.find("..")!=app.npos)return false;
    const auto wide=text::Wide(app);
    if(wide.empty())return false;
    for(const auto ch:wide){
        if((ch>=L'a'&&ch<=L'z')||(ch>=L'A'&&ch<=L'Z')||(ch>=L'0'&&ch<=L'9')||
            ch==L'_'||ch==L' '||ch==L'-'||ch==L'.'||ch==L'+'||ch==L'('||ch==L')')continue;
        WORD flags=0;
        if(ch<128||!GetStringTypeW(CT_CTYPE1,&ch,1,&flags)||!(flags&(C1_ALPHA|C1_DIGIT)))return false;
    }
    return true;
}
namespace {
constexpr std::size_t MaxBars=16;
constexpr auto Interval=std::chrono::milliseconds(1500);
struct Reading {
    double low=0,high=0,value=0;
    bool Valid()const{
        return std::isfinite(low)&&std::isfinite(high)&&std::isfinite(value)&&
            std::isfinite(high-low)&&high>low&&value>=low&&value<=high;
    }
    int Percent()const{
        if(value>=high)return 100;
        // 99.9% never counts as completion.
        return static_cast<int>(std::clamp((value-low)/(high-low)*100.,0.,99.));
    }
};
struct Target {
    HWND hwnd=nullptr;
    DWORD pid=0;
    FILETIME created{};
    std::string app;
    std::vector<int> runtime;
    Reading reading;
};
bool BlockedProgram(const std::wstring& name){
    // Do not ask a browser, shell host, chat app, terminal, password manager
    // or this desktop app for an accessibility tree.
    for(const auto* word:{L"codex",L"chatgpt",L"openai",L"chrome",L"firefox",L"msedge",
        L"opera",L"vivaldi",L"brave",L"browser",L"iexplore",L"waterfox",L"librewolf",
        L"tor.exe",L"webview",L"keepass",L"1password",L"bitwarden",L"credential",
        L"logonui",L"consent.exe",L"windowssecurity",L"securityhealth",L"windowsdefender",
        L"conhost",L"windowsterminal",L"powershell",L"pwsh.exe",L"cmd.exe",L"wezterm",
        L"wechat",L"weixin",L"qq.exe",L"teams",L"slack",L"discord",L"telegram",L"whatsapp",
        L"luma",L"windsend",L"wifi.exe",L"systemsettings",L"applicationframehost",
        L"startmenuexperiencehost",L"searchhost",L"shellexperiencehost"})
        if(FindStringOrdinal(FIND_FROMSTART,name.c_str(),-1,word,-1,TRUE)>=0)return true;
    return false;
}
bool SameProcess(const Target& a,const Target& b){
    return a.hwnd==b.hwnd&&a.pid==b.pid&&a.app==b.app&&
        a.created.dwHighDateTime==b.created.dwHighDateTime&&a.created.dwLowDateTime==b.created.dwLowDateTime;
}
bool SameBar(const Target& a,const Target& b){
    return SameProcess(a,b)&&!a.runtime.empty()&&a.runtime==b.runtime&&
        a.reading.low==b.reading.low&&a.reading.high==b.reading.high;
}

// The UIA provider is isolated behind a worker-only source. It never requests
// names, accessible text, titles, arbitrary values, screenshots or inputs.
struct DesktopSource {
    struct Apartment {
        const HRESULT status=CoInitializeEx(nullptr,COINIT_MULTITHREADED);
        ~Apartment(){if(SUCCEEDED(status))CoUninitialize();}
    } apartment;
    winrt::com_ptr<IUIAutomation> api;
    winrt::com_ptr<IUIAutomationCondition> bars;
    winrt::com_ptr<IUIAutomationElement> chosen;
    DesktopSource(){
        if(FAILED(apartment.status)||FAILED(CoCreateInstance(__uuidof(CUIAutomation8),nullptr,
            CLSCTX_INPROC_SERVER,IID_PPV_ARGS(api.put())))||!api)return;
        if(const auto limits=api.try_as<IUIAutomation2>()){
            limits->put_ConnectionTimeout(400);
            limits->put_TransactionTimeout(450);
        }
        VARIANT type{};type.vt=VT_I4;type.lVal=UIA_ProgressBarControlTypeId;
        if(FAILED(api->CreatePropertyCondition(UIA_ControlTypePropertyId,type,bars.put())))bars=nullptr;
    }
    static bool WebClass(HWND window){
        wchar_t cls[128]{};
        if(!GetClassNameW(window,cls,128))return true;
        for(const auto* value:{L"Chrome_",L"Mozilla",L"IEFrame",L"Internet Explorer_Server",
            L"WebView",L"WebKit",L"Electron",L"CefBrowser",L"QtWebEngine",
            L"Windows.UI.Core.CoreWindow",L"ConsoleWindowClass",L"Shell_TrayWnd",L"Progman",L"WorkerW"})
            if(FindStringOrdinal(FIND_FROMSTART,cls,-1,value,-1,TRUE)>=0)return true;
        return false;
    }
    static bool Inspect(HWND window,Target& t){
        if(!IsWindowVisible(window)||WebClass(window))return false;
        DWORD pid=0;
        if(!GetWindowThreadProcessId(window,&pid)||!pid||pid==GetCurrentProcessId())return false;
        HANDLE process=OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,FALSE,pid);
        if(!process)return false;
        wchar_t path[1024]{};
        DWORD count=1024;
        FILETIME end{},kernel{},user{};
        const bool identified=QueryFullProcessImageNameW(process,0,path,&count)&&
            count&&count<1024&&GetProcessTimes(process,&t.created,&end,&kernel,&user);
        CloseHandle(process);
        if(!identified)return false;
        const auto* slash=std::wcsrchr(path,L'\\');
        if(!slash||!slash[1])return false;
        const std::wstring name(slash+1);
        if(name.size()<=4||_wcsicmp(name.c_str()+name.size()-4,L".exe")||BlockedProgram(name))return false;
        t.app=text::Utf8(name);t.pid=pid;t.hwnd=window;
        return LinkProgramName(t.app);
    }
    static bool EmbeddedWeb(HWND window){
        bool skip=false;
        EnumChildWindows(window,[](HWND child,LPARAM param)->BOOL{
            if(!WebClass(child))return TRUE;
            *reinterpret_cast<bool*>(param)=true;
            return FALSE;
        },reinterpret_cast<LPARAM>(&skip));
        return skip;
    }
    static bool Identity(IUIAutomationElement* control,Target& t){
        int pid=0;BOOL secret=TRUE;CONTROLTYPEID type=0;
        if(FAILED(control->get_CurrentControlType(&type))||type!=UIA_ProgressBarControlTypeId||
           FAILED(control->get_CurrentProcessId(&pid))||static_cast<DWORD>(pid)!=t.pid||
           FAILED(control->get_CurrentIsPassword(&secret))||secret)return false;
        SAFEARRAY* id=nullptr;
        if(FAILED(control->GetRuntimeId(&id))||!id)return false;
        LONG first=0,last=0;
        const bool valid=SafeArrayGetDim(id)==1 && SafeArrayGetElemsize(id)==sizeof(int) &&
            SUCCEEDED(SafeArrayGetLBound(id,1,&first))&&SUCCEEDED(SafeArrayGetUBound(id,1,&last))&&
            first>=0&&last>=first&&last<64;
        if(valid){
            std::array<int,64> values{};
            for(LONG k=first;k<=last;++k){
                if(FAILED(SafeArrayGetElement(id,&k,&values[static_cast<std::size_t>(k-first)]))){
                    SafeArrayDestroy(id);return false;
                }
            }
            SafeArrayDestroy(id);
            t.runtime.assign(values.begin(),values.begin()+(last-first+1));
        }else SafeArrayDestroy(id);
        return valid;
    }
    static bool Read(IUIAutomationElement* control,Target& t){
        if(!Identity(control,t))return false;
        winrt::com_ptr<IUIAutomationRangeValuePattern> p;
        if(FAILED(control->GetCurrentPatternAs(UIA_RangeValuePatternId,
                    IID_PPV_ARGS(p.put())))||!p)return false;
        auto& r=t.reading;
        return SUCCEEDED(p->get_CurrentMinimum(&r.low))&&SUCCEEDED(p->get_CurrentMaximum(&r.high))&&
               SUCCEEDED(p->get_CurrentValue(&r.value))&&r.Valid();
    }
    winrt::com_ptr<IUIAutomationElementArray> List(HWND h){
        winrt::com_ptr<IUIAutomationElement> root;
        winrt::com_ptr<IUIAutomationElementArray> elements;
        if(!api||!bars||EmbeddedWeb(h)||FAILED(api->ElementFromHandle(h,root.put()))||!root||
           FAILED(root->FindAll(TreeScope_Descendants,bars.get(),elements.put())))return nullptr;
        return elements;
    }
    std::vector<Target> Scan(const std::function<bool()>& cancelled){
        if(!api||!bars)return {};
        std::vector<Target> found;
        struct Handles {std::array<HWND,128> windows{};std::size_t count=0;} list;
        EnumWindows([](HWND window,LPARAM value)->BOOL{
            auto& s=*reinterpret_cast<Handles*>(value);
            if(IsWindowVisible(window)&&GetAncestor(window,GA_ROOT)==window&&
                !(GetWindowLongPtrW(window,GWL_EXSTYLE)&WS_EX_TOOLWINDOW))
                s.windows[s.count++]=window;
            return s.count<s.windows.size()?TRUE:FALSE;
        },reinterpret_cast<LPARAM>(&list));
        const auto limit=GetTickCount64()+5000;
        for(std::size_t i=0;i<list.count;++i){
            if(cancelled()||GetTickCount64()>=limit||found.size()>=MaxBars)break;
            Target base;
            if(!Inspect(list.windows[i],base))continue;
            auto matches=List(base.hwnd);
            int count=0;
            if(!matches||FAILED(matches->get_Length(&count)))continue;
            for(int k=0;k<std::min(count,48)&&found.size()<MaxBars;++k){
                if(cancelled()||GetTickCount64()>=limit)break;
                auto t=base;
                winrt::com_ptr<IUIAutomationElement> bar;
                if(SUCCEEDED(matches->GetElement(k,bar.put()))&&bar&&Read(bar.get(),t)&&
                   t.reading.value<t.reading.high)found.push_back(std::move(t));
            }
        }
        return found;
    }
    std::optional<Target> Sample(const Target& target){
        Target candidate;
        if(!Inspect(target.hwnd,candidate)||!SameProcess(target,candidate))return {};
        if(!chosen){
            auto matches=List(target.hwnd);
            int count=0;
            if(!matches||FAILED(matches->get_Length(&count)))return {};
            // Only during selection: bind once by exact UIA runtime ID.
            // No rescans of other windows or progress bars on later samples.
            for(int i=0;i<std::min(count,48);++i){
                winrt::com_ptr<IUIAutomationElement> element;
                if(SUCCEEDED(matches->GetElement(i,element.put()))&&element&&
                   Identity(element.get(),candidate)&&candidate.runtime==target.runtime){
                    chosen=std::move(element);break;
                }
            }
        }
        if(!chosen||!Read(chosen.get(),candidate)||!SameBar(target,candidate))return {};
        return candidate;
    }
};

struct Request {
    std::uint64_t epoch=0;
    std::optional<Target> target;
};
struct Batch {
    std::vector<Target> rows;
    int percent=-1;
    bool scanned=false;
};
// Only a single background worker may touch UIA. A disconnected or slow
// provider can't stall the UI or deliver a previous monitor's notification.
struct Worker final: std::enable_shared_from_this<Worker>{
    std::mutex mutex;
    std::condition_variable changed;
    std::function<void()> wake;
    bool running=false;
    std::uint64_t epoch=0;
    std::optional<Request> queued;
    std::optional<Batch> result;
    bool Start(std::optional<Target> target){
        std::lock_guard lock(mutex);
        result.reset();queued=Request{++epoch,std::move(target)};
        changed.notify_all();
        if(running)return true;
        running=true;
        try{std::thread([self=shared_from_this()]{self->Run();}).detach();}
        catch(...){running=false;queued.reset();return false;}
        return true;
    }
    void Cancel(bool closing=false){
        std::lock_guard lock(mutex);
        ++epoch;queued.reset();result.reset();
        if(closing)wake={};
        changed.notify_all();
    }
    void Publish(std::uint64_t token,Batch packet){
        std::lock_guard lock(mutex);
        if(token!=epoch)return;
        const bool notify=!result;
        result=std::move(packet);
        if(notify&&wake)try{wake();}catch(...){}
    }
    void Execute(const Request& req){
        DesktopSource source;
        auto cancelled=[&]{std::lock_guard lock(mutex);return epoch!=req.epoch;};
        if(!req.target){
            auto rows=source.Scan(cancelled);
            rows.erase(std::remove_if(rows.begin(),rows.end(),[](const auto& t){
                return !LinkProgramName(t.app)||!t.reading.Valid()||t.reading.value>=t.reading.high||
                       t.runtime.empty()||BlockedProgram(text::Wide(t.app));
            }),rows.end());
            if(rows.size()>MaxBars)rows.resize(MaxBars);
            Publish(req.epoch,Batch{std::move(rows),-1,true});
            return;
        }
        int last=req.target->reading.Percent();
        for(;;){
            if(cancelled())return;
            const auto sample=source.Sample(*req.target);
            if(!sample||!SameBar(*req.target,*sample)||!sample->reading.Valid()){
                Publish(req.epoch,Batch{});return;
            }
            const auto n=sample->reading.Percent();
            if(n!=last){
                Publish(req.epoch,Batch{{},n,false});
                if(n==100)return;
                last=n;
            }
            std::unique_lock lock(mutex);
            if(changed.wait_for(lock,Interval,[&]{return epoch!=req.epoch;}))return;
        }
    }
    void Run(){
        for(;;){
            Request req;
            {
                std::lock_guard lock(mutex);
                if(!queued){running=false;return;}
                req=std::move(*queued);queued.reset();
            }
            try{Execute(req);}catch(...){Publish(req.epoch,Batch{{},-1,!req.target});}
        }
    }
};
std::string SessionId(){
    GUID g{};
    if(FAILED(CoCreateGuid(&g)))return {};
    constexpr char hex[]="0123456789abcdef";
    std::string id;
    for(auto value:g.Data4){id+=hex[value>>4];id+=hex[value&15];}
    return id;
}
}
struct LinkProgress::Impl {
    LinkProgressView view;
    std::vector<Target> candidates;
    std::shared_ptr<Worker> worker=std::make_shared<Worker>();
    ~Impl(){worker->Cancel(true);}
    void Reset(){
        worker->Cancel();view={};candidates.clear();
    }
    void Watch(const std::string& id){
        if(view.status=="scanning"||id.empty())return;
        for(std::size_t i=0;i<view.items.size();++i){
            const auto& row=view.items[i];
            if(row.id!=id||row.percent>=100)continue;
            if(view.watching==id)return;
            view.watching=id;view.status="watching";
            if(!worker->Start(candidates[i])){view.watching.clear();view.status="unsupported";}
            return;
        }
    }
    bool Drain(std::string& completedApp){
        completedApp.clear();
        Batch incoming;
        {
            std::lock_guard lock(worker->mutex);
            if(!worker->result)return false;
            incoming=std::move(*worker->result);worker->result.reset();
        }
        if(incoming.scanned){
            view={};candidates.clear();
            for(auto& item:incoming.rows){
                const auto id=SessionId();
                if(id.empty())continue;
                const auto number=std::to_string(view.items.size()+1);
                view.items.push_back({id,item.app+"  #"+number,item.reading.Percent()});
                candidates.push_back(std::move(item));
            }
            if(view.items.empty())view.status="unsupported";
            return true;
        }
        if(view.watching.empty())return false;
        for(std::size_t i=0;i<view.items.size();++i)if(view.items[i].id==view.watching){
            if(incoming.percent<0){
                view.watching.clear();view.status="lost";
                view.items.erase(view.items.begin()+static_cast<std::ptrdiff_t>(i));
                candidates.erase(candidates.begin()+static_cast<std::ptrdiff_t>(i));
                return true;
            }
            view.items[i].percent=incoming.percent;
            if(incoming.percent==100){
                completedApp=candidates[i].app;
                view.watching.clear();view.status="done";
            }
            return true;
        }
        return false;
    }
};
LinkProgress::LinkProgress(std::function<void()> wake):impl_(std::make_unique<Impl>()){
    impl_->worker->wake=std::move(wake);
}
LinkProgress::~LinkProgress()=default;
void LinkProgress::Stop(){impl_->Reset();}
void LinkProgress::Scan(){
    if(impl_->view.status=="scanning")return;
    impl_->Reset();
    impl_->view.status=impl_->worker->Start(std::nullopt)?"scanning":"unsupported";
}
void LinkProgress::Watch(const std::string& id){impl_->Watch(id);}
const LinkProgressView& LinkProgress::View()const{return impl_->view;}
bool LinkProgress::Drain(std::string& completedApp){return impl_->Drain(completedApp);}
} // namespace lume::shell

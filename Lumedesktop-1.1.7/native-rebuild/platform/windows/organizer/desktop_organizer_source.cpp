#include "platform/windows/organizer/desktop_organizer_source.h"
#include "platform/windows/organizer/organizer_text.h"
#include <shellapi.h>
#include <shlobj.h>
#include <shobjidl.h>
#include <wrl/client.h>
#include "core/organizer/organizer_ffi.h"
#include <atomic>
#include <condition_variable>
#include <filesystem>
#include <mutex>
#include <thread>
namespace lume::platform::windows {
namespace {
using namespace organizer::ffi;
using Wide = View<wchar_t>;
enum class Shell : unsigned { Begin, Queue, Perform, Probe, Removed };
extern "C" {
    bool lens_organizer_application(Text);
    bool lens_organizer_scan_desktop(View<Wide>,std::size_t,std::size_t,void*,
        bool(*)(void*),bool(*)(void*,Text,Text,organizer::ItemKind,bool));
    bool lens_organizer_desktop_permits(View<Wide>,View<Text>);
    void lens_organizer_desktop_recycle(View<Wide>,View<Text>,void*,unsigned(*)(void*,Shell,std::size_t));
}
std::vector<Wide> Roots(const std::vector<std::wstring>& values) {
    std::vector<Wide> roots;
    for(const auto& path:values) roots.push_back({path.data(),path.size()});
    return roots;
}
constexpr UINT Changed=WM_APP+0x6c1,Ready=WM_APP+0x6c2;
constexpr UINT_PTR ScanTimer=1,ReconcileTimer=2;
std::string Id(){
    GUID guid{};wchar_t text[40]{};
    if(FAILED(CoCreateGuid(&guid))||!StringFromGUID2(guid,text,40))return {};
    return OrganizerUtf8(std::wstring_view(text+1,36));
}
bool ShortcutApplication(const std::filesystem::path& path){
    IShellLinkW* link=nullptr;
    if(FAILED(CoCreateInstance(CLSID_ShellLink,nullptr,CLSCTX_INPROC_SERVER,IID_PPV_ARGS(&link))))return true;
    IPersistFile* file=nullptr;bool application=true;
    if(SUCCEEDED(link->QueryInterface(IID_PPV_ARGS(&file)))){
        if(SUCCEEDED(file->Load(path.c_str(),STGM_READ))){
            wchar_t raw[32768]{};
            if(SUCCEEDED(link->GetPath(raw,32768,nullptr,SLGP_RAWPATH))&&*raw){
                // Classify by the stored target only: never probe a network or
                // disconnected shortcut target while reading the desktop.
                application=lens_organizer_application(Bytes(OrganizerPathKey(std::filesystem::path(raw).extension().u8string())));
            }
        }
        file->Release();
    }
    link->Release();return application;
}
std::vector<std::wstring> DesktopRoots(const std::vector<std::wstring>& roots,bool& complete){
    if(!roots.empty())return roots;
    std::vector<std::wstring> directories;
    for(const auto* folderId:{&FOLDERID_Desktop,&FOLDERID_PublicDesktop}){
        PWSTR raw=nullptr;
        if(FAILED(SHGetKnownFolderPath(*folderId,KF_FLAG_DONT_VERIFY,nullptr,&raw))||!raw)complete=false;
        else directories.emplace_back(raw);
        CoTaskMemFree(raw);
    }
    return directories;
}
organizer::DesktopSnapshot ReadDesktop(const std::atomic_bool& stop,const std::vector<std::wstring>& roots){
    struct Context {const std::atomic_bool& stop;organizer::DesktopSnapshot result;};
    Context ctx{stop,{}};
    struct Apartment {
        HRESULT status=CoInitializeEx(nullptr,COINIT_MULTITHREADED);
        ~Apartment(){if(SUCCEEDED(status))CoUninitialize();}
    } apartment;
    bool complete=true;
    const auto directories=DesktopRoots(roots,complete);
    const auto scanned=lens_organizer_scan_desktop(Span(Roots(directories)),organizer::MaxStateBytes,
        sizeof(organizer::DesktopEntry),&ctx,
        [](void* raw) noexcept { return static_cast<Context*>(raw)->stop.load(); },
        [](void* raw,Text path,Text name,organizer::ItemKind kind,bool application) noexcept {
            try {
                auto id=Id();if(id.empty())return false;
                auto target=Copy(path);
                if(kind==organizer::ItemKind::Shortcut)application=ShortcutApplication(OrganizerWide(target));
                static_cast<Context*>(raw)->result.entries.push_back(
                    {{std::move(id),std::move(target),Copy(name),kind,true},application});
                return true;
            } catch(...) {return false;}
        });
    ctx.result.complete=complete&&scanned;
    return std::move(ctx.result);
}
}
struct DesktopOrganizerSource::Impl {
    Impl(HINSTANCE instance,Receive receive,std::vector<std::wstring> roots):instance(instance),receive(std::move(receive)),roots(std::move(roots)){}
    ~Impl(){Stop();}
    static LRESULT CALLBACK Procedure(HWND hwnd,UINT message,WPARAM w,LPARAM l){
        auto* self=reinterpret_cast<Impl*>(GetWindowLongPtrW(hwnd,GWLP_USERDATA));
        if(message==WM_NCCREATE){self=static_cast<Impl*>(reinterpret_cast<CREATESTRUCTW*>(l)->lpCreateParams);SetWindowLongPtrW(hwnd,GWLP_USERDATA,reinterpret_cast<LONG_PTR>(self));}
        if(self&&message==Changed){SetTimer(hwnd,ScanTimer,250,nullptr);return 0;}
        if(self&&message==WM_TIMER){
            if(w==ScanTimer)KillTimer(hwnd,ScanTimer);
            if(w==ScanTimer||w==ReconcileTimer)self->Request();
            return 0;
        }
        if(self&&message==Ready){
            organizer::DesktopSnapshot snapshot;
            {std::lock_guard lock(self->mutex);if(!self->latest)return 0;snapshot=std::move(*self->latest);self->latest.reset();}
            if(!self->stop&&self->receive)self->receive(std::move(snapshot));
            return 0;
        }
        return DefWindowProcW(hwnd,message,w,l);
    }
    bool Start(){
        if(window)return true;
        WNDCLASSEXW cls{};cls.cbSize=sizeof(cls);cls.hInstance=instance;cls.lpfnWndProc=Procedure;cls.lpszClassName=L"LumeDesktopOrganizerSource";
        if(!RegisterClassExW(&cls)&&GetLastError()!=ERROR_CLASS_ALREADY_EXISTS)return false;
        window=CreateWindowExW(0,cls.lpszClassName,L"",0,0,0,0,0,HWND_MESSAGE,nullptr,instance,this);
        if(!window)return false;
        std::vector<PIDLIST_ABSOLUTE> identifiers;
        if(roots.empty()){
            for(const auto* id:{&FOLDERID_Desktop,&FOLDERID_PublicDesktop}){
                PIDLIST_ABSOLUTE pidl=nullptr;SHGetKnownFolderIDList(*id,0,nullptr,&pidl);if(pidl)identifiers.push_back(pidl);
            }
        }else for(const auto& root:roots){
            PIDLIST_ABSOLUTE pidl=nullptr;SHParseDisplayName(root.c_str(),nullptr,&pidl,0,nullptr);if(pidl)identifiers.push_back(pidl);
        }
        std::vector<SHChangeNotifyEntry> registrations;for(const auto id:identifiers)registrations.push_back({id,FALSE});
        if(!registrations.empty())watch=SHChangeNotifyRegister(window,SHCNRF_ShellLevel|SHCNRF_InterruptLevel,
            SHCNE_CREATE|SHCNE_DELETE|SHCNE_MKDIR|SHCNE_RMDIR|SHCNE_RENAMEITEM|SHCNE_RENAMEFOLDER|SHCNE_UPDATEDIR|SHCNE_ATTRIBUTES,
            Changed,static_cast<int>(registrations.size()),registrations.data());
        for(const auto id:identifiers)CoTaskMemFree(id);
        stop=false;requested=true;
        try{worker=std::thread([this]{Run();});}catch(...){Stop();return false;}
        if(!SetTimer(window,ReconcileTimer,30000,nullptr)){Stop();return false;}
        return true;
    }
    void Request(){std::lock_guard lock(mutex);requested=true;wake.notify_one();}
    void Run(){
        for(;;){
            {std::unique_lock lock(mutex);wake.wait(lock,[this]{return stop||requested;});if(stop)break;requested=false;}
            organizer::DesktopSnapshot snapshot;
            try{snapshot=ReadDesktop(stop,roots);}catch(...){snapshot.complete=false;}
            {std::lock_guard lock(mutex);if(stop)break;latest=std::move(snapshot);}
            PostMessageW(window,Ready,0,0);
        }
    }
    void Stop(){
        {std::lock_guard lock(mutex);stop=true;}wake.notify_one();if(worker.joinable())worker.join();
        if(watch){SHChangeNotifyDeregister(watch);watch=0;}
        if(window){DestroyWindow(window);window=nullptr;}
        latest.reset();requested=false;
    }
    HINSTANCE instance;Receive receive;HWND window=nullptr;ULONG watch=0;
    const std::vector<std::wstring> roots;
    std::atomic_bool stop{true};std::thread worker;std::mutex mutex;std::condition_variable wake;
    bool requested=false;std::optional<organizer::DesktopSnapshot> latest;
};
DesktopOrganizerSource::DesktopOrganizerSource(HINSTANCE instance,Receive receive,std::vector<std::wstring> roots):impl_(std::make_unique<Impl>(instance,std::move(receive),std::move(roots))){}
DesktopOrganizerSource::~DesktopOrganizerSource()=default;
bool DesktopOrganizerSource::Start(){return impl_->Start();}
void DesktopOrganizerSource::Refresh(){if(impl_->window)impl_->Request();}
void DesktopOrganizerSource::Stop(){impl_->Stop();}
bool DesktopOrganizerSource::CanRecycle(const std::vector<std::string>& paths) const {
    bool complete=true;
    const auto roots=DesktopRoots(impl_->roots,complete);
    return lens_organizer_desktop_permits(Span(Roots(roots)),Span(Strings(paths)));
}
std::vector<std::string> DesktopOrganizerSource::Recycle(HWND owner,const std::vector<std::string>& paths) const {
    // Shell operations run nested UI. Own every reference before entering COM.
    struct Request {
        HWND owner;
        std::vector<std::string> paths,removed;
        Microsoft::WRL::ComPtr<IFileOperation> operation;
    } request{owner,paths,{},{}};
    bool complete=true;
    const auto roots=DesktopRoots(impl_->roots,complete);
    lens_organizer_desktop_recycle(Span(Roots(roots)),Span(Strings(request.paths)),&request,
        [](void* raw,Shell action,std::size_t index) noexcept -> unsigned {
            auto& req=*static_cast<Request*>(raw);
            auto& op=req.operation;
            try {
                switch(action) {
                case Shell::Begin:
                    return SUCCEEDED(CoCreateInstance(CLSID_FileOperation,nullptr,CLSCTX_INPROC_SERVER,IID_PPV_ARGS(&op))) &&
                        SUCCEEDED(op->SetOwnerWindow(req.owner)) &&
                        SUCCEEDED(op->SetOperationFlags(FOF_ALLOWUNDO|FOFX_RECYCLEONDELETE|FOFX_ADDUNDORECORD|FOF_WANTNUKEWARNING));
                case Shell::Queue:{
                    const auto path=OrganizerWide(req.paths.at(index));
                    Microsoft::WRL::ComPtr<IShellItem> item;
                    return !path.empty() && GetFileAttributesW(path.c_str())!=INVALID_FILE_ATTRIBUTES &&
                        SUCCEEDED(SHCreateItemFromParsingName(path.c_str(),nullptr,IID_PPV_ARGS(&item))) &&
                        SUCCEEDED(op->DeleteItem(item.Get(),nullptr));
                }
                case Shell::Perform:return SUCCEEDED(op->PerformOperations());
                case Shell::Probe:{
                    const auto path=OrganizerWide(req.paths.at(index));
                    if(path.empty())return ERROR_INVALID_NAME;
                    return GetFileAttributesW(path.c_str())==INVALID_FILE_ATTRIBUTES?GetLastError():ERROR_SUCCESS;
                }
                case Shell::Removed:req.removed.push_back(req.paths.at(index));return 1;
                }
            } catch(...) {}
            return 0;
        });
    return std::move(request.removed);
}
bool DesktopOrganizerSource::Running()const{return impl_->window!=nullptr;}
}

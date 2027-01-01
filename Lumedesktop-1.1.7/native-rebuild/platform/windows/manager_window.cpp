#include "platform/windows/manager_window.h"
#include "platform/windows/manager_resources.h"
#include "platform/windows/widget_ui/direct_write_text.h"
#include "platform/windows/widget_ui/desktop_level.h"
#include "platform/windows/lume_resource.h"
#include "platform/windows/diagnostics/runtime_log.h"
#include <shlobj.h>
#include <shellscalingapi.h>
#include <dwmapi.h>
#include "platform/windows/rounded_window_surface.h"
#include <mutex>
#include <thread>
#include <utility>

namespace lume::platform::windows {
// Synchronous UI-thread ABI in rust/lens-shell/src/manager/host.rs.
// Services and their UTF-16 views stay owned by this instance of Run.
struct LensManagerHost;
struct ManagerBridge;
struct ManagerServices {
    ManagerBridge* context;
    bool (*start)(ManagerBridge*);
    int (*poll)(ManagerBridge*,const wchar_t**,size_t*);
    void (*log)(ManagerBridge*,const char*);
    void (*paintError)(HDC,RECT,const wchar_t*,size_t,float);
    void (*round)(HWND,float);
    void (*glass)(ManagerBridge*,HWND,float,bool,bool);
    void (*selected)();
    void (*restack)();
    void (*wake)(ManagerBridge*);
    void (*visibility)(ManagerBridge*,bool);
    int (*parse)(const wchar_t*,size_t);
    void (*page)(ManagerBridge*,int);
    void (*application)(ManagerBridge*,const wchar_t*,size_t);
};
static_assert(sizeof(ManagerServices)==14*sizeof(void*));
static_assert(LumeMaterialStatusChangedMessage==WM_APP+0x5a0 &&
    static_cast<int>(ui::PageCommand::Ready)==1 && static_cast<int>(ui::PageCommand::Drag)==5 &&
    static_cast<int>(ui::PageCommand::MusicDropFiles)==10 && static_cast<int>(ui::PageCommand::ManagerHome)==5908212);

extern "C" {
int lens_manager_run(const LensManagerHost**, const ManagerServices*, ManagerWindow*, HINSTANCE,
    const wchar_t*, RECT, unsigned, int, UINT, const char*, size_t);
LRESULT lens_manager_proc(const LensManagerHost*, HWND, UINT, WPARAM, LPARAM);
bool lens_manager_ready(const LensManagerHost*);
bool lens_manager_scale(const LensManagerHost*, int);
void lens_manager_post(const LensManagerHost*, const wchar_t*, size_t);
void lens_manager_material(const LensManagerHost*, const char*, size_t);
void lens_manager_covered(const LensManagerHost*, bool);
void lens_manager_present(const LensManagerHost*);
}

namespace manager_detail {
std::filesystem::path ExecutableDirectory() {
    std::wstring path(32768, L'\0');
    const auto length = GetModuleFileNameW(nullptr, path.data(), static_cast<DWORD>(path.size()));
    if (!length || length >= path.size()) return {};
    path.resize(length);
    return std::filesystem::path(path).parent_path();
}
std::filesystem::path ProfileDirectory(bool verification) {
    if (verification) return ExecutableDirectory() / L"test-webview-profile" / std::to_wstring(GetCurrentProcessId());
    PWSTR local = nullptr;
    if (FAILED(SHGetKnownFolderPath(FOLDERID_LocalAppData, 0, nullptr, &local))) return {};
    const auto path = std::filesystem::path(local) / L"LumeMiFi" / L"WebView2";
    CoTaskMemFree(local);
    return path;
}
std::shared_ptr<UiIntegrityTask> StartIntegrityTask(const std::filesystem::path& directory,
    const std::filesystem::path& cache,bool verification) {
    static std::mutex mutex;
    static std::weak_ptr<UiIntegrityTask> active[2];
    std::lock_guard lock(mutex);
    auto& slot=active[verification?1:0];
    auto task=slot.lock();
    // Reopening during slow I/O reuses the sole in-flight check. The worker
    // owns only paths/results, never a window, COM interface or host pointer.
    if(task&&!task->done.load())return task;
    task=std::make_shared<UiIntegrityTask>();
    auto manifest=BuiltUiManifest();
    std::thread([task,directory,cache,manifest=std::move(manifest)]{
        try{task->result=PrepareUiDirectory(directory/L"ui",directory/L"ui-recovery",cache,manifest);}
        catch(...){task->result.failedFile=L"ui";}
        task->done.store(true);
    }).detach();
    slot=task;
    return task;
}

std::shared_ptr<UiIntegrityTask> CheckResources(bool verification) {
    const auto profile=ProfileDirectory(verification);
    const auto cache=profile.empty()?std::filesystem::path{}:
        profile.parent_path()/L"UiRecovery"/BuiltUiIdentity();
    return StartIntegrityTask(ExecutableDirectory(),cache,verification);
}

void DrawFailure(HDC target, RECT rect, const std::wstring& error, float radius) {
    RoundedWindowPaint buffer(target,rect.right,rect.bottom);
    auto dc=buffer.Dc();
    FillRect(dc, &rect, static_cast<HBRUSH>(GetStockObject(BLACK_BRUSH)));
    InflateRect(&rect, -40, -50);
    direct_write::Style style;
    style.flags = DT_LEFT | DT_WORDBREAK | DT_NOPREFIX;
    direct_write::Draw(dc,error,rect,RGB(225,225,225),style);
    buffer.Present(radius);
}

void ApplyGlass(WidgetMaterialRuntime& glass, HWND hwnd, float radius, bool frosted, bool reduced) {
    if(!hwnd){glass.Detach();return;}
    LumeMaterialParameters p{};
    p.size=sizeof(p);p.owner=hwnd;
    p.frosted=frosted?1u:0u;
    p.opticalProfile=1;p.lightForeground=1;
    p.studioScope=glass_scope::None;
    p.cornerRadius=radius;
    p.reducedMotion=reduced?1u:0u;
    if(glass.State()==WidgetMaterialState::Detached)glass.Attach(p);
    else if(!glass.Update(p))glass.Detach();
}
}


using namespace manager_detail;
namespace {
// A modal callback can enter a different manager. Each borrowed Rust host
// is discoverable only by its owner, on its own thread and inside its Run.
struct ManagerBinding {
    static inline thread_local ManagerBinding* current=nullptr;
    ManagerBinding* previous=current;
    const ManagerWindow* owner;
    const LensManagerHost* host=nullptr;
    explicit ManagerBinding(const ManagerWindow* window):owner(window){current=this;}
    ~ManagerBinding(){current=previous;}
};
const LensManagerHost* Native(const ManagerWindow* owner) {
    for(auto* entry=ManagerBinding::current;entry;entry=entry->previous)
        if(entry->owner==owner)return entry->host;
    return nullptr;
}

}
// No browser, deferred messages or JavaScript callbacks are constructed for
// an ordinary launch. The Rust host decides when to invoke these adapters.
struct ManagerBridge {
    ManagerWindow& owner;
    ManagerWindow::CommandHandler handler;
    ManagerWindow::ApplicationCommandHandler application;
    ManagerWindow::VisibilityHandler visibility;
    std::function<void()> wake;
    std::shared_ptr<UiIntegrityTask> check{};
    WidgetMaterialRuntime glass{};
    ULONGLONG startupAt=GetTickCount64();
    bool failed=false;

    void Abort() noexcept {
        failed=true;
        owner.RequestClose();
    }

    ManagerServices Services() {
        return {
            this,
            [](ManagerBridge* self) noexcept {
                try { self->check=CheckResources(false);return true; }
                catch(...) { return false; }
            },
            [](ManagerBridge* self,const wchar_t** text,size_t* length) noexcept {
                if(!self->check)return -1;
                if(!self->check->done.load())return 0;
                const auto& result=self->check->result;
                if(result.directory.empty()){
                    *text=result.failedFile.data();*length=result.failedFile.size();
                    return -1;
                }
                try {
                    const auto* stage=result.recovered?"ui-recovered":"ui-verified";
                    diag::Log("manager-startup",std::string(stage)+" elapsedMs="+std::to_string(GetTickCount64()-self->startupAt));
                    diag::Log("manager-startup",std::string(stage)+" files="+
                        std::to_string(BuiltUiManifest().size())+" damaged="+std::to_string(result.damaged));
                } catch(...) {}
                *text=result.directory.c_str();*length=result.directory.native().size();
                return 1;
            },
            [](ManagerBridge* self,const char* stage) noexcept {
                try {diag::Log("manager-startup",std::string(stage)+" elapsedMs="+std::to_string(GetTickCount64()-self->startupAt));}
                catch(...) {}
            },
            [](HDC target,RECT rect,const wchar_t* text,size_t len,float radius) noexcept {
                try { DrawFailure(target,rect,std::wstring(text,len),radius); }
                catch(...) { DrawTextW(target,text,static_cast<int>(len),&rect,DT_LEFT|DT_WORDBREAK|DT_NOPREFIX); }
            },
            [](HWND hwnd,float radius) noexcept {
                if(!(GetWindowLongPtrW(hwnd,GWL_EXSTYLE)&WS_EX_LAYERED)){
                    ConfigureRoundedWindow(hwnd,radius,true);
                    return;
                }
                // The Rust alpha mask owns the entire contour, including its
                // antialiased rim. A DWM frame behind transparent pixels would
                // expose an extra white border on light Windows themes.
                const auto mode=DWMWCP_DONOTROUND;
                const COLORREF border=DWMWA_COLOR_NONE;
                DwmSetWindowAttribute(hwnd,DWMWA_WINDOW_CORNER_PREFERENCE,&mode,sizeof(mode));
                DwmSetWindowAttribute(hwnd,DWMWA_BORDER_COLOR,&border,sizeof(border));
            },
            [](ManagerBridge* self,HWND hwnd,float radius,bool frosted,bool reduced) noexcept {
                try { ApplyGlass(self->glass,hwnd,radius,frosted,reduced); }
                catch(...) { self->glass.Detach(); }
            },
            []() noexcept {desktop_level::ManagerSelected();},
            []() noexcept {desktop_level::RequestAll();},
            [](ManagerBridge* self) noexcept {
                try { if(self->wake)self->wake(); } catch(...) { self->Abort(); }
            },
            [](ManagerBridge* self,bool visible) noexcept {
                try { if(self->visibility)self->visibility(visible); } catch(...) { self->Abort(); }
            },
            [](const wchar_t* data,size_t len) noexcept {
                // ParsePageJson calls the shared Rust allowlist with the native city catalogue.
                return static_cast<int>(ui::ParsePageJson({data,len}));
            },
            [](ManagerBridge* self,int command) noexcept {
                try { if(self->handler)self->owner.Post(self->handler(static_cast<ui::PageCommand>(command))); }
                catch(...) { self->Abort(); }
            },
            [](ManagerBridge* self,const wchar_t* data,size_t len) noexcept {
                try { if(self->application)self->application({data,len}); }
                catch(...) { self->Abort(); }
            },
        };
    }
};

LRESULT CALLBACK ManagerWindow::WindowProc(HWND hwnd, UINT message, WPARAM wparam, LPARAM lparam) {
    auto* owner = reinterpret_cast<ManagerWindow*>(GetWindowLongPtrW(hwnd,GWLP_USERDATA));
    if (message==WM_NCCREATE) {
        owner=static_cast<ManagerWindow*>(reinterpret_cast<CREATESTRUCTW*>(lparam)->lpCreateParams);
        if (!owner) return FALSE;
        SetWindowLongPtrW(hwnd,GWLP_USERDATA,reinterpret_cast<LONG_PTR>(owner));
        if(GetWindowLongPtrW(hwnd,GWLP_USERDATA)!=reinterpret_cast<LONG_PTR>(owner))return FALSE;
        owner->handle_=hwnd;
    }
    if (!owner) return DefWindowProcW(hwnd,message,wparam,lparam);
    if (message==WM_NCDESTROY) {
        SetWindowLongPtrW(hwnd,GWLP_USERDATA,0);
        owner->handle_=nullptr;
    }
    if (const auto* host=Native(owner)) return lens_manager_proc(host,hwnd,message,wparam,lparam);
#if defined(LENS_WEBVIEW_VERIFICATION)
    return owner->VerificationProc(hwnd,message,wparam,lparam);
#else
    return DefWindowProcW(hwnd,message,wparam,lparam);
#endif
}

int ManagerWindow::Run(HINSTANCE instance,CommandHandler handler,bool verification,
    const std::wstring& verificationReadyScript,unsigned verificationRasterDpi) {
    if(Native(this)||state_)return 1;
#if !defined(LENS_WEBVIEW_VERIFICATION)
    // Never turn a verification request into an ordinary desktop launch.
    if(verification || !verificationReadyScript.empty() || verificationRasterDpi)return 1;
#endif
    const auto initialized = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
    if (FAILED(initialized)) return 1;
    WNDCLASSEXW windowClass{}; windowClass.cbSize = sizeof(windowClass);
    windowClass.hInstance = instance; windowClass.lpfnWndProc = WindowProc; windowClass.lpszClassName = kClassName;
    windowClass.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    windowClass.hIcon = LoadIconW(instance, MAKEINTRESOURCEW(IDI_LUME_APP)); windowClass.hIconSm = windowClass.hIcon;
    if (!RegisterClassExW(&windowClass) && GetLastError() != ERROR_CLASS_ALREADY_EXISTS) { CoUninitialize(); return 1; }
    const HMONITOR primary = MonitorFromPoint(POINT{0, 0}, MONITOR_DEFAULTTOPRIMARY);
    MONITORINFO monitor{}; monitor.cbSize = sizeof(monitor); GetMonitorInfoW(primary, &monitor);
    // The window opens on the primary monitor, at that monitor's DPI; the
    // system DPI differs when scaling changed since sign-in or on mixed-DPI setups.
    UINT monitorDpi = 96, unusedDpi = 96;
    if (FAILED(GetDpiForMonitor(primary, MDT_EFFECTIVE_DPI, &monitorDpi, &unusedDpi)) || !monitorDpi) monitorDpi = GetDpiForSystem();
#if defined(LENS_WEBVIEW_VERIFICATION)
    if(verification)return RunVerification(instance,std::move(handler),verificationReadyScript,
                                             verificationRasterDpi,monitorDpi,monitor);
#endif
    int result=1;
    {
        ManagerBridge bridge{*this,std::move(handler),applicationHandler_,visibilityHandler_,wakeHandler_};
        const auto services=bridge.Services();
        ManagerBinding binding(this);
        result=lens_manager_run(&binding.host,&services,this,instance,kClassName,monitor.rcWork,
            monitorDpi,interfaceScale_,wakeHandler_?wakeMessage_:0,backgroundMaterial_.data(),backgroundMaterial_.size());
        handle_=nullptr;
        if(bridge.failed)result=1;
    }
    CoUninitialize();
    return result;
}
void ManagerWindow::ConfigureThreadWake(UINT message,std::function<void()> handler) {
    wakeMessage_=message;
    wakeHandler_=std::move(handler);
}
void ManagerWindow::ConfigureWallpaper(WallpaperHandler handler,std::wstring mediaDirectory,
    WallpaperDropHandler dropHandler) {
    wallpaperHandler_=std::move(handler);
    wallpaperMediaDirectory_=std::move(mediaDirectory);
    wallpaperDropHandler_=std::move(dropHandler);
}
void ManagerWindow::ConfigureMusicDrop(MusicDropHandler handler) {
    musicDropHandler_=std::move(handler);
}
void ManagerWindow::ConfigureMusicBackground(std::wstring mediaDirectory) {
    musicBackgroundMediaDirectory_=std::move(mediaDirectory);
}
void ManagerWindow::ConfigureMusicFonts(std::wstring fontDirectory, MusicFontAssetLookup lookup) {
    musicFontDirectory_=std::move(fontDirectory);
    musicFontAssetLookup_=std::move(lookup);
}
void ManagerWindow::ConfigureApplicationCommands(ApplicationCommandHandler handler) {
    applicationHandler_=std::move(handler);
}
void ManagerWindow::ConfigureVisibility(VisibilityHandler handler) {
    visibilityHandler_=std::move(handler);
}
bool ManagerWindow::SetInterfaceScale(int percent) {
    if (!lens_manager_scale(Native(this),percent)) return false;
#if defined(LENS_WEBVIEW_VERIFICATION)
    if(!VerificationScale(percent))return false;
#endif
    interfaceScale_=percent;
    return true;
}
void ManagerWindow::SetBackgroundMaterial(std::string_view material) {
    if(backgroundMaterial_==material)return;
    backgroundMaterial_=material;
    if(const auto* host=Native(this))lens_manager_material(host,backgroundMaterial_.data(),backgroundMaterial_.size());
#if defined(LENS_WEBVIEW_VERIFICATION)
    VerificationMaterial();
#endif
}
void ManagerWindow::SetGameCovered(bool covered) {
    if(const auto* host=Native(this)){lens_manager_covered(host,covered);return;}
#if defined(LENS_WEBVIEW_VERIFICATION)
    VerificationCovered(covered);
#endif
}
void ManagerWindow::RequestClose() {
    if (const auto hwnd=Handle()) PostMessageW(hwnd, WM_CLOSE, 0, 0);
}
HWND ManagerWindow::Handle() const {
    return handle_.load();
}
bool ManagerWindow::PageReady() const {
    if(const auto* host=Native(this))return lens_manager_ready(host);
#if defined(LENS_WEBVIEW_VERIFICATION)
    return VerificationReady();
#else
    return false;
#endif
}
void ManagerWindow::Post(const std::wstring& message) {
    if(const auto* host=Native(this))lens_manager_post(host,message.data(),message.size());
#if defined(LENS_WEBVIEW_VERIFICATION)
    else VerificationPost(message);
#endif
}
void ManagerWindow::Present() {
    if(const auto* host=Native(this)){lens_manager_present(host);return;}
#if defined(LENS_WEBVIEW_VERIFICATION)
    VerificationPresent();
#endif
}
}

#include "apps/shell/desktop_icons_session.h"
#include "platform/windows/local_settings_file_store.h"
#include "apps/shell/feature_status.h"
#include "core/ui/system_feature_page_commands.h"
#include <atomic>

namespace lume::shell {
using namespace platform::windows;
namespace {
constexpr UINT ChangedMessage = WM_APP + 137;
enum class Step { Restore,Enable,Configure,Stop,Save };
struct Session {
    desktop_icons::Preferences preferences;
    DesktopIconsError error=DesktopIconsError::None;
    bool restored=false;
};
using Run=bool(*)(void*,Step,const desktop_icons::Preferences*);
static_assert(sizeof(Session)==20 && int(DesktopIconsError::Startup)==1 &&
              int(DesktopIconsError::Save)==4 && int(DesktopIconsError::Rollback)==5);
extern "C" bool lens_icons_restore(Session*,void*,Run);
extern "C" bool lens_icons_apply(Session*,desktop_icons::Preferences,bool,desktop_icons::Preferences,void*,Run);
extern "C" void lens_icons_result(Session*,bool,desktop_icons::Preferences,DesktopIconsError);
}
struct DesktopIconsSession::Impl {
    Impl(HINSTANCE instance, std::string path, Notify notify, settings::IFileStore* files,
         DesktopIconsRuntime::Discover discover)
        : path(std::move(path)), notify(std::move(notify)), store(files ? *files : localFiles),
          loaded(store.Load(this->path)), session{loaded.value}, runtime(std::move(discover)) {
        WNDCLASSEXW wc{}; wc.cbSize = sizeof(wc); wc.hInstance = instance;
        wc.lpfnWndProc = WindowProc; wc.lpszClassName = L"LumeDesktopIconsSession";
        if (!RegisterClassExW(&wc) && GetLastError() != ERROR_CLASS_ALREADY_EXISTS) {
            session.error = DesktopIconsError::Startup; return;
        }
        window = CreateWindowExW(0, wc.lpszClassName, L"", 0, 0, 0, 0, 0,
                                 HWND_MESSAGE, nullptr, instance, this);
        if (!window) session.error = DesktopIconsError::Startup;
    }
    ~Impl() { notify = {}; Shutdown(); }
    DesktopIconsCallbacks Callbacks() {
        const HWND receiver = window;
        return {
            [this](const auto& next) {
                const bool saved = store.Save(path, next);
                if (saved) ++saves;
                return saved;
            },
            [this, receiver] {
                if (!posted.exchange(true) && !PostMessageW(receiver, ChangedMessage, 0, 0))
                    posted = false;
            }
        };
    }
    static LRESULT CALLBACK WindowProc(HWND hwnd, UINT message, WPARAM w, LPARAM l) {
        auto* self = reinterpret_cast<Impl*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
        if (message == WM_NCCREATE) {
            self = static_cast<Impl*>(reinterpret_cast<CREATESTRUCTW*>(l)->lpCreateParams);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(self));
        }
        if (self && message == ChangedMessage) {
            self->posted = false;
            if (!self->applying && !self->stopped && self->notify) {
                const auto state = self->runtime.Snapshot();
                (void)state;  // Background runtime errors show in the page without opening it.
                self->notify(self->State(), false);
            }
            return 0;
        }
        return DefWindowProcW(hwnd, message, w, l);
    }
    static bool RunStep(void* ctx,Step step,const desktop_icons::Preferences* value) noexcept {
        auto& self=*static_cast<Impl*>(ctx);
        try{
            switch(step){
            case Step::Restore:return self.runtime.Start(*value,self.Callbacks());
            case Step::Enable:return self.runtime.Start(*value,self.Callbacks(),true);
            case Step::Configure:return self.runtime.Configure(*value);
            case Step::Stop:return self.runtime.Stop();
            case Step::Save:
                if(!self.store.Save(self.path,*value))return false;
                ++self.saves;
                return true;
            }
        }catch(...){}
        return false;
    }
    bool Restore() {
        if (stopped || !window || applying) return false;
        applying=true;
        const bool ok=lens_icons_restore(&session,this,RunStep);
        if(!ok)lens_icons_result(&session,false,{},runtime.Snapshot().error);
        applying=false;
        return ok;
    }
    std::wstring State(bool completed = false, bool saved = false) const {
        const auto state = runtime.Snapshot();
        const auto load = saves.load() ? desktop_icons::LoadState::Loaded : loaded.state;
        return feature_status::Icons(state,session.preferences,load,feature_status::IconError(session.error),completed,saved);
    }
    bool Apply(desktop_icons::Preferences next) {
        const auto before=runtime.Snapshot();
        applying=true;
        const bool ok=lens_icons_apply(&session,before.preferences,before.running,next,this,RunStep);
        const auto after=runtime.Snapshot();
        lens_icons_result(&session,ok,after.preferences,after.error);
        applying=false;
        return ok;
    }
    std::optional<std::wstring> HandlePage(ui::PageCommand command) {
        if (stopped || applying) return {};
        if (command == ui::PageCommand::Ready) return State();
        const auto state = runtime.Snapshot();
        const auto next = ui::IconsPreferencesForPage(command, state.running ? state.preferences : session.preferences);
        if (!next) return {};
        const bool saved = window && Apply(*next);
        if (!window) session.error = DesktopIconsError::Startup;
        return State(true, saved);
    }
    bool Shutdown() {
        stopped = true;
        const bool ok = runtime.Stop();
        if (window) { DestroyWindow(window); window = nullptr; }
        return ok;
    }
    std::string path;
    Notify notify;
    LocalSettingsFileStore localFiles;
    desktop_icons::PreferencesStore store;
    desktop_icons::LoadedPreferences loaded;
    Session session;
    std::atomic_uint saves{0};
    std::atomic_bool posted{false};
    DesktopIconsRuntime runtime;
    HWND window = nullptr;
    bool applying = false, stopped = false;
};
DesktopIconsSession::DesktopIconsSession(HINSTANCE i, std::string p, Notify n, settings::IFileStore* f,
                                         DesktopIconsRuntime::Discover d)
    : impl_(std::make_unique<Impl>(i, std::move(p), std::move(n), f, std::move(d))) {}
DesktopIconsSession::~DesktopIconsSession() = default;
bool DesktopIconsSession::Restore() { return impl_->Restore(); }
std::optional<std::wstring> DesktopIconsSession::HandlePage(ui::PageCommand c) { return impl_->HandlePage(c); }
std::wstring DesktopIconsSession::State() const { return impl_->State(); }
bool DesktopIconsSession::Running() const { return impl_->runtime.Snapshot().running; }
bool DesktopIconsSession::HasRecovery() const { return impl_->runtime.Snapshot().pendingRestores != 0; }
bool DesktopIconsSession::Shutdown() { return impl_->Shutdown(); }
}

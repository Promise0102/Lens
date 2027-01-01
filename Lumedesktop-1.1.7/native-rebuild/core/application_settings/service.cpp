#include "core/application_settings/bridge.h"
#include "core/ui/application_settings_page_protocol.h"

namespace lume::application_settings {
using namespace bridge;
namespace {
// All nonnegative IDs are the existing typed page ABI.
enum Internal { ReadPreferences=-1, ReadAll=-2, RestoreAll=-3, Games=-4, Begin=-5,
                Finish=-6, ProgressChanged=-7, Unsupported=-8, Cancel=-9 };
using Action=ui::ApplicationSettingsAction;
Request Page(Action action) { return {static_cast<int>(action)}; }
}
Service::Service(IPreferencesFile& file, IStartupRegistration& startup, std::wstring executable,
                 std::function<bool(const Preferences::PerformanceSettings&)> apply,
                 const Cancellation* cancellation, bool restoreStartup)
    : file_(file),startup_(startup),applyPerformanceSettings_(std::move(apply)),
      cancellation_(cancellation),handle_(lens_settings_new(Borrow(executable),restoreStartup)) {}
Service::~Service() { lens_settings_drop(handle_); }

bool Service::Execute(const Request& request) {
    const Host host{this,
        [](Service* s) noexcept { return s->cancellation_ && s->cancellation_->cancelled; },
        [](Service* s,Sink out) noexcept {
            try {
                const auto file=s->file_.Read();
                if (file.status==ReadStatus::Loaded && !out.Send(file.bytes)) out.Send({});
                return file.status;
            } catch (...) { return ReadStatus::Failed; }
        },
        [](Service* s,Str bytes) noexcept {
            try { return s->file_.WriteAtomically(bytes.Copy()); } catch (...) { return false; }
        },
        [](Service* s,void* ctx,bool (*copy)(void*,const Registration*)) noexcept {
            try {
                StartupEntry entry;
                if (!s->startup_.Read(entry)) return false;
                const auto value=View(entry);
                return copy(ctx,&value);
            } catch (...) { return false; }
        },
        [](Service* s,const Registration* value) noexcept {
            try { return s->startup_.Write(value->Copy()); } catch (...) { return false; }
        },
        [](Service* s,const Perf* p) noexcept {
            try { return s->applyPerformanceSettings_ && s->applyPerformanceSettings_(p->Copy()); }
            catch (...) { return false; }
        }};
    return lens_settings_execute(handle_,&host,&request,&state_,[](void* ctx,const bridge::State* s) noexcept {
        try {
            Snapshot result;
            result.preferences=s->preferences.Copy();
            result.revision=s->revision;
            result.update=s->update.Copy();
            result.busy=s->busy;
            result.error=s->error.Copy();
            *static_cast<Snapshot*>(ctx)=std::move(result);
            return true;
        } catch (...) { return false; }
    });
}
bool Service::ExecutePage(const ui::ApplicationSettingsPageCommand& c) {
    auto request=Page(c.action);
    const auto route=lens_settings_route(request.action);
    if (route!=Route::Queue && route!=Route::Game) return false;
    request.number=(c.action==Action::RemoveGame || c.action==Action::GameBehavior) ? static_cast<int>(c.gameIndex) : c.scalePercent;
    request.gameBehavior=Text(c.gameBehavior);
    request.flag=c.flag;
    request.language=Text(c.language);
    request.theme=Text(c.uiTheme);
    request.directory=Text(c.directory);
    request.performance=View(c.performanceSettings);
    return Execute(request);
}

bool Service::LoadPreferences() { return Execute({ReadPreferences}); }
bool Service::Load() { return Execute({ReadAll}); }
bool Service::Restore() { return Execute({RestoreAll}); }
bool Service::SetLanguage(const std::string& value) {
    auto r=Page(Action::Language); r.language=Text(value); return Execute(r);
}
bool Service::SetUiTheme(const std::string& value) {
    auto r=Page(Action::UiTheme); r.theme=Text(value); return Execute(r);
}
bool Service::SetInterfaceScale(int value) {
    auto r=Page(Action::InterfaceScale); r.number=value; return Execute(r);
}
bool Service::SetGamePrograms(std::vector<std::string> programs) {
    std::vector<Str> paths;
    Request r{Games}; r.games=Paths(programs,paths); return Execute(r);
}
bool Service::SetPerformanceSettings(const Preferences::PerformanceSettings& value) {
    auto r=Page(Action::PerformanceSettings); r.performance=View(value); return Execute(r);
}
bool Service::SetBalancedMode(bool enabled) {
    auto r=Page(Action::BalancedMode); r.flag=enabled; return Execute(r);
}
bool Service::SetAutostart(bool enabled) {
    auto r=Page(Action::Autostart); r.flag=enabled; return Execute(r);
}
bool Service::SetUpdateReminders(bool enabled) {
    auto r=Page(Action::UpdateReminders); r.flag=enabled; return Execute(r);
}
bool Service::SetWallpaperDirectory(const std::string& value) {
    auto r=Page(Action::SetWallpaperDirectory); r.directory=Text(value); return Execute(r);
}
bool Service::BeginCheck() { return Execute({Begin}); }
void Service::FinishCheck(const ManifestResult& value) {
    Request r{Finish}; r.update=View(value.update); r.error=Text(value.error); Execute(r);
}
void Service::UnsupportedUpdate() { Execute({Unsupported}); }
void Service::UpdateProgress(UpdateState update, std::string error) {
    Request r{ProgressChanged}; r.update=View(update); r.error=Text(error); Execute(r);
}
void Service::CancelCheck() { Execute({Cancel}); }
const Snapshot& Service::State() const noexcept { return state_; }
}

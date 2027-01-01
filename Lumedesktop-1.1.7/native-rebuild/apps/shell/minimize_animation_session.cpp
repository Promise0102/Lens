#include "apps/shell/minimize_animation_session.h"
#include "core/widget/widget_bridge.h"
#include "platform/windows/local_settings_file_store.h"

namespace lume::shell {
using namespace platform::windows;
namespace {
namespace wire=widget::bridge;
using Prefs=minimize_animation::Preferences;
struct Session {
    Prefs preferences;
    minimize_animation::LoadState loaded;
    int error=0;
    bool stopped=false,restored=false;
};
struct SnapshotView {
    bool running,x64,x86;
    unsigned hosts,hooks,workers,entries,pending;
    DWORD systemError;
    wire::Str error;
};
struct Input {const wchar_t* data;std::size_t size;};
struct Result {bool ok,notify;};
enum class Step { Start,Configure,Stop,Save,Running };
enum class Message { Ignore,State,Apply };
struct Context {
    const std::string& path;
    minimize_animation::PreferencesStore& store;
    MinimizeAnimationRuntime& runtime;
};
static_assert(sizeof(Prefs)==24 && offsetof(Prefs,engine)==16 && sizeof(Session)==36 && sizeof(Result)==2);
static_assert(sizeof(SnapshotView)==(sizeof(void*)==8?48:36));
int Run(Context* ctx,Step step,const Prefs* p)noexcept{
    constexpr int ok=-1;
    try{
        switch(step){
        case Step::Start:if(ctx->runtime.Start(*p))return ok;break;
        case Step::Configure:if(ctx->runtime.Configure(*p))return ok;break;
        case Step::Stop:if(ctx->runtime.Stop())return ok;break;
        case Step::Save:return ctx->store.Save(ctx->path,*p)?ok:0;
        case Step::Running:return ctx->runtime.Snapshot().running?ok:0;
        }
        return int(ctx->runtime.Snapshot().error);
    }catch(...){return int(MinimizeAnimationError::InvalidSettings);}
}
extern "C" {
Result lens_minimize_restore(Session*,Context*,decltype(&Run));
Result lens_minimize_apply(Session*,Prefs,Context*,decltype(&Run));
bool lens_minimize_state(const Session*,const SnapshotView*,bool,bool,wire::Sink);
Message lens_minimize_message(const Session*,Input,Prefs*);
}
}
struct MinimizeAnimationSession::Impl {
    Impl(std::string value,Notify callback,settings::IFileStore* files,MinimizeAnimationScope scope)
        :path(std::move(value)),notify(std::move(callback)),store(files?*files:local),
         runtime(std::move(scope)){
        const auto loaded=store.Load(path);
        model={loaded.value,loaded.state};
    }
    std::string path;
    Notify notify;
    LocalSettingsFileStore local;
    minimize_animation::PreferencesStore store;
    MinimizeAnimationRuntime runtime;
    Session model{};
    std::wstring State(bool applied=false,bool saved=false) const {
        const auto s=runtime.Snapshot();
        const auto error=model.error>0?static_cast<MinimizeAnimationError>(model.error):s.error;
        const SnapshotView view{s.running,s.x64,s.x86,s.hostCount,s.hooks,s.workers,s.entries,s.pendingCleanup,
                                s.systemError,wire::Text(MinimizeAnimationErrorName(error))};
        std::string output;
        lens_minimize_state(&model,&view,applied,saved,wire::To(output));
        return {output.begin(),output.end()};
    }
    bool Restore() {
        Context host{path,store,runtime};
        const auto result=lens_minimize_restore(&model,&host,Run);
        if(result.notify&&notify)notify(State(),false);
        return result.ok;
    }
    bool Apply(const Prefs& next) {
        if(!minimize_animation::Valid(next))return false;
        Context host{path,store,runtime};
        const auto result=lens_minimize_apply(&model,next,&host,Run);
        if(result.notify&&notify)notify(State(true,result.ok),!result.ok);
        return result.ok;
    }
    std::optional<std::wstring> Handle(std::wstring_view message) {
        Prefs next;
        switch(lens_minimize_message(&model,{message.data(),message.size()},&next)){
        case Message::Ignore:return {};
        case Message::State:return State();
        case Message::Apply:return State(true,Apply(next));
        }
        return {};
    }
};
MinimizeAnimationSession::MinimizeAnimationSession(HINSTANCE,std::string path,Notify notify,
    settings::IFileStore* files,MinimizeAnimationScope scope)
    :impl_(std::make_unique<Impl>(std::move(path),std::move(notify),files,std::move(scope))) {}
MinimizeAnimationSession::~MinimizeAnimationSession() {impl_->notify={};Shutdown();}
bool MinimizeAnimationSession::Restore() {return impl_->Restore();}
bool MinimizeAnimationSession::Apply(const minimize_animation::Preferences& p) {return impl_->Apply(p);}
std::optional<std::wstring> MinimizeAnimationSession::HandleMessage(std::wstring_view m) {return impl_->Handle(m);}
std::wstring MinimizeAnimationSession::State() const {return impl_->State();}
bool MinimizeAnimationSession::Running() const {return impl_->runtime.Snapshot().running;}
bool MinimizeAnimationSession::Shutdown() {impl_->model.stopped=true;return impl_->runtime.Stop();}
const minimize_animation::Preferences& MinimizeAnimationSession::Preferences() const {return impl_->model.preferences;}
MinimizeAnimationSnapshot MinimizeAnimationSession::Snapshot() const {return impl_->runtime.Snapshot();}
}

#include "apps/shell/system_glass_session.h"
#include "core/widget/widget_bridge.h"
#include "platform/windows/local_settings_file_store.h"

namespace lume::shell {
namespace {
namespace wire=widget::bridge;
struct Wide {const wchar_t* data;std::size_t size;};
struct Plan {
    wire::Str mode,style;
    unsigned modules;
    int material,opacity;
    bool enabled,apply,frame;
};
enum class Reply {Unknown,Retry,Apply,Failed};
static_assert(sizeof(Plan)==48 && offsetof(Plan,modules)==32 && sizeof(Wide)==16);
extern "C" {
SystemGlassModel* lens_system_glass_new(bool verification);
void lens_system_glass_free(SystemGlassModel*);
void lens_system_glass_stop(SystemGlassModel*);
Plan lens_system_glass_plan(const SystemGlassModel*);
bool lens_system_glass_frame(const SystemGlassModel*,wire::Str status);
bool lens_system_glass_restore(SystemGlassModel*,const wire::Files*,wire::Str);
Reply lens_system_glass_message(SystemGlassModel*,const wire::Files*,wire::Str,Wide);
bool lens_system_glass_state(const SystemGlassModel*,wire::Str,unsigned,unsigned,wire::Sink);
}
}
SystemGlassSession::SystemGlassSession(std::string path,bool verification,std::function<void()> wake)
    :explorer_(std::move(wake)),file_(std::move(path)),model_(lens_system_glass_new(verification),lens_system_glass_free){}
void SystemGlassSession::Shutdown(){
    lens_system_glass_stop(model_.get());
    backdrop_.Shutdown();
    explorer_.Shutdown();
}
bool SystemGlassSession::Enabled()const{return lens_system_glass_plan(model_.get()).enabled;}
void SystemGlassSession::Apply(bool retry){
    const auto plan=lens_system_glass_plan(model_.get());
    if(!plan.apply)return;
    if(!plan.frame)backdrop_.Configure(0,plan.material);
    explorer_.Set(plan.modules,plan.mode.Copy(),plan.opacity,plan.style.Copy(),retry);
    ApplyFrame();
}
void SystemGlassSession::ApplyFrame(){
    if(lens_system_glass_frame(model_.get(),wire::Text(explorer_.Status())))
        backdrop_.Configure(2u,lens_system_glass_plan(model_.get()).material);
}
bool SystemGlassSession::Changed(){
    if(!explorer_.Changed())return false;
    ApplyFrame();
    return true;
}
void SystemGlassSession::Restore(){
    platform::windows::LocalSettingsFileStore local;
    const auto files=wire::Port(local);
    if(lens_system_glass_restore(model_.get(),&files,wire::Text(file_)))Apply();
}
std::wstring SystemGlassSession::State()const{
    std::string result;
    lens_system_glass_state(model_.get(),wire::Text(explorer_.Status()),backdrop_.AppliedMask(),
                            backdrop_.UnavailableMask(),wire::To(result));
    return {result.begin(),result.end()};
}
std::optional<std::wstring> SystemGlassSession::HandleMessage(std::wstring_view raw){
    if(raw.size()>384||raw.find(L"\"systemGlass\"")==raw.npos)return {};
    platform::windows::LocalSettingsFileStore local;
    const auto files=wire::Port(local);
    switch(lens_system_glass_message(model_.get(),&files,wire::Text(file_),{raw.data(),raw.size()})){
    case Reply::Unknown:return {};
    case Reply::Retry:Apply(true);break;
    case Reply::Apply:Apply();break;
    case Reply::Failed:break;
    }
    return State();
}
} // namespace lume::shell

#include "apps/shell/glass_settings_session.h"
#include "core/widget/widget_bridge.h"
#include "platform/windows/local_settings_file_store.h"
#include "platform/windows/material/glass_scope.h"
#include "platform/windows/material/widget_material_runtime.h"
#include "platform/windows/widget_ui/widget_corner.h"
#include <array>

namespace lume::shell {
namespace {
namespace wire=widget::bridge;
namespace scope=platform::windows::glass_scope;
namespace corner=platform::windows::widget_corner;
using platform::windows::AcrylicSettings;
using Resolver=std::function<uint32_t(uint32_t)>;
struct Defaults {
    LumeStudioSettings glass;
    AcrylicSettings acrylic;
    float radius,minimum,maximum;
};
struct Host {
    const Resolver* context;
    uint32_t (*shown)(const Resolver*,uint32_t);
    void (*glass)(uint32_t,const LumeStudioSettings*,const float*);
    void (*acrylic)(uint32_t,const AcrylicSettings*);
};
Host Port(const Resolver& resolver) {
    return {&resolver,
        [](const Resolver* fn,uint32_t kind) noexcept -> uint32_t {
            try{return *fn?(*fn)(kind):kind;}catch(...){return 0;}
        },
        [](uint32_t id,const LumeStudioSettings* glass,const float* radius) noexcept {
            try {
                platform::windows::WidgetMaterialRuntime::SetStudioSettings(id,glass);
                corner::Set(id,radius);
            }catch(...){}
        },
        [](uint32_t id,const AcrylicSettings* settings) noexcept {
            try{platform::windows::SetAcrylicSettings(id,settings);}catch(...){}
        }};
}
struct Wide {const wchar_t* data;std::size_t size;};
enum class Reply {Ignore,State,Flush};
static_assert(sizeof(LumeStudioSettings)==132 && offsetof(LumeStudioSettings,blurEdge)==40 &&
    offsetof(LumeStudioSettings,frostBrightness)==128 && sizeof(AcrylicSettings)==16);
static_assert(sizeof(Defaults)==160 && sizeof(Host)==32 && sizeof(Wide)==16);
extern "C" {
StudioModel* lens_studio_new(const Defaults*);
void lens_studio_free(StudioModel*);
void lens_studio_kind(StudioModel*,wire::Str,const uint32_t*,std::size_t);
void lens_studio_restore(StudioModel*,const Host*,const wire::Files*,wire::Str);
bool lens_studio_reset(StudioModel*,const Host*,uint32_t,wire::Str);
void lens_studio_copy(StudioModel*,const Host*,uint32_t,uint32_t);
Reply lens_studio_message(StudioModel*,const Host*,Wide);
bool lens_studio_flush(StudioModel*,const wire::Files*,wire::Str);
bool lens_studio_state(const StudioModel*,const Host*,wire::Sink);
}
constexpr Defaults defaults{LumeStudioSettingsDefaults,{},corner::Default,corner::Minimum,corner::Maximum};
}

GlassSettingsSession::GlassSettingsSession(std::string path)
    :path_(std::move(path)),model_(lens_studio_new(&defaults),lens_studio_free) {
    for(const auto& kind:scope::Names){
        std::array<uint32_t,scope::LimitOf(scope::TodayTodo)> slots{};
        for(uint32_t i=0;i<scope::LimitOf(kind.scope);++i)slots.at(i)=scope::ForInstance(kind.scope,i);
        lens_studio_kind(model_.get(),wire::Text(kind.key),slots.data(),scope::LimitOf(kind.scope));
    }
    Restore();
}
void GlassSettingsSession::Restore(){
    platform::windows::LocalSettingsFileStore local;
    const auto files=wire::Port(local);
    const auto host=Port(resolve_);
    lens_studio_restore(model_.get(),&host,&files,wire::Text(path_));
}
void GlassSettingsSession::ResetScope(uint32_t id){
    const auto host=Port(resolve_);
    lens_studio_reset(model_.get(),&host,id,{});
}
void GlassSettingsSession::CopyScope(uint32_t from,uint32_t to){
    const auto host=Port(resolve_);
    lens_studio_copy(model_.get(),&host,from,to);
}
bool GlassSettingsSession::Reset(std::string_view component){
    const auto host=Port(resolve_);
    return lens_studio_reset(model_.get(),&host,0,wire::Text(component));
}
bool GlassSettingsSession::Flush(){
    platform::windows::LocalSettingsFileStore local;
    const auto files=wire::Port(local);
    return lens_studio_flush(model_.get(),&files,wire::Text(path_));
}
std::wstring GlassSettingsSession::State()const{
    const auto host=Port(resolve_);
    std::string result;
    lens_studio_state(model_.get(),&host,wire::To(result));
    return {result.begin(),result.end()};
}
std::optional<std::wstring> GlassSettingsSession::Handle(std::wstring_view raw){
    const auto host=Port(resolve_);
    const auto reply=lens_studio_message(model_.get(),&host,{raw.data(),raw.size()});
    if(reply==Reply::Ignore)return {};
    if(reply==Reply::Flush)Flush();
    return State();
}
}  // namespace lume::shell
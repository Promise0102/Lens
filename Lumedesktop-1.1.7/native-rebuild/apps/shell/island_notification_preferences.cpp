#include "apps/shell/island_notification_preferences.h"
#include "apps/shell/island_settings_ffi.h"
#include <utility>

namespace lume::shell {
namespace {
using namespace island_settings;
using Preferences=IslandNotificationSettings;
using Change=IslandNotificationChange;
constexpr std::size_t MaxFileBytes=4096;

struct View {
    IslandNotificationValues values;
    Bytes sleep,work,style;
    explicit View(const Preferences& p):values(p),sleep(Borrow(p.sleepTime)),work(Borrow(p.offWorkTime)),style(Borrow(p.offWorkStyle)){}
};
struct Receiver {
    void* ctx;
    void (*receive)(void*,const View*) noexcept;
};
struct Status {
    std::uint64_t revision;
    Bytes loaded,error;
    bool applied,saved;
};
static_assert(sizeof(View)==96&&sizeof(Status)==48&&sizeof(Change)==8);
extern "C" {
bool lens_island_settings_read(Bytes,const View*,Receiver) noexcept;
void lens_island_settings_write(const View*,const Status*,Writer) noexcept;
Change lens_island_settings_command(Text,const View*,const View*,bool runtime,bool enabled,Receiver) noexcept;
}
Receiver Receive(Preferences& next){
    return {&next,[](void* ctx,const View* candidate)noexcept{
        auto& p=*static_cast<Preferences*>(ctx);
        static_cast<IslandNotificationValues&>(p)=candidate->values;
        p.sleepTime=candidate->sleep.View();p.offWorkTime=candidate->work.View();p.offWorkStyle=candidate->style.View();
    }};
}
std::string SettingsPath(const std::string& islandPath) {
    if (islandPath.empty()) return {};
    const auto dot = islandPath.rfind(".json");
    return dot != std::string::npos && dot + 5 == islandPath.size()
        ? islandPath.substr(0, dot) + "-notifications.json" : islandPath + ".notifications.json";
}
}
IslandNotificationPreferences::IslandNotificationPreferences(settings::IFileStore& files,const std::string& islandPath)
    : files_(files),path_(SettingsPath(islandPath)){Load();}
void IslandNotificationPreferences::Load(){
    if(path_.empty()||!files_.Exists(path_))return;
    std::string data;
    const View defaults(preferences_);
    Preferences next;
    if(files_.ReadBounded(path_,MaxFileBytes,data)&&lens_island_settings_read(Borrow(data),&defaults,Receive(next))){
        preferences_=std::move(next);loaded_="loaded";return;
    }
    loaded_="failed";error_="load";
}
bool IslandNotificationPreferences::Commit(const Preferences& next){
    if(path_.empty()){error_="save";return false;}
    const View view(next);
    std::string data;
    lens_island_settings_write(&view,nullptr,Write(data));
    if(Replace(files_,path_,data,MaxFileBytes)){
        preferences_=next;loaded_="loaded";error_.clear();return true;
    }
    error_="save";return false;
}
std::wstring IslandNotificationPreferences::State(bool applied,bool saved)const{
    const Status status{revision_,Borrow(loaded_),Borrow(error_),applied,saved};
    const View view(preferences_);
    std::string data;
    lens_island_settings_write(&view,&status,Write(data));
    return {data.begin(),data.end()}; // The schema only permits ASCII values.
}
std::wstring IslandNotificationPreferences::State()const{return State(false,false);}
std::optional<std::wstring> IslandNotificationPreferences::Handle(std::wstring_view raw,Change* effect,bool enabled){
    using Op=Change::Op;
    if(effect)*effect={};
    const Preferences initial;
    Preferences next;
    const View before(preferences_),defaults(initial);
    const auto plan=lens_island_settings_command({raw.data(),raw.size()},&before,&defaults,effect!=nullptr,enabled,Receive(next));
    switch(plan.op){
    case Op::Ignore:return {};
    case Op::Snapshot:return State();
    case Op::Invalid:++revision_;error_="invalid";return State(true,false);
    case Op::Apply:
        ++revision_;
        if(!Commit(next))return State(true,false);
        if(effect)*effect=plan;
        return State(true,true);
    default:
        if(effect)*effect=plan;
        return State(true,false);
    }
}
} // namespace lume::shell

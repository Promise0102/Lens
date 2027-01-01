#include "apps/shell/island_reminder_scheduler.h"
#include "core/dynamic_island/island_ffi.h"
#include <algorithm>

namespace lume::shell {
namespace {
using dynamic_island::ffi::Text;
using dynamic_island::ffi::View;
struct Hour {Text label;int temperature,code;};
struct TickView {
    std::uint64_t now;
    std::int64_t day;
    std::uint64_t idle,age,revision;
    Text sleepTime,offTime,city;
    Hour hours[6];
    std::size_t count;
    int minute,second,waterInterval,waterGoal,standInterval,sleepLead,temperature,code,dropDegrees;
    bool locked,english,water,stand,sleep,off,countdown,severe,rain,cooling,weather;
};
struct Output {
    void* context;
    void (*send)(void*,IslandReminderKind,Text,Text,bool) noexcept;
};
static_assert(sizeof(TickView)==288&&offsetof(TickView,locked)==276&&sizeof(Output)==16);
extern "C" {
IslandSchedule* lens_island_reminder_new() noexcept;
void lens_island_reminder_drop(IslandSchedule*) noexcept;
void lens_island_reminder_tick(IslandSchedule*,const TickView*,Output) noexcept;
}
}
IslandReminderScheduler::IslandReminderScheduler()
    :state_(lens_island_reminder_new(),lens_island_reminder_drop){}

std::vector<IslandReminderNotice> IslandReminderScheduler::Tick(
    const IslandNotificationSettings& p,const IslandReminderTick& t) {
    const auto& w=t.weather;
    const std::wstring sleep(p.sleepTime.begin(),p.sleepTime.end()),off(p.offWorkTime.begin(),p.offWorkTime.end());
    const bool countdown=p.offWorkStyle=="countdown";
    TickView view{t.nowMs,t.localDay,t.idleMs,t.weatherAgeMs,t.weatherRevision,View(sleep),View(off),View(w.city),{},
        std::min(w.hours,w.hourly.size()),t.minuteOfDay,t.secondOfMinute,p.waterIntervalMinutes,p.waterGoal,
        p.standIntervalMinutes,p.sleepLeadMinutes,w.temperature,w.code,p.temperatureDropDegrees,t.locked,t.english,
        p.waterEnabled,p.standEnabled,p.sleepEnabled,p.offWorkEnabled&&(countdown||p.offWorkStyle=="default"),
        countdown,p.weatherSevere,p.weatherRain,p.weatherTemperatureDrop,w.enabled&&w.available&&!w.failed};
    for(std::size_t i=0;i<view.count;++i){
        const auto& hour=w.hourly[i];
        view.hours[i]={View(hour.label),hour.temperature,hour.code};
    }
    struct Result {std::uint64_t now;std::vector<IslandReminderNotice> notices;};
    Result out{t.nowMs,{}};
    lens_island_reminder_tick(state_.get(),&view,{&out,[](void* ctx,IslandReminderKind kind,Text title,Text body,bool voice) noexcept {
        auto& result=*static_cast<Result*>(ctx);
        constexpr const char* names[]={"water","stand","sleep","severe-weather","rain","temperature-drop","off-work"};
        const std::string id=std::string(names[static_cast<unsigned>(kind)])+"-"+std::to_string(result.now);
        result.notices.push_back({id,{title.ptr,title.size},{body.ptr,body.size},kind,voice?"countdown":"default"});
    }});
    return std::move(out.notices);
}
} // namespace lume::shell

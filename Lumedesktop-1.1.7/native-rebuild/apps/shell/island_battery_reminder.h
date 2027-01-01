#pragma once
#include "platform/windows/dynamic_island/island_batteries.h"
#include <cstdint>
#include <functional>
#include <memory>

namespace lume::shell {
namespace island_battery {
struct Battery;
enum class Stage : unsigned {None,Low,Critical};
extern "C" {
    Battery* lens_notice_battery_new();
    void lens_notice_battery_drop(Battery*);
    bool lens_notice_battery_due(const Battery*,std::uint64_t);
    bool lens_notice_battery_sample(Battery*,std::uint64_t,bool);
    Stage lens_notice_battery_stage(Battery*,unsigned,std::size_t,int,bool);
    void lens_notice_battery_shown(Battery*,unsigned,std::size_t,bool);
}
}
class IslandBatteryReminder final {
    std::unique_ptr<island_battery::Battery,decltype(&island_battery::lens_notice_battery_drop)> state_{
        island_battery::lens_notice_battery_new(),island_battery::lens_notice_battery_drop};
public:
    template<class Read,class Present>
    void Poll(std::uint64_t now,const Read& read,const Present& present){
        using namespace island_battery;
        if(!lens_notice_battery_due(state_.get(),now))return;
        const auto snapshot=read();
        if(!lens_notice_battery_sample(state_.get(),now,snapshot.pending))return;
        for(const auto& row:snapshot.devices){
            const auto kind=static_cast<unsigned>(row.kind);
            const auto key=row.sourceId?row.sourceId:std::hash<std::wstring>{}(row.name);
            const auto stage=lens_notice_battery_stage(state_.get(),kind,key,row.percent,row.charging);
            const bool critical=stage==Stage::Critical;
            if(stage!=Stage::None&&present(row,critical))lens_notice_battery_shown(state_.get(),kind,key,critical);
        }
    }
};
} // namespace lume::shell

#include "platform/windows/dynamic_island/compact_widgets.h"
#include "platform/windows/dynamic_island/island_media_paint.h"
#include "core/calendar/lunar_calendar.h"
#include "platform/windows/text_util.h"
#include "platform/windows/dynamic_island/notification_icon.h"
#include <array>
#include <cmath>
#include <limits>

namespace lume::platform::windows {
namespace {
using W=dynamic_island::CompactWidget;
island_icon::Bitmap Icon(W kind) {
    thread_local std::array<island_icon::Bitmap,dynamic_island::CompactWidgetIds.size()> icons;
    thread_local std::uint32_t attempted=0;
    const auto index=static_cast<unsigned>(kind);
    if(index>=icons.size())return {};
    island_icon::lens_compact_icon(&attempted,index,&icons[index],island_icon::Copy);
    return icons[index];
}
struct Result {double progress,other;unsigned color;bool available,hasProgress,hasOther;};
static_assert(sizeof(Result)==24);
struct Update {
    std::uint64_t refreshed,diskAt;
    double disk;
    unsigned battery;
    bool hasBattery,plugged,charging,diskRead;
};
static_assert(sizeof(Update)==32);
extern "C" {
bool lens_compact_refresh(SYSTEMTIME*,Update*) noexcept;
Result lens_island_read_compact(const CompactSample*,W,void*,
    void (*)(void*,CompactBytes,CompactBytes) noexcept) noexcept;
void lens_island_compact_values(const CompactSample*,void*,void (*)(void*,CompactBytes) noexcept) noexcept;
}
}
void CompactData::Refresh() {
    Update state{};state.refreshed=refreshed;state.diskAt=diskAt;
    if(!lens_compact_refresh(&time,&state))return;
    refreshed=state.refreshed;diskAt=state.diskAt;
    plugged=state.plugged;charging=state.charging;hasBattery=state.hasBattery;
    battery=state.battery<=100?std::optional<double>{state.battery}:std::nullopt;
    if(state.diskRead)disk=std::isfinite(state.disk)?std::optional<double>{state.disk}:std::nullopt;
}
CompactSample CollectCompact(const CompactData& data,const dynamic_island::Weather& weather,
    const std::optional<performance::Snapshot>& metrics,bool english,bool lunar) {
    using dynamic_island::ffi::View;
    constexpr double absent=std::numeric_limits<double>::quiet_NaN();
    const auto& t=data.time;
    const auto label=lunar?calendar::LookupLunar({t.wYear,t.wMonth,t.wDay}).lunarDate:std::string_view{};
    return {t,GetTickCount64(),metrics?metrics->monotonicMillis:0,{label.data(),label.size()},
        View(weather.condition),View(weather.sunrise),View(weather.sunset),
        data.battery.value_or(absent),data.disk.value_or(absent),
        metrics?metrics->cpu.value_or(absent):absent,metrics?metrics->memory.value_or(absent):absent,
        metrics?metrics->download.value_or(absent):absent,metrics?metrics->upload.value_or(absent):absent,
        weather.humidity.value_or(absent),weather.windSpeed.value_or(absent),weather.windDirection.value_or(absent),
        weather.uv.value_or(absent),weather.pressure.value_or(absent),weather.visibility.value_or(absent),
        weather.apparentTemperature.value_or(absent),weather.precipitation.value_or(absent),
        weather.high,weather.low,weather.temperature,data.files,english,data.plugged,data.hasBattery,
        weather.available,weather.hasRange,metrics.has_value()};
}
std::wstring EncodeCompact(const CompactSample& sample) {
    std::wstring encoded;
    lens_island_compact_values(&sample,&encoded,[](void* ctx,CompactBytes value) noexcept {
        *static_cast<std::wstring*>(ctx)=text::Wide({value.data,value.size});
    });
    return encoded;
}
CompactValue ReadCompact(W kind,const CompactData& data,const dynamic_island::Weather& weather,
    const std::optional<performance::Snapshot>& metrics,bool english) {
    const auto sample=CollectCompact(data,weather,metrics,english,kind==W::Lunar);
    CompactValue value;
    const auto result=lens_island_read_compact(&sample,kind,&value,[](void* ctx,CompactBytes a,CompactBytes b) noexcept {
        auto& out=*static_cast<CompactValue*>(ctx);
        out.text=text::Wide({a.data,a.size});out.secondary=text::Wide({b.data,b.size});
    });
    value.available=result.available;value.color=result.color;
    if(result.hasProgress)value.progress=result.progress;
    if(result.hasOther)value.secondProgress=result.other;
    return value;
}
void DrawCompact(WidgetCanvas& c,W kind,WidgetRect r,const CompactData& data,const dynamic_island::Weather& weather,
    const std::optional<performance::Snapshot>& metrics,bool english,float alpha,bool right) {
    if(kind==W::None||alpha<=.01f)return;
    const auto value=ReadCompact(kind,data,weather,metrics,english);
    const auto icon=kind>=W::Files?Icon(kind):nullptr;
    const island_paint::Reading reading{data.time,island_paint::View(value.text),island_paint::View(value.secondary),
        island_paint::Image(icon),value.progress.value_or(-1.),value.secondProgress.value_or(-1.),
        static_cast<unsigned>(kind),value.color,data.files,value.available};
    island_paint::lens_island_reading(island_paint::Paint(c),&reading,r,alpha,right);
}
}

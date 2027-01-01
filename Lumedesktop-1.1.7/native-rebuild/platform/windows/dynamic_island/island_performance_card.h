#pragma once
#include "platform/windows/dynamic_island/compact_widgets.h"
#include "platform/windows/dynamic_island/island_batteries.h"
#include "platform/windows/dynamic_island/island_paint.h"
#include <algorithm>
#include <limits>

namespace lume::platform::windows {
namespace island_paint {
struct Battery { Text name; unsigned kind; int percent; bool charging; };
struct Performance { double readings[3]; Battery devices[3]; unsigned count; bool pending,english; };
static_assert(sizeof(Battery)==32 && sizeof(Performance)==128);
extern "C" void lens_island_performance(Canvas,WidgetRect,const Performance*,float alpha) noexcept;
}

// The shared sampler owns device identity. Only the three visible names,
// status values and charge flags are borrowed during a paint.
inline void DrawIslandPerformanceCard(WidgetCanvas& canvas,WidgetRect card,
    const std::optional<performance::Snapshot>& snapshot,const IslandBatteries& batteries,bool english,float alpha=1.f) {
    const auto missing=std::numeric_limits<double>::quiet_NaN();
    island_paint::Performance state{{snapshot?snapshot->cpu.value_or(missing):missing,
        snapshot?snapshot->gpu.value_or(missing):missing,snapshot?snapshot->memory.value_or(missing):missing},
        {},static_cast<unsigned>(std::min<std::size_t>(3,batteries.devices.size())),batteries.pending,english};
    for(unsigned i=0;i<state.count;++i){
        const auto& d=batteries.devices[i];
        state.devices[i]={island_paint::View(d.name),static_cast<unsigned>(d.kind),d.percent,d.charging};
    }
    island_paint::lens_island_performance(island_paint::Paint(canvas),card,&state,alpha);
}
}

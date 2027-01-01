#pragma once
#include "core/dock/dock_model.h"
#include "platform/windows/display_monitors.h"
#include <cstddef>
#include <optional>
#include <vector>

namespace lume::platform::windows {
extern "C" bool lens_dock_occupied(RECT,RECT,dock::Edge) noexcept;
extern "C" bool lens_dock_edge(POINT,RECT,RECT,dock::Edge) noexcept;
struct DockArea { RECT bounds,work; };
struct DockDisplays {
    const void* context;
    std::size_t count;
    DockArea (*get)(const void*,std::size_t) noexcept;
    explicit DockDisplays(const std::vector<DisplayMonitor>& screens) noexcept:
        context(&screens),count(screens.size()),get([](const void* data,std::size_t i) noexcept {
            const auto& m=(*static_cast<const std::vector<DisplayMonitor>*>(data))[i];
            return DockArea{m.bounds,m.work};
        }) {}
};
extern "C" std::size_t lens_dock_edge_entry(const DockDisplays*,POINT,dock::Edge,bool,bool,bool*) noexcept;
class DockSummonEdge {
public:
    // A reserved strip (usually the Windows taskbar) keeps its whole hit
    // area. On that side the trigger is a narrow band in the work area.
    static bool Occupied(const DisplayMonitor& screen, dock::Edge edge) {
        return lens_dock_occupied(screen.bounds,screen.work,edge);
    }
    static bool AtEdge(POINT point, const DisplayMonitor& screen, dock::Edge edge) {
        return lens_dock_edge(point,screen.bounds,screen.work,edge);
    }

    void Reset(std::optional<POINT> point, const std::vector<DisplayMonitor>& screens, dock::Edge edge) {
        const DockDisplays displays(screens);
        lens_dock_edge_entry(&displays,point.value_or(POINT{}),edge,true,point.has_value(),&touching_);
    }

    std::optional<std::size_t> Move(POINT point, const std::vector<DisplayMonitor>& screens, dock::Edge edge) {
        const DockDisplays displays(screens);
        const auto i=lens_dock_edge_entry(&displays,point,edge,false,true,&touching_);
        return i<screens.size()?std::optional<std::size_t>{i}:std::nullopt;
    }

private:
    bool touching_ = true;
};
}  // namespace lume::platform::windows

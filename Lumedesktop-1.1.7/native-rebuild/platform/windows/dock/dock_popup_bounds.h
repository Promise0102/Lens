#pragma once
#include "core/dock/dock_model.h"
#include <windows.h>
#include <algorithm>

namespace lume::platform::windows {
extern "C" RECT lens_dock_space(RECT,RECT,dock::Edge,LONG) noexcept;
extern "C" POINT lens_dock_origin(RECT,RECT,dock::Edge,LONG,LONG) noexcept;

inline RECT SpaceInsideDock(RECT work, const RECT& anchor, dock::Edge edge, LONG gap) {
    return lens_dock_space(work,anchor,edge,gap);
}
inline POINT DockPopupOrigin(const RECT& space, const RECT& anchor, dock::Edge edge, LONG width, LONG height) {
    return lens_dock_origin(space,anchor,edge,width,height);
}
}

#pragma once
#include "platform/windows/dock/dock_native.h"
#include "platform/windows/widget_ui/widget_canvas.h"
#include <algorithm>
#include <cmath>

namespace lume::platform::windows {
// Keep the full icon-sized bitmap so drawing preserves its width; the ratio
// controls only how much of the mirrored image has nontransparent pixels.
inline WidgetBitmap MakeDockReflection(const WidgetBitmap& source, int ratio, dock::Edge edge = dock::Edge::Bottom){
    if(ratio<=0||!source.width||!source.height||source.pixels.size()!=
        static_cast<std::size_t>(source.width)*source.height)return {};
    WidgetBitmap result{source.width,source.height,{}};
    result.pixels.resize(source.pixels.size());
    if (!dock_native::lens_dock_reflect(dock::ffi::Span(source.pixels),
        {source.width,source.height},ratio,edge,result.pixels.data())) return {};
    return result;
}
}

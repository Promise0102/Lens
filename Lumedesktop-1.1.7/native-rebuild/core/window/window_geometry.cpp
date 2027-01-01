#include "core/window/window_geometry.h"
#include "core/geometry_ffi.h"

namespace lume::window {

int ScaleLogicalToPhysical(int pixels, unsigned dpi) {
    return geometry::lens_logical_to_physical(pixels, dpi);
}

int ScalePhysicalToLogical(int pixels, unsigned dpi) {
    return geometry::lens_physical_to_logical(pixels, dpi);
}

PhysicalRect ScaleLogicalToPhysical(const LogicalRect& r, unsigned dpi) {
    return {ScaleLogicalToPhysical(r.x, dpi), ScaleLogicalToPhysical(r.y, dpi),
            ScaleLogicalToPhysical(r.width, dpi), ScaleLogicalToPhysical(r.height, dpi)};
}

LogicalRect ScalePhysicalToLogical(const PhysicalRect& r, unsigned dpi) {
    return {ScalePhysicalToLogical(r.x, dpi), ScalePhysicalToLogical(r.y, dpi),
            ScalePhysicalToLogical(r.width, dpi), ScalePhysicalToLogical(r.height, dpi)};
}

LogicalRect ClampToWorkArea(const LogicalRect& bounds, const WorkArea& area) {
    return geometry::lens_clamp_to_work_area(bounds, area);
}

bool Contains(const LogicalRect& bounds, int x, int y) noexcept {
    return geometry::lens_contains(bounds, x, y);
}

}  // namespace lume::window

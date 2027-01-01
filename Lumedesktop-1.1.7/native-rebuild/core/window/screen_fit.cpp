#include "core/window/screen_fit.h"
#include "core/geometry_ffi.h"

namespace lume::window {

double FitScale(double width, double height) noexcept {
    return geometry::lens_fit_scale(width, height);
}

int FitLength(int length, double scale, int minimum) noexcept {
    return geometry::lens_fit_length(length, scale, minimum);
}

PhysicalRect FitInside(PhysicalRect bounds, const PhysicalRect& work, int minWidth, int minHeight) noexcept {
    return geometry::lens_fit_inside(bounds, work, minWidth, minHeight);
}

PhysicalRect FreeSlot(const PhysicalRect& work, int width, int height, int margin, int gap,
                      const std::vector<PhysicalRect>& occupied) {
    return geometry::lens_free_slot(work, width, height, margin, gap, occupied.data(), occupied.size());
}

}  // namespace lume::window

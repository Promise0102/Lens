#include "core/ui/original_window_layout.h"
#include "core/geometry_ffi.h"

namespace lume::ui {

PageBounds CalculateOriginalWindowBounds(PageBounds work) noexcept {
    return geometry::lens_original_window(work);
}

PageBounds CalculateManagerWindowBounds(PageBounds work) noexcept {
    return geometry::lens_manager_window(work);
}

double CalculateOriginalZoom(int width, int height) noexcept {
    return geometry::lens_original_zoom(width, height);
}

PageBounds ScaleManagerWindowBounds(PageBounds baseline, int percent) noexcept {
    return geometry::lens_scale_manager(baseline, percent);
}

double CalculateManagerZoom(int width, int height, int percent) noexcept {
    return geometry::lens_manager_zoom(width, height, percent);
}

PageBounds RestoreOriginalWindowBounds(PageBounds saved, PageBounds oldWork, PageBounds currentWork,
                                       int savedDpi, int currentDpi) noexcept {
    return geometry::lens_restore_window(saved, oldWork, currentWork, savedDpi, currentDpi);
}

}  // namespace lume::ui

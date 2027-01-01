#pragma once

#include "core/glass/glass_types.h"
#include "core/ui/original_window_layout.h"
#include "core/window/window_types.h"

#include <cstddef>
#include <type_traits>

namespace lume::geometry {

// All these value types must match Rust's #[repr(C)] geometry::Rect, including
// the elements borrowed from the occupied vector for the duration of FreeSlot.
template <typename T>
inline constexpr bool RectLayout =
    std::is_standard_layout_v<T> && std::is_trivially_copyable_v<T> &&
    sizeof(T) == 16 && alignof(T) == 4 && offsetof(T, x) == 0 &&
    offsetof(T, y) == 4 && offsetof(T, width) == 8 && offsetof(T, height) == 12;
static_assert(sizeof(int) == 4 && RectLayout<window::LogicalRect> && RectLayout<window::WorkArea> &&
              RectLayout<window::PhysicalRect> && RectLayout<glass::PhysicalRect> && RectLayout<ui::PageBounds>);

extern "C" {
int lens_logical_to_physical(int, unsigned) noexcept;
int lens_physical_to_logical(int, unsigned) noexcept;
window::LogicalRect lens_clamp_to_work_area(window::LogicalRect, window::WorkArea) noexcept;
bool lens_contains(window::LogicalRect, int, int) noexcept;
double lens_fit_scale(double, double) noexcept;
int lens_fit_length(int, double, int) noexcept;
window::PhysicalRect lens_fit_inside(window::PhysicalRect, window::PhysicalRect, int, int) noexcept;
window::PhysicalRect lens_free_slot(window::PhysicalRect, int, int, int, int,
                                    const window::PhysicalRect*, std::size_t) noexcept;
glass::PhysicalRect lens_glass_sample(glass::PhysicalRect, glass::PhysicalRect, int) noexcept;
ui::PageBounds lens_original_window(ui::PageBounds) noexcept;
ui::PageBounds lens_manager_window(ui::PageBounds) noexcept;
double lens_original_zoom(int, int) noexcept;
double lens_manager_zoom(int, int, int) noexcept;
ui::PageBounds lens_scale_manager(ui::PageBounds, int) noexcept;
ui::PageBounds lens_restore_window(ui::PageBounds, ui::PageBounds, ui::PageBounds, int, int) noexcept;
}

}  // namespace lume::geometry

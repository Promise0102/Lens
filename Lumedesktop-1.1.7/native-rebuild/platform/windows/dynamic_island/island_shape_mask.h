#pragma once
#include "core/dynamic_island/island_shape.h"
#include "platform/windows/widget_ui/widget_canvas.h"
#include <cstddef>
#include <cstdint>
#include <memory>

namespace lume::platform::windows {
namespace island_mask {
struct Mask;
struct Shape { unsigned stride,rows; float width,height,radius,mix,scale; };
struct Stats { std::uint64_t generation; std::size_t entries,capacity; };
extern "C" {
Mask* lens_island_mask_new() noexcept;
void lens_island_mask_drop(Mask*) noexcept;
void lens_island_mask_reset(Mask*) noexcept;
Stats lens_island_mask_stats(const Mask*) noexcept;
bool lens_island_mask_apply(Mask*,std::uint32_t* pixels,std::size_t count,Shape) noexcept;
float lens_island_distance(float x,float y,float width,float height,float radius,float mix) noexcept;
}
}

class IslandShapeMask final {
public:
    bool Apply(WidgetBitmap& bitmap,float width,float height,float radius,float mix,float scale) {
        return island_mask::lens_island_mask_apply(mask_.get(),bitmap.pixels.data(),bitmap.pixels.size(),
            {bitmap.width,bitmap.height,width,height,radius,mix,scale});
    }
    void Reset() { island_mask::lens_island_mask_reset(mask_.get()); }
    std::uint64_t Generation() const { return island_mask::lens_island_mask_stats(mask_.get()).generation; }
    std::size_t EntryCount() const { return island_mask::lens_island_mask_stats(mask_.get()).entries; }
    std::size_t Capacity() const { return island_mask::lens_island_mask_stats(mask_.get()).capacity; }
private:
    std::unique_ptr<island_mask::Mask,decltype(&island_mask::lens_island_mask_drop)> mask_{
        island_mask::lens_island_mask_new(),&island_mask::lens_island_mask_drop};
};
} // namespace lume::platform::windows

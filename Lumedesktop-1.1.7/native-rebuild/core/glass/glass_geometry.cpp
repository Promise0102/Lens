#include "core/glass/glass_geometry.h"
#include "core/geometry_ffi.h"

namespace lume::glass {

MaterialCoordinates ComputeMaterialCoordinates(const PhysicalRect& owner,
                                               const PhysicalRect& background,
                                               int padding) {
    return {owner, geometry::lens_glass_sample(owner, background, padding)};
}

}  // namespace lume::glass

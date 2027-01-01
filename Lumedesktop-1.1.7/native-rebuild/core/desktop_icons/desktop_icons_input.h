#pragma once
#include <cstdint>

namespace lume::desktop_icons {
// Input coordinates are physical pixels, including negative monitor coordinates.
// The transport supplies Windows' double-click time and half-rectangle tolerances.
class DoubleClick final {
public:
    bool Press(std::uintptr_t target, bool blank, int x, int y, std::uint32_t now,
               std::uint32_t interval, int halfWidth, int halfHeight) noexcept;
    void Reset() noexcept { target_ = 0; }
private:
    std::uintptr_t target_ = 0;
    int x_ = 0, y_ = 0;
    std::uint32_t time_ = 0;
};
}

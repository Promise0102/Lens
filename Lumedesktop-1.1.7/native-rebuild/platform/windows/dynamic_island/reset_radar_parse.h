#pragma once

#include <optional>
#include <string>

namespace lume::platform::windows::radar {
// Only validated times, fixed tokens and locally formatted labels cross into the UI.
struct Summary {
    std::string day, status = "none", kind = "unknown", observed, next, checked;
    int count = 0;
    bool degraded = false;
};

std::optional<Summary> Parse(const std::string& utf8);
} // namespace lume::platform::windows::radar

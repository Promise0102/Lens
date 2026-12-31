#pragma once

#include <cstdint>
#include <optional>
#include <string>

namespace lume::platform::windows::radar {
// Only validated times, fixed tokens and locally formatted labels cross into the UI.
struct Summary {
    std::string day, status = "none", kind = "unknown", observed, next, checked;
    int count = 0;
    bool degraded = false;
    // UTC Unix seconds, with zero for an unspecified endpoint. Calendar
    // dates without a clock use the Beijing day bounds for expiry only.
    std::int64_t nextFrom=0,nextThrough=0,estimateFrom=0,estimateThrough=0;
    std::string precision;
    bool inferred=false;
    std::string nextKind="unknown",eventTime;
    bool pendingConfirmation=false;
};

std::optional<Summary> Parse(const std::string& utf8);
} // namespace lume::platform::windows::radar

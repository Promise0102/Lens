#pragma once

#include "platform/windows/dynamic_island/island_batteries.h"
#include <cstdint>
#include <functional>
#include <map>
#include <utility>

namespace lume::shell {
// Run from the island's existing notification tick. A missing device, an
// unsuccessful read or a sleeping receiver is not evidence of a recharge.
class IslandBatteryReminder final {
    using Battery = platform::windows::IslandBattery;
    enum class Stage { Low, Critical };
    std::map<std::pair<Battery::Kind, std::size_t>, Stage> warned_;
    std::uint64_t nextCheck_ = 0;
    unsigned pendingChecks_ = 0;

public:
    template<class Read, class Present>
    void Poll(std::uint64_t now, const Read& read, const Present& present) {
        if (now < nextCheck_) return;
        const auto snapshot = read();
        // Both workers can return the previous sample while refreshing.
        // Re-check completion briefly, then back off even if a driver hangs.
        if (snapshot.pending && ++pendingChecks_ <= 5) {
            nextCheck_ = now + 1000;
            return;
        }
        nextCheck_ = now + 60000;
        pendingChecks_ = 0;
        if (snapshot.pending) return;

        for (const auto& row : snapshot.devices) {
            const auto key = std::make_pair(row.kind, row.sourceId ? row.sourceId : std::hash<std::wstring>{}(row.name));
            if (row.charging || (row.percent >= 25 && row.percent <= 100)) {
                warned_.erase(key);
                continue;
            }
            if (row.percent < 0 || row.percent > 100) continue;
            // Five percentage points of hysteresis at each threshold.
            const auto previous = warned_.find(key);
            if (previous != warned_.end() && row.percent >= 15) previous->second = Stage::Low;
            if (row.percent > 20) continue;
            const auto stage = row.percent <= 10 ? Stage::Critical : Stage::Low;
            if (previous != warned_.end() && previous->second >= stage) continue;
            // Starting at or below 10% consumes both alerts. A blocked popup
            // leaves this alert eligible on the next fresh sample.
            if (present(row, stage == Stage::Critical)) warned_[key] = stage;
        }
    }
};
} // namespace lume::shell

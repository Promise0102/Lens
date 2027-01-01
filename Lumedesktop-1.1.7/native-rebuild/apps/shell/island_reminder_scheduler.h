#pragma once
#include "apps/shell/island_notification_preferences.h"
#include "core/dynamic_island/island_model.h"
#include <array>
#include <cstdint>
#include <limits>
#include <memory>
#include <optional>
#include <string>
#include <vector>

namespace lume::shell {
enum class IslandReminderKind { Water, Stand, Sleep, SevereWeather, Rain, TemperatureDrop, OffWork };
struct IslandReminderNotice {
    std::string id;
    std::wstring title, body;
    IslandReminderKind kind = IslandReminderKind::Water;
    std::string style = "default";
};
struct IslandReminderTick {
    std::uint64_t nowMs = 0;       // monotonic, e.g. GetTickCount64()
    std::int64_t localDay = 0;     // consecutive civil days, never YYYYMMDD
    int minuteOfDay = 0;
    std::uint64_t idleMs = 0;
    bool locked = false, english = false;
    dynamic_island::Weather weather;
    // Age of the actual provider snapshot, not time since this view last saw it.
    std::uint64_t weatherAgeMs = std::numeric_limits<std::uint64_t>::max();
    std::uint64_t weatherRevision = 0; // stable updatedAt/sourceUpdatedAt of that snapshot
    int secondOfMinute = 0;
};

// Pure policy: no timers, I/O, permissions, weather requests or window ownership.
// Call on the UI timer and immediately after confirmed preference changes.
struct IslandSchedule;
class IslandReminderScheduler final {
public:
    IslandReminderScheduler();
    static constexpr std::uint64_t IdleBreakMillis = 5 * 60 * 1000;
    static constexpr std::uint64_t MaxTickGapMillis = 2 * 60 * 1000;
    static constexpr std::uint64_t MaxWeatherAgeMillis = 90 * 60 * 1000;
    static constexpr std::size_t MaxNoticesPerTick = 7;
    std::vector<IslandReminderNotice> Tick(const IslandNotificationSettings&, const IslandReminderTick&);
private:
    using Deleter=void (*)(IslandSchedule*) noexcept;
    std::unique_ptr<IslandSchedule,Deleter> state_;
};
} // namespace lume::shell

#pragma once
#include "platform/windows/dynamic_island/reset_radar_parse.h"
#include <array>
#include <cstdint>
#include <string>

namespace lume::platform::windows::radar {
inline constexpr std::array<int,6> Intervals{10,30,60,120,360,720};
struct Snapshot {
    std::array<Summary,2> products{};
    std::array<std::int64_t,2> fetched{};
    std::array<bool,2> failed{};
    bool loading=false;
    int interval=120;
    bool saveFailed=false;
    bool rateLimited=false;
};
void Start(const std::string& path,bool enabled);
void Enable(bool enabled);
void Stop();
Snapshot Read();
bool Refresh();
bool ChangeInterval(int minutes);
// Used by the native private-desktop test. Only available without a running feed.
void SetTestSnapshot(const Snapshot* data);
}

// Pure simulation: no device handles, foreground windows or system timers.
#include "apps/shell/island_battery_reminder.h"
#include <cassert>
#include <cstdio>

using lume::platform::windows::IslandBatteries;
using lume::platform::windows::IslandBattery;
using lume::shell::IslandBatteryReminder;
using Kind = IslandBattery::Kind;

int main() {
    IslandBatteryReminder reminder;
    IslandBatteries snapshot;
    unsigned reads = 0;
    bool allowed = true;
    std::vector<int> notices;
    const auto read = [&] { ++reads; return snapshot; };
    const auto present = [&](const IslandBattery& device, bool critical) {
        if (!allowed) return false;
        assert(critical == (device.percent <= 10));
        assert(!device.charging);
        notices.push_back(device.percent);
        return true;
    };
    IslandBattery mouse{Kind::Mouse, L"VGN F2 Ultra+", 20, false, 11};
    snapshot = {{mouse}, true};
    reminder.Poll(0, read, present);
    reminder.Poll(999, read, present);
    assert(reads == 1 && notices.empty()); // Never alert using the old pending sample.
    snapshot.pending = false;
    snapshot.devices.front().percent = 80;
    reminder.Poll(1000, read, present);
    reminder.Poll(60999, read, present);
    assert(reads == 2 && notices.empty());

    std::uint64_t now = 1000;
    const auto sample = [&](std::vector<IslandBattery> devices) {
        snapshot.devices = std::move(devices);
        now += 60000;
        reminder.Poll(now, read, present);
    };
    const auto level = [&](int percent, bool charging = false) {
        mouse.percent = percent;
        mouse.charging = charging;
        sample({mouse});
    };
    level(20); level(21); level(20); level(14);
    sample({}); // Sleep or disconnect does not signal a charge.
    level(-1); level(101); level(13); level(10); level(11); level(10); level(0);
    assert((notices == std::vector<int>{20, 10}));
    level(15); level(10); level(24); level(20); level(9);
    assert((notices == std::vector<int>{20, 10, 10, 9}));
    level(25); level(18); level(-1, true); level(4, true); level(8); level(0); level(14);
    assert((notices == std::vector<int>{20, 10, 10, 9, 18, 8}));

    // A blocked alert is retried using the new reading; the first observed
    // critical level raises a single alert without a separate 20% popup.
    level(100); allowed = false; level(9); allowed = true;
    notices.clear();
    level(7); level(6); level(11);
    assert((notices == std::vector<int>{7}));

    // All devices are considered, including those beyond the card's first
    // three slots and distinct paired devices with the same display name.
    std::vector<IslandBattery> several{
        mouse, {Kind::Keyboard, L"AULA F75", 20, false, 11},
        {Kind::Bluetooth, L"Headset", 19, false, 12},
        {Kind::Bluetooth, L"Headset", 0, false, 13},
        {Kind::Bluetooth, L"Charging", 3, true, 14}};
    notices.clear();
    sample(several);
    sample(several);
    assert((notices == std::vector<int>{20, 19, 0}));
    several[2].name = L"Renamed headset";
    sample(several);
    assert(notices.size() == 3);

    snapshot.pending = true;
    const auto before = reads;
    for (int i = 0; i < 60; ++i) reminder.Poll(now + 60000 + i * 1000, read, present);
    assert(reads - before == 6 && notices.size() == 3);
    std::puts("PASS battery alerts: 20/10, charging, recovery, disconnection, multiple devices, backoff");
}

#pragma once
#include <cstddef>
#include <string>
#include <vector>

namespace lume::platform::windows {
struct IslandBattery {
    enum class Kind { Mouse, Keyboard, Bluetooth };
    Kind kind;
    std::wstring name;
    int percent; // -1 if the device only reports that it is charging
    bool charging=false;
    std::size_t sourceId=0; // Process-local identity, even for two devices with the same name.
};
struct IslandBatteries {
    std::vector<IslandBattery> devices;
    bool pending=false;
};

// Both return immediately and share asynchronous refreshes of expired caches.
IslandBatteries ReadIslandBatterySnapshot(); // All devices for reminders.
// The expanded card shows a rotating subset.
IslandBatteries ReadIslandBatteries();
}

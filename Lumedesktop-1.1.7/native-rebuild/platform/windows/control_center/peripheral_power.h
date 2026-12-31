#pragma once
#include <cstdint>
#include <cstddef>
#include <string>

namespace lume::platform::windows::control_center {
enum class PeripheralState { Missing, Pending, Ready, Charging, Sleeping, NoReply, InUse, Ambiguous };
struct Accessory {
    PeripheralState state=PeripheralState::Pending;
    std::wstring name;
    int percent=-1;          // a confirmed level only
    int receiverPercent=-1;  // some keyboards freeze their report when plugged in
    int lastLevel=-1;
    std::uint64_t lastRead=0;
    std::size_t sourceId=0; // Process-local receiver identity, not serialized.
};
struct PeripheralPower {
    Accessory mouse,keyboard;
    bool loading=false;
    std::uint64_t checkedAt=0;
};
// Shared by the control center, island performance card and battery reminders.
// Copy the latest result without waiting on a HID operation.
PeripheralPower ReadPower(bool request=false,bool manual=false);
}

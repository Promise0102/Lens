#pragma once
#include <windows.h>
#include <optional>
#include <functional>
#include <string>
#include <vector>

namespace lume::platform::windows::control_center {
// Every control reports whether this computer has it; the panel hides or
// explains what is missing instead of failing. All functions block (DDC/CI,
// WinRT radios) and belong on a worker thread with COM initialized.
struct Choice { std::wstring id, name; };
struct BrightnessMonitor {
    std::wstring id, name;
    int level = 0;
    bool internal = false;
};
struct Radio { bool available = false, on = false; };
struct State {
    Radio wifi, bluetooth;
    std::optional<bool> wifiAdapter; // unknown when adapter enumeration failed
    std::wstring ssid;            // connected Wi-Fi network, empty when none
    int signal = 0;               // 0-100
    bool ethernet = false;        // a wired connection is up
    // Lume's airplane mode: every radio off. Windows has no public API for the
    // system airplane switch; available needs at least one radio.
    bool airplaneAvailable = false, airplaneOn = false;
    bool audioAvailable = false, muted = false;
    int volume = 0;               // 0-100
    std::wstring output;          // default render endpoint id
    std::vector<Choice> outputs;
    bool brightnessAvailable = false;
    int brightness = 0;           // 0-100 of the selected display
    std::wstring display;         // opaque identity of the selected physical display
    std::vector<Choice> displays; // only displays whose brightness can be set
    bool batteryAvailable = false, charging = false;
    int battery = 0;
};
// display: selected display (empty picks the first adjustable one).
// readBrightness=false keeps the cached value (DDC/CI reads are slow).
State Read(const std::wstring& display, bool readBrightness);
// Snapshots from the last brightness refresh on the control-center worker.
// These helpers do not issue hardware queries or start a polling loop.
std::vector<BrightnessMonitor> BrightnessMonitors();
unsigned UnavailableBrightnessCount();
unsigned UnavailableExternalBrightnessCount();
bool SetRadio(bool wifi, bool on);
bool SetAirplane(bool on);
bool SetVolume(int percent);
bool SetMute(bool muted);
bool SetOutput(const std::wstring& id);
bool SetBrightness(const std::wstring& display, int percent);
enum class TrayPlacement { Above, Below, Left, Right };
// Both the first Lens paint and Explorer use the same monitor clamp.
RECT TrayTarget(POINT anchor, TrayPlacement placement, SIZE size, int inset);
bool ShellOverflow(HWND window) noexcept;
using TrayCover = std::function<HWND(HWND)>;
// Returns a visible window that the native panel should be placed behind.
// The ordinary Windows path does not prepare or consult a Lens cover.
bool OpenTrayOverflow(POINT anchor, TrayPlacement placement = TrayPlacement::Below,
                      HWND* opened = nullptr, int inset = 0, const TrayCover& cover = {},
                      const std::function<bool()>& awaitBacking = {});
}  // namespace lume::platform::windows::control_center

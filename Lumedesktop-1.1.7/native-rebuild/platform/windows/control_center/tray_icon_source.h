#pragma once

#include <windows.h>
#include <memory>

namespace lume::platform::windows {
struct WidgetBitmap;

namespace control_center {
// Owned by the tray worker for one open panel. Start, polling and destruction
// belong on that same thread. Closing a WGC session can wait on the OS.
class TrayIconSource final {
public:
    TrayIconSource() noexcept;
    ~TrayIconSource();
    TrayIconSource(const TrayIconSource&) = delete;
    TrayIconSource& operator=(const TrayIconSource&) = delete;

    bool Active() const noexcept { return static_cast<bool>(state_); }
    bool Start(HWND overflow) noexcept;
    // A successful poll replaces pixels with the panel's BGRA surface.
    // Leave the previous bitmap untouched while waiting or on failure.
    bool Next(WidgetBitmap& pixels) noexcept;

private:
    struct State;
    std::unique_ptr<State> state_;
};
}  // namespace control_center
}  // namespace lume::platform::windows

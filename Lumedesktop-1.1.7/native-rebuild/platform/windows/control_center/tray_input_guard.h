#pragma once

#include <windows.h>
#include <array>
#include <cstddef>

namespace lume::platform::windows::control_center {
struct TrayFrame;

// Owned by the visible tray on its UI thread. The input region contains only
// the panel surround and gaps. Real icon buttons are holes in the window.
class TrayInputGuard final {
public:
    TrayInputGuard() = default;
    ~TrayInputGuard() { Close(); }
    TrayInputGuard(const TrayInputGuard&) = delete;
    TrayInputGuard& operator=(const TrayInputGuard&) = delete;

    bool Sync(HWND owner, const TrayFrame& frame, int paddingPx, float radiusPx) noexcept;
    void Close() noexcept;
    HWND Handle() const noexcept { return window_; }

private:
    static LRESULT CALLBACK Proc(HWND hwnd, UINT message, WPARAM wp, LPARAM lp) noexcept;
    HWND window_ = nullptr;
    RECT bounds_{};
    std::array<RECT, 128> cells_{};
    std::size_t count_ = 0;
    unsigned dpi_ = 0;
    int padding_ = 0, diameter_ = 0;
};
}  // namespace lume::platform::windows::control_center

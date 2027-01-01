#pragma once
#include <windows.h>

namespace lume::platform::windows {
// Dock-only policy: no application window may be below the Dock. Other desktop
// widgets retain their existing direct-selection behavior.
class DockDesktopLayer final {
public:
    static constexpr UINT Message = WM_APP + 0x7c2;
    static constexpr UINT_PTR FallbackTimer = 0x7c2;
    DockDesktopLayer() = default;
    DockDesktopLayer(const DockDesktopLayer&) = delete;
    DockDesktopLayer& operator=(const DockDesktopLayer&) = delete;
    ~DockDesktopLayer() { Stop(); }
    void Start(HWND icons, HWND bar);
    void Stop();
    void Place();
    bool Summon(bool allowFullscreen = true);
    void Restore();
    bool Consumed(WPARAM posted, bool timer);
    // True only during shared foreground fullscreen/exclusive protection.
    // Ordinary maximized/background windows just cover the resident Dock.
    bool Summoned() const;
    bool FullscreenBypass() const;
    bool Covered() const;
private:
    UINT_PTR token_=0;
};
}  // namespace lume::platform::windows

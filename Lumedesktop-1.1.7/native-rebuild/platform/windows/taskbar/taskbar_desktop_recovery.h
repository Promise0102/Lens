#pragma once
#include <windows.h>
#include <vector>

namespace lume::platform::windows::taskbar_desktop_recovery {
// A conservative read-only snapshot. Unknown visibility/identity is never an
// invitation to show a tray or change the user's taskbar configuration.
struct Candidate {
    bool explorerTray = false;
    bool visible = false;
    bool opaque = false;
    bool iconic = false;
    bool cloaked = true;
    bool topmost = true;
    bool belowDesktop = false;
    bool exposedMonitorEdge = false;
    bool fullScreenAboveDesktop = true;
};
static_assert(sizeof(Candidate)==9);
extern "C" bool lens_tray_can_repair(const Candidate*,bool,bool);
extern "C" bool lens_tray_verified(const Candidate*,bool);
extern "C" bool lens_tray_monitor_edge(const RECT*,const RECT*);
inline bool CanRepair(const Candidate& c, bool autoHide, bool suppressed) {
    return lens_tray_can_repair(&c,autoHide,suppressed);
}
bool ExposedMonitorEdge(const RECT& taskbar, const RECT& monitor);
// Uses the actual foreground and current Explorer identity, never a remembered
// foreground-desktop flag from an animation or an earlier input event.
HWND CurrentDesktop();
class Recovery final {
public:
    // Checks actual state after a queued request on the following tick. The
    // return value counts verified results, never asynchronous API acceptance.
    // Changes only Z-order, never show/position/size/opacity/settings.
    int Tick(HWND settledDesktop, bool suppressed);
    void Reset() { pending_.clear(); }
private:
    struct Request { HWND window, desktop; DWORD shell; ULONGLONG at; };
    std::vector<Request> pending_;
};
}  // namespace lume::platform::windows::taskbar_desktop_recovery

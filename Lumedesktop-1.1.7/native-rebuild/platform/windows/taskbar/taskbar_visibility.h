#pragma once
#include "core/taskbar/taskbar_state.h"
#include <windows.h>

namespace lume::platform::windows::taskbar_visibility {
// The port validates Explorer identity and journals Capture before calling Hide.
bool Capture(HWND, taskbar::Visibility&);
bool Hide(HWND);
// While Explorer owns the overflow popup, keep a normally auto-hidden bar out
// of view. The Dock owns the lifetime, including cancellation and shutdown.
class OverflowGuard final {
public:
    OverflowGuard()=default;
    OverflowGuard(const OverflowGuard&)=delete;
    OverflowGuard& operator=(const OverflowGuard&)=delete;
    ~OverflowGuard(){Release();}
    bool Begin();
    bool Poll(bool opening);
    void Release();
private:
    HWND bar_=nullptr;
    DWORD pid_=0;
    taskbar::Visibility before_{};
    ULONGLONG nextStateCheck_=0;
};
bool Restore(HWND, const taskbar::Visibility&);
// True when the window carries exactly the fully-hidden marks Hide() applies:
// layered, click-through and zero alpha. Explorer never sets these itself.
bool LooksHidden(HWND);
// Shows Explorer taskbars left fully hidden without a journal entry (a lost
// record, an older build or the removed menu bar). Returns how many it repaired.
int RepairOrphans();
}

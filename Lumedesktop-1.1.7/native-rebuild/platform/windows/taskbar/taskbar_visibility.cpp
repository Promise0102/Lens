#include "platform/windows/taskbar/taskbar_visibility.h"
#include <shellapi.h>

namespace lume::platform::windows::taskbar_visibility {
static_assert(sizeof(taskbar::Visibility)==56);
static_assert(WS_EX_LAYERED==0x80000 && WS_EX_TRANSPARENT==0x20 && LWA_ALPHA==2);
extern "C" {
ULONG_PTR lens_taskbar_mask(ULONG_PTR);
bool lens_taskbar_hidden(ULONG_PTR,DWORD,BYTE);
bool lens_taskbar_needs_alpha(bool,DWORD,BYTE);
void lens_taskbar_recover_original(taskbar::Visibility*) noexcept;
ULONG_PTR lens_taskbar_restore_style(ULONG_PTR,const taskbar::Visibility*) noexcept;
bool lens_taskbar_restored(const taskbar::Visibility*,DWORD,COLORREF,BYTE,DWORD) noexcept;
bool lens_tray_hold(RECT,RECT,POINT,bool,bool) noexcept;
}
namespace {
constexpr wchar_t OwnerMark[] = L"Lume.Taskbar.FullyHidden.v1";
bool SetStyle(HWND window, LONG_PTR style) {
    SetLastError(ERROR_SUCCESS);
    return SetWindowLongPtrW(window, GWL_EXSTYLE, style) != 0 || GetLastError() == ERROR_SUCCESS;
}
}
bool LooksHidden(HWND window) {
    if (!IsWindow(window)) return false;
    const auto style = GetWindowLongPtrW(window, GWL_EXSTYLE);
    if (static_cast<ULONG_PTR>(style)!=lens_taskbar_mask(style)) return false;
    COLORREF key = 0; BYTE alpha = 255; DWORD flags = 0;
    return GetLayeredWindowAttributes(window, &key, &alpha, &flags) && lens_taskbar_hidden(style,flags,alpha);
}
bool Capture(HWND window, taskbar::Visibility& out) {
    if (!IsWindow(window)) return false;
    out.extendedStyle = static_cast<std::uint32_t>(GetWindowLongPtrW(window, GWL_EXSTYLE));
    out.visible = IsWindowVisible(window) != FALSE;
    if (GetPropW(window, OwnerMark) && LooksHidden(window)) {
        // Already hidden (a record was lost): never journal that as the
        // original, or restoring would leave the taskbar invisible.
        lens_taskbar_recover_original(&out);
        return true;
    }
    if (out.extendedStyle & WS_EX_LAYERED) {
        COLORREF key = 0; BYTE alpha = 255; DWORD flags = 0;
        if (!GetLayeredWindowAttributes(window, &key, &alpha, &flags)) return false;
        out.colorKey = key; out.alpha = alpha; out.layeredFlags = flags;
    }
    return true;
}
static bool Mask(HWND window) {
    if (!IsWindow(window)) return false;
    const auto style = GetWindowLongPtrW(window, GWL_EXSTYLE);
    const auto hiddenStyle = static_cast<LONG_PTR>(lens_taskbar_mask(style));
    if (!GetPropW(window, OwnerMark) && !LooksHidden(window) &&
        !SetPropW(window, OwnerMark, reinterpret_cast<HANDLE>(1))) return false;
    if (style != hiddenStyle && !SetStyle(window, hiddenStyle)) return false;
    COLORREF key = 0; BYTE alpha = 255; DWORD flags = 0;
    const bool known=GetLayeredWindowAttributes(window,&key,&alpha,&flags)!=FALSE;
    if (lens_taskbar_needs_alpha(known,flags,alpha) &&
        !SetLayeredWindowAttributes(window, 0, 0, LWA_ALPHA)) return false;
    return LooksHidden(window);
}
bool Hide(HWND window) {
    if(!Mask(window))return false;
    // Opacity and click-through prevent edge activation from revealing or
    // intercepting the desktop even before Explorer handles this async request.
    return !IsWindowVisible(window) || ShowWindowAsync(window, SW_HIDE) != FALSE;
}
static bool RestoreStyle(HWND window, const taskbar::Visibility& original, bool restoreVisibility) {
    if (!IsWindow(window)) return false;
    const auto style = static_cast<ULONG_PTR>(GetWindowLongPtrW(window, GWL_EXSTYLE));
    if (!SetStyle(window,static_cast<LONG_PTR>(lens_taskbar_restore_style(style,&original)))) return false;
    if ((original.extendedStyle & WS_EX_LAYERED) &&
        !SetLayeredWindowAttributes(window, original.colorKey, original.alpha, original.layeredFlags)) return false;
    const auto restored = static_cast<DWORD>(GetWindowLongPtrW(window,GWL_EXSTYLE));
    COLORREF key = 0; BYTE alpha = 255; DWORD flags = 0;
    if ((original.extendedStyle & WS_EX_LAYERED) &&
        !GetLayeredWindowAttributes(window,&key,&alpha,&flags)) return false;
    if (!lens_taskbar_restored(&original,restored,key,alpha,flags)) return false;
    if (restoreVisibility && !ShowWindowAsync(window, original.visible ? SW_SHOWNA : SW_HIDE)) return false;
    RemovePropW(window, OwnerMark);
    RedrawWindow(window, nullptr, nullptr, RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_FRAME);
    return true;
}
bool Restore(HWND window, const taskbar::Visibility& original) {
    return RestoreStyle(window,original,true);
}
static bool AutoHiding() {
    APPBARDATA data{sizeof(data)};
    return (SHAppBarMessage(ABM_GETSTATE,&data)&ABS_AUTOHIDE)!=0;
}
static bool ExplorerBar(HWND window,DWORD& process) {
    DWORD shell=0;
    GetWindowThreadProcessId(GetShellWindow(),&shell);
    return shell&&GetWindowThreadProcessId(window,&process)&&process==shell;
}
bool OverflowGuard::Begin() {
    if(bar_)return true;
    const auto window=FindWindowW(L"Shell_TrayWnd",nullptr);
    if(!window||!ExplorerBar(window,pid_)||!AutoHiding()||!IsWindowVisible(window)||
       GetPropW(window,OwnerMark)||LooksHidden(window)||!Capture(window,before_))return false;
    // Keep the native bar alive for UI Automation and Explorer's hide animation.
    // Only mask the surface. Never alter ABM_SETSTATE or the user's preference.
    bar_=window;
    if(!Mask(bar_)){Release();return false;}
    nextStateCheck_=GetTickCount64()+1000;
    return true;
}
void OverflowGuard::Release() {
    if(!bar_)return;
    DWORD pid=0;
    if(ExplorerBar(bar_,pid)&&pid==pid_&&GetPropW(bar_,OwnerMark)&&IsWindowVisible(bar_))
        RestoreStyle(bar_,before_,false);
    bar_=nullptr;
}
bool OverflowGuard::Poll(bool opening) {
    if(!bar_)return false;
    RECT r{};MONITORINFO mi{sizeof(mi)};POINT cursor{};
    const auto now=GetTickCount64();
    if(!IsWindowVisible(bar_)||!GetWindowRect(bar_,&r)||
       !GetMonitorInfoW(MonitorFromWindow(bar_,MONITOR_DEFAULTTONEAREST),&mi)||
       (now>=nextStateCheck_&&!AutoHiding())){
        Release();return false;
    }
    if(now>=nextStateCheck_)nextStateCheck_=now+1000;
    const bool hasCursor=GetCursorPos(&cursor)!=FALSE;
    if(!lens_tray_hold(r,mi.rcMonitor,cursor,hasCursor,opening)){Release();return false;}
    return true;
}
int RepairOrphans() {
    struct State { int repaired = 0; } state;
    EnumWindows([](HWND window, LPARAM data) -> BOOL {
        wchar_t name[64]{};
        if (!GetClassNameW(window, name, 64) ||
            (wcscmp(name, L"Shell_TrayWnd") && wcscmp(name, L"Shell_SecondaryTrayWnd")) ||
            !GetPropW(window, OwnerMark) || !LooksHidden(window)) return TRUE;
        taskbar::Visibility normal;
        normal.extendedStyle = static_cast<std::uint32_t>(GetWindowLongPtrW(window,GWL_EXSTYLE));
        lens_taskbar_recover_original(&normal);
        if (Restore(window, normal)) ++reinterpret_cast<State*>(data)->repaired;
        return TRUE;
    }, reinterpret_cast<LPARAM>(&state));
    return state.repaired;
}
}

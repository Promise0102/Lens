#pragma once
#include "platform/windows/lume_window_ids.h"
#include "platform/windows/shell_surface.h"
#include "platform/windows/widget_ui/desktop_peek.h"
#include <windows.h>
#include <commctrl.h>
#include <dwmapi.h>
#include <shellapi.h>
#include <algorithm>
#include <functional>
#include <unordered_map>
#include <cwchar>
#include <vector>

namespace lume::platform::windows::window_layer {
enum class Kind { Desktop, Popup, Editor, ExplicitTool, Island };
struct Context {
    HWND foreground = nullptr;
    bool foreignForeground = false;
    bool allDisplays = false;
    bool exclusive = false;
    std::vector<RECT> fullscreen;
    // Cached with the foreground policy, independently of fullscreen hiding.
    // Used only to suspend invisible desktop content, never to hide overlays.
    RECT foregroundBounds{};
    bool captureOverlay = false;
    bool desktop = false;
    bool maximized = false;
    RECT display{};
};
inline bool Covers(const RECT& window, const RECT& monitor) {
    return window.left <= monitor.left && window.top <= monitor.top &&
           window.right >= monitor.right && window.bottom >= monitor.bottom;
}
inline bool Intersects(const RECT& a, const RECT& b) {
    RECT overlap{}; return IntersectRect(&overlap, &a, &b) != FALSE;
}
inline bool ShellDesktop(HWND window) {
    DWORD pid = 0, shell = 0;
    GetWindowThreadProcessId(window, &pid); GetWindowThreadProcessId(GetShellWindow(), &shell);
    wchar_t name[64]{}; GetClassNameW(window, name, 64);
    return shell && pid == shell && (!wcscmp(name, L"Progman") || !wcscmp(name, L"WorkerW"));
}
using shell_surface::ShellSurfaceImage;
using shell_surface::ExplorerSurfaceClass;
using shell_surface::ShellSurface;
inline bool ExclusiveNotificationState(QUERY_USER_NOTIFICATION_STATE state) {
    return state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_PRESENTATION_MODE;
}
inline bool ForegroundCoversMonitor(const RECT& bounds, const RECT& monitor, bool maximized, DWORD style,
                                   QUERY_USER_NOTIFICATION_STATE notification) {
    // Changing taskbar/work-area visibility can give an ordinary maximized
    // window the full monitor rectangle for a few frames. Chromium custom
    // frames may retain THICKFRAME without CAPTION, so account for both.
    // A borderless/POPUP fullscreen can also report IsZoomed: its geometry,
    // and genuine exclusive/presentation state, must continue to protect.
    const bool ordinaryFrame = !(style & WS_POPUP) &&
        ((style & WS_THICKFRAME) || (style & WS_CAPTION) == WS_CAPTION);
    return Covers(bounds, monitor) &&
        (!maximized || !ordinaryFrame || ExclusiveNotificationState(notification));
}
inline bool ForegroundCanOccludeContent(DWORD exStyle) {
    return !(exStyle & (WS_EX_LAYERED | WS_EX_TRANSPARENT));
}
// Keep geometry and notification-state decisions together. Clearing only the
// monitor list for a taskbar thumbnail would let stale QUNS fullscreen state
// immediately turn that same shell foreground into global suppression.
inline void ApplyForegroundProtection(Context& result, bool shellForeground, QUERY_USER_NOTIFICATION_STATE state) {
    result.exclusive = false;
    result.allDisplays = false;
    if (shellForeground || result.captureOverlay) {
        result.maximized = false;
        result.fullscreen.clear();
        result.foreignForeground = false;
        result.foregroundBounds = {};
        return;
    }
    if (ExclusiveNotificationState(state)) {
        result.exclusive = true;
        result.allDisplays = result.fullscreen.empty();
    }
}
inline Context Capture() {
    Context result; result.foreground = GetForegroundWindow();
    const HWND foreground = result.foreground;
    DWORD pid = 0; GetWindowThreadProcessId(foreground, &pid);
    const auto exStyle=static_cast<DWORD>(GetWindowLongPtrW(foreground,GWL_EXSTYLE));
    // A capture UI must not make the game policy hide the content being
    // selected, even if the shell is still reporting a previous D3D session.
    if (capture_overlay::IsSelection(foreground,pid,exStyle)) {
        result.captureOverlay=true;
        return result;
    }
    QUERY_USER_NOTIFICATION_STATE state = QUNS_ACCEPTS_NOTIFICATIONS;
    if (FAILED(SHQueryUserNotificationState(&state))) state = QUNS_ACCEPTS_NOTIFICATIONS;
    const bool application = foreground && IsWindowVisible(foreground) && !IsIconic(foreground) &&
        pid && pid != GetCurrentProcessId() && !ShellDesktop(foreground);
    result.foreignForeground = application;
    if (application) {
        RECT bounds{};
        DWORD cloaked = 0;
        const bool hidden = SUCCEEDED(DwmGetWindowAttribute(foreground, DWMWA_CLOAKED, &cloaked, sizeof(cloaked))) && cloaked;
        if (!hidden && (SUCCEEDED(DwmGetWindowAttribute(foreground, DWMWA_EXTENDED_FRAME_BOUNDS, &bounds, sizeof(bounds))) ||
                        GetWindowRect(foreground, &bounds))) {
            if (ForegroundCanOccludeContent(exStyle)) result.foregroundBounds = bounds;
            result.maximized = IsZoomed(foreground) != FALSE;
            struct Scan {
                RECT bounds; bool maximized; DWORD style; QUERY_USER_NOTIFICATION_STATE notification;
                std::vector<RECT>* displays; RECT* display; long long overlap;
            } scan{bounds, result.maximized,
                   static_cast<DWORD>(GetWindowLongPtrW(foreground, GWL_STYLE)), state, &result.fullscreen, &result.display, 0};
            EnumDisplayMonitors(nullptr, nullptr, [](HMONITOR monitor, HDC, LPRECT, LPARAM data) -> BOOL {
                auto& value = *reinterpret_cast<Scan*>(data); MONITORINFO info{sizeof(info)};
                if (!GetMonitorInfoW(monitor, &info))return TRUE;
                RECT area{};
                if(IntersectRect(&area,&value.bounds,&info.rcMonitor)){
                    const auto pixels=static_cast<long long>(area.right-area.left)*(area.bottom-area.top);
                    if(pixels>value.overlap){*value.display=info.rcMonitor;value.overlap=pixels;}
                }
                if (ForegroundCoversMonitor(value.bounds, info.rcMonitor, value.maximized, value.style,
                                           value.notification)) value.displays->push_back(info.rcMonitor);
                return TRUE;
            }, reinterpret_cast<LPARAM>(&scan));
        }
    }
    if (!result.fullscreen.empty()) result.maximized = false;
    result.desktop = ShellDesktop(foreground) || ShellDesktop(GetAncestor(foreground, GA_ROOT));
    bool shellForeground = result.desktop;
    // Exclude Start, the system taskbar and shell popups from focus rules.
    // Resolve identity only on a real foreground transition.
    if (!shellForeground && application) {
        struct Identity { HWND window=nullptr; DWORD process=0; bool shell=false; };
        static thread_local Identity last;
        if(last.window!=foreground || last.process!=pid) {
            last={foreground,pid,shell_surface::ShellOwnerSurface(foreground)};
        }
        shellForeground=last.shell;
    }
    ApplyForegroundProtection(result, shellForeground, state);
    return result;
}
// Global budget for desktop surfaces, set on the watcher's UI thread.
inline thread_local bool balancedIdle=false;
inline thread_local bool balancedPolicyIdle=false;
inline thread_local std::function<bool(const Context&)> balancedPolicy;
inline thread_local bool fullscreenProtection=true;
inline thread_local bool pauseFullscreen=true;

// Computed once on the policy thread, never by the renderer. A regular rule
// parks painting but leaves the submitted frame in place. Only immersive
// apps require temporary suppression to keep overlays away from the game.
struct RenderPlan {
    bool active=false, all=false, hideAll=false, skipCoverage=false;
    std::vector<RECT> paused, hidden;
    // The foreground desktop budget may pause windows behind an application.
    // Keep it separate from battery, display, audio and explicit app rules.
    bool foregroundAll = false;
    RECT foregroundScreen{};
    bool HasSoftPause() const {
        return all || foregroundAll || !paused.empty() || !IsRectEmpty(&foregroundScreen);
    }
    static bool Targets(const RECT& bounds, const std::vector<RECT>& displays) {
        if (displays.empty() || IsRectEmpty(&bounds)) return false;
        const POINT center{bounds.left+(bounds.right-bounds.left)/2,
                           bounds.top+(bounds.bottom-bounds.top)/2};
        for (const auto& r:displays) if (PtInRect(&r,center)) return true;
        return false;
    }
    bool Freezes(const RECT& bounds, bool liveOverlay = false) const {
        if (all || Targets(bounds, paused)) return true;
        if (liveOverlay) return false;
        if (foregroundAll) return true;
        if (IsRectEmpty(&foregroundScreen) || IsRectEmpty(&bounds)) return false;
        const POINT center{bounds.left + (bounds.right-bounds.left)/2,
                           bounds.top + (bounds.bottom-bounds.top)/2};
        return PtInRect(&foregroundScreen, center) != FALSE;
    }
    bool Hides(const RECT& bounds) const {return hideAll || Targets(bounds,hidden);}
};
inline thread_local RenderPlan renderPlan;
inline thread_local bool displayAsleep=false;
inline bool RenderPaused(HWND window) {
    return window && GetPropW(window, lume::window_ids::RenderPausedProp) != nullptr;
}
inline bool RenderPausedAt(const RECT& bounds) {
    return renderPlan.active && (renderPlan.Freezes(bounds) || renderPlan.Hides(bounds));
}
inline bool ResumeDrawing(const Context& state) {
    if (renderPlan.active) return state.captureOverlay || renderPlan.skipCoverage;
    return state.captureOverlay||(!pauseFullscreen&&(!state.fullscreen.empty()||state.exclusive));
}
inline bool Protected(const RECT& bounds, const Context& state, bool hideFullscreen = true) {
    if (renderPlan.active) return !state.captureOverlay && hideFullscreen && renderPlan.Hides(bounds);
    return fullscreenProtection && (state.allDisplays || ((hideFullscreen || state.exclusive) &&
        std::any_of(state.fullscreen.begin(), state.fullscreen.end(),
            [&](const RECT& display) { return Intersects(bounds, display); })));
}
inline thread_local Context context;
inline thread_local bool enabled = false, applying = false;
inline thread_local std::function<void(HWND, Kind, bool)> observer;
inline thread_local std::function<HWND()> applicationCeiling;
inline thread_local std::function<bool()> desktopForeground;
// Injection seam for isolated tests; production always reads the actual desktop.
inline thread_local std::function<Context()> contextReader;
inline Context ReadContext() { return contextReader ? contextReader() : Capture(); }
struct Entry {
    Kind kind; HWND owner; bool wanted; bool suppressed; bool pending = false;
    bool aboveApplications = false, hideFullscreen = true;
    bool contentOccluded = false;
    bool fullscreenBypass = false;
    RECT coverageBounds{};
    bool covered = false;
    bool retryRestore = false;
    // Transient content has a stricter fullscreen privacy gate than the
    // base island. It must not change the base overlay's motion preference.
    bool liveIsland = false;
};
inline thread_local std::unordered_map<HWND, Entry> windows;
inline const Entry* IslandPolicy(const Entry& entry) {
    const Entry* current=&entry;
    for(unsigned depth=0;depth<8;++depth) {
        if(current->kind==Kind::Island)return current;
        const auto parent=windows.find(current->owner);
        if(parent==windows.end())break;
        current=&parent->second;
    }
    return nullptr;
}
inline bool Overlay(const Entry& entry) {
    const auto* island=IslandPolicy(entry);
    return island && island->aboveApplications;
}
inline bool Suppressed(HWND window) {
    return window && GetPropW(window, lume::window_ids::LayerSuppressedProp) != nullptr;
}
inline bool Registered(HWND window) {
    return window && GetPropW(window, lume::window_ids::LayerRoleProp) != nullptr;
}
inline bool ResidentDesktop(const Entry& entry) {
    return !entry.owner && (entry.kind == Kind::Desktop || (entry.kind == Kind::Island && !Overlay(entry)));
}
inline bool WantsDesktop(HWND window) {
    const auto found = windows.find(window);
    return found != windows.end() && ResidentDesktop(found->second) && found->second.wanted;
}
// Explicit lifecycle hiding (for example a suspended clock) differs from
// Explorer minimizing/hiding a still-enabled resident surface during Win+D.
inline void WantHidden(HWND window) {
    const auto found = windows.find(window);
    if (found != windows.end()) {
        found->second.wanted = false;
        found->second.retryRestore = false;
    }
}
inline void RestoreDesktop(HWND window) {
    const auto found = windows.find(window);
    if (found == windows.end() || !ResidentDesktop(found->second) || !found->second.wanted ||
        found->second.suppressed || Suppressed(window) || !desktopForeground || !desktopForeground() ||
        (!IsIconic(window) && IsWindowVisible(window))) return;
    // Restore without activation. The module's restack handler immediately
    // places it inside its desktop band, under the same application ceiling.
    // No topmost transition is needed to undo Show Desktop minimization.
    ShowWindow(window, SW_SHOWNOACTIVATE);
}
inline bool DesktopFamily(HWND window) {
    const auto role=reinterpret_cast<ULONG_PTR>(GetPropW(window,lume::window_ids::LayerRoleProp));
    return role==static_cast<ULONG_PTR>(Kind::Desktop)+1 || role==static_cast<ULONG_PTR>(Kind::Popup)+1 ||
        role==static_cast<ULONG_PTR>(Kind::Island)+1;
}
inline bool Blocked(HWND window, const Entry& entry, const Context& state, const RECT* proposed = nullptr) {
    if (!enabled || entry.kind == Kind::ExplicitTool || entry.fullscreenBypass) return false;
    if (entry.owner && (!IsWindow(entry.owner) || Suppressed(entry.owner))) return true;
    if (entry.owner && entry.kind == Kind::Popup && !IsWindowVisible(entry.owner)) return true;
    RECT bounds{}; if(proposed)bounds=*proposed;else GetWindowRect(window, &bounds);
    if (IsRectEmpty(&bounds) && entry.owner) GetWindowRect(entry.owner, &bounds);
    const auto* island=IslandPolicy(entry);
    if (renderPlan.active) {
        if (state.captureOverlay || entry.kind == Kind::Editor) return false;
        return Protected(bounds,state,island?island->hideFullscreen:true);
    }
    if (ResumeDrawing(state)) return false;
    // An active caption or an island explicitly kept above games must stay usable.
    if (balancedIdle && entry.kind!=Kind::Editor && !(entry.kind==Kind::Island&&!entry.hideFullscreen)) return true;
    return Protected(bounds,state,island?island->hideFullscreen:true);
}
inline void HideCompanions(HWND owner) {
    EnumWindows([](HWND window, LPARAM data) -> BOOL {
        const HWND parent = reinterpret_cast<HWND>(data);
        if (GetPropW(window, lume::window_ids::GlassSurfaceOwnerProp) == parent) {
            // The material worker owns this HWND and checks the owner's current
            // suppression flag before every show; never wait on that thread here.
            // The material worker re-checks its owner when it handles this.
            // A second blind SW_HIDE could arrive *after* the owner returned.
            PostMessageW(window, lume::window_ids::GlassRestackMessage, 0, 0);
        } else if (GetPropW(window, lume::window_ids::DesktopCompanionOwnerProp) == parent) {
            // Split widget displays live on the owner's thread. Don't enqueue
            // a stale hide behind a fast fullscreen-to-desktop transition.
            if (GetWindowThreadProcessId(window, nullptr) == GetCurrentThreadId()) ShowWindow(window, SW_HIDE);
            else ShowWindowAsync(window, SW_HIDE);
        }
        return TRUE;
    }, reinterpret_cast<LPARAM>(owner));
}
inline UINT RestackMessage() { static const UINT value = RegisterWindowMessageW(L"Lume.DesktopLevel.v1"); return value; }
inline UINT PolicyMessage() { static const UINT value = RegisterWindowMessageW(L"Lume.DisplayPolicy.v1"); return value; }
inline UINT ContentVisibilityMessage() { static const UINT value = RegisterWindowMessageW(L"Lume.ContentVisibility.v1"); return value; }
// Sample the Z order once per policy tick. A window contributes only to
// surfaces below it. Preserve holes in custom window regions and ignore
// layered, click-through, cloaked and shell surfaces when opacity is unknown.
inline thread_local bool allDesktopCovered = false;
inline void SampleDesktopCoverage() {
    struct Scan {
        unsigned remaining = 0, covered = 0;
        RECT extent{};
        DWORD shell = 0;
        HRGN mask = nullptr, part = nullptr, frame = nullptr;
    } scan;
    allDesktopCovered = false;
    for (auto& [hwnd, entry] : windows) {
        entry.coverageBounds = {};
        entry.covered = false;
        if (entry.kind != Kind::Desktop || entry.owner || entry.fullscreenBypass ||
            !IsWindowVisible(hwnd) || IsIconic(hwnd)) continue;
        RECT rect{};
        if (!GetWindowRect(hwnd, &rect) || IsRectEmpty(&rect)) continue;
        entry.coverageBounds = rect;
        UnionRect(&scan.extent, &scan.extent, &rect);
        ++scan.remaining;
    }
    if (!scan.remaining) return;
    const auto total = scan.remaining;
    GetWindowThreadProcessId(GetShellWindow(), &scan.shell);
    scan.mask = CreateRectRgn(0,0,0,0);
    scan.part = CreateRectRgn(0,0,0,0);
    scan.frame = CreateRectRgn(0,0,0,0);
    if (scan.mask && scan.part && scan.frame) {
        EnumWindows([](HWND hwnd, LPARAM data) -> BOOL {
            auto& s = *reinterpret_cast<Scan*>(data);
            const auto found = windows.find(hwnd);
            if (found != windows.end()) {
                auto& entry = found->second;
                const RECT& r = entry.coverageBounds;
                if (!IsRectEmpty(&r)) {
                    if (SetRectRgn(s.part, r.left, r.top, r.right, r.bottom) &&
                        CombineRgn(s.part, s.part, s.mask, RGN_DIFF) == NULLREGION) {
                        entry.covered = true;
                        ++s.covered;
                    }
                    if (!--s.remaining) return FALSE;
                }
                return TRUE;
            }
            if (!IsWindowVisible(hwnd) || IsIconic(hwnd)) return TRUE;
            const auto exStyle=static_cast<DWORD>(GetWindowLongPtrW(hwnd,GWL_EXSTYLE));
            if (!ForegroundCanOccludeContent(exStyle)) return TRUE;
            RECT rect{};
            if (!GetWindowRect(hwnd, &rect) || !Intersects(rect, s.extent)) return TRUE;
            DWORD pid = 0, cloaked = 0;
            GetWindowThreadProcessId(hwnd, &pid);
            if (!pid || (pid == s.shell && shell_surface::ShellOwnerSurface(hwnd))) return TRUE;
            if (pid == GetCurrentProcessId() && (Registered(hwnd) ||
                GetPropW(hwnd, lume::window_ids::GlassSurfaceOwnerProp) ||
                GetPropW(hwnd, lume::window_ids::DesktopCompanionOwnerProp))) return TRUE;
            if (SUCCEEDED(DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &cloaked, sizeof(cloaked))) && cloaked)
                return TRUE;
            // A selector can be split across monitors or remain non-activating.
            // Do not let any of its windows fill the opaque coverage mask.
            if (capture_overlay::IsSelection(hwnd,pid,exStyle)) return TRUE;
            RECT bounds{};
            if (FAILED(DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &bounds, sizeof(bounds))))
                bounds = rect;
            if (!IntersectRect(&bounds, &bounds, &s.extent) ||
                !SetRectRgn(s.frame, bounds.left, bounds.top, bounds.right, bounds.bottom)) return TRUE;
            HRGN shape = s.frame;
            if (GetWindowRgn(hwnd, s.part) != ERROR) {
                if (OffsetRgn(s.part, rect.left, rect.top) == ERROR ||
                    CombineRgn(s.part, s.part, s.frame, RGN_AND) == ERROR) return TRUE;
                shape = s.part;
            }
            return CombineRgn(s.mask, s.mask, shape, RGN_OR) != ERROR;
        }, reinterpret_cast<LPARAM>(&scan));
    }
    if (scan.mask) DeleteObject(scan.mask);
    if (scan.part) DeleteObject(scan.part);
    if (scan.frame) DeleteObject(scan.frame);
    allDesktopCovered = scan.covered == total;
}
inline bool ContentOccluded(HWND window) {
    if (!enabled||ResumeDrawing(context)) return false;
    const auto found = windows.find(window);
    if (found == windows.end()) return false;
    const Entry* entry=&found->second;
    if (entry->kind == Kind::Desktop && !IsRectEmpty(&entry->coverageBounds)) {
        RECT current{};
        return entry->covered && !entry->fullscreenBypass && GetWindowRect(window, &current) &&
            EqualRect(&current, &entry->coverageBounds);
    }
    if (!context.foreignForeground || IsRectEmpty(&context.foregroundBounds)) return false;
    for(unsigned depth=0;entry->owner&&depth<8;++depth) {
        const auto owner=windows.find(entry->owner);if(owner==windows.end())return false;entry=&owner->second;
    }
    if(!ResidentDesktop(*entry)||entry->fullscreenBypass)return false;
    RECT bounds{};
    return GetWindowRect(window, &bounds) && !IsRectEmpty(&bounds) && Covers(context.foregroundBounds, bounds);
}
inline bool ContentVisible(HWND window) {
    return window && IsWindowVisible(window) && !IsIconic(window) && !Suppressed(window)
        && !RenderPaused(window) && !ContentOccluded(window);
}
inline void Apply(HWND window) {
    const auto found = windows.find(window); if (found == windows.end() || !IsWindow(window)) return;
    // Set this before hiding or sending WM_CANCELMODE. Glass workers may
    // inspect the property concurrently and must not tear down a paused lease.
    const bool blocked = Blocked(window, found->second, context);
    const bool resident = found->second.kind == Kind::Desktop || found->second.kind == Kind::Island;
    bool paused = false;
    if (enabled && resident && !found->second.fullscreenBypass && !context.captureOverlay) {
        RECT bounds{};
        if (renderPlan.active) {
            const auto& entry = found->second;
            const bool live = entry.kind == Kind::Island && entry.aboveApplications &&
                              (entry.liveIsland || !entry.hideFullscreen);
            if (!renderPlan.paused.empty() || (!live && !IsRectEmpty(&renderPlan.foregroundScreen)))
                GetWindowRect(window, &bounds);
            paused = blocked || renderPlan.Freezes(bounds, live);
        } else {
            paused = blocked;
        }
    }
    const bool changed = RenderPaused(window)!=paused;
    // Keep the lease parked until the owner's show has finished. A material
    // worker may be waking on another thread halfway through this transition.
    const bool unparkAfterShow = changed && !paused && !blocked &&
        (found->second.suppressed || found->second.retryRestore);
    if (changed) {
        if (paused) SetPropW(window,lume::window_ids::RenderPausedProp,reinterpret_cast<HANDLE>(1));
        else if (!unparkAfterShow) RemovePropW(window,lume::window_ids::RenderPausedProp);
    }
    const bool occluded = !paused && ContentOccluded(window);
    if (found->second.contentOccluded != occluded || changed) {
        found->second.contentOccluded = occluded;
        if(occluded)SetPropW(window,lume::window_ids::ContentOccludedProp,reinterpret_cast<HANDLE>(1));
        else RemovePropW(window,lume::window_ids::ContentOccludedProp);
        PostMessageW(window, ContentVisibilityMessage(), 0, 0);
        // Only on coverage transitions. Wake worker-owned material HWNDs
        // without restacking, hiding or waiting for their message threads.
        EnumWindows([](HWND surface,LPARAM owner)->BOOL {
            if(GetPropW(surface,lume::window_ids::GlassSurfaceOwnerProp)==reinterpret_cast<HWND>(owner))
                PostMessageW(surface,ContentVisibilityMessage(),0,0);
            return TRUE;
        },reinterpret_cast<LPARAM>(window));
    }
    const Entry previous = found->second;
    if (changed && !blocked && !previous.suppressed) PostMessageW(window,RestackMessage(),0,0);
    if (blocked == previous.suppressed && !(Suppressed(window) && !blocked) &&
        !(blocked && IsWindowVisible(window)) && !previous.retryRestore) return;
    found->second.suppressed = blocked;
    found->second.retryRestore = false;
    if (!changed && previous.kind == Kind::Desktop && previous.suppressed != blocked)
        PostMessageW(window, ContentVisibilityMessage(), 0, 0);
    const bool wasApplying = applying; applying = true;
    if (blocked) {
        SetPropW(window, lume::window_ids::LayerSuppressedProp, reinterpret_cast<HANDLE>(1));
        if (previous.kind == Kind::Popup) {
            found->second.wanted = false;
        }
        if (previous.kind == Kind::Popup || previous.kind == Kind::Desktop || previous.kind == Kind::Island)
            SendMessageW(window, WM_CANCELMODE, 0, 0);
        if (GetCapture() == window) ReleaseCapture();
        if (IsWindow(window)) ShowWindow(window, SW_HIDE);
        HideCompanions(window);
    } else {
        RemovePropW(window, lume::window_ids::LayerSuppressedProp);
        if (previous.wanted) {
            // Reappear at the bottom first. The module's normal placement code
            // repairs its band, without a one-frame jump over an application.
            const HWND ceiling = applicationCeiling ? applicationCeiling() : nullptr;
            SetWindowPos(window, Overlay(previous)?HWND_TOPMOST:
                previous.kind == Kind::Editor && ceiling ? ceiling : HWND_BOTTOM, 0, 0, 0, 0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW);
            // A display mode transition can discard a show request. Preserve
            // the intent and retry on the next ordinary policy pass only.
            if (previous.kind == Kind::Desktop || previous.kind == Kind::Island) {
                const auto current = windows.find(window);
                if (current != windows.end() && current->second.wanted && !IsWindowVisible(window))
                    current->second.retryRestore = true;
            }
        }
        if (unparkAfterShow && IsWindow(window) && (!previous.wanted || IsWindowVisible(window))) {
            RemovePropW(window,lume::window_ids::RenderPausedProp);
            // WM_SHOWWINDOW ran while the retained frame was still parked.
            // Complete the hand-off synchronously on the owner thread so a
            // dormant widget can submit its first frame without another tick.
            if (GetWindowThreadProcessId(window,nullptr)==GetCurrentThreadId())
                SendMessageW(window,ContentVisibilityMessage(),0,0);
            else PostMessageW(window,ContentVisibilityMessage(),0,0);
        }
        // The island can settle to zero opacity while suppressed and mark
        // itself hidden. Its own CheckForeground must still run after release.
        if (previous.wanted || previous.kind == Kind::Island)
            PostMessageW(window, RestackMessage(), 0, 0);
    }
    applying = wasApplying;
    if (observer) observer(window, previous.kind, blocked);
}
inline void Update(const Context& next, bool sampleDesktop = false) {
    context = next;
    if (enabled && sampleDesktop && !ResumeDrawing(next)) SampleDesktopCoverage();
    else {
        allDesktopCovered = false;
        for (auto& pair : windows) pair.second.coverageBounds = {};
    }
    std::vector<HWND> roots, children;
    for (const auto& pair : windows) (pair.second.owner ? children : roots).push_back(pair.first);
    for (const auto window : roots) Apply(window);
    for (const auto window : children) Apply(window);
}
// Only evaluate non-activating selectors on a potential transition into
// fullscreen suppression or while already parked. The process-wide shell
// notification state may actually be reporting an overlay *above* the app.
// No pixels, captions, filenames or screenshots are captured here.
inline bool VisibleCaptureLayer() {
    struct Search { RECT displays[32]{}; unsigned count=0; bool match=false; } search;
    EnumDisplayMonitors(nullptr,nullptr,[](HMONITOR monitor,HDC,LPRECT,LPARAM data)->BOOL{
        auto& s=*reinterpret_cast<Search*>(data);
        MONITORINFO mi{sizeof(mi)};
        if(s.count<32&&GetMonitorInfoW(monitor,&mi))s.displays[s.count++]=mi.rcMonitor;
        return s.count<32?TRUE:FALSE;
    },reinterpret_cast<LPARAM>(&search));
    if(!search.count)return false;
    EnumWindows([](HWND hwnd, LPARAM parameter)->BOOL {
        if(!IsWindowVisible(hwnd)||IsIconic(hwnd))return TRUE;
        const auto ex=static_cast<DWORD>(GetWindowLongPtrW(hwnd,GWL_EXSTYLE));
        if(!(ex&(WS_EX_TOPMOST|WS_EX_NOACTIVATE|WS_EX_TOOLWINDOW)))return TRUE;
        RECT bounds{};
        if(!GetWindowRect(hwnd,&bounds)||IsRectEmpty(&bounds))return TRUE;
        // Exclude small floating toolbars, pinned images and tray popups.
        auto& scan=*reinterpret_cast<Search*>(parameter);
        const bool fills=std::any_of(scan.displays,scan.displays+scan.count,[&](const RECT& r){
            return bounds.left<=r.left+2 && bounds.top<=r.top+2 &&
                bounds.right>=r.right-2 && bounds.bottom>=r.bottom-2;
        });
        if(!fills)return TRUE;
        DWORD pid=0,cloaked=0;
        GetWindowThreadProcessId(hwnd,&pid);
        if(!pid||!capture_overlay::IsSelection(hwnd,pid,ex)||
           (SUCCEEDED(DwmGetWindowAttribute(hwnd,DWMWA_CLOAKED,&cloaked,sizeof(cloaked)))&&cloaked))return TRUE;
        scan.match=true;
        return FALSE;
    },reinterpret_cast<LPARAM>(&search));
    return search.match;
}
inline void PreparePolicy(Context& state,bool detectOverlays) {
    if(!state.captureOverlay && detectOverlays &&
       (state.exclusive || !state.fullscreen.empty() || balancedPolicyIdle || balancedIdle ||
        renderPlan.HasSoftPause() || state.maximized || !renderPlan.hidden.empty()))
        state.captureOverlay=VisibleCaptureLayer();
    if(state.captureOverlay)ApplyForegroundProtection(state,false,QUNS_ACCEPTS_NOTIFICATIONS);
    // Without a screen-sized foreground window, an exclusive notification
    // is not proof that the foreground program is a game. This also covers
    // the interval before a tool window is shown and just after dismissal.
    if(!fullscreenProtection&&state.fullscreen.empty()){
        state.exclusive=false;state.allDisplays=false;
    }
}
inline void Refresh() {
    if (!enabled) return;
    auto next=ReadContext();
    PreparePolicy(next,!contextReader);
    const bool requested=balancedPolicy&&balancedPolicy(next);
    balancedPolicyIdle=requested&&(renderPlan.active||pauseFullscreen)&&!next.captureOverlay;
    const bool opaqueApp=next.foreignForeground&&!IsRectEmpty(&next.foregroundBounds);
    balancedIdle=balancedPolicyIdle&&(renderPlan.active||fullscreenProtection||balancedIdle||opaqueApp||
        (next.foreground&&next.foreignForeground&&next.exclusive));
    Update(next,!contextReader&&!balancedIdle);
}
inline void WantVisible(HWND window) {
    const auto i=windows.find(window);if(i==windows.end())return;
    i->second.wanted=true;
    if(enabled)context=ReadContext();
    Apply(window);
}
inline void Start(bool protectFullscreen = true) {
    fullscreenProtection = protectFullscreen;
    enabled = true;
    Refresh();
}
inline void Stop() {
    enabled = false;
    fullscreenProtection = true;
    pauseFullscreen=true;
    renderPlan={}; displayAsleep=false;
    balancedPolicy={}; balancedIdle=false; balancedPolicyIdle=false; Update({}); observer = {}; desktopForeground = {};
}
inline LRESULT CALLBACK Procedure(HWND window, UINT message, WPARAM w, LPARAM l, UINT_PTR id, DWORD_PTR) {
    if (message == RestackMessage()) RestoreDesktop(window);
    if(message==PolicyMessage()) {
        const auto i=windows.find(window);if(i!=windows.end())i->second.pending=false;
        if(enabled)context=ReadContext();Apply(window);return 0;
    }
    if (message == WM_NCDESTROY) {
        windows.erase(window); RemovePropW(window, lume::window_ids::LayerSuppressedProp);
        RemovePropW(window,lume::window_ids::RenderPausedProp);
        RemovePropW(window,lume::window_ids::ContentOccludedProp);
        desktop_peek::Forget(window);
        RemovePropW(window, lume::window_ids::LayerRoleProp); RemoveWindowSubclass(window, Procedure, id);
        return DefSubclassProc(window, message, w, l);
    }
    if (message == WM_WINDOWPOSCHANGING && l) {
        auto* position = reinterpret_cast<WINDOWPOS*>(l);
        auto found = windows.find(window);
        if (found != windows.end() && !applying) {
            if (position->flags & SWP_HIDEWINDOW) {
                const bool desktopTransition = ResidentDesktop(found->second) &&
                    (IsIconic(window) || (desktopForeground && desktopForeground()));
                if (!desktopTransition && !found->second.suppressed) {
                    found->second.wanted = false;
                    found->second.retryRestore = false;
                }
            }
            if (position->flags & SWP_SHOWWINDOW) {
                found->second.wanted = true;
                if (enabled) context = ReadContext();
            }
            RECT proposed{};GetWindowRect(window,&proposed);
            const LONG width=proposed.right-proposed.left,height=proposed.bottom-proposed.top;
            if(!(position->flags&SWP_NOMOVE)){proposed.left=position->x;proposed.top=position->y;proposed.right=proposed.left+width;proposed.bottom=proposed.top+height;}
            if(!(position->flags&SWP_NOSIZE)){proposed.right=proposed.left+position->cx;proposed.bottom=proposed.top+position->cy;}
            if (Blocked(window, found->second, context,&proposed)) {
                if(found->second.kind==Kind::Popup)found->second.wanted=false;
                if(found->second.kind==Kind::Desktop || found->second.kind==Kind::Island)
                    SetPropW(window,lume::window_ids::RenderPausedProp,reinterpret_cast<HANDLE>(1));
                SetPropW(window, lume::window_ids::LayerSuppressedProp, reinterpret_cast<HANDLE>(1));
                position->flags = (position->flags & ~SWP_SHOWWINDOW) | SWP_HIDEWINDOW | SWP_NOACTIVATE;
                if(!found->second.pending)found->second.pending=PostMessageW(window,PolicyMessage(),0,0)!=FALSE;
            } else if((position->flags&SWP_SHOWWINDOW) && (found->second.suppressed || Suppressed(window))) {
                // A deliberate show can follow its owner's restoration before
                // the queued family refresh. Clear the old policy state now;
                // otherwise a later protection event may skip hiding this popup.
                found->second.suppressed=false;
                RemovePropW(window,lume::window_ids::LayerSuppressedProp);
            }
            if (found->second.kind != Kind::ExplicitTool && !found->second.fullscreenBypass &&
                !Overlay(found->second) && !(position->flags & SWP_NOZORDER) &&
                position->hwndInsertAfter == HWND_TOPMOST) {
                const HWND ceiling = applicationCeiling ? applicationCeiling() : nullptr;
                position->hwndInsertAfter = found->second.kind == Kind::Popup && ceiling ? ceiling : HWND_NOTOPMOST;
                position->flags |= SWP_NOACTIVATE | SWP_NOOWNERZORDER;
            }
            if(enabled && found->second.kind==Kind::Popup && !found->second.fullscreenBypass && !Overlay(found->second) && context.foreignForeground &&
               ((position->flags&SWP_SHOWWINDOW)||!(position->flags&SWP_NOZORDER)) && applicationCeiling) {
                if(const HWND ceiling=applicationCeiling()){
                    position->hwndInsertAfter=ceiling;position->flags&=~SWP_NOZORDER;
                    position->flags|=SWP_NOACTIVATE|SWP_NOOWNERZORDER;
                }
            }
        }
    }
    return DefSubclassProc(window, message, w, l);
}
inline bool Register(HWND window, Kind kind, HWND owner = nullptr, bool aboveApplications = false, bool hideFullscreen = true) {
    if (!window || GetWindowThreadProcessId(window, nullptr) != GetCurrentThreadId()) return false;
    if (windows.count(window)) return true;
    if (!SetWindowSubclass(window, Procedure, 0x4c5952, 0)) return false;
    const auto inserted=windows.emplace(window, Entry{kind,owner,IsWindowVisible(window)!=FALSE,false,false,
        kind==Kind::Island&&aboveApplications,hideFullscreen});
    SetPropW(window, lume::window_ids::LayerRoleProp, reinterpret_cast<HANDLE>(static_cast<ULONG_PTR>(kind) + 1));
    // Aero Peek previews another application by fading ordinary windows. The
    // Dock, widgets and their display companions remain part of the desktop,
    // including an island the user keeps above apps. Editors and transient
    // popups retain normal preview behavior; the manager is never registered
    // as a desktop surface. Fullscreen suppression still hides these HWNDs.
    if (kind == Kind::Desktop || kind == Kind::Island) desktop_peek::SetExcluded(window, true);
    if (kind != Kind::ExplicitTool && !Overlay(inserted.first->second) && (GetWindowLongPtrW(window,GWL_EXSTYLE)&WS_EX_TOPMOST))
        SetWindowPos(window,HWND_BOTTOM,0,0,0,0,SWP_NOMOVE|SWP_NOSIZE|SWP_NOACTIVATE|SWP_NOOWNERZORDER);
    if (enabled) { context = ReadContext(); Apply(window); }
    return true;
}
inline void ConfigureIsland(HWND window,bool aboveApplications,bool hideFullscreen,bool liveIsland=false) {
    const auto found=windows.find(window);
    if(found==windows.end()||found->second.kind!=Kind::Island)return;
    found->second.aboveApplications=aboveApplications;found->second.hideFullscreen=hideFullscreen;
    found->second.liveIsland=liveIsland;
    if(enabled){context=ReadContext();Apply(window);}
}
inline bool SetFullscreenBypass(HWND window,bool bypass) {
    const auto found=windows.find(window);
    if(found==windows.end())return false;
    if(found->second.kind==Kind::Popup) {
        const auto owner=windows.find(found->second.owner);
        if(bypass&&(owner==windows.end()||!owner->second.fullscreenBypass))return false;
    } else if(found->second.kind!=Kind::Desktop)return false;
    if(found->second.fullscreenBypass==bypass)return true;
    found->second.fullscreenBypass=bypass;
    if(enabled){context=ReadContext();Apply(window);}
    if(bypass)EnumWindows([](HWND surface,LPARAM owner)->BOOL {
        if(GetPropW(surface,lume::window_ids::GlassSurfaceOwnerProp)==reinterpret_cast<HWND>(owner))
            PostMessageW(surface,lume::window_ids::GlassRestackMessage,0,0);
        return TRUE;
    },reinterpret_cast<LPARAM>(window));
    return true;
}
} // namespace lume::platform::windows::window_layer

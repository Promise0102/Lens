#pragma once
#include "core/taskbar/taskbar_state.h"
#include <algorithm>
#include <array>
#include <cstdint>
#include <cwchar>
#include <windows.h>

namespace lume::platform::windows::taskbar_backing {
// A fully clipped DC can report success from FillRect without changing a
// single pixel. Check this before the draw, without ever reading any pixels.
inline bool Clear(HDC dc, const RECT& region) {
    RECT clip{}, overlap{};
    if (!dc || GetClipBox(dc, &clip) <= NULLREGION || !IntersectRect(&overlap,&clip,&region)) return false;
    return FillRect(dc, &region, static_cast<HBRUSH>(GetStockObject(BLACK_BRUSH))) != 0;
}
inline bool Confirmed(const taskbar::TransparencyStatus& report) {
    return report.taskbarType == "xaml" && report.effectStatus == "applied" && report.hresult >= 0 &&
        report.registeredTaskbars && report.appliedTaskbars == report.registeredTaskbars &&
        report.backgrounds == report.registeredTaskbars;
}
inline bool Eligible(const taskbar::Status& state, const taskbar::TransparencyStatus& report) {
    return state.active && state.running && !state.fullyHidden && !state.pendingRecovery &&
        state.error == taskbar::Error::None && state.preferences.enabled && state.preferences.transparentTaskbar &&
        (state.mode == taskbar::Mode::Windows11X64 || state.mode == taskbar::Mode::Windows11Arm64) && Confirmed(report);
}

// A background report is necessary but insufficient. Also require an actual
// taskbar-size XAML host belonging to the same shell process. The bridge
// doesn't need WS_VISIBLE: on Windows 11 it can be hidden even when its
// compositor surface is the active taskbar.
inline bool Region(const RECT& tray, const RECT& bridge, RECT& local) {
    const LONG w = tray.right - tray.left, h = tray.bottom - tray.top;
    if (w <= 0 || h <= 0) return false;
    local = {(std::max)(tray.left, bridge.left) - tray.left, (std::max)(tray.top, bridge.top) - tray.top,
             (std::min)(tray.right, bridge.right) - tray.left, (std::min)(tray.bottom, bridge.bottom) - tray.top};
    return local.right - local.left >= (w + 1) / 2 && local.bottom - local.top >= (h + 1) / 2;
}
inline bool IsBridge(const wchar_t* name) {
    return !_wcsicmp(name,L"Windows.UI.Composition.DesktopWindowContentBridge") ||
           !_wcsicmp(name,L"Microsoft.UI.Content.DesktopChildSiteBridge");
}
inline bool Exposed(const RECT& tray,const RECT& display) {
    RECT intersection{};
    return IntersectRect(&intersection,&tray,&display) &&
           intersection.bottom-intersection.top>3 && intersection.right-intersection.left>3;
}
// childOf only returns children in the verified shell process.
template<typename ChildOf,typename Visible>
inline bool EmptyLegacyBand(HWND child,const wchar_t* cls,ChildOf childOf,Visible visible) {
    const HWND band=!_wcsicmp(cls,L"ReBarWindow32") ? childOf(child,L"MSTaskSwWClass") :
        !_wcsicmp(cls,L"MSTaskSwWClass") ? child : nullptr;
    if(!band)return false;
    const HWND list=childOf(band,L"MSTaskListWClass");
    return list && !visible(list);
}
struct Layout {
    RECT tray{},band{};
    HWND bridge=nullptr;
    std::int64_t area=0;
    unsigned bridges=0,hiddenBridges=0,legacyHosts=0;
    std::array<RECT,32> native{};
    std::size_t count=0;

    // Copy only child geometry; no taskbar title, process name or pixels.
    // On builds with several bridges, never rely on child enumeration order.
    bool Child(HWND window,const wchar_t* name,const RECT& bounds,bool sameOwner,
               bool visible,bool emptyLegacyBand) {
        if (IsBridge(name) && sameOwner) {
            RECT local{};
            if (Region(tray,bounds,local)) {
                ++bridges;
                if(!visible)++hiddenBridges;
                const auto size=static_cast<std::int64_t>(local.right-local.left)*(local.bottom-local.top);
                if(size>area){bridge=window;area=size;}
            }
            return true;
        }
        RECT intersection{};
        if(!visible || !IntersectRect(&intersection,&bounds,&tray))return true;
        // ReBarWindow32 / MSTaskSwWClass still cover the icon strip, but
        // do not own the XAML icons. Clipping out this empty compatibility
        // band leaves precisely the white rectangle under the centred icons.
        if (sameOwner && emptyLegacyBand &&
            (!_wcsicmp(name,L"ReBarWindow32") || !_wcsicmp(name,L"MSTaskSwWClass"))) {
            OffsetRect(&intersection,-tray.left,-tray.top);
            band=intersection;
            ++legacyHosts;
            return true;
        }
        if(count>=native.size())return false;
        OffsetRect(&intersection,-tray.left,-tray.top);
        native[count++]=intersection;
        return true;
    }
    bool Paint(HDC dc,const RECT& client) const {
        if(!dc||!bridge||!area)return false;
        const auto saved=SaveDC(dc);
        if(!saved)return false;
        bool ok=true;
        for(std::size_t i=0;i<count;++i) {
            const auto& r=native[i];
            if(ExcludeClipRect(dc,r.left,r.top,r.right,r.bottom)<=NULLREGION){ok=false;break;}
        }
        if(ok && legacyHosts && !RectVisible(dc,&band))ok=false;
        if(ok)ok=Clear(dc,client);
        RestoreDC(dc,saved);
        return ok;
    }
};

// The taskbar worker already checks the verified core every second.
// Reuse that heartbeat as a fallback for paints with no accompanying event.
// During auto-hide, only prime the backing on an event, not on idle ticks.
class Schedule {
public:
    void Changed() { remaining_ = 2; }
    bool Take(const taskbar::Status& state, const taskbar::TransparencyStatus& report, std::uint64_t now) {
        if (!Eligible(state, report)) { *this = {}; return false; }
        if (attached_ != report.registeredTaskbars) {
            attached_ = report.registeredTaskbars;
            Changed();
        }
        if (now < earliest_ || (!remaining_ && now < heartbeat_)) return false;
        event_=remaining_!=0;
        if(remaining_)--remaining_;
        earliest_=now+65;
        heartbeat_=now+950;
        return true;
    }
    bool Event()const{return event_;}
    std::uint64_t NextPass()const{return remaining_?earliest_:0;}
private:
    std::uint32_t attached_ = 0;
    unsigned remaining_ = 0;
    std::uint64_t earliest_ = 0, heartbeat_=0;
    bool event_=false;
};
} // namespace lume::platform::windows::taskbar_backing

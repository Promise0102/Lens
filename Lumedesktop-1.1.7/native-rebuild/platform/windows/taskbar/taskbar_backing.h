#pragma once
#include "core/taskbar/taskbar_state.h"
#include "platform/windows/taskbar/taskbar_watch.h"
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
struct Report {
    bool xaml, applied;
    std::int32_t hresult;
    std::uint32_t registered, backgrounds, changed;
};
inline Report Evidence(const taskbar::TransparencyStatus& r) {
    return {r.taskbarType=="xaml", r.effectStatus=="applied", r.hresult,
            r.registeredTaskbars, r.backgrounds, r.appliedTaskbars};
}
struct Layout;
class Schedule;
struct Clock;
extern "C" {
bool lens_backing_confirmed(Report);
bool lens_backing_track(const taskbar::Status*);
bool lens_backing_eligible(const taskbar::Status*, Report);
bool lens_backing_exposed(RECT, RECT);
bool lens_backing_child(Layout*, std::uintptr_t, RECT, bool, bool, bool, bool);
void lens_backing_changed(Schedule*);
std::uint64_t lens_backing_next(const Schedule*);
bool lens_backing_take(Schedule*, const taskbar::Status*, Report, std::uint64_t);
void lens_backing_arm(Clock*, const taskbar::Status*, bool, bool, bool, const Schedule*, std::uint64_t);
void lens_backing_event(Clock*, const taskbar::Status*, int, bool, Schedule*, std::uint64_t);
}
inline bool Confirmed(const taskbar::TransparencyStatus& report) {
    return lens_backing_confirmed(Evidence(report));
}
inline bool Eligible(const taskbar::Status& state, const taskbar::TransparencyStatus& report) {
    return lens_backing_eligible(&state,Evidence(report));
}
inline bool IsBridge(const wchar_t* name) {
    return !_wcsicmp(name,L"Windows.UI.Composition.DesktopWindowContentBridge") ||
           !_wcsicmp(name,L"Microsoft.UI.Content.DesktopChildSiteBridge");
}
inline bool Exposed(const RECT& tray,const RECT& display) {
    return lens_backing_exposed(tray,display);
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
        const bool emptyBand = emptyLegacyBand &&
            (!_wcsicmp(name,L"ReBarWindow32") || !_wcsicmp(name,L"MSTaskSwWClass"));
        return lens_backing_child(this,reinterpret_cast<std::uintptr_t>(window),bounds,
                                  IsBridge(name),sameOwner,visible,emptyBand);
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
    void Changed() { lens_backing_changed(this); }
    bool Take(const taskbar::Status& state, const taskbar::TransparencyStatus& report, std::uint64_t now) {
        return lens_backing_take(this,&state,Evidence(report),now);
    }
    bool Event() const { return event_; }
    std::uint64_t NextPass() const { return lens_backing_next(this); }
private:
    std::uint32_t attached_ = 0, remaining_ = 0;
    std::uint64_t earliest_ = 0, heartbeat_ = 0;
    bool event_ = false;
};

struct Clock {
    unsigned failures = 0;
    bool settle = false;
    std::uint64_t due = 0;
    void Arm(const taskbar::Status& state, bool ok, bool reveal, const Schedule& backing, std::uint64_t now) {
        lens_backing_arm(this,&state,ok,reveal,taskbar::RequiresExplicitRetry(state.error),&backing,now);
    }
    void Event(const taskbar::Status& state, TaskbarWatch::Change change, Schedule& backing, std::uint64_t now) {
        lens_backing_event(this,&state,int(change),taskbar::RequiresExplicitRetry(state.error),&backing,now);
    }
};
static_assert(sizeof(Report)==20 && sizeof(Layout)==584 && sizeof(Schedule)==32 && sizeof(Clock)==16);
static_assert(int(taskbar::Mode::Windows11X64)==2 && int(taskbar::Mode::Windows11Arm64)==3);
static_assert(int(TaskbarWatch::Change::None)==0 && int(TaskbarWatch::Change::Layout)==2 &&
              int(TaskbarWatch::Change::Environment)==3);
}  // namespace lume::platform::windows::taskbar_backing

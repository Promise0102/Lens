#include "platform/windows/dock/dock_desktop_layer.h"
#include "platform/windows/lume_window_ids.h"
#include "platform/windows/widget_ui/desktop_level.h"
#include <cwchar>
#include <utility>

namespace lume::platform::windows {
namespace {
// Desktop placement is shared by several native widgets. These adapters keep
// PlacementScope and its shared fallback anchor in their owning translation unit.
struct Api {
    bool (*idle)();
    bool (*protectedWindow)(HWND);
    bool (*wants)(HWND);
    void (*apply)(HWND);
    void (*restore)(HWND);
    bool (*suppressed)(HWND);
    bool (*bypass)(HWND,bool);
    HWND (*host)();
    bool (*foreground)(HWND);
    bool (*overlay)(HWND);
    HWND (*owner)(HWND);
    bool (*sink)(HWND);
    bool (*desktop)(HWND);
    bool (*above)(HWND,HWND);
    HWND (*sibling)(HWND);
    void (*glass)(HWND);
    bool (*position)(HWND,HWND,UINT,HWND,bool);
};
struct Status { bool summoned,bypass,covered; };
static_assert(sizeof(Api)==17*sizeof(void*) && sizeof(Status)==3);
extern "C" {
UINT_PTR lens_dock_layer_start(const Api*,HWND,HWND,UINT,UINT_PTR) noexcept;
void lens_dock_layer_stop(UINT_PTR) noexcept;
void lens_dock_layer_place(UINT_PTR) noexcept;
bool lens_dock_layer_summon(UINT_PTR,bool) noexcept;
void lens_dock_layer_restore(UINT_PTR) noexcept;
bool lens_dock_layer_consume(UINT_PTR,UINT_PTR,bool) noexcept;
Status lens_dock_layer_status(UINT_PTR) noexcept;
}
const Api api{
    []{return window_layer::balancedIdle;},
    [](HWND bar) {
        RECT area{}; GetWindowRect(bar,&area);
        return window_layer::enabled && (window_layer::balancedIdle || window_layer::Protected(area,window_layer::ReadContext()));
    },
    window_layer::WantsDesktop,window_layer::Apply,window_layer::RestoreDesktop,
    window_layer::Suppressed,window_layer::SetFullscreenBypass,
    desktop_level::Host,desktop_level::DesktopForeground,
    [](HWND window) {
        if (desktop_level::IsDesktopWidget(window)) return true;
        wchar_t name[64]{};
        return GetClassNameW(window,name,64) && (!wcscmp(name,lume::window_ids::LaunchpadClass) ||
            !wcscmp(name,lume::window_ids::CollectionPopupClass));
    },
    desktop_level::SurfaceOwner,desktop_level::NotificationSink,desktop_level::InDesktopLayer,desktop_level::Above,
    [](HWND host){return desktop_level::desktopPlacementAnchor.AboveHost(host);},
    desktop_level::KeepOwnedGlassBelow,
    [](HWND window,HWND anchor,UINT flags,HWND host,bool request) {
        desktop_level::PlacementScope placement(window);
        if (request) return desktop_level::RequestPlacement(window,anchor,flags,host);
        return SetWindowPos(window,anchor,0,0,0,0,flags)!=FALSE;
    },
};
}

void DockDesktopLayer::Start(HWND icons, HWND bar) {
    Stop();
    token_=lens_dock_layer_start(&api,icons,bar,Message,FallbackTimer);
}
void DockDesktopLayer::Stop() {
    if (token_) lens_dock_layer_stop(std::exchange(token_,0));
}
void DockDesktopLayer::Place() { lens_dock_layer_place(token_); }
bool DockDesktopLayer::Summon(bool allowFullscreen) { return lens_dock_layer_summon(token_,allowFullscreen); }
void DockDesktopLayer::Restore() { lens_dock_layer_restore(token_); }
bool DockDesktopLayer::Consumed(WPARAM posted,bool timer) { return lens_dock_layer_consume(token_,posted,timer); }
bool DockDesktopLayer::Summoned() const { return lens_dock_layer_status(token_).summoned; }
bool DockDesktopLayer::FullscreenBypass() const { return lens_dock_layer_status(token_).bypass; }
bool DockDesktopLayer::Covered() const { return lens_dock_layer_status(token_).covered; }
}  // namespace lume::platform::windows

#include "platform/windows/material/acrylic_background.h"
#include "platform/windows/dock/dock_window.h"
#include "platform/windows/widget_ui/widget_corner.h"
#include "platform/windows/lume_window_ids.h"
#include "platform/windows/dock/dock_frame.h"
#include "platform/windows/dock/dock_reflection.h"
#include "platform/windows/dock/dock_desktop_layer.h"
#include "platform/windows/dock/dock_popup_bounds.h"
#include "platform/windows/dock/frame_clock.h"
#include "platform/windows/widget_ui/layered_surface.h"
#include "platform/windows/widget_ui/text_fit.h"
#include "platform/windows/organizer/organizer_drop_target.h"
#include "platform/windows/organizer/organizer_text.h"
#include "platform/windows/widget_ui/desktop_level.h"
#include "core/window/screen_fit.h"
#include "platform/windows/dock/dock_slots.h"
#include "platform/windows/dock/dock_animation_targets.h"
#include "platform/windows/dock/dock_sources.h"
#include <dwmapi.h>
#include <shellscalingapi.h>
#include <windowsx.h>
#include <algorithm>
#include <cmath>
#include <cstring>
#include <iterator>
#include <map>
#include <set>
#include <utility>

namespace lume::platform::windows {
using dock::ffi::Span;
namespace {
constexpr const wchar_t* IconClass = lume::window_ids::DockIconsClass;
constexpr const wchar_t* BarClass = lume::window_ids::DockBarClass;
constexpr wchar_t GhostClass[] = L"LumeNativeDockDragIcon", PreviewClass[] = L"LumeNativeDockPreview";
constexpr UINT_PTR PreviewTimer = 0x7c3;
constexpr UINT_PTR PreviewLeaveTimer = 0x7c4;
constexpr UINT FrameMessage = WM_APP + 0x7c1;
constexpr UINT PaintMessage = WM_APP + 0x7c3;
constexpr double MinFrameInterval = 1.0 / 90.0;
constexpr float DragThreshold=5;
// Keep the original item indices for activation, context menus and drag commits.
std::vector<std::size_t> DefaultOrder(const std::vector<dock::Item>& items,
        const std::vector<std::string>& running = {}, const std::vector<std::size_t>& current = {},
        std::size_t dragged = DockWindow::None, std::size_t slot = 0, bool pinning = false) {
    std::vector<dock_native::OrderItem> input;
    input.reserve(items.size());
    for (const auto& item : items) {
        const auto rank = running.empty() || item.kind != dock::Kind::Running ? running.size() :
            static_cast<std::size_t>(std::find(running.begin(),running.end(),dock::MotionKey(item)) - running.begin());
        input.push_back({item.kind,item.orderIndex,rank,dock::ffi::Bytes(item.name)});
    }
    const dock::ffi::Rows plan(dock_native::lens_dock_order(Span(input),Span(current),dragged,slot,pinning));
    std::vector<std::size_t> order;
    order.reserve(plan.size());
    for (const auto& row : plan) order.push_back(row.source);
    return order;
}
struct DockLayout {
    static constexpr float RowPitch = 88.f;
    float width = 0;
    bool stacked = false;
    std::vector<WidgetRect> slots;
    std::vector<dock_native::Tile> tiles;
    float Height() const { return DockWindow::BarHeight + (stacked ? RowPitch : 0.f); }
    bool Upper(std::size_t i) const { return stacked && slots[i].y < RowPitch; }

    // Use the same geometry for resting, animated and drop-preview layouts.
    template<class Scale>
    void Arrange(const std::vector<dock::Item>& items, const std::vector<std::size_t>& order,
                 float spacing, bool bottom, Scale scale, std::size_t pinning = DockWindow::None,
                 std::size_t removing = DockWindow::None, std::size_t gapSlot = 0, float gap = 0) {
        slots.resize(items.size());
        tiles.resize(items.size());
        for (std::size_t i=0;i<items.size();++i) tiles[i]={items[i].kind,scale(i),items[i].orderIndex};
        const auto result=dock_native::lens_dock_layout(Span(tiles),Span(order),slots.data(),spacing,bottom,
                                                       pinning,removing,gapSlot,gap);
        stacked=result.stacked;
        width=result.width;
    }
    std::size_t DropSlot(float x,std::size_t skip) const {
        return dock_native::lens_dock_slot(Span(tiles),Span(slots),x,skip);
    }
};
DockLayout DefaultLayout(const std::vector<dock::Item>& items, float spacing) {
    DockLayout layout;
    layout.Arrange(items, DefaultOrder(items), spacing, true, [](std::size_t) { return 1.f; });
    return layout;
}
using dock::Movable;
using dock::Removable;
const auto Key = dock::MotionKey;
}  // namespace

float DockWindow::Width(const std::vector<dock::Item>& items, float spacing) {
    return DefaultLayout(items, spacing).width;
}
WidgetRect DockWindow::Slot(const std::vector<dock::Item>& items, std::size_t index, float spacing) {
    return index < items.size() ? DefaultLayout(items, spacing).slots[index] : WidgetRect{};
}
std::size_t DockWindow::Hit(const std::vector<dock::Item>& items, float x, float y) {
    const auto layout = DefaultLayout(items, Gap);
    return dock_native::lens_dock_hit(Span(layout.tiles),Span(layout.slots),{},{},x,y,Gap,layout.stacked);
}
float DockWindow::Magnification(float distance, float spacing) {
    return dock_native::lens_dock_magnification(distance,spacing);
}
std::size_t DockWindow::DropSlot(const std::vector<dock::Item>& items, float x, std::size_t skip, float spacing) {
    return DefaultLayout(items, spacing).DropSlot(x, skip);
}

struct DockWindow::Impl {
    dock_native::Dynamics dynamics{};
    HINSTANCE instance;
    DockWindowPorts ports;
    HWND icons = nullptr, bar = nullptr;
    unsigned dpi = 96;
    bool frosted = false, visible = false, hovering = false, reducedMotion = false;
    bool paintPending=false, renderParked=false;
    bool Paused() const {
        return window_layer::RenderPaused(icons) || window_layer::RenderPaused(bar);
    }
    DockAppearance look;
    unsigned monitorDpi = 96;  // dpi is this times the icon scale
    // Reflections cached per icon bitmap (keyed by identity, dropped with it).
    std::map<const WidgetBitmap*, std::pair<std::weak_ptr<const WidgetBitmap>, std::shared_ptr<const WidgetBitmap>>> mirrors;
    HWND preview = nullptr;
    struct PreviewCard {
        std::uint64_t window = 0;
        std::wstring caption;
        RECT imageRect{};
        HTHUMBNAIL thumbnail = nullptr;
    };
    std::vector<PreviewCard> previewCards;
    std::vector<dock::ProgramWindow> previewWindows;
    std::unique_ptr<dock_native::GallerySession,decltype(&dock_native::lens_gallery_free)>
        galleryState{dock_native::lens_gallery_new(),dock_native::lens_gallery_free};
    auto PreviewStatus() const { return dock_native::lens_gallery_status(galleryState.get()); }
    std::vector<std::string> runningOrder;
    std::unique_ptr<WidgetCanvas> previewCanvas;
    WidgetBitmap previewBitmap;
    LayeredSurface previewSurface;
    POINT previewOrigin{};
    // Published positions for the minimize animation (dock_slots.h).
    HANDLE slotsMapping = nullptr;
    dock_slots::Table* slots = nullptr;
    dock_animation::Publisher animationTargets;
    std::vector<std::vector<ULONGLONG>> collectionProgramKeys;
    RECT AnimationRect(std::size_t index) {
        const auto window = items[index].window;
        const auto thumb = thumbnails.find(window);
        return ScreenRect(window ? WindowBox(index, thumb == thumbnails.end() ? SIZE{1,1} : thumb->second.source)
                                 : IconRect(index));
    }
    void PublishAnimationTargets() {
        if (!look.animation) { animationTargets.Reset(); return; }
        dock_animation::Targets table{};
        table.bar = HandleToLong(bar);
        table.icons = HandleToLong(icons);
        table.edge = static_cast<LONG>(look.edge);
        if (visible && !Paused() && !desktopLayer.Covered() && layout.slots.size() == items.size()) {
            auto add = [&](LONG kind, ULONGLONG key, RECT r, LONG area = 0) {
                if (key && table.count < dock_animation::Capacity)
                    table.slots[table.count++] = {kind, area, key, r.left, r.top, r.right, r.bottom};
            };
            // Keep visible running icons first even if a very large collection fills the table.
            for (auto kind : {dock::Kind::Running, dock::Kind::Window, dock::Kind::Pinned, dock::Kind::Lume, dock::Kind::Collection}) {
                for (std::size_t i = 0; i < items.size(); ++i) {
                    const auto& item = items[i];
                    if (item.kind != kind) continue;
                    const RECT r = AnimationRect(i);
                    const LONG area = kind == dock::Kind::Running || kind == dock::Kind::Window ? dock_animation::RunningArea : 0;
                    if (kind == dock::Kind::Collection) {
                        for (const auto hwnd : item.animationWindows) add(dock_animation::CollectionWindow, hwnd, r);
                        for (const auto key : collectionProgramKeys[i]) add(dock_animation::CollectionProgram, key, r);
                        continue;
                    }
                    for (const auto window : item.animationWindows) add(dock_slots::WindowSlot, window, r, area);
                    if (item.window && item.animationWindows.empty()) add(dock_slots::WindowSlot, item.window, r, area);
                    const auto& path = !item.runningProgram.empty() ? item.runningProgram :
                                       !item.target.empty() ? item.target : item.path;
                    add(dock_slots::ProgramSlot, dock_slots::ProgramKey(OrganizerWide(path)), r, area);
                }
            }
        }
        animationTargets.Publish(MonitorFromWindow(bar, MONITOR_DEFAULTTONEAREST), table);
    }
    void PublishSlots() {
        PublishAnimationTargets();
        if (!ports.publishSlots) return;
        if (!slots) {
            slotsMapping = CreateFileMappingW(INVALID_HANDLE_VALUE, nullptr, PAGE_READWRITE, 0, sizeof(dock_slots::Table),
                                              ports.slotsName.empty() ? dock_slots::MappingName : ports.slotsName.c_str());
            if (!slotsMapping) return;
            slots = static_cast<dock_slots::Table*>(MapViewOfFile(slotsMapping, FILE_MAP_WRITE, 0, 0, sizeof(dock_slots::Table)));
            if (!slots) { CloseHandle(slotsMapping); slotsMapping = nullptr; return; }
        }
        InterlockedIncrement(&slots->sequence);
        LONG count = 0;
        const bool shown = visible && !Paused() && !desktopLayer.Covered() && layout.slots.size() == items.size();
        for (std::size_t i = 0; shown && i < items.size() && count < dock_slots::Capacity; ++i) {
            const auto& item = items[i];
            dock_slots::Slot slot{};
            RECT r{};
            if (item.kind == dock::Kind::Window && item.window) {
                const auto found = thumbnails.find(item.window);
                r = ScreenRect(WindowBox(i, found == thumbnails.end() ? SIZE{1, 1} : found->second.source));
                slot.kind = dock_slots::WindowSlot;
                slot.key = item.window;
            } else if (item.kind == dock::Kind::Pinned || item.kind == dock::Kind::Running) {
                r = ScreenRect(IconRect(i));
                slot.kind = dock_slots::ProgramSlot;
                slot.key = dock_slots::ProgramKey(OrganizerWide(item.target.empty() ? item.path : item.target));
            } else continue;
            slot.left = r.left; slot.top = r.top; slot.right = r.right; slot.bottom = r.bottom;
            slots->slots[count++] = slot;
        }
        // A restored window leaves the Dock at once, but its restore animation
        // starts a moment later: keep publishing where its thumbnail was.
        const auto now = GetTickCount64();
        for (const auto& slot : lastWindowSlots) {
            const bool still = std::any_of(slots->slots, slots->slots + count, [&](const dock_slots::Slot& s) {
                return s.kind == dock_slots::WindowSlot && s.key == slot.key;
            });
            if (!still) recentWindows.push_back({slot, now});
        }
        recentWindows.erase(std::remove_if(recentWindows.begin(), recentWindows.end(),
                                           [&](const auto& r) { return now - r.second > 1500; }), recentWindows.end());
        lastWindowSlots.clear();
        for (LONG i = 0; i < count; ++i)
            if (slots->slots[i].kind == dock_slots::WindowSlot) lastWindowSlots.push_back(slots->slots[i]);
        for (const auto& r : recentWindows)
            if (count < dock_slots::Capacity) slots->slots[count++] = r.first;
        slots->count = count;
        InterlockedIncrement(&slots->sequence);
    }
    std::vector<dock_slots::Slot> lastWindowSlots;
    std::vector<std::pair<dock_slots::Slot, ULONGLONG>> recentWindows;
    void ReleaseSlots() {
        animationTargets.Reset();
        if (slots) { InterlockedIncrement(&slots->sequence); slots->count = 0; InterlockedIncrement(&slots->sequence); UnmapViewOfFile(slots); }
        slots = nullptr;
        if (slotsMapping) CloseHandle(slotsMapping);
        slotsMapping = nullptr;
    }
    std::vector<dock::Item> items;
    std::vector<std::size_t> order;  // display order (indices into items)
    std::vector<dock_native::Actor> actors;
    std::vector<std::string> keys;
    std::vector<dock_native::Art> art;
    std::vector<dock_native::Paint::Images> imageBanks;
    DockLayout rest, layout;
    float barWidth = 0, overlayWidth = 0, barLeft = 0;
    POINT overlayOrigin{};
    double lastFrame = 0;
    float pointerX = -1e9f, pointerY = -1e9f;
    std::size_t hover = None, pressed = None, middlePressed = None, dragged = None, dropSlot = 0;
    HWND organizerDrop = nullptr;
    POINT pressPoint{};
    float dragX = 0, dragY = 0, grabOffset = 0, grabOffsetY = 0;
    // The dragged icon follows the pointer anywhere on screen in its own window.
    HWND ghost = nullptr;
    std::unique_ptr<WidgetCanvas> ghostCanvas;
    LayeredSurface ghostSurface;
    bool removing = false, pinningRunning = false;
    // Live DWM thumbnails of minimized windows, drawn on the bar window so the
    // icon layer above can put each program's badge over them.
    struct Thumbnail { HTHUMBNAIL handle = nullptr; SIZE source{}; RECT shown{}; bool visible = false; };
    std::map<std::uint64_t, Thumbnail> thumbnails;
    std::vector<dock::Item> pending;
    bool hasPending = false;
    DockAppearance pendingLook;
    // External drop: a spring-opened gap at a pinned slot.
    std::size_t gapSlot = None, lastGapSlot = 0;
    std::size_t collectTarget = None;
    std::size_t discardTarget = None;  // The Recycle Bin under a dragged Dock icon.
    std::string dropCollection;
    std::string recycleHover;
    struct RecycleVisual {
        std::string target;
        POINT release{};  // Screen pixels, so a layout refresh can't move the origin.
        std::shared_ptr<const WidgetBitmap> bitmap;
        bool multiple = false;
        double started = 0;
    };
    RecycleVisual pendingRecycle, recycling;
    std::unique_ptr<WidgetCanvas> iconCanvas;
    WidgetBitmap iconBitmap;  // populated only by IconLayerBitmap() diagnostics
    float cachedBarWidth = 0, cachedBarHeight = 0;
    unsigned cachedBarDpi = 0;
    LayeredSurface iconSurface, barSurface;
    WidgetMaterialRuntime material;
    LumeMaterialParameters lastMaterial{};
    FrameClock clock;
    DockDesktopLayer desktopLayer;
    OrganizerDropTarget dropTarget;
    Impl(HINSTANCE i, DockWindowPorts p) : instance(i), ports(std::move(p)) {}
    ~Impl() { Stop(); }
    float Px(float dip) const { return dip * static_cast<float>(dpi) / 96; }
    float BaseDepth() const { return Headroom + rest.Height() + BottomMargin; }
    float SurfaceDepth() const { return BaseDepth() + IconSize * MaxScale; }
    float Bottom(std::size_t index) const { return Headroom + layout.slots[index].y + IconSize; }
    bool Vertical() const { return dock::Vertical(look.edge); }
    float AlongOrigin() const { return static_cast<float>(Vertical() ? overlayOrigin.y : overlayOrigin.x) * 96 / dpi; }
    WidgetRect Physical(WidgetRect slot) const {
        return dock_native::lens_dock_physical(slot,look.edge,SurfaceDepth());
    }
    RECT ScreenRect(WidgetRect physical) const {
        return {overlayOrigin.x + std::lround(Px(physical.x)), overlayOrigin.y + std::lround(Px(physical.y)),
                overlayOrigin.x + std::lround(Px(physical.x + physical.width)),
                overlayOrigin.y + std::lround(Px(physical.y + physical.height))};
    }
    WidgetRect IconRect(std::size_t index) {
        return dock_native::lens_dock_icon_rect(&actors[index],layout.slots[index],barLeft,look.edge,SurfaceDepth());
    }
    bool Register(const wchar_t* name) {
        WNDCLASSEXW wc{};
        wc.cbSize = sizeof(wc);
        wc.hInstance = instance;
        wc.lpfnWndProc = Procedure;
        wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
        wc.lpszClassName = name;
        return RegisterClassExW(&wc) || GetLastError() == ERROR_CLASS_ALREADY_EXISTS;
    }
    bool Create() {
        if (icons) return true;
        if (!Register(IconClass) || !Register(BarClass)) return false;
        bar = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT, BarClass, L"Lens Dock",
                              WS_POPUP, 0, 0, 1, 1, nullptr, nullptr, instance, this);
        icons = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, IconClass, L"Lens Dock", WS_POPUP,
                                0, 0, 1, 1, nullptr, nullptr, instance, this);
        if (!bar || !icons) { Stop(); return false; }
        if(!window_layer::Register(icons,window_layer::Kind::Desktop)||
           !window_layer::Register(bar,window_layer::Kind::Desktop,icons)){Stop();return false;}
        desktopLayer.Start(icons, bar);
        iconCanvas = std::make_unique<WidgetCanvas>();
        // The organizer also hands files to windows marked as drop receivers.
        // Keep this separate from DesktopShelfProp so pinning leaves its icons in place.
        if (dropTarget.Attach(icons, [this](const OrganizerDropFeedback& feedback) { DragOver(feedback); },
                          [this](const std::vector<std::string>& paths, POINT point) { return DropPaths(paths, point); },
                           true))  // 回收站, 此电脑 and other shell locations can be pinned too.
            SetPropW(icons, lume::window_ids::FileDropProp, reinterpret_cast<HANDLE>(1));
        return true;
    }
    std::vector<std::size_t> RestOrder() const { return DefaultOrder(items,runningOrder); }
    std::vector<std::size_t> DisplayOrder() const {
        return DefaultOrder(items,runningOrder,order,dragged,dropSlot,pinningRunning);
    }
    float Spacing() const { return static_cast<float>(look.iconSpacing); }
    void RestLayout() {
        rest.Arrange(items, order, Spacing(), look.edge == dock::Edge::Bottom, [](std::size_t) { return 1.f; });
    }
    void Layout() {
        layout.Arrange(items, order, Spacing(), look.edge == dock::Edge::Bottom,
                       [&](std::size_t i) { return actors[i].motion.scale.value; },
                       pinningRunning ? dragged : None, removing ? dragged : None,
                       lastGapSlot, dynamics.gap.value * (IconSize + Spacing()));
        barWidth = layout.width;
        Anchor();
    }
    float RestAnchor() const {
        return dock_native::lens_dock_anchor(overlayWidth,barWidth,look.positionMode,look.positionOffset);
    }
    // The bar stays centred; magnified icons widen it evenly on both sides.
    void Anchor() { barLeft = std::clamp(dynamics.anchor.value, 0.f, std::max(0.f, overlayWidth - barWidth)); }
    float Visual(std::size_t i) { return layout.slots[i].x + actors[i].motion.offset.value; }
    // Changes the display order while keeping every icon where it is on screen.
    void Reorder(std::vector<std::size_t> next) {
        if (next == order && layout.slots.size() == items.size()) return;
        const bool had=layout.slots.size()==actors.size();
        if (had) dock_native::lens_dock_rebase(actors.data(),Span(layout.slots),barLeft,true);
        order = std::move(next);
        RestLayout();
        Layout();
        if (had) dock_native::lens_dock_rebase(actors.data(),Span(layout.slots),barLeft,false);
    }
    bool Position() {
        const auto monitor = look.monitor ? MonitorFromRect(&look.monitor->bounds, MONITOR_DEFAULTTONEAREST) :
            MonitorFromPoint({0, 0}, MONITOR_DEFAULTTOPRIMARY);
        MONITORINFO info{};
        info.cbSize = sizeof(info);
        if (!GetMonitorInfoW(monitor, &info)) return false;
        if (look.monitor) { info.rcMonitor = look.monitor->bounds; info.rcWork = look.monitor->work; }
        UINT dpiX = 96, dpiY = 96;
        monitorDpi = SUCCEEDED(GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &dpiX, &dpiY)) && dpiX ? dpiX : 96;
        // The icon size zooms the whole Dock: every DIP below becomes larger.
        // 100% is the standard size for this display: smaller displays (most
        // laptops) get a proportionally smaller Dock.
        const double fit = window::FitScale((info.rcMonitor.right - info.rcMonitor.left) * 96.0 / monitorDpi,
                                            (info.rcMonitor.bottom - info.rcMonitor.top) * 96.0 / monitorDpi);
        const auto frame = dock_native::lens_dock_stage(info.rcWork,monitorDpi,look.edge,look.iconScale,fit,
            look.positionMode,look.positionOffset,look.bottomOffset,rest.width,Spacing(),BaseDepth(),SurfaceDepth()-BaseDepth());
        dpi = frame.dpi;
        overlayWidth = frame.width;
        overlayOrigin = frame.origin;
        // The bar's content is constant (a near-transparent fill under the glass):
        // render it once at the widest size and show a slice of it each frame.
        const auto shape = Physical({0, Headroom, overlayWidth, rest.Height()});
        const bool vertical = Vertical();
        const auto stage = vertical ? lume::window_ids::DockVerticalStageProp : lume::window_ids::DockHorizontalStageProp;
        const auto previousStage = vertical ? lume::window_ids::DockHorizontalStageProp : lume::window_ids::DockVerticalStageProp;
        SetPropW(bar, stage, icons);
        RemovePropW(bar, previousStage);
        if (barSurface.Width() && shape.width == cachedBarWidth && shape.height == cachedBarHeight &&
            cachedBarDpi == dpi) return true;
        // Preserve the fractional edge rasterization, but the same bar DIB
        // can be reused until its geometry changes. No persistent second canvas.
        WidgetCanvas fill;
        if (!fill.Begin(shape.width, shape.height, dpi)) return false;
        dock_native::Paint layer(fill);
        dock_native::lens_dock_body(&layer.sink,{0,0,shape.width,shape.height},0);
        if (!fill.Finish(barSurface)) return false;
        cachedBarWidth = shape.width; cachedBarHeight = shape.height; cachedBarDpi = dpi;
        return true;
    }
    void RestackVisible() {
        if (!icons || !bar || !visible) return;
        // Explorer can hide either layered window during a desktop-host
        // restart. Reinsert both windows as one pair and explicitly show
        // them so a refresh can recover without restarting Lume.
        desktopLayer.Place();
        // A monitor-local pause may retain both HWNDs on screen. Neither a
        // pause nor temporary fullscreen suppression relinquishes the bar,
        // icon DIB, reflection cache, or its glass renderer.
        const bool parked=Paused() || desktopLayer.Covered();
        if (parked == renderParked) return;
        renderParked = parked;
        if (parked) {
            clock.Pause();
            hovering=false;hover=None;
            HidePreview();
            PublishAnimationTargets();
        } else if (hasPending && dragged==None) {
            auto nextLook=pendingLook;
            Show(std::move(pending),nextLook);
        } else if (Paint()) {
            desktopLayer.Place();  // The new glass surface joins the pair.
            Animate();  // Finish any springs interrupted by fullscreen.
        }
    }
    bool Show(std::vector<dock::Item> next, const DockAppearance& nextLook, bool interaction=false) {
        if (!Create()) return false;
        // A periodic refresh must not cancel a drag; apply it when the drag ends.
        // A parked frame and its hit targets refer to the same inventory.
        // Collapse updates to the latest snapshot. A monitor reassignment
        // must still move the HWND so the new monitor's policy can take over.
        if (dragged != None || (!interaction && visible && Paused() && look.monitor == nextLook.monitor)) {
            pending=std::move(next);pendingLook=nextLook;hasPending=true;
            if (dragged==None) RestackVisible();
            return true;
        }
        hasPending = false;
        BOOL animate = TRUE;
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &animate, 0);
        reducedMotion = !animate;
        const bool horizontalPositionChanged = !(look.monitor == nextLook.monitor) || look.edge != nextLook.edge || look.positionMode != nextLook.positionMode ||
                                              look.positionOffset != nextLook.positionOffset;
        const float oldLeft=barLeft+AlongOrigin();
        std::vector<dock::ffi::Text> before;
        before.reserve(keys.size());
        for (const auto& key:keys) before.push_back(dock::ffi::Bytes(key));
        std::vector<std::string> nextKeys;
        std::vector<dock_native::Identity> identities;
        nextKeys.reserve(next.size());
        identities.reserve(next.size());
        for (const auto& item:next) {
            nextKeys.push_back(Key(item));
            identities.push_back({dock::ffi::Bytes(nextKeys.back()),item.running});
        }
        std::vector<dock_native::Actor> adopted(next.size());
        dock_native::lens_dock_adopt(Span(before),Span(actors),Span(layout.slots),Span(identities),adopted.data(),
            oldLeft,!horizontalPositionChanged && layout.slots.size()==actors.size(),visible&&!reducedMotion);
        actors=std::move(adopted);
        keys=std::move(nextKeys);
        items=std::move(next);
        collectionProgramKeys.assign(items.size(), {});
        for (std::size_t i = 0; i < items.size(); ++i)
            for (const auto& program : items[i].collectionPrograms)
                collectionProgramKeys[i].push_back(dock_slots::ProgramKey(OrganizerWide(program)));
        PruneSnapshots();
        runningOrder.erase(std::remove_if(runningOrder.begin(), runningOrder.end(), [&](const auto& key) {
            return std::find(keys.begin(),keys.end(),key)==keys.end();
        }), runningOrder.end());
        if (!nextLook.reflection || look.reflectionRatio != nextLook.reflectionRatio || look.edge != nextLook.edge) mirrors.clear();
        look = nextLook;
        if (!dock::ValidEdge(look.edge)) look.edge = dock::Edge::Bottom;
        look.reflectionRatio = std::clamp(look.reflectionRatio, 0, 100);
        look.reflectionTransparency = std::clamp(look.reflectionTransparency, 0, 100);
        look.iconScale = std::clamp(look.iconScale, 50, 200);
        if (!dock::ValidPosition(look.position)) look.position = dock::DefaultPosition;
        if (!dock::ValidPositionMode(look.positionMode)) look.positionMode = dock::PositionCenter;
        if (!dock::ValidPositionOffset(look.positionOffset)) look.positionOffset = dock::DefaultPositionOffset;
        if (!dock::ValidBottomOffset(look.bottomOffset)) look.bottomOffset = dock::DefaultBottomOffset;
        if (!dock::ValidIconSpacing(look.iconSpacing)) look.iconSpacing = dock::DefaultIconSpacing;
        frosted = look.frosted;
        if (look.transparent || look.acrylic) { material.Detach(); lastMaterial = {}; }
        const auto previousOrigin = overlayOrigin;
        const auto previousDpi = dpi;
        const bool hadPointer = visible && hovering && !horizontalPositionChanged;
        pressed = middlePressed = hover = None;
        dynamics.labelIndex=None;
        dynamics.label={};
        HidePreview();
        order = RestOrder();
        RestLayout();
        if (!Position()) {
            // Let the session retry if a monitor/D2D transition temporarily
            // prevents the new surface from being prepared.
            visible = false;
            return false;
        }
        const float newOrigin = AlongOrigin();
        dynamics.anchor = {visible && !horizontalPositionChanged ? oldLeft - newOrigin : RestAnchor(), 0};
        Layout();
        if (!visible || horizontalPositionChanged) { dynamics.anchor = {RestAnchor(), 0}; barLeft = RestAnchor(); }
        dock_native::lens_dock_rebase(actors.data(),Span(layout.slots),barLeft+newOrigin,false);
        visible = true;
        // A settings/material refresh can happen while the pointer remains
        // over the Dock. Re-hit-test immediately so the transition never
        // paints one frame with a stale hover target.
        RefreshPointer(hadPointer && previousDpi == dpi &&
                       previousOrigin.x == overlayOrigin.x && previousOrigin.y == overlayOrigin.y);
        if(interaction){
            // Settle without starting an animation thread or replaying a
            // backlog of item changes on a paused monitor.
            const auto reduced=reducedMotion;
            reducedMotion=true;hovering=false;hover=None;
            Step();
            reducedMotion=reduced;
        }
        if (!Paint(interaction)) {
            // A transient D2D/layered-window failure must not leave a
            // logically-running but unrendered Dock that future refreshes
            // would incorrectly skip.
            visible = false;
            return false;
        }
        RestackVisible();
        Animate();
        return true;
    }
    void Animate(bool immediateHover = false) {
        if (!icons || Paused() || desktopLayer.Covered() || clock.Running()) return;
        lastFrame = AnimationSeconds();
        // Queue the first hover frame without waiting for a second vblank. Following
        // mouse moves update the same target until the next rate-limited frame.
        if (immediateHover) {
            lastFrame -= MinFrameInterval;
            PostMessageW(icons, FrameMessage, 1, 0);
        }
        clock.Start(icons, FrameMessage);
    }
    void RequestPaint() {
        if (icons && !Paused() && !paintPending) paintPending = PostMessageW(icons, PaintMessage, 0, 0) != FALSE;
    }
    void RecycleHover(std::string target) {
        if (recycleHover == target) return;
        recycleHover = std::move(target);
        RequestPaint();
    }
    void CompleteRecycle(const std::string& target, bool success) {
        if (target.empty() || pendingRecycle.target != target) return;
        auto visual = std::exchange(pendingRecycle, {});
        if (!success || !visible || desktopLayer.Covered() ||
            std::none_of(items.begin(), items.end(), [&](const dock::Item& item) {
                return item.kind == dock::Kind::Pinned && item.path == target;
            })) return;
        visual.started = AnimationSeconds();
        recycling = std::move(visual);
        RequestPaint();
        Animate();
    }
    bool Step() {
        const auto now=AnimationSeconds();
        if (actors.size()!=rest.slots.size() || actors.size()!=layout.slots.size() ||
            actors.size()!=layout.tiles.size()) return false;
        const dock_native::Input input{Span(order),Span(rest.slots),pointerX,pointerY,barLeft,
            overlayWidth,Spacing(),look.positionMode,look.positionOffset,hover,pressed,dragged,gapSlot,lastGapSlot,
            rest.stacked,look.edge==dock::Edge::Bottom,hovering,removing,pinningRunning,
            !dropCollection.empty(),PreviewStatus().index!=None,reducedMotion};
        const auto frame=dock_native::lens_dock_frame(&input,&dynamics,actors.data(),
            layout.tiles.data(),layout.slots.data(),now-lastFrame);
        lastFrame=now;
        barWidth=layout.width=frame.bar.width;
        layout.stacked=frame.bar.stacked;
        barLeft=frame.left;
        if (recycling.started && !dock_native::lens_dock_recycle_phase(now-recycling.started,reducedMotion).live)
            recycling={};
        return frame.moving || recycling.started!=0;
    }
    // The radius chosen on the settings page (圆角), or the bar's own.
    float BarCornerRadius() const {
        return std::min(widget_corner::Resolve(glass_scope::Dock, static_cast<float>(CornerRadius)), BarHeight / 2.f);
    }
    bool Paint(bool interaction=false) {
        if (!icons || !visible || !iconCanvas) return false;
        if (desktopLayer.Covered() || (Paused() && !interaction && iconSurface.Width())) return true;
        if (look.reflection) {
            for (auto it = mirrors.begin(); it != mirrors.end();)
                it = it->second.first.expired() ? mirrors.erase(it) : std::next(it);
        }
        if (!iconCanvas->Begin(Vertical() ? SurfaceDepth() : overlayWidth, Vertical() ? overlayWidth : SurfaceDepth(), dpi)) {
            visible = false; return false;
        }
        // A near-transparent body over the bar keeps it hit-testable; the
        // headroom stays fully transparent and passes clicks through.
        const auto body = Physical({barLeft, Headroom, barWidth, rest.Height()});
        if (look.acrylic) {
            const auto rasterLimit = static_cast<unsigned>(std::clamp(
                std::ceil(static_cast<double>(Px(std::max(body.width, body.height)))), 1.0, 8192.0));
            PaintAcrylic(*iconCanvas, icons, glass_scope::Dock, body, BarCornerRadius(), &overlayOrigin,
                0, dpi, rasterLimit);
        } else {
            ForgetAcrylicWindow(icons);
            dock_native::Paint layer(*iconCanvas);
            dock_native::lens_dock_body(&layer.sink,body,BarCornerRadius());
        }
        const auto barRect = ScreenRect(body);
        const POINT barOrigin{barRect.left, barRect.top};
        const SIZE barSize{std::lround(Px(body.width)), std::lround(Px(body.height))};
        if (!barSurface.Compose(bar, barOrigin, barSize)) { visible = false; return false; }
        UpdateThumbnails(barOrigin);
        DrawIcons();
        if (dragged != None) PaintGhost();
        if (!iconCanvas->Finish(iconSurface) || !iconSurface.PresentCurrent(icons, &overlayOrigin)) {
            visible = false;
            return false;
        }
        PublishSlots();
        if (look.transparent || look.acrylic || desktopLayer.Covered()) return true;  // "无": no glass under the icons
        LumeMaterialParameters p;
        std::memset(&p, 0, sizeof(p));
        p.size = sizeof(p);
        p.owner = bar;
        p.frosted = frosted;
        p.studioScope = lume::platform::windows::glass_scope::Dock;
        // Profile 3 selects the cool tint in the frosted shader; liquid glass
        // ignores the profile.
        p.opticalProfile = 3;
        p.lightForeground = 1;
        // The material measures in the monitor's DIPs, not the zoomed ones.
        p.cornerRadius = BarCornerRadius() * look.iconScale / 100.f;
        p.reducedMotion = reducedMotion;
        // While an icon is dragged (a Dock reorder, or a launchpad item
        // hovering for a drop) the pointer sits on the bar, and a moving
        // contact point makes the engine re-render refraction every frame.
        // Keep the last contact for the gesture, as the launchpad does.
        if (frosted && lastMaterial.size) {
            // Frosted glass does not use the liquid interaction contact, so
            // keep it stable while the pointer moves over icons. Recomputing
            // this value would submit a material update on every hover frame.
            p.contactX = lastMaterial.contactX;
            p.contactY = lastMaterial.contactY;
        } else if ((dragged != None || gapSlot != None || !dropCollection.empty()) && lastMaterial.size) {
            p.contactX = lastMaterial.contactX;
            p.contactY = lastMaterial.contactY;
        } else {
            MaterialContact(bar, body.width, body.height, dpi, p.contactX, p.contactY);
        }
        SubmitMaterial(material, p, lastMaterial);
        return true;
    }
    void ResetMaterial() {
        material.Detach();
        lastMaterial = {};
    }
    // The shell supplies live DWM snapshots and cached icon handles only.
    // The model index is also the image bank for the current Rust scene.
    void DrawIcons() {
        dock_native::Paint target(*iconCanvas);
        target.banks.swap(imageBanks);
        target.banks.resize(items.size()+1);
        art.assign(items.size(),{});
        const float reflection=look.reflection && look.reflectionRatio>0 ?
            (100-look.reflectionTransparency)/100.f : 0.f;
        for (const auto i:order) {
            const auto& item=items[i];
            if (i==dragged || item.kind==dock::Kind::Separator) continue;
            auto& row=art[i];
            auto& images=target.banks[i];
            row.hover=i==discardTarget || (!recycleHover.empty() && item.path==recycleHover);
            row.pulse=recycling.started && item.kind==dock::Kind::Pinned && item.path==recycling.target;
            if (item.window) {
                const auto cover=item.kind==dock::Kind::Window && ports.cover ? ports.cover(item) : nullptr;
                const auto found=thumbnails.find(item.window);
                const auto snapshot=cover ? nullptr : BarSnapshot(item);
                row.thumbnail=WindowBox(i,snapshot?SIZE{static_cast<LONG>(snapshot->width),static_cast<LONG>(snapshot->height)}:
                    cover || found==thumbnails.end()?SIZE{1,1}:found->second.source);
                images[1]=cover?cover:snapshot;
                row.hasThumbnail=images[1] || (found!=thumbnails.end() && found->second.visible);
            }
            if (item.kind==dock::Kind::Collection) {
                row.collectionTarget=i==collectTarget || (!dropCollection.empty() && item.path==dropCollection);
                row.count=static_cast<unsigned>(std::min<std::size_t>(4,item.previewPaths.size()));
                for (unsigned n=0;n<row.count;++n) images[n]=Icon({dock::Kind::Pinned,item.previewPaths[n],{}});
            } else if (item.kind!=dock::Kind::StartMenu) {
                images[0]=Icon(item);
                if (reflection>0 && !layout.Upper(i) && !row.hasThumbnail && images[0] &&
                    (item.kind==dock::Kind::Pinned || item.kind==dock::Kind::Running ||
                     item.kind==dock::Kind::Window || item.kind==dock::Kind::Lume)) images[2]=Mirror(images[0]);
            }
        }
        target.banks.back()[0]=recycling.bitmap;
        const dock_native::Flight flight{dock_native::lens_dock_recycle_phase(
            recycling.started ? AnimationSeconds()-recycling.started : -1.,reducedMotion),
            (recycling.release.x-overlayOrigin.x)*96.f/dpi,(recycling.release.y-overlayOrigin.y)*96.f/dpi,
            !!recycling.bitmap,recycling.multiple};
        const auto label=dynamics.labelIndex;
        const auto text=label<items.size() ? OrganizerWide(items[label].name) : std::wstring{};
        const dock_native::BarStyle style{look.edge,SurfaceDepth(),barLeft,overlayWidth,reflection,
            dynamics.label.value,dragged,label,layout.stacked,reducedMotion,frosted,gapSlot!=None || !dropCollection.empty()};
        dock_native::lens_dock_scene(&target.sink,&style,Span(order),Span(layout.tiles),Span(layout.slots),
            Span(actors),Span(art),&flight,dock_native::WideText(text));
        target.banks.clear();
        imageBanks.swap(target.banks);
    }
    std::shared_ptr<const WidgetBitmap> Icon(const dock::Item& item) {
        return ports.icon ? ports.icon(item) : nullptr;
    }
    // A non-modal gallery for both single-window and grouped running icons.
    // Moving through the gap into the gallery gets a grace period.
    void SyncPreview() {
        using dock_native::Hover;
        const auto plan = dock_native::lens_gallery_sync(galleryState.get(),hover,
            hover < items.size() ? static_cast<int>(items[hover].kind) : -1,
            hover < items.size() && items[hover].running,dragged != None);
        switch (plan.action) {
        case Hover::Idle: return;
        case Hover::Keep: KillTimer(icons, PreviewLeaveTimer); return;
        case Hover::Leave: SetTimer(icons, PreviewLeaveTimer, plan.delay, nullptr); return;
        case Hover::Hide: case Hover::Schedule:
            HidePreview(dragged == None, plan.action == Hover::Schedule ? hover : None);
            if (plan.action == Hover::Schedule && icons) SetTimer(icons, PreviewTimer, plan.delay, nullptr);
        }
    }
    void ReleasePreviewCards() {
        for (auto& card : previewCards)
            if (card.thumbnail) DwmUnregisterThumbnail(card.thumbnail);
        previewCards.clear();
    }
    void ReleasePreviewCapture() {
        if (preview && GetCapture() == preview) ReleaseCapture();
    }
    void HidePreview(bool animate = false, std::size_t pendingIndex = None) {
        if (icons) {
            KillTimer(icons, PreviewTimer);
            KillTimer(icons, PreviewLeaveTimer);
        }
        const bool fade = animate && !reducedMotion && !desktopLayer.Covered() && preview && IsWindowVisible(preview);
        const auto action = dock_native::lens_gallery_hide(galleryState.get(),pendingIndex,fade,fade ? AnimationSeconds() : 0);
        ReleasePreviewCapture();
        if (action == dock_native::Retire::Finish) FinishPreview();
        else if (action == dock_native::Retire::Fade) {
            // Retire the live gallery without delaying input to the next window.
            SetWindowLongPtrW(preview, GWL_EXSTYLE, GetWindowLongPtrW(preview, GWL_EXSTYLE) | WS_EX_TRANSPARENT);
            Animate();
        }
    }
    void FinishPreview() {
        const bool fading = dock_native::lens_gallery_finish(galleryState.get());
        ReleasePreviewCards();
        previewWindows.clear();
        if (preview) ShowWindow(preview, SW_HIDE);
        if (fading && preview)
            SetWindowLongPtrW(preview, GWL_EXSTYLE, GetWindowLongPtrW(preview, GWL_EXSTYLE) & ~static_cast<LONG_PTR>(WS_EX_TRANSPARENT));
        // The preview is painted in full on each opening. Its retained DIB,
        // readback and format/image caches are not used by a hidden window.
        previewSurface.Release();
        previewBitmap = {};
        previewCanvas.reset();
    }
    void ClosePreviewWindow(std::uint64_t handle) {
        const auto previewIndex = PreviewStatus().index;
        if (!handle || !ports.closeOne || previewIndex >= items.size()) return;
        const auto item = items[previewIndex];
        HidePreview();
        ports.closeOne(item, handle);
    }
    bool ContainsPreviewPoint(POINT screen) const {
        RECT bounds{};
        return !PreviewStatus().fading && preview && IsWindowVisible(preview) && GetWindowRect(preview, &bounds) && PtInRect(&bounds, screen);
    }
    void ShowPreview(std::size_t index) {
        if (index >= items.size() || layout.slots.size() != items.size()) return;
        const auto item = items[index];
        HidePreview();
        PruneSnapshots();
        if (item.kind == dock::Kind::Window)
            previewWindows.push_back({item.path, item.name, item.window, true});
        else if (ports.windowsFor) previewWindows = ports.windowsFor(item);
        else previewWindows = dock_sources::ProgramWindowsFor(item.path);
        previewWindows.erase(std::remove_if(previewWindows.begin(), previewWindows.end(), [](const auto& window) {
            return !IsWindow(reinterpret_cast<HWND>(window.handle));
        }), previewWindows.end());
        if (previewWindows.empty()) return;
        if (!preview) {
            if (!Register(PreviewClass)) return;
            // Accept input: WS_EX_TRANSPARENT would send preview clicks through.
            preview = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                PreviewClass, L"Lens · 窗口预览", WS_POPUP, 0, 0, 1, 1, icons, nullptr, instance, this);
            if (!preview) return;
            window_layer::Register(preview,window_layer::Kind::Popup,icons);
        }
        if (!previewCanvas) previewCanvas = std::make_unique<WidgetCanvas>();
        if (index >= items.size() || items[index].kind != item.kind || items[index].path != item.path ||
            items[index].window != item.window || layout.slots.size() != items.size()) return;
        std::vector<std::uint64_t> handles;
        handles.reserve(previewWindows.size());
        for (const auto& window : previewWindows) handles.push_back(window.handle);
        dock_native::lens_gallery_open(galleryState.get(),index,Span(handles));
        PaintPreview(true);
    }
    void PaintPreview(bool opening = false, bool highlightOnly = false) {
        const auto previewIndex = PreviewStatus().index;
        if (previewIndex >= items.size() || previewWindows.empty()) { HidePreview(); return; }
        MONITORINFO info{sizeof(info)};
        if (!GetMonitorInfoW(MonitorFromWindow(icons, MONITOR_DEFAULTTOPRIMARY), &info)) { HidePreview(); return; }
        if (look.monitor) info.rcWork = look.monitor->work;
        const float unit = static_cast<float>(monitorDpi) / 96;
        const float size = IconSize * actors[previewIndex].motion.scale.value;
        const auto anchorRect = ScreenRect(Physical({barLeft + Visual(previewIndex), std::min(Headroom, Bottom(previewIndex) - size),
                                                      size, std::max(rest.Height(), size)}));
        auto work = info.rcWork;
        const int margin = MulDiv(8, static_cast<int>(monitorDpi), 96);
        InflateRect(&work, -margin, -margin);
        if (IsRectEmpty(&work)) { HidePreview(); return; }
        const auto space = SpaceInsideDock(work, anchorRect, look.edge, margin);
        const float availableWidth = (space.right - space.left) / unit, availableHeight = (space.bottom - space.top) / unit;
        if (availableWidth<64 || availableHeight<72) { HidePreview(); return; }
        const auto& item = items[previewIndex];
        const bool closable = ports.closeOne && item.kind != dock::Kind::Lume;
        const auto scene=dock_native::lens_gallery_scene(galleryState.get(),availableWidth,availableHeight,unit,closable,highlightOnly);
        const auto& gallery=scene.layout;
        const auto pages=gallery.pages,begin=gallery.begin,count=gallery.count;
        if (!previewCanvas->Begin(gallery.width,gallery.height,monitorDpi)) { HidePreview(); return; }
        auto galleryTitle = OrganizerWide(items[previewIndex].name) + L" · " + std::to_wstring(previewWindows.size()) + L" 个窗口";
        if (pages > 1) galleryTitle += L"  (" + std::to_wstring(gallery.page + 1) + L"/" + std::to_wstring(pages) + L"，滚轮切换)";
        if (!highlightOnly) SetWindowTextW(preview, galleryTitle.c_str());
        const auto pixels = [unit](WidgetRect r) {
            return RECT{static_cast<LONG>(std::lround(r.x * unit)), static_cast<LONG>(std::lround(r.y * unit)),
                static_cast<LONG>(std::lround((r.x + r.width) * unit)), static_cast<LONG>(std::lround((r.y + r.height) * unit))};
        };
        // Hover changes only the button ink. Keep both the popup anchor and live DWM registrations.
        if (scene.rebuild) {
            ReleasePreviewCards();
            previewCards.resize(count);
        }
        const auto appIcon = Icon(item);
        for (std::size_t n = 0; n < count; ++n) {
            const auto& window = previewWindows[begin + n];
            const auto source = reinterpret_cast<HWND>(window.handle);
            auto& entry=previewCards[n];
            entry.window=window.handle;
            dock_native::Paint target(*previewCanvas);
            target.images[0]=appIcon;
            const auto card=dock_native::lens_dock_card(&target.sink,&gallery,n,!!appIcon,closable,scene.highlights[n]);
            const auto& captionText=card.caption;
            if (captionText.width > 0) {
                constexpr auto weight = WidgetTextWeight::Normal;
                if (!highlightOnly || entry.caption.empty()) {
                    wchar_t title[512]{};
                    const int titleLength = GetWindowTextW(source, title, static_cast<int>(std::size(title)));
                    auto titleText = titleLength > 0 ? std::wstring(title, titleLength) : OrganizerWide(window.title);
                    if (titleText.empty()) titleText = L"点击打开窗口";
                    entry.caption = FitWeightedText(*previewCanvas, std::move(titleText), captionText.width, 14, weight);
                }
            }
            const auto snapshot = entry.thumbnail ? nullptr : Snapshot(window.handle, window.executable);
            SIZE sourceSize{};
            if (snapshot) sourceSize = {static_cast<LONG>(snapshot->width), static_cast<LONG>(snapshot->height)};
            else if (entry.thumbnail || SUCCEEDED(DwmRegisterThumbnail(preview, source, &entry.thumbnail))) {
                if (FAILED(DwmQueryThumbnailSourceSize(entry.thumbnail, &sourceSize)) || sourceSize.cx <= 0 || sourceSize.cy <= 0) {
                    DwmUnregisterThumbnail(entry.thumbnail);
                    entry.thumbnail = nullptr;
                    sourceSize = {};
                }
            }
            target.images[1]=snapshot;
            const auto image=dock_native::lens_dock_card_image(&target.sink,&card,dock_native::WideText(entry.caption),
                                                                sourceSize.cx,sourceSize.cy);
            entry.imageRect = pixels(image);
        }
        if (!previewCanvas->Finish(previewSurface)) { HidePreview(); return; }
        const LONG w = static_cast<LONG>(previewSurface.Width()), h = static_cast<LONG>(previewSurface.Height());
        if (!highlightOnly) previewOrigin = DockPopupOrigin(space, anchorRect, look.edge, w, h);
        if (opening) {
            window_layer::SetFullscreenBypass(preview, desktopLayer.FullscreenBypass());
        }
        PresentPreviewFrame(opening);
        if (PreviewStatus().index == None) return;
        if (opening) {
            const bool summoned = desktopLayer.Summoned();
            SetWindowPos(preview, summoned ? HWND_TOPMOST : HWND_NOTOPMOST, 0, 0, 0, 0,
                         SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW);
        }
        if (opening || PreviewStatus().busy) Animate();
    }
    void PresentPreviewFrame(bool opening = false) {
        const auto state=dock_native::lens_gallery_frame(galleryState.get(),AnimationSeconds(),monitorDpi,look.edge,reducedMotion,opening);
        if (PreviewStatus().fading && state.done) { FinishPreview(); return; }
        const BYTE opacity=state.opacity;
        const POINT position{previewOrigin.x+state.dx,previewOrigin.y+state.dy};
        const SIZE size{static_cast<LONG>(previewSurface.Width()), static_cast<LONG>(previewSurface.Height())};
        if (!previewSurface.Compose(preview, position, size, {}, opacity)) {
            if (PreviewStatus().fading) FinishPreview(); else HidePreview();
            return;
        }
        for (const auto& card : previewCards) {
            if (!card.thumbnail) continue;
            DWM_THUMBNAIL_PROPERTIES properties{};
            properties.dwFlags = DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY;
            properties.rcDestination = card.imageRect;
            properties.fVisible = TRUE;
            properties.opacity = opacity;
            DwmUpdateThumbnailProperties(card.thumbnail, &properties);
        }
    }
    // Where a minimized window is drawn (icon-layer DIPs): its shape fitted
    // into the icon's square, standing on the icon baseline.
    WidgetRect WindowBox(std::size_t i, SIZE source) {
        const float size = IconSize * actors[i].motion.scale.value;
        const float left = barLeft + Visual(i), bottom = Bottom(i) - actors[i].motion.lift.value;
        return Physical(dock_native::lens_dock_window_box(left,bottom,size,source.cx,source.cy,Vertical()));
    }
    std::shared_ptr<const WidgetBitmap> BarSnapshot(const dock::Item& item) {
        if (item.kind == dock::Kind::Running && !IsIconic(reinterpret_cast<HWND>(item.window))) return nullptr;
        return Snapshot(item.window, item.path);
    }
    void UpdateThumbnails(POINT barOrigin) {
        std::map<std::uint64_t, bool> live;
        const bool show = !desktopLayer.Covered();
        for (const auto i : order) {
            const auto& item = items[i];
            if (!item.window || i == dragged) continue;
            const auto source = reinterpret_cast<HWND>(item.window);
            if (!IsWindow(source)) continue;
            live[item.window] = true;
            auto& t = thumbnails[item.window];
            if (!t.handle) {
                if (FAILED(DwmRegisterThumbnail(bar, source, &t.handle))) { t.handle = nullptr; continue; }
                DwmQueryThumbnailSourceSize(t.handle, &t.source);
            }
            const bool cover = item.kind == dock::Kind::Window && ports.cover && ports.cover(item);
            // A snapshot from just before minimizing replaces DWM's image (grey for some apps).
            const auto snapshot = BarSnapshot(item);
            const auto box = WindowBox(i, snapshot ? SIZE{static_cast<LONG>(snapshot->width), static_cast<LONG>(snapshot->height)} : t.source);
            const LONG dx = overlayOrigin.x - barOrigin.x, dy = overlayOrigin.y - barOrigin.y;
            const RECT shown{static_cast<LONG>(std::lround(Px(box.x))) + dx, static_cast<LONG>(std::lround(Px(box.y))) + dy,
                             static_cast<LONG>(std::lround(Px(box.x + box.width))) + dx,
                             static_cast<LONG>(std::lround(Px(box.y + box.height))) + dy};
            const bool visibleNow = show && !cover && !snapshot && shown.right > shown.left + 1 && shown.bottom > shown.top + 1;
            if (visibleNow == t.visible && EqualRect(&shown, &t.shown)) continue;
            DWM_THUMBNAIL_PROPERTIES p{};
            p.dwFlags = DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | DWM_TNP_SOURCECLIENTAREAONLY;
            p.rcDestination = shown;
            p.fVisible = visibleNow;
            p.opacity = 255;
            p.fSourceClientAreaOnly = FALSE;
            if (SUCCEEDED(DwmUpdateThumbnailProperties(t.handle, &p))) { t.shown = shown; t.visible = visibleNow; }
        }
        for (auto it = thumbnails.begin(); it != thumbnails.end();) {
            if (live.count(it->first)) { ++it; continue; }
            if (it->second.handle) DwmUnregisterThumbnail(it->second.handle);
            it = thumbnails.erase(it);
        }
    }
    // Snapshots published by the minimize animation, re-read when their serial changes.
    struct CachedSnapshot {
        LONG serial = -1;
        std::shared_ptr<const WidgetBitmap> image;
        ULONGLONG checked = 0;
        std::string programKey;
    };
    std::map<std::uint64_t, CachedSnapshot> snapshots;
    void PruneSnapshots() {
        if (snapshots.empty()) return;
        std::set<std::uint64_t> windows;
        std::set<std::string> programs;
        for (const auto& item : items) {
            if (item.kind == dock::Kind::Window) windows.insert(item.window);
            else if (item.kind == dock::Kind::Running || item.kind == dock::Kind::Pinned) {
                programs.insert(dock_sources::PathKey(item.target.empty() ? item.path : item.target));
                if (!item.runningProgram.empty()) programs.insert(dock_sources::PathKey(item.runningProgram));
            }
        }
        // Keep a live minimized window's last image: DWM may no longer have
        // usable pixels for it. Historical windows and removed programs do
        // not need that protection, and must not accumulate for a Dock session.
        for (auto it = snapshots.begin(); it != snapshots.end();) {
            if (!IsWindow(reinterpret_cast<HWND>(it->first)) ||
                (!windows.count(it->first) && !programs.count(it->second.programKey)))
                it = snapshots.erase(it);
            else ++it;
        }
    }
    std::shared_ptr<const WidgetBitmap> Snapshot(std::uint64_t window, const std::string& program) {
        if (!window || !IsWindow(reinterpret_cast<HWND>(window))) {
            snapshots.erase(window);
            return nullptr;
        }
        const auto programKey = dock_sources::PathKey(program);
        auto& cached = snapshots[window];
        if (cached.programKey != programKey) {
            cached = {};
            cached.programKey = programKey;
        }
        const auto now = GetTickCount64();
        if (cached.checked && now - cached.checked < 250) return cached.image;
        cached.checked = now;
        HANDLE mapping = OpenFileMappingW(FILE_MAP_READ, FALSE, dock_slots::SnapshotName(window).c_str());
        if (!mapping) { cached.serial = -1; cached.image.reset(); return nullptr; }
        const auto* view = static_cast<const unsigned char*>(MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, dock_slots::SnapshotBytes));
        if (view) {
            const auto& header = *reinterpret_cast<const dock_slots::SnapshotHeader*>(view);
            const LONG serial = header.serial;
            const LONG w = header.width, h = header.height;
            if (!(serial & 1) && serial != cached.serial && w > 0 && h > 0 && w <= dock_slots::SnapshotSide && h <= dock_slots::SnapshotSide) {
                auto image = std::make_shared<WidgetBitmap>();
                image->width = static_cast<unsigned>(w);
                image->height = static_cast<unsigned>(h);
                image->pixels.resize(static_cast<std::size_t>(w) * h);
                std::memcpy(image->pixels.data(), view + sizeof(dock_slots::SnapshotHeader), image->pixels.size() * 4);
                MemoryBarrier();
                if (header.serial == serial) { cached.serial = serial; cached.image = std::move(image); }
            }
            UnmapViewOfFile(view);
        }
        CloseHandle(mapping);
        return cached.image;
    }
    void ReleaseThumbnails() {
        snapshots.clear();
        for (auto& [window, t] : thumbnails)
            if (t.handle) DwmUnregisterThumbnail(t.handle);
        thumbnails.clear();
    }
    bool EnsureGhost() {
        if (ghost) return true;
        if (!Register(GhostClass)) return false;
        ghost = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOPMOST,
                                GhostClass, L"Lens Dock", WS_POPUP, 0, 0, 1, 1, nullptr, nullptr, instance, this);
        if (!ghost) return false;
        window_layer::Register(ghost,window_layer::Kind::Popup,icons);
        ghostCanvas = std::make_unique<WidgetCanvas>();
        return true;
    }
    // The dragged icon under the pointer, with "移除" above it once releasing
    // would take it off the Dock.
    void PaintGhost() {
        if (dragged >= items.size() || !EnsureGhost()) return;
        const auto& item = items[dragged];
        const auto frame=dock_native::lens_dock_drag_ghost({dragX,dragY,grabOffset,grabOffsetY},look.edge,SurfaceDepth());
        if (frame.canvas.width<=0 || !ghostCanvas->Begin(frame.canvas.width,frame.canvas.height,dpi)) return;
        dock_native::Paint target(*ghostCanvas);
        target.images[0]=Icon(item);
        std::wstring label;
        if (organizerDrop||removing) {
            label=organizerDrop?L"添加到收纳":item.kind==dock::Kind::Running?L"关闭窗口":L"移除图标";
            SetWindowTextW(ghost,label.c_str());
        }
        dock_native::lens_dock_ghost(&target.sink,frame.icon,dock_native::WideText(label),removing,false,false);
        if (!ghostCanvas->Finish(ghostSurface)) return;
        const POINT origin{overlayOrigin.x+std::lround(Px(frame.canvas.x)),overlayOrigin.y+std::lround(Px(frame.canvas.y))};
        if (ghostSurface.PresentCurrent(ghost, &origin) && !IsWindowVisible(ghost))
            ShowWindow(ghost, SW_SHOWNOACTIVATE);
    }
    void HideGhost() {
        if (ghost) ShowWindow(ghost, SW_HIDE);
        if (ghostCanvas) ghostCanvas->ReleaseSurface();
        ghostSurface.Release();
    }
    // The mirrored portion is cached for the current ratio.
    std::shared_ptr<const WidgetBitmap> Mirror(const std::shared_ptr<const WidgetBitmap>& source) {
        const auto found = mirrors.find(source.get());
        if (found != mirrors.end()) return found->second.second;
        auto result=std::make_shared<const WidgetBitmap>(MakeDockReflection(*source, look.reflectionRatio, look.edge));
        mirrors[source.get()] = {source, result};
        return result;
    }
    // The drag targets include padding and gaps. Context and close actions
    // must only match the icon actually painted under the pointer.
    std::size_t IconHit(POINT screen) {
        for (const auto index : order) {
            if (items[index].kind == dock::Kind::Separator) continue;
            const auto bounds = ScreenRect(IconRect(index));
            if (PtInRect(&bounds, screen)) return index;
        }
        return None;
    }
    // Animated hit test in icon-layer coordinates.
    std::size_t HitAt(float x, float y) {
        return dock_native::lens_dock_hit_animated(Span(layout.tiles),Span(layout.slots),Span(order),
            Span(actors),x-barLeft,y,barWidth,Spacing(),layout.stacked);
    }
    dock_native::Pointer Project(POINT client) const {
        return dock_native::lens_dock_pointer(client,{{},overlayWidth,dpi},look.edge,SurfaceDepth());
    }
    dock_native::Pointer Project(LPARAM position) const {
        return Project({GET_X_LPARAM(position),GET_Y_LPARAM(position)});
    }
    void TrackLeave() const {
        TRACKMOUSEEVENT track{sizeof(TRACKMOUSEEVENT),TME_LEAVE,icons,0};
        TrackMouseEvent(&track);
    }
    void Pointer(float x, float y) {
        hovering = dock_native::lens_dock_hovering(x,y,{barLeft,Headroom,barWidth,rest.Height()},dragged != None,hover != None);
        pointerX = x;
        pointerY = y;
        const auto previous = hover;
        hover = hovering ? HitAt(x, y) : None;
        SyncPreview();
        Animate(hover != None && hover != previous && dragged == None && gapSlot == None);
    }
    void RefreshPointer(bool sameSurface = false) {
        if (!icons || !visible) return;
        POINT cursor{};
        if (GetCursorPos(&cursor)) {
            const auto point=dock_native::lens_dock_pointer(
                cursor,{overlayOrigin,overlayWidth,dpi},look.edge,SurfaceDepth());
            if (point.inside) {
                Pointer(point.x,point.y);
                TrackLeave();
                return;
            }
        }
        // Preserve the tracked move across material-only repaints until its
        // leave notification. Never reuse logical coordinates after a move.
        if (sameSurface) Pointer(pointerX,pointerY);
        else Leave();
    }
    void Leave() { hovering = false; hover = None; SyncPreview(); Animate(); }
    // Pinned insertion slot for a point in icon-layer DIPs, against the rest
    // layout centred where the bar is now. Animated positions are not used: they
    // still carry hover magnification when a drag starts and skew the slot.
    std::size_t SlotAt(float x, std::size_t skip) const {
        const float restLeft = barLeft + (barWidth - rest.width) / 2;
        return rest.DropSlot(x - restLeft, skip);
    }
    std::size_t TargetAt(float x, std::size_t skip) const {
        return dock_native::lens_dock_target(Span(layout.tiles),Span(layout.slots),Span(order),skip,pinningRunning,barLeft,x);
    }
    dock_native::Placement PersistenceTarget(std::size_t skip,std::size_t insertion) const {
        return dock_native::lens_dock_place(Span(layout.tiles),Span(order),skip,insertion,pinningRunning);
    }
    // Centre of the dragged icon as drawn.
    float DraggedCentre() const {
        const float scale=actors[dragged].motion.scale.value;
        return dragX - grabOffset * scale + IconSize * scale / 2;
    }
    void BeginDrag() {
        dragged = pressed;
        pinningRunning = false;
        const auto start=Project(pressPoint);
        const auto grip=dock_native::lens_dock_grab(&actors[dragged],layout.slots[dragged],barLeft,
            start.x,start.y);
        grabOffset=grip.grabX;
        grabOffsetY=grip.grabY;
        removing = false;
        organizerDrop = nullptr;
        dropSlot = TargetAt(DraggedCentre(), dragged);
        Reorder(DisplayOrder());
        Animate();
    }
    void Drag(float x, float y) {
        dragX = x;
        dragY = y;
        const auto& item = items[dragged];
        const auto pointer = ScreenRect(Physical({x, y, 0, 0}));
        organizerDrop = dock_native::lens_dock_shelf(item.kind,!item.path.empty())
            ? OrganizerDropTarget::ShelfAt({pointer.left, pointer.top}) : nullptr;
        // Shortcuts leave the Dock; running items request their windows to close.
        const bool nextRemoving = dock_native::lens_dock_removing(item.kind,{barLeft,Headroom,barWidth,rest.Height()},x,y,organizerDrop != nullptr);
        if (nextRemoving != removing) {
            removing = nextRemoving;
            if (!removing) {
                dropSlot = TargetAt(DraggedCentre(), dragged);
                Reorder(DisplayOrder());
            }
        }
        if (organizerDrop || removing) { collectTarget = discardTarget = None; Animate(); return; }
        const auto hit = HitAt(x, y);
        const auto destination = dock_native::lens_dock_destination(item.kind,
            hit == None ? -1 : static_cast<int>(items[hit].kind),hit != None && hit != dragged && AcceptsDrop(hit));
        collectTarget = destination == dock_native::Target::Collect ? hit : None;
        if (collectTarget != None) { discardTarget = None; Animate(); return; }
        const auto previousDiscardTarget = discardTarget;
        discardTarget = destination == dock_native::Target::Discard ? hit : None;
        if (discardTarget != previousDiscardTarget) RequestPaint();
        if (destination != dock_native::Target::Move) { Animate(); return; }
        const bool wasPinning = pinningRunning;
        if (item.kind == dock::Kind::Running) {
            pinningRunning = dock_native::lens_dock_pinning(Span(rest.tiles),Span(rest.slots),rest.stacked,
                barLeft + (barWidth - rest.width) / 2,x,y);
        }
        const auto target = TargetAt(DraggedCentre(), dragged);
        if (wasPinning != pinningRunning || target != dropSlot) {
            dropSlot = target;
            Reorder(DisplayOrder());
        }
        Animate();
    }
    void EndDrag(bool commit) {
        const auto from = dragged;
        if (from == None) return;
        const auto group = collectTarget < items.size() ? items[collectTarget].path : std::string{};
        const auto sourcePath = items[from].path;
        const bool removed = removing && Removable(items[from]);
        const bool onBin = discardTarget < items.size();
        const auto bin = onBin && commit ? items[discardTarget] : dock::Item{};
        const auto discarded = items[from];
        RecycleVisual visual;
        if (onBin && commit && ports.recycleItem && pendingRecycle.target.empty()) {
            const auto span=ScreenRect(dock_native::lens_dock_drag_ghost(
                {dragX,dragY,grabOffset,grabOffsetY},look.edge,SurfaceDepth()).target);
            visual = {bin.path, {(span.left + span.right) / 2, (span.top + span.bottom) / 2}, Icon(discarded)};
        }
        const auto committedOrder = DisplayOrder();
        collectTarget = None;
        discardTarget = None;
        organizerDrop = nullptr;
        removing = false;
        HideGhost();
        const auto target = PersistenceTarget(from, dropSlot);
        const bool changed = dock_native::lens_dock_changed(Span(layout.tiles),from,target,pinningRunning);
        dock_native::lens_dock_land(&actors[from],{dragX,dragY,grabOffset,grabOffsetY},
            barLeft,layout.slots[from],rest.slots[from],removed);
        const dock_native::BarDrop input{discarded.kind,commit,onBin,removed,!group.empty(),pinningRunning,
            changed,!!ports.recycleItem,!!ports.discard,!!ports.collect,!!ports.place};
        const auto release=dock_native::lens_dock_commit(&input);
        using dock_native::Destination;
        if (release.runningOrder) {
            runningOrder.clear();
            for (const auto index : committedOrder)
                if (index < items.size() && items[index].kind == dock::Kind::Running)
                    runningOrder.push_back(Key(items[index]));
        }
        dragged = None;
        Reorder(release.commitOrder ? committedOrder : RestOrder());
        pinningRunning = false;
        Animate();
        if (release.action==Destination::Recycle) {
            if (hasPending) Show(std::move(pending), pendingLook);
            if (!visual.target.empty()) {
                pendingRecycle = std::move(visual);
                if (!ports.recycleItem(discarded, bin)) CompleteRecycle(bin.path, false);
            }
            return;
        }
        if (release.action==Destination::Discard) {
            if (hasPending) Show(std::move(pending), pendingLook);
            ports.discard(discarded);
            return;
        }
        if (release.action==Destination::Collect) {
            if (!ports.collect(sourcePath, group) && hasPending) Show(std::move(pending), pendingLook);
        }
        else if (release.action==Destination::Place)
            ports.place(from, target.pinnedSlot, target.lumePosition);
        if (hasPending) Show(std::move(pending), pendingLook);
    }
    void DragOver(const OrganizerDropFeedback& feedback) {
        if (!visible) return;
        if (feedback.phase == OrganizerDropFeedback::Phase::Leave || !feedback.supported) {
            gapSlot = None;
            dropCollection.clear();
            RecycleHover({});
            Animate();
            return;
        }
        const auto point=Project(feedback.point);
        const auto hit=HitAt(point.x,point.y);
        const auto dest=dock_native::lens_dock_external(hit==None?-1:static_cast<int>(items[hit].kind),
            !feedback.hasShellLocations&&AcceptsDrop(hit),feedback.hasShellLocations);
        dropCollection = dest!=dock_native::External::Pin ? items[hit].path : std::string{};
        RecycleHover(dest==dock_native::External::Recycle ? items[hit].path : std::string{});
        if (!dropCollection.empty()) {
            gapSlot = hover = None;
            hovering = false;
            HidePreview();
            Animate();
            return;
        }
        const auto slot = SlotAt(point.x, None);
        gapSlot = slot;
        if (slot != lastGapSlot) {
            const bool had=actors.size()==layout.slots.size();
            if (had) dock_native::lens_dock_rebase(actors.data(),Span(layout.slots),barLeft,true);
            lastGapSlot=slot;
            Layout();
            if (had) dock_native::lens_dock_rebase(actors.data(),Span(layout.slots),barLeft,false);
        }
        hovering = false;
        hover = None;
        Animate();
    }
    bool AcceptsDrop(std::size_t index) const {
        return index < items.size() && items[index].kind == dock::Kind::Pinned && ports.acceptsDrop && ports.acceptsDrop(items[index]);
    }
    bool DropPaths(const std::vector<std::string>& paths, POINT point) {
        const auto position=Project(point);
        const auto hit=HitAt(position.x,position.y);
        // A shell item is a location to pin, including when it lands over
        // the Recycle Bin. Keep its shared shortcut out of file operations.
        const bool accepts=AcceptsDrop(hit);
        const auto dest=dock_native::lens_dock_external(hit==None?-1:static_cast<int>(items[hit].kind),accepts,
            accepts&&std::any_of(paths.begin(),paths.end(),IsManagedShellLocationShortcut));
        if (dest==dock_native::External::Recycle) {
            const auto target = items[hit];  // The port may refresh items.
            dropCollection.clear(); RecycleHover({}); gapSlot = None; dynamics.gap = {0, 0}; Animate();
            if (paths.empty() || !ports.dropOnto || !pendingRecycle.target.empty()) return false;
            POINT release = point;
            if (!ClientToScreen(icons, &release)) {
                release = {overlayOrigin.x + point.x, overlayOrigin.y + point.y};
            }
            pendingRecycle = {target.path, release, paths.size() == 1 ? Icon({dock::Kind::Pinned, paths.front(), {}}) : nullptr,
                              paths.size() > 1};
            if (ports.dropOnto(paths, target)) return true;
            CompleteRecycle(target.path, false);
            return false;
        }
        const auto group = dest==dock_native::External::Group ? items[hit].path : std::string{};
        dropCollection.clear();
        RecycleHover({});
        const auto slot = SlotAt(position.x, None);
        gapSlot = None;
        // The new icons take the open gap's place, so it closes at once.
        dynamics.gap = {0, 0};
        Animate();
        if (!group.empty()) return ports.dropCollection && ports.dropCollection(paths, group);
        return ports.drop && ports.drop(paths, slot);
    }
    void Stop() {
        visible = false;
        paintPending=false;
        desktopLayer.Stop();
        renderParked=false;hasPending=false;pending.clear();
        dragged = pressed = middlePressed = hover = gapSlot = None;
        collectTarget = discardTarget = None; dropCollection.clear();
        recycleHover.clear();
        pendingRecycle = recycling = {};
        removing = false;
        ReleaseThumbnails();
        ReleaseSlots();
        HidePreview();
        if (preview) { auto old = preview; preview = nullptr; DestroyWindow(old); }
        if (ghost) { auto old = ghost; ghost = nullptr; DestroyWindow(old); }
        ghostSurface.Release();
        ghostCanvas.reset();
        mirrors.clear();
        clock.Pause();
        if (icons) RemovePropW(icons, lume::window_ids::FileDropProp);
        dropTarget.Detach();
        material.Detach();
        iconSurface.Release();
        barSurface.Release();
        if (icons) { auto old = icons; icons = nullptr; DestroyWindow(old); }
        if (bar) {
            auto old = bar;
            bar = nullptr;
            RemovePropW(old, lume::window_ids::DockHorizontalStageProp);
            RemovePropW(old, lume::window_ids::DockVerticalStageProp);
            DestroyWindow(old);
        }
        iconCanvas.reset();
        iconBitmap = {};
        actors.clear(); keys.clear(); dynamics={};
        layout = {}; rest = {};
        order.clear();
    }
    bool PreviewInput(dock_native::PreviewEvent event,POINT point,WPARAM buttons) {
        using Event=dock_native::PreviewEvent;
        using Result=dock_native::ResultKind;
        const bool middle=event==Event::MiddleDown || event==Event::MiddleUp;
        const bool enabled=middle && ports.canCloseOne && ports.canCloseOne();
        // ReleaseCapture can synchronously send WM_CAPTURECHANGED. Do it before recording a new press.
        if (event==Event::LeftDown || event==Event::MiddleDown || event==Event::Next || event==Event::Previous)
            ReleasePreviewCapture();
        const auto result=dock_native::lens_gallery_input(galleryState.get(),event,point.x,point.y,
            static_cast<unsigned>(buttons),enabled,AnimationSeconds());
        if (result.release) ReleasePreviewCapture();
        if (result.animate) Animate(true);
        if (result.leaveDelay) SetTimer(icons, PreviewLeaveTimer, result.leaveDelay, nullptr);
        switch(result.action) {
        case Result::Capture: SetCapture(preview); break;
        case Result::Close: ClosePreviewWindow(result.window); break;
        case Result::Focus:
            HidePreview();
            if (ports.focusWindow) ports.focusWindow(result.window);
            else dock_sources::FocusWindow(result.window);
            break;
        case Result::Page: PaintPreview(); break;
        default: break;
        }
        return result.handled;
    }
    static LRESULT CALLBACK Procedure(HWND hwnd, UINT message, WPARAM w, LPARAM l) {
        auto* self = reinterpret_cast<Impl*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
        if (message == WM_NCCREATE) {
            self = static_cast<Impl*>(reinterpret_cast<CREATESTRUCTW*>(l)->lpCreateParams);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(self));
        }
        if (!self) return DefWindowProcW(hwnd, message, w, l);
        if (message == WM_NCDESTROY) { ForgetAcrylicWindow(hwnd); SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0); return DefWindowProcW(hwnd, message, w, l); }
        if (message == WM_MOUSEACTIVATE) {
            // A click on the Dock moves on from a widget lifted over an application.
            if (hwnd == self->icons) desktop_level::Deselect();
            return MA_NOACTIVATE;
        }
        if (message == WM_WINDOWPOSCHANGING && (hwnd == self->icons || hwnd == self->bar))
            desktop_level::Changing(l);
        if (message == WM_ERASEBKGND) return 1;
        if (message == WM_PAINT) { PAINTSTRUCT paint{}; BeginPaint(hwnd, &paint); EndPaint(hwnd, &paint); return 0; }
        if (message == widget_corner::Message()) {
            if (hwnd == self->icons && self->visible) self->Paint();
            return 0;
        }
        if (message == desktop_level::Message() || message == window_layer::ContentVisibilityMessage()) {
            if (self->visible) self->RestackVisible();
            return 0;
        }
        if (hwnd == self->preview) {
            if (self->PreviewStatus().fading) return message == WM_NCHITTEST ? HTTRANSPARENT : DefWindowProcW(hwnd, message, w, l);
            const POINT point{GET_X_LPARAM(l), GET_Y_LPARAM(l)};
            using Event=dock_native::PreviewEvent;
            switch (message) {
            case WM_MOUSEMOVE: {
                KillTimer(self->icons, PreviewLeaveTimer);
                self->PreviewInput(Event::Move,point,w);
                TRACKMOUSEEVENT track{sizeof(track), TME_LEAVE, hwnd, 0};
                TrackMouseEvent(&track);
                return 0;
            }
            case WM_MOUSELEAVE:
                self->PreviewInput(Event::Leave,{},0);
                return 0;
            case WM_LBUTTONDOWN: self->PreviewInput(Event::LeftDown,point,w); return 0;
            case WM_RBUTTONDOWN:
            case WM_CANCELMODE:
            case WM_CAPTURECHANGED:
                self->PreviewInput(Event::Cancel,{},0);
                break;
            case WM_MBUTTONDOWN:
                if (!self->PreviewInput(Event::MiddleDown,point,w)) return DefWindowProcW(hwnd,message,w,l);
                return 0;
            case WM_MBUTTONUP: self->PreviewInput(Event::MiddleUp,point,w); return 0;
            case WM_LBUTTONUP: self->PreviewInput(Event::LeftUp,point,w); return 0;
            case WM_MOUSEWHEEL:
                self->PreviewInput(GET_WHEEL_DELTA_WPARAM(w)<0 ? Event::Next : Event::Previous,point,w);
                return 0;
            }
            return DefWindowProcW(hwnd, message, w, l);
        }
        if (hwnd != self->icons) return DefWindowProcW(hwnd, message, w, l);
        if (self->Paused() && message>=WM_MOUSEFIRST && message<=WM_MOUSELAST) {
            if (window_layer::Suppressed(hwnd) || self->desktopLayer.Covered()) return 0;
            // Keep a softly parked Dock usable. Only an explicit pointer
            // gesture can flush a stale inventory. Never reinterpret the
            // press as a click on a different program after a reorder.
            if (self->hasPending && self->dragged==None) {
                const auto before=self->Project(l);
                const auto old=self->HitAt(before.x,before.y);
                const auto key=old<self->keys.size()?self->keys[old]:std::string{};
                const auto nextLook=self->pendingLook;
                if(!self->Show(std::move(self->pending),nextLook,true))return 0;
                if(GetCapture()==hwnd)ReleaseCapture();
                if(message==WM_LBUTTONUP || message==WM_MBUTTONUP)return 0;
                const auto after=self->Project(l);
                const auto hit=self->HitAt(after.x,after.y);
                if(key.empty() || hit>=self->keys.size() || self->keys[hit]!=key)return 0;
            }
            if (message==WM_MOUSEMOVE && !(w & (MK_LBUTTON|MK_RBUTTON|MK_MBUTTON))) return 0;
        }
        if (message == DockDesktopLayer::Message || (message == WM_TIMER && w == DockDesktopLayer::FallbackTimer)) {
            if (self->desktopLayer.Consumed(w,message==WM_TIMER) && self->visible) self->RestackVisible();
            return 0;
        }
        switch (message) {
        case WM_TIMER:
            if (w == PreviewTimer) {
                KillTimer(hwnd, PreviewTimer);
                const auto index = dock_native::lens_gallery_timeout(self->galleryState.get(),self->hover,
                    self->hovering && self->dragged == None && self->visible);
                if (index < self->items.size()) self->ShowPreview(index);
                return 0;
            }
            if (w == PreviewLeaveTimer) {
                KillTimer(hwnd, PreviewLeaveTimer);
                POINT cursor{};
                const bool inside=GetCursorPos(&cursor) && self->ContainsPreviewPoint(cursor);
                if (dock_native::lens_gallery_leave_timeout(self->galleryState.get(),inside)) self->HidePreview(true);
                return 0;
            }
            break;
        case WM_CANCELMODE:
            if (std::exchange(self->middlePressed, None) != None && GetCapture() == hwnd) ReleaseCapture();
            if(self->dragged!=None)self->EndDrag(false);
            self->HidePreview();self->HideGhost();self->hovering=false;self->hover=None;
            self->dynamics.labelIndex=None;
            self->dynamics.label={};
            self->pressed=None;
            for (auto& actor:self->actors) actor.motion.press={};
            self->dropCollection.clear(); self->gapSlot=None; self->RecycleHover({});
            self->RequestPaint();
            self->Animate();
            return 0;
        case FrameMessage: {
            if (!w && !self->clock.Consumed(l)) return 0;  // Immediate hover frames do not own the clock latch.
            if (!self->visible || self->Paused() || self->desktopLayer.Covered()) { self->clock.Pause(); return 0; }
            // The bitmap path does a software draw, readback and layered-window
            // update. On high-refresh displays, skip surplus vblanks.
            if (AnimationSeconds() - self->lastFrame < MinFrameInterval) return 0;
            const auto previousFrame = self->lastFrame;
            const bool moving = self->Step();
            self->Paint();
            // An open drop gap only needs frames while it springs; DragHover
            // restarts the clock when the slot changes. Keeping it running
            // repainted the whole Dock at the display rate for as long as a
            // launchpad item hovered, on the thread that also moves that item.
            // Pointer messages restart the clock when a dragged icon moves.
            // Holding it still needs no software bitmap or vblank polling.
            const auto redraw=dock_native::lens_gallery_tick(self->galleryState.get(),
                static_cast<float>(self->lastFrame - previousFrame),self->reducedMotion);
            if (redraw==dock_native::Redraw::Paint) self->PaintPreview(false,true);
            else if (redraw==dock_native::Redraw::Present) self->PresentPreviewFrame();
            if (!moving && !self->PreviewStatus().busy) self->clock.Pause();
            return 0;
        }
        case PaintMessage:self->paintPending=false;if(self->visible)self->Paint();return 0;
        case WM_MOUSEMOVE: {
            const auto location=self->Project(l);
            if (self->pressed != None && Movable(self->items[self->pressed]) && (w & MK_LBUTTON)) {
                const POINT point{GET_X_LPARAM(l), GET_Y_LPARAM(l)};
                if (self->dragged == None && (std::abs(point.x - self->pressPoint.x) > self->Px(DragThreshold) ||
                                              std::abs(point.y - self->pressPoint.y) > self->Px(DragThreshold))) {
                    self->dragX = location.x;
                    self->dragY = location.y;
                    self->BeginDrag();
                }
                if (self->dragged != None) self->Drag(location.x, location.y);
            }
            self->Pointer(location.x,location.y);
            self->TrackLeave();
            return 0;
        }
        case WM_MOUSELEAVE:
            if (self->dragged == None) self->Leave();
            return 0;
        case WM_MBUTTONDOWN: {
            if (!self->ports.canCloseOne || !self->ports.canCloseOne()) return 0;
            if ((w & (MK_LBUTTON | MK_RBUTTON)) || self->dragged != None ||
                self->pressed != None || !self->ports.closeOne) return 0;
            POINT point{GET_X_LPARAM(l), GET_Y_LPARAM(l)};
            if (!ClientToScreen(hwnd, &point)) return 0;
            const auto hit = self->IconHit(point);
            if (hit == None) return 0;
            const auto& item = self->items[hit];
            if (item.kind != dock::Kind::Running && item.kind != dock::Kind::Window &&
                !(item.kind == dock::Kind::Pinned && item.running)) return 0;
            self->HidePreview();
            self->middlePressed = hit;
            SetCapture(hwnd);
            return 0;
        }
        case WM_MBUTTONUP: {
            const auto hit = std::exchange(self->middlePressed, None);
            if (GetCapture() == hwnd && self->pressed == None && self->dragged == None) ReleaseCapture();
            POINT point{GET_X_LPARAM(l), GET_Y_LPARAM(l)};
            if (!self->visible || (w & (MK_LBUTTON | MK_RBUTTON)) || hit >= self->items.size() ||
                !self->ports.canCloseOne || !self->ports.canCloseOne() || !ClientToScreen(hwnd, &point) || self->IconHit(point) != hit || !self->ports.closeOne) return 0;
            const auto item = self->items[hit];
            self->HidePreview();
            self->ports.closeOne(item, item.window);
            return 0;
        }
        case WM_LBUTTONDOWN: {
            self->middlePressed = None;
            const auto location=self->Project(l);
            const auto hit=self->HitAt(location.x,location.y);
            self->pressed = hit;
            self->HidePreview();
            if (hit != None && !self->reducedMotion) self->Animate(true);
            self->pressPoint = {GET_X_LPARAM(l), GET_Y_LPARAM(l)};
            if (hit != None && Movable(self->items[hit])) SetCapture(hwnd);
            return 0;
        }
        case WM_LBUTTONUP: {
            const bool wasDragging = self->dragged != None;
            const auto pressed = self->pressed;
            self->pressed = None;
            if (pressed != None && !self->reducedMotion) self->Animate();
            // End the drag before releasing capture, whose notification cancels drags.
            if (wasDragging) {
                POINT screen{GET_X_LPARAM(l), GET_Y_LPARAM(l)};
                ClientToScreen(hwnd, &screen);
                const auto item = self->items[self->dragged];
                const auto shelf = dock_native::lens_dock_shelf(item.kind,!item.path.empty())
                    ? OrganizerDropTarget::ShelfAt(screen) : nullptr;
                if (shelf) {
                    self->EndDrag(false);
                    if (GetCapture() == hwnd) ReleaseCapture();
                    OrganizerDropTarget::DropOnShelf(shelf, screen, {item.path});
                    return 0;
                }
                const auto location=self->Project(l);
                if (location.x != self->dragX || location.y != self->dragY) self->Drag(location.x, location.y);
                self->EndDrag(true);
                if (GetCapture() == hwnd) ReleaseCapture();
                return 0;
            }
            if (GetCapture() == hwnd) ReleaseCapture();
            const auto location=self->Project(l);
            const auto hit=self->HitAt(location.x,location.y);
            if (hit != None && hit == pressed && self->ports.activate) self->ports.activate(hit);
            return 0;
        }
        case WM_CAPTURECHANGED:
            if (self->dragged != None && reinterpret_cast<HWND>(l) != hwnd) self->EndDrag(false);
            if (self->pressed != None) self->Animate();
            self->pressed = self->middlePressed = None;
            return 0;
        case WM_KEYDOWN:
            if (w == VK_ESCAPE && self->dragged != None) { ReleaseCapture(); return 0; }
            break;
        case WM_RBUTTONUP: {
            self->HidePreview();
            POINT point{GET_X_LPARAM(l), GET_Y_LPARAM(l)};
            ClientToScreen(hwnd, &point);
            const auto hit = self->IconHit(point);
            if (self->ports.context) self->ports.context(hit, point);
            return 0;
        }
        case WM_DISPLAYCHANGE:
        case WM_DPICHANGED:
            if (self->visible) {
                if (!self->Position()) {
                    self->visible = false;
                    return message == WM_DPICHANGED ? 0 : DefWindowProcW(hwnd, message, w, l);
                }
                self->Layout();
                self->HidePreview();
                self->RefreshPointer();
                if (self->Paint()) self->RestackVisible();
            }
            return message == WM_DPICHANGED ? 0 : DefWindowProcW(hwnd, message, w, l);
        case LumeAcrylicChangedMessage:
            if (self->look.acrylic && self->visible) self->Paint();
            return 0;
        case WM_SETTINGCHANGE:
            if (w == SPI_SETCLIENTAREAANIMATION) {
                BOOL animate = TRUE;
                if (SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &animate, 0)) {
                    self->reducedMotion = !animate;
                    self->RequestPaint();
                }
            }
            if (w==SPI_SETDESKWALLPAPER && self->look.acrylic) InvalidateAcrylicWallpaper();
            if (w == SPI_SETWORKAREA && self->visible) {
                if (!self->Position()) { self->visible = false; break; }
                self->Layout();
                self->HidePreview();
                self->RefreshPointer();
                if (self->Paint()) self->RestackVisible();
            }
            break;
        }
        return DefWindowProcW(hwnd, message, w, l);
    }
};

DockWindow::DockWindow(HINSTANCE instance, DockWindowPorts ports) : impl_(std::make_unique<Impl>(instance, std::move(ports))) {}
DockWindow::~DockWindow() = default;
bool DockWindow::Show(std::vector<dock::Item> items, bool frosted) {
    DockAppearance look;
    look.frosted = frosted;
    return impl_->Show(std::move(items), look);
}
bool DockWindow::Show(std::vector<dock::Item> items, const DockAppearance& look) { return impl_->Show(std::move(items), look); }
void DockWindow::Stop() { impl_->Stop(); }
bool DockWindow::Paint() { return impl_->Paint(); }
bool DockWindow::SummonTemporarily(bool allowFullscreen) {
    if (!impl_->visible || !impl_->icons || !impl_->bar) return false;
    if (!impl_->desktopLayer.Summoned()) impl_->ResetMaterial();
    if (!impl_->desktopLayer.Summon(allowFullscreen)) {
        impl_->Paint();
        return false;
    }
    if (impl_->Paint()) return true;
    impl_->desktopLayer.Restore();
    return false;
}
bool DockWindow::IsTemporarilySummoned() const { return impl_->desktopLayer.Summoned(); }
bool DockWindow::OwnsInputWindow(HWND window) const {
    return window && (window == impl_->icons || window == impl_->bar || window == impl_->preview);
}
bool DockWindow::ContainsPreviewPoint(POINT screen) const { return impl_->ContainsPreviewPoint(screen); }
const WidgetBitmap& DockWindow::PreviewBitmap() const {
    impl_->previewSurface.Snapshot(impl_->previewBitmap);
    return impl_->previewBitmap;
}
const WidgetBitmap& DockWindow::IconLayerBitmap() const {
    impl_->iconSurface.Snapshot(impl_->iconBitmap);
    return impl_->iconBitmap;
}
void DockWindow::RestoreDesktopLayer() {
    const bool wasSummoned = impl_->desktopLayer.Summoned();
    if (wasSummoned) {
        impl_->ResetMaterial();
        if (impl_->preview) {
            impl_->HidePreview();
            window_layer::SetFullscreenBypass(impl_->preview, false);
        }
    }
    impl_->desktopLayer.Restore();
    if (wasSummoned) impl_->Paint();
}
void DockWindow::RequestPaint() {
    impl_->RequestPaint();
}
HWND DockWindow::Handle() const { return impl_->icons; }
HWND DockWindow::BarHandle() const { return impl_->bar; }
bool DockWindow::Visible() const { return impl_->visible; }
void DockWindow::RefreshDesktopLayer() { impl_->RestackVisible(); }
bool DockWindow::LayersVisible() const {
    // Hidden under a maximized window still counts: it returns by itself.
    return impl_->visible && impl_->icons && impl_->bar &&
           (impl_->desktopLayer.Covered() || (IsWindowVisible(impl_->icons) && IsWindowVisible(impl_->bar)));
}
RECT DockWindow::ScreenBounds() const {
    RECT r{};
    if (impl_->bar) GetWindowRect(impl_->bar, &r);
    return r;
}
WidgetMaterialState DockWindow::MaterialState() const { return impl_->material.State(); }
bool DockWindow::Animating() const { return impl_->clock.Running(); }
float DockWindow::ScaleOf(std::size_t index) const {
    return index<impl_->actors.size() ? impl_->actors[index].motion.scale.value : 0;
}
float DockWindow::GapOpen() const { return impl_->dynamics.gap.value; }
bool DockWindow::Removing() const { return impl_->removing; }
std::optional<dock::Item> DockWindow::ItemAt(std::size_t index) const {
    return index < impl_->items.size() ? std::optional<dock::Item>{impl_->items[index]} : std::nullopt;
}
bool DockWindow::HasThumbnail(std::size_t index) const {
    if (index >= impl_->items.size() || !impl_->items[index].window) return false;
    const auto found = impl_->thumbnails.find(impl_->items[index].window);
    // A live DWM thumbnail, or the snapshot taken just before minimizing.
    return (found != impl_->thumbnails.end() && found->second.handle && found->second.visible) ||
           impl_->Snapshot(impl_->items[index].window, impl_->items[index].path) != nullptr;
}
std::wstring DockWindow::PreviewCaption(std::uint64_t window) const {
    for (const auto& card : impl_->previewCards)
        if (card.window == window) return card.caption;
    return {};
}
std::size_t DockWindow::CachedSnapshotCount() const { return impl_->snapshots.size(); }
bool DockWindow::HasCachedSnapshot(std::uint64_t window) const {
    const auto found = impl_->snapshots.find(window);
    return found != impl_->snapshots.end() && found->second.image != nullptr;
}
RECT DockWindow::IconBounds(std::size_t index) const {
    auto& s = *impl_;
    if (index >= s.items.size() || s.layout.slots.size() != s.items.size()) return {};
    return s.ScreenRect(s.IconRect(index));
}
void DockWindow::RecordAppClick(std::size_t index, const std::string& program) {
    auto& s = *impl_;
    if (!s.look.animation || !s.visible || index >= s.items.size()) return;
    const auto key = dock_slots::ProgramKey(OrganizerWide(program));
    const auto& item = s.items[index];
    const auto window = item.kind == dock::Kind::Collection ? 0 :
        item.window ? item.window : item.animationWindows.empty() ? 0 : item.animationWindows.front();
    if (item.kind != dock::Kind::Running && item.kind != dock::Kind::Window) {
        for (std::size_t i = 0; i < s.items.size(); ++i) {
            const auto& candidate = s.items[i];
            if (candidate.kind != dock::Kind::Running && candidate.kind != dock::Kind::Window) continue;
            const auto& path = candidate.runningProgram.empty() ? candidate.path : candidate.runningProgram;
            const bool sameWindow = window && (candidate.window == window ||
                std::find(candidate.animationWindows.begin(), candidate.animationWindows.end(), window) != candidate.animationWindows.end());
            if ((sameWindow || (key && key == dock_slots::ProgramKey(OrganizerWide(path)))) &&
                s.animationTargets.RecordClick(key, window, s.AnimationRect(i))) return;
        }
    }
    s.animationTargets.RecordClick(key, window, s.AnimationRect(index));
}
bool DockWindow::DragHover(POINT screen) {
    auto& s = *impl_;
    if (!s.icons || !s.visible) return false;
    RECT bar{};
    GetWindowRect(s.bar, &bar);
    const int margin = static_cast<int>(s.Px(24));
    InflateRect(&bar, s.Vertical() ? margin : 0, s.Vertical() ? 0 : margin);
    if (!PtInRect(&bar, screen)) { DragLeave(); return false; }
    POINT client = screen;
    ScreenToClient(s.icons, &client);
    s.DragOver({OrganizerDropFeedback::Phase::Over, client, 1, true});
    return true;
}
void DockWindow::DragLeave() {
    auto& s = *impl_;
    if (s.gapSlot == None && s.dropCollection.empty()) return;
    s.DragOver({OrganizerDropFeedback::Phase::Leave, {}, 0, false});
}
std::size_t DockWindow::DragSlot() const { return impl_->gapSlot; }
std::string DockWindow::CollectionTarget() const { return impl_->dropCollection; }
bool DockWindow::DropPathsAt(const std::vector<std::string>& paths, POINT screen) {
    if (!impl_->visible || !impl_->icons) return false;
    ScreenToClient(impl_->icons, &screen);
    return impl_->DropPaths(paths, screen);
}
void DockWindow::CompleteRecycle(const std::string& targetPath, bool recycled) {
    impl_->CompleteRecycle(targetPath, recycled);
}
}  // namespace lume::platform::windows

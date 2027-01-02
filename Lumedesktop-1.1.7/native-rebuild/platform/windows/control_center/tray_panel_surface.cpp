#include "platform/windows/control_center/tray_panel_surface.h"
#include "platform/windows/material/acrylic_background.h"
#include "platform/windows/widget_ui/desktop_level.h"
#include "platform/windows/widget_ui/widget_corner.h"
#include <algorithm>

namespace lume::platform::windows::control_center {
namespace {
using Material = ControlCenterWindow::Material;

bool Companion(HWND window, HWND owner) noexcept {
    DWORD pid = 0;
    return window && GetWindowThreadProcessId(window, &pid) && pid == GetCurrentProcessId() &&
        GetPropW(window, window_ids::GlassSurfaceOwnerProp) == owner && IsWindowVisible(window) &&
        !IsIconic(window);
}

bool CoversSource(HWND popup, HWND glass, HWND source) {
    // A ready frame can still belong to the previous size or be underneath
    // Explorer after the shell activates its popup. Keep the owner opaque.
    if (!glass || !IsWindowVisible(popup)) return false;
    // An unrelated tool or a hidden helper can temporarily be adjacent.
    // Keep the live frame if our own surface still shields the real flyout.
    auto next = GetWindow(popup, GW_HWNDNEXT);
    for (int i = 0; next && next != glass && next != source && i < 16; ++i)
        next = GetWindow(next, GW_HWNDNEXT);
    if (next != glass) {
        desktop_level::KeepOwnedGlassBelow(popup);
        return false;
    }
    const auto contains = [](const RECT& outer, const RECT& inner) {
        return !IsRectEmpty(&inner) && outer.left <= inner.left && outer.top <= inner.top &&
               outer.right >= inner.right && outer.bottom >= inner.bottom;
    };
    RECT cover{}, panel{}, tray{};
    if (!GetWindowRect(glass, &cover) || !GetWindowRect(popup, &panel) ||
        !contains(cover, panel)) return false;
    if (!source) return true;
    if (!IsWindowVisible(source) || !GetWindowRect(source, &tray)) return true;
    RECT overlap{};
    if (!IntersectRect(&overlap, &panel, &tray)) return true;
    // Other topmost windows may sit between the two. Never raise the pair
    // over an unrelated context menu, or wait for Explorer's UI thread.
    auto below = glass;
    for (int i = 0; i < 64; ++i) {
        below = GetWindow(below, GW_HWNDNEXT);
        if (below == source) return true;
        if (!below) break;
    }
    return false;
}

// A fine inner highlight, stronger along the top where it meets the light.
void Rim(WidgetCanvas& canvas, float width, float height, float radius, float stroke) {
    constexpr std::uint32_t white = 0xffffff;
    const float inset = stroke * .5f;
    const float inner = std::max(0.f, radius - stroke);
    canvas.Line(radius, inset, width - radius, inset, white, .24f, stroke);
    canvas.Line(inset, radius, inset, height - radius, white, .14f, stroke);
    canvas.Line(width - inset, radius, width - inset, height - radius, white, .14f, stroke);
    canvas.Line(radius, height - inset, width - radius, height - inset, white, .09f, stroke);
    if (radius <= 0) return;
    canvas.AnnularSector(radius, radius, inner, radius, 270, 90, white, .19f);
    canvas.AnnularSector(width - radius, radius, inner, radius, 0, 90, white, .19f);
    canvas.AnnularSector(width - radius, height - radius, inner, radius, 90, 90, white, .11f);
    canvas.AnnularSector(radius, height - radius, inner, radius, 180, 90, white, .11f);
}
} // namespace

void TrayPanelSurface::Detach() {
    const auto popup = popup_;
    popup_ = source_ = nullptr;
    failed_ = false;
    gate_ = {};
    if (popup && look_ == Material::Acrylic) ForgetAcrylicWindow(popup);
    canvas_.reset();
    surface_.Release();
    material_.Detach();
}

HWND TrayPanelSurface::Backing() const noexcept {
    if (!popup_ || failed_ || (look_ != Material::Liquid && look_ != Material::Frosted)) return nullptr;
    const auto adjacent = GetWindow(popup_, GW_HWNDNEXT);
    if (Companion(adjacent, popup_)) return adjacent;
    HWND candidate = nullptr;
    while ((candidate = FindWindowExW(nullptr, candidate, window_ids::GlassSurfaceClass, nullptr))) {
        if (Companion(candidate, popup_)) return candidate;
    }
    return nullptr;
}

bool TrayPanelSurface::Check() {
    if (!popup_ || failed_ || (look_ != Material::Liquid && look_ != Material::Frosted)) return false;
    const auto status = material_.Status();
    const bool ready = status.frameReady && status.frames;
    const bool wasSolid = gate_.NeedsSolid();
    const bool couldOpen = gate_.CanOpen();
    failed_ = status.failed != 0;
    gate_.Observe(failed_, ready, ready && CoversSource(popup_, Backing(), source_), GetTickCount64());
    return wasSolid != gate_.NeedsSolid() || couldOpen != gate_.CanOpen() || failed_;
}

void PaintTrayUnderlay(WidgetCanvas& canvas, WidgetRect bounds, float radius, bool preparing, bool solid) {
    // Alpha > 0 on the opening frame catches blind clicks. Do not replace
    // the user's real backdrop with a painted gradient, even for one frame.
    if (solid) canvas.Rounded(bounds, radius, 0x1e1e22);
    else if (preparing) canvas.Rounded(bounds, radius, 0x121820, .012f);
}

bool TrayPanelSurface::Draw(HWND popup, HWND source, Material dockLook,
                            const WidgetBitmap& foreground, unsigned dpi, bool preparing) {
    if (!popup || !dpi || !foreground.width || !foreground.height ||
        foreground.pixels.size() != static_cast<std::size_t>(foreground.width) * foreground.height)
        return false;

    const auto selection = ControlCenterWindow::MaterialOverride();
    const auto look = selection.value_or(dockLook);
    const auto scope = selection ? glass_scope::ControlCenter : glass_scope::Dock;
    const bool glass = look == Material::Liquid || look == Material::Frosted;
    const bool first = popup_ != popup || look_ != look || scope_ != scope;
    if (first) {
        Detach();
        popup_ = popup;
        look_ = look;
        scope_ = scope;
        canvas_ = std::make_unique<WidgetCanvas>();
        gate_.Begin(glass, GetTickCount64());
    }
    // Changing the system target never restarts the material or its reveal.
    source_ = source;

    const float dip = 96.f / dpi;
    const float width = foreground.width * dip, height = foreground.height * dip;
    // Keep the curved edge outside the native flyout, even at the largest
    // user radius. PaddingDip covers the inset of a 30 DIP quarter circle.
    const float radius = std::min({widget_corner::Resolve(scope, 22.f), 30.f, width / 2, height / 2});
    radiusPixels_ = radius / dip;
    const WidgetRect bounds{0, 0, width, height};
    LumeMaterialParameters p{};
    if (glass && !failed_) {
        p.size = sizeof(p);
        p.owner = popup;
        // The material engine excludes the verified flyout throughout the
        // handoff. Always sample from the same owner, including warm-up.
        p.sceneAnchor = nullptr;
        p.studioScope = scope;
        p.frosted = look == Material::Frosted;
        p.opticalProfile = p.frosted ? 1u : 3u;
        p.lightForeground = 1;
        // An exact zero selects the DLL's default rounded shape.
        p.cornerRadius = std::max(.01f, radius);
        BOOL animations = TRUE;
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &animations, 0);
        p.reducedMotion = !animations;
        MaterialContact(popup, width, height, dpi, p.contactX, p.contactY);
        if (!(first ? material_.Attach(p) : material_.Update(p))) {
            failed_ = true;
            gate_.Observe(true, false, false, GetTickCount64());
        }
    }

    if (!canvas_->Begin(width, height, dpi)) return false;
    if (glass) {
        PaintTrayUnderlay(*canvas_, bounds, radius, preparing, gate_.NeedsSolid());
    } else {
        canvas_->Rounded(bounds, radius, 0x1e1e22);
        if (look == Material::Acrylic)
            PaintAcrylic(*canvas_, popup, scope, bounds, radius, nullptr, 0, dpi);
    }
    Rim(*canvas_, width, height, radius, std::max(dip, .75f));
    // ImageFrame retains immutable premultiplied BGRA. The caller can reuse
    // its hover buffer as soon as Draw returns.
    const bool drawn = canvas_->ImageFrame(std::make_shared<WidgetBitmap>(foreground), bounds);
    if (!canvas_->Finish(surface_) || !drawn || !surface_.PresentCurrent(popup)) return false;

    if (failed_) material_.Detach();
    return true;
}

} // namespace lume::platform::windows::control_center

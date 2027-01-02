#include "platform/windows/control_center/tray_panel_surface.h"
#include "platform/windows/material/acrylic_background.h"
#include "platform/windows/widget_ui/widget_corner.h"
#include <algorithm>

namespace lume::platform::windows::control_center {
namespace {
using Material = ControlCenterWindow::Material;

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
    glass_ = Glass::Off;
    if (popup && look_ == Material::Acrylic) ForgetAcrylicWindow(popup);
    canvas_.reset();
    surface_.Release();
    material_.Detach();
}

bool TrayPanelSurface::Check(bool expired) {
    if (glass_ != Glass::Starting && glass_ != Glass::Ready) return false;
    const auto status = material_.Status();
    const bool ready = status.frameReady && status.frames;
    const auto previous = glass_;
    if (status.failed || (expired && !ready)) glass_ = Glass::Failed;
    else glass_ = ready ? Glass::Ready : Glass::Starting;
    return glass_ != previous;
}

bool TrayPanelSurface::Draw(HWND popup, HWND source, Material dockLook,
                            const WidgetBitmap& foreground, unsigned dpi) {
    if (!popup || !dpi || !foreground.width || !foreground.height ||
        foreground.pixels.size() != static_cast<std::size_t>(foreground.width) * foreground.height)
        return false;

    const auto selection = ControlCenterWindow::MaterialOverride();
    const auto look = selection.value_or(dockLook);
    const auto scope = selection ? glass_scope::ControlCenter : glass_scope::Dock;
    if (popup_ != popup || source_ != source || look_ != look || scope_ != scope) {
        Detach();
        popup_ = popup;
        source_ = source;
        look_ = look;
        scope_ = scope;
        canvas_ = std::make_unique<WidgetCanvas>();
    }

    const float dip = 96.f / dpi;
    const float width = foreground.width * dip, height = foreground.height * dip;
    // Keep the curved edge outside the native flyout, even at the largest
    // user radius. PaddingDip covers the inset of a 30 DIP quarter circle.
    const float radius = std::min({widget_corner::Resolve(scope, 22.f), 30.f, width / 2, height / 2});
    const WidgetRect bounds{0, 0, width, height};
    const bool glass = look == Material::Liquid || look == Material::Frosted;
    LumeMaterialParameters p{};
    if (glass && glass_ != Glass::Failed) {
        p.size = sizeof(p);
        p.owner = popup;
        // Start sampling below Explorer's opaque flyout. The companion surface
        // is inserted immediately below our window, above the real icons.
        p.sceneAnchor = source;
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
        if (glass_ != Glass::Off && !material_.Update(p)) glass_ = Glass::Failed;
    }

    // Icons stay on the layered HWND throughout. Only its backing colour goes
    // away once the companion window has actually presented a frame.
    if (!canvas_->Begin(width, height, dpi)) return false;
    if (glass_ != Glass::Ready && (look != Material::Acrylic || source))
        canvas_->Rounded(bounds, radius, 0x1e1e22);
    if (look == Material::Acrylic)
        PaintAcrylic(*canvas_, popup, scope, bounds, radius, nullptr, 0, dpi);
    Rim(*canvas_, width, height, radius, std::max(dip, .75f));
    // ImageFrame retains immutable premultiplied BGRA. The caller can reuse
    // its hover buffer as soon as Draw returns.
    const bool drawn = canvas_->ImageFrame(std::make_shared<WidgetBitmap>(foreground), bounds);
    if (!canvas_->Finish(surface_) || !drawn || !surface_.PresentCurrent(popup)) return false;

    if (glass && glass_ == Glass::Off)
        glass_ = material_.Attach(p) ? Glass::Starting : Glass::Failed;
    if (glass_ == Glass::Failed) material_.Detach();
    return true;
}

} // namespace lume::platform::windows::control_center

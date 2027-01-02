#include "platform/windows/control_center/tray_panel_surface.h"
#include "platform/windows/material/acrylic_background.h"
#include "platform/windows/widget_ui/desktop_level.h"
#include "platform/windows/widget_ui/widget_corner.h"
#include <algorithm>
#include <cmath>

namespace lume::platform::windows::control_center {
namespace {
using Material = ControlCenterWindow::Material;
constexpr ULONGLONG RevealMs = 96;

// No desktop readback is needed for the first paint. The cool highlight and
// reflected light at the bottom stay opaque inside the antialiased outline.
std::shared_ptr<const WidgetBitmap> Cover(unsigned width, unsigned height, float radius, bool frost) {
    auto out = std::make_shared<WidgetBitmap>();
    out->width = width;
    out->height = height;
    out->pixels.resize(static_cast<std::size_t>(width) * height);
    const float lift = frost ? 14.f : 0.f;
    for (unsigned y = 0; y < height; ++y) {
        const float v = (y + .5f) / height;
        const float dy = std::max(0.f, radius - std::min(y, height - 1 - y) - .5f);
        for (unsigned x = 0; x < width; ++x) {
            const float u = (x + .5f) / width;
            const float dx = std::max(0.f, radius - std::min(x, width - 1 - x) - .5f);
            const float coverage = dx > 0 && dy > 0
                ? std::clamp(radius + .5f - std::sqrt(dx * dx + dy * dy), 0.f, 1.f) : 1.f;
            const float light = (1.f - u) * (1.f - v);
            const float reflection = u * u * v;
            const auto channel = [coverage](float c) { return static_cast<unsigned>(c * coverage + .5f); };
            out->pixels[static_cast<std::size_t>(y) * width + x] = (channel(255) << 24)
                | (channel(42 + lift + 40 * light + 22 * reflection) << 16)
                | (channel(50 + lift + 53 * light + 14 * reflection) << 8)
                | channel(64 + lift + 58 * light + 36 * reflection);
        }
    }
    return out;
}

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
    if (GetWindow(popup, GW_HWNDNEXT) != glass) {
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
    if (!IsWindowVisible(source) || !GetWindowRect(source, &tray) || !contains(panel, tray))
        return false;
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
    popup_ = source_ = stableBacking_ = nullptr;
    priorFrames_ = 0;
    revealAt_ = 0;
    preparing_ = false;
    bounds_ = {};
    glass_ = Glass::Off;
    if (popup && look_ == Material::Acrylic) ForgetAcrylicWindow(popup);
    canvas_.reset();
    cover_.reset();
    surface_.Release();
    material_.Detach();
}

HWND TrayPanelSurface::Backing() const noexcept {
    if (!popup_ || glass_ == Glass::Off || glass_ == Glass::Failed) return nullptr;
    const auto adjacent = GetWindow(popup_, GW_HWNDNEXT);
    if (Companion(adjacent, popup_)) return adjacent;
    HWND candidate = nullptr;
    while ((candidate = FindWindowExW(nullptr, candidate, window_ids::GlassSurfaceClass, nullptr))) {
        if (Companion(candidate, popup_)) return candidate;
    }
    return nullptr;
}

bool TrayPanelSurface::Check(bool expired) {
    if (glass_ != Glass::Starting && glass_ != Glass::Ready) return false;
    const auto status = material_.Status();
    const auto previous = glass_;
    const bool ready = status.frameReady && status.frames;
    if (status.failed || (expired && !preparing_ && !ready)) {
        glass_ = Glass::Failed;
    } else {
        const bool fresh = ready && status.frames != priorFrames_;
        const auto backing = fresh && (!preparing_ || source_) ? Backing() : nullptr;
        const auto safe = CoversSource(popup_, backing, source_) ? backing : nullptr;
        // Observe the same visible surface in order on two successive Dock
        // ticks. Neither a prewarmed frame nor a queued restack is sufficient.
        glass_ = safe && safe == stableBacking_ ? Glass::Ready : Glass::Starting;
        stableBacking_ = safe;
    }
    if (glass_ != previous) revealAt_ = glass_ == Glass::Ready ? GetTickCount64() : 0;
    return glass_ != previous || revealAt_ != 0;
}

bool TrayPanelSurface::Draw(HWND popup, HWND source, Material dockLook,
                            const WidgetBitmap& foreground, unsigned dpi, bool preparing) {
    if (!popup || !dpi || !foreground.width || !foreground.height ||
        foreground.pixels.size() != static_cast<std::size_t>(foreground.width) * foreground.height)
        return false;

    const auto selection = ControlCenterWindow::MaterialOverride();
    const auto look = selection.value_or(dockLook);
    const auto scope = selection ? glass_scope::ControlCenter : glass_scope::Dock;
    if (popup_ != popup || look_ != look || scope_ != scope) {
        Detach();
        popup_ = popup;
        look_ = look;
        scope_ = scope;
        canvas_ = std::make_unique<WidgetCanvas>();
    }
    RECT boundsPx{};
    if (!GetWindowRect(popup, &boundsPx)) return false;
    if ((source_ != source || !EqualRect(&bounds_, &boundsPx)) &&
        (glass_ == Glass::Starting || glass_ == Glass::Ready)) {
        // Updating the scene anchor wakes the existing material worker.
        // Do not detach its GPU and capture resources during the handoff.
        // A move alone may already have been painted by the time we get
        // here. Only a new scene anchor will force another material update.
        if (source_ != source) priorFrames_ = material_.Status().frames;
        stableBacking_ = nullptr;
        revealAt_ = 0;
        glass_ = Glass::Starting;
    }
    bounds_ = boundsPx;
    source_ = source;
    preparing_ = preparing;

    const float dip = 96.f / dpi;
    const float width = foreground.width * dip, height = foreground.height * dip;
    // Keep the curved edge outside the native flyout, even at the largest
    // user radius. PaddingDip covers the inset of a 30 DIP quarter circle.
    const float radius = std::min({widget_corner::Resolve(scope, 22.f), 30.f, width / 2, height / 2});
    radiusPixels_ = radius / dip;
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
    if (glass) {
        float opacity = glass_ == Glass::Ready ? 0.f : 1.f;
        if (revealAt_ && glass_ == Glass::Ready) {
            const auto elapsed = GetTickCount64() - revealAt_;
            if (elapsed >= RevealMs || p.reducedMotion) revealAt_ = 0;
            else opacity = 1.f - static_cast<float>(elapsed) / static_cast<float>(RevealMs);
        }
        // Even after glass is visible the preparing window must not have
        // zero-alpha holes over native icons that have not yet been shown.
        if (preparing) canvas_->Rounded(bounds, radius, 0x121820, .012f);
        if (opacity > 0) {
            const float px = radius / dip;
            if (!cover_ || cover_->width != foreground.width || cover_->height != foreground.height ||
                coverRadius_ != px) {
                cover_ = Cover(foreground.width, foreground.height, px, look == Material::Frosted);
                coverRadius_ = px;
            }
            if (!canvas_->ImageFrame(cover_, bounds, opacity)) canvas_->Rounded(bounds, radius, 0x364355);
        } else cover_.reset();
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

    if (glass && glass_ == Glass::Off)
        glass_ = material_.Attach(p) ? Glass::Starting : Glass::Failed;
    if (glass_ == Glass::Failed) material_.Detach();
    return true;
}

} // namespace lume::platform::windows::control_center

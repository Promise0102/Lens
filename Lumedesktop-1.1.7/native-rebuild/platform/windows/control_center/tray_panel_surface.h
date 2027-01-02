#pragma once

#include "platform/windows/control_center/control_center_window.h"
#include "platform/windows/widget_ui/layered_surface.h"

namespace lume::platform::windows::control_center {

// Wait for a submitted, visible glass surface, not for Explorer or WGC icon
// extraction. Normal presentation never needs to paint an opaque substitute.
class TrayGlassGate final {
public:
    void Begin(bool glass, ULONGLONG now) noexcept {
        started_ = now;
        glass_ = glass;
        open_ = !glass;
        live_ = false;
    }
    void Observe(bool failed, bool frameReady, bool ordered, ULONGLONG now) noexcept {
        if (!glass_) return;
        live_ = !failed && frameReady && ordered;
        if (failed || live_ || now - started_ >= 500) open_ = true;
    }
    bool CanOpen() const noexcept { return open_; }
    bool NeedsSolid() const noexcept { return glass_ && open_ && !live_; }
    bool Live() const noexcept { return live_; }
private:
    ULONGLONG started_ = 0;
    bool glass_ = false, open_ = true, live_ = false;
};

void PaintTrayUnderlay(WidgetCanvas& canvas, WidgetRect bounds, float radius, bool preparing, bool solid);

// The Dock thread draws the icon layer. The native target stays behind the
// companion and only receives input after the new icon grid is verified.
class TrayPanelSurface final {
public:
    static constexpr int PaddingDip = 12;

    ~TrayPanelSurface() { Detach(); }
    void Detach();
    bool Draw(HWND popup, HWND source, ControlCenterWindow::Material dockLook,
              const WidgetBitmap& foreground, unsigned dpi, bool preparing = false);
    HWND Backing() const noexcept;
    float RadiusPixels() const noexcept { return radiusPixels_; }
    bool Check();
    bool CanOpen() const noexcept { return gate_.CanOpen(); }
    bool Live() const noexcept { return gate_.Live(); }

private:
    HWND popup_ = nullptr, source_ = nullptr;
    std::uint32_t scope_ = glass_scope::None;
    ControlCenterWindow::Material look_ = ControlCenterWindow::Material::None;
    float radiusPixels_ = 0;
    bool failed_ = false;
    TrayGlassGate gate_;
    WidgetMaterialRuntime material_;
    LayeredSurface surface_;
    std::unique_ptr<WidgetCanvas> canvas_;
};

} // namespace lume::platform::windows::control_center

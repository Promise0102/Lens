#pragma once

#include "platform/windows/control_center/control_center_window.h"
#include "platform/windows/widget_ui/layered_surface.h"

namespace lume::platform::windows::control_center {

// The Dock UI thread owns both this surface and its layered HWND. The caller
// enables click-through only once the real, aligned icons have been painted.
class TrayPanelSurface final {
public:
    static constexpr int PaddingDip = 12;

    ~TrayPanelSurface() { Detach(); }
    void Detach();
    bool Draw(HWND popup, HWND source, ControlCenterWindow::Material dockLook,
              const WidgetBitmap& foreground, unsigned dpi, bool preparing = false);
    // The visible material companion, if available. Explorer belongs below it.
    HWND Backing() const noexcept;
    float RadiusPixels() const noexcept { return radiusPixels_; }
    // Redraw on a transition between the opaque cover and a presented glass frame.
    bool Check(bool expired);

private:
    enum class Glass { Off, Starting, Ready, Failed };
    HWND popup_ = nullptr;
    HWND source_ = nullptr;
    HWND stableBacking_ = nullptr;
    std::uint32_t priorFrames_ = 0;
    ULONGLONG revealAt_ = 0;
    bool preparing_ = false;
    RECT bounds_{};
    ControlCenterWindow::Material look_ = ControlCenterWindow::Material::None;
    std::uint32_t scope_ = glass_scope::None;
    Glass glass_ = Glass::Off;
    WidgetMaterialRuntime material_;
    LayeredSurface surface_;
    std::unique_ptr<WidgetCanvas> canvas_;
    std::shared_ptr<const WidgetBitmap> cover_;
    float radiusPixels_ = 0;
    float coverRadius_ = 0;
};

} // namespace lume::platform::windows::control_center

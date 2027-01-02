#pragma once

#include "platform/windows/control_center/control_center_window.h"
#include "platform/windows/widget_ui/layered_surface.h"

namespace lume::platform::windows::control_center {

// The Dock UI thread owns both this surface and its click-through layered HWND.
// Explorer retains its own window, icon state and input handling.
class TrayPanelSurface final {
public:
    static constexpr int PaddingDip = 12;

    ~TrayPanelSurface() { Detach(); }
    void Detach();
    bool Draw(HWND popup, HWND source, ControlCenterWindow::Material dockLook,
              const WidgetBitmap& foreground, unsigned dpi);
    // Redraw on a transition between the opaque cover and a presented glass frame.
    bool Check(bool expired);

private:
    enum class Glass { Off, Starting, Ready, Failed };
    HWND popup_ = nullptr;
    HWND source_ = nullptr;
    ControlCenterWindow::Material look_ = ControlCenterWindow::Material::None;
    std::uint32_t scope_ = glass_scope::None;
    Glass glass_ = Glass::Off;
    WidgetMaterialRuntime material_;
    LayeredSurface surface_;
    std::unique_ptr<WidgetCanvas> canvas_;
};

} // namespace lume::platform::windows::control_center

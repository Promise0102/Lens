#pragma once

#include "platform/windows/control_center/control_center_window.h"
#include "platform/windows/control_center/system_controls.h"
#include "platform/windows/widget_ui/widget_canvas.h"
#include <memory>
#include <vector>

namespace lume::platform::windows::control_center {

// Top-left origin in physical pixels, excluding the Lens surround.
struct TrayFrame {
    WidgetBitmap icons;
    std::vector<RECT> cells;
    unsigned dpi = 96;
};
bool ExtractTrayFrame(const WidgetBitmap& source, unsigned dpi, const std::vector<RECT>& slots, TrayFrame& result);
bool PaintTrayFrame(WidgetCanvas& canvas, const TrayFrame& frame, int hover, WidgetBitmap& foreground);

// Only the Dock UI thread owns the panel. The native overflow remains the
// keyboard, pointer, drag-and-drop and accessibility target for every icon.
class TrayPanel final {
public:
    TrayPanel();
    ~TrayPanel();
    TrayPanel(const TrayPanel&) = delete;
    TrayPanel& operator=(const TrayPanel&) = delete;
    bool Open(HINSTANCE instance, POINT anchor, TrayPlacement placement, unsigned dpi, bool custom,
              ControlCenterWindow::Material dockLook);
    void OnShellShow(HWND window) noexcept;
    // Synthetic input only: no shell invocation or capture, private desktop only.
    bool OpenForTest(HINSTANCE instance, POINT anchor, TrayPlacement placement, unsigned dpi,
                     ControlCenterWindow::Material dockLook, HWND syntheticSource);
    void SupplyForTest(const TrayFrame& frame);
    const WidgetBitmap* ForegroundForTest() const noexcept;
    HWND GuardForTest() const noexcept;
    bool Opening() const noexcept;
    bool ShowingAt(POINT anchor, TrayPlacement placement, unsigned dpi) const noexcept;
    bool Poll(ControlCenterWindow::Material dockLook);
    // Ordinary dismissal retains the most recent extracted icons only.
    void Close() noexcept;
    // Session changes, an Explorer restart and opt-out also evict the icons.
    void Invalidate() noexcept;
    void DisableCache() noexcept;
private:
    struct Impl;
    std::unique_ptr<Impl> impl_;
};

} // namespace lume::platform::windows::control_center

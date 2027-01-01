#pragma once

#include "core/clock/clock_types.h"
#include "core/widget/widget_registry.h"
#include "platform/windows/material/widget_material_runtime.h"
#include "platform/windows/widget_ui/widget_snap_controller.h"
#include "platform/windows/widget_ui/widget_canvas.h"
#include <windows.h>
#include <functional>
#include <cstdint>
#include <memory>
#include <optional>

namespace lume::platform::windows {
class NativeClockWindow final : public widget::IWidget {
public:
    NativeClockWindow(HINSTANCE instance, std::function<void(clock::Action)> handler);
    ~NativeClockWindow() override;
    NativeClockWindow(const NativeClockWindow&) = delete;
    NativeClockWindow& operator=(const NativeClockWindow&) = delete;
    bool Configure(clock::Style style, const clock::Appearance& appearance);
    bool Start() override;
    void Stop() override;
    void Suspend() override;
    void Resume() override;
    void Dispose() override;
    HWND Handle() const;
    void SetGlassScope(std::uint32_t scope);
    bool IsRunning() const;
    void Center();
    void CenterHorizontally();
private:
    const void* controller_=nullptr;
};
} // namespace lume::platform::windows

#pragma once
#include "platform/windows/ui_integrity.h"
#include "platform/windows/material/widget_material_runtime.h"
#include "platform/windows/lume_window_ids.h"
#include <windows.h>
#include <atomic>
#include <memory>
#include <filesystem>

namespace lume::platform::windows::manager_detail {
inline constexpr const wchar_t* kClassName = lume::window_ids::ManagerClass;
struct UiIntegrityTask {
    std::atomic<bool> done{false};
    UiIntegrityResult result;
};
std::filesystem::path ExecutableDirectory();
std::filesystem::path ProfileDirectory(bool verification);
std::shared_ptr<UiIntegrityTask> CheckResources(bool verification);
void DrawFailure(HDC, RECT, const std::wstring&, float);
void ApplyGlass(WidgetMaterialRuntime&, HWND, float, bool, bool);
}

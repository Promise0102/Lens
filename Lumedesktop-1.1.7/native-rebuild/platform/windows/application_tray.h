#pragma once
#include <windows.h>
#include <functional>
#include <optional>
#include <string>
namespace lume::platform::windows {
enum class TrayAction { Open, OpenDiagnostics, ExportDiagnostics, Exit };
std::optional<TrayAction> MapTrayCommand(UINT command);
class ApplicationTray final {
public:
    bool Create(HINSTANCE instance, std::function<void(TrayAction)> handler,
        std::function<void()> heartbeat = {}, std::function<void()> invalidateTrayCache = {});
    bool ShowDiagnosticNotice(bool english);
    // A warning balloon; clicking it opens Settings > Report a problem.
    bool ShowNotice(const std::wstring& title, const std::wstring& text);
    HWND Window() const { return window_; }
    bool CanWatchTrayCache() const noexcept { return window_ && taskbarCreated_ && sessionNotifications_; }
    ~ApplicationTray();
private:
    HWND window_ = nullptr;
    UINT taskbarCreated_ = 0;
    bool sessionNotifications_ = false;
    std::function<void(TrayAction)> handler_;
    std::function<void()> heartbeat_;
    std::function<void()> invalidateTrayCache_;
    bool AddIcon();
    static LRESULT CALLBACK WindowProc(HWND,UINT,WPARAM,LPARAM);
};
}

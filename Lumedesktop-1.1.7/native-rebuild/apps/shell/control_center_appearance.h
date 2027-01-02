#pragma once

#include <optional>
#include <string>
#include <string_view>

namespace lume::shell {
struct CenterChoice { int id=-1; bool failed=false; bool trayPanel=true; };
// Read this on the Dock UI thread before starting any tray icon work.
bool UseLensTrayPanel() noexcept;
// The material choice belongs to the control center. Optical parameters and
// corner radius use its own component in the shared glass settings session.
class ControlCenterAppearance final {
public:
    explicit ControlCenterAppearance(const std::string& dockPreferencesPath);
    std::wstring State() const;
    std::optional<std::wstring> HandleMessage(std::wstring_view message);
private:
    void Apply() const;
    std::string path_;
    CenterChoice choice_;
};
}


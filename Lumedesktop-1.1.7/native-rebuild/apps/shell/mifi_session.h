#pragma once
#include <windows.h>
#include <functional>
#include <memory>
#include <optional>
#include <string>
#include <string_view>

namespace lume::shell {
class MifiSession final {
public:
    using Notify = std::function<void(const std::wstring&)>;
    using Open = std::function<void(std::wstring)>;
    MifiSession(HINSTANCE, std::string path, Notify notify, Open open);
    ~MifiSession();
    bool Restore();
    void Shutdown();
    // Reset the card's shared per-component settings, including its corner.
    void SetGlassResetHandler(std::function<bool()> reset);
    HWND Handle() const;
    std::wstring State() const;
    std::optional<std::wstring> HandleMessage(std::wstring_view message);
private:
    struct Impl;
    std::unique_ptr<Impl> impl_;
};
}


#pragma once
#include "platform/windows/dynamic_island/island_link.h"
#include <windows.h>
#include <functional>
#include <memory>
#include <optional>
#include <string>
#include <string_view>

namespace lume::shell {
// UI-thread owner of this copy's optional, explicitly enabled WindSend process.
// No startup registration and no persistent enabled preference.
class LinkSession final {
public:
    explicit LinkSession(std::function<void()> wake, bool verification=false);
    ~LinkSession();
    LinkSession(const LinkSession&) = delete;
    LinkSession& operator=(const LinkSession&) = delete;
    void Restore(const std::string& path);
    bool PasteEnabled() const;
    std::optional<int> TakePasteCount();
    bool Enabled() const;
    bool DropReady() const;
    std::vector<platform::windows::LinkPhone> Devices() const;
    bool Send(const std::string& id,const std::vector<std::wstring>& paths);
    bool Notify(const std::string& kind,const std::string& app);
    std::wstring State() const;
    std::optional<std::wstring> HandleMessage(std::wstring_view raw,HWND parent=nullptr);
    std::optional<std::wstring> Drain();
    void Shutdown();
private:
    struct Impl;
    std::unique_ptr<Impl> impl_;
};
} // namespace lume::shell

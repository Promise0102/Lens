#pragma once
#include "apps/shell/system_backdrop.h"
#include "apps/shell/explorer_glass.h"
#include <string>
#include <string_view>
#include <optional>
#include <utility>
namespace lume::shell {
struct SystemGlassModel;
class SystemGlassSession final {
public:
    explicit SystemGlassSession(std::string path,bool verification=false,std::function<void()> wake={});
    void Restore();
    void Shutdown();
    bool Enabled() const;
    bool Changed();
    std::wstring State() const;
    std::optional<std::wstring> HandleMessage(std::wstring_view message);
private:
    void Apply(bool retry=false);
    void ApplyFrame();
    SystemBackdrop backdrop_;
    ExplorerGlass explorer_;
    std::string file_;
    std::unique_ptr<SystemGlassModel,void(*)(SystemGlassModel*)> model_;
};
}

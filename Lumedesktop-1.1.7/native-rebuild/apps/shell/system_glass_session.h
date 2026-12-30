#pragma once
#include "apps/shell/system_backdrop.h"
#include "apps/shell/explorer_glass.h"
#include <string>
#include <string_view>
#include <optional>
#include <utility>
namespace lume::shell {
class SystemGlassSession final {
public:
    explicit SystemGlassSession(std::string path, bool verification=false,std::function<void()> wake={}) :
        explorer_(std::move(wake)),file_(std::move(path)), verification_(verification) {}
    void Restore();
    void Shutdown() { stopped_=true;backdrop_.Shutdown();explorer_.Shutdown(); }
    bool Enabled() const { return !stopped_ && enabled_ && targets_!=0; }
    bool Changed();
    std::wstring State() const;
    std::optional<std::wstring> HandleMessage(std::wstring_view message);
private:
    void Apply(bool retry=false);
    static constexpr unsigned AllTargets=63u;
    static constexpr int ZenOpacity=77;
    unsigned ModuleMask() const { return Enabled() ? targets_&(mode_=="frame"?~2u:AllTargets) : 0u; }
    SystemBackdrop backdrop_;
    ExplorerGlass explorer_;
    std::string file_;
    bool verification_=false, stopped_=false, enabled_=false, saveError_=false;
    unsigned targets_=AllTargets;
    int material_=3,transparency_=ZenOpacity;
    std::string mode_="zen",shellStyle_="zen";
};
}

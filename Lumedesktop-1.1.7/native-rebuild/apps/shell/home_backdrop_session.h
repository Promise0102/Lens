#pragma once
#include <optional>
#include <string>
#include <string_view>
#include <utility>

namespace lume::shell {
class HomeBackdropSession final {
public:
    explicit HomeBackdropSession(std::string file) : file_(std::move(file)) {}
    void Restore();
    std::wstring State() const;
    std::optional<std::wstring> HandleMessage(std::wstring_view raw);
    std::string_view VisibleMaterial() const {return transparency_ ? std::string_view(material_) : "none";}

private:
    std::string file_;
    std::string material_="liquid-glass";
    int transparency_=100;
    bool saveError_=false;
};
} // namespace lume::shell

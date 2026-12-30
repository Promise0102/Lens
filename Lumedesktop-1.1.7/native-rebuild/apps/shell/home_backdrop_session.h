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
    bool UsesWallpaper() const { return transparency_<100; }
    std::wstring State() const;
    std::optional<std::wstring> HandleMessage(std::wstring_view raw);

private:
    std::string file_;
    int transparency_=0;
    bool saveError_=false;
};
} // namespace lume::shell

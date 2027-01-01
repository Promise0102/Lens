#pragma once
#include <optional>
#include <string>
#include <string_view>

struct LensBackdrop;

namespace lume::shell {
class HomeBackdropSession final {
public:
    explicit HomeBackdropSession(const std::string& file);
    ~HomeBackdropSession();
    HomeBackdropSession(const HomeBackdropSession&) = delete;
    HomeBackdropSession& operator=(const HomeBackdropSession&) = delete;
    void Restore();
    std::wstring State() const;
    std::optional<std::wstring> HandleMessage(std::wstring_view raw);
    std::string_view VisibleMaterial() const;

private:
    LensBackdrop* host_;
};
} // namespace lume::shell

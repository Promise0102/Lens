#pragma once
#include <functional>
#include <memory>
#include "core/paste_selection.h"
#include "platform/windows/paste_popup.h"
namespace lume::platform::windows {
// Optional text picker. Only its size and preferences reach the settings UI.
class PasteHistory final {
public:
    PasteHistory();
    ~PasteHistory();
    PasteHistory(const PasteHistory&)=delete;
    PasteHistory& operator=(const PasteHistory&)=delete;
    bool Enable();
    void Configure(const PasteAppearance& value);
    void SetLimit(int limit);
    void Clear();
    int Count() const;
    void SetChanged(std::function<void()> wake);
    bool Enabled()const;
    void Disable();
private:
    struct Worker;
    PasteAppearance look_{};
    int limit_=paste::DefaultLimit;
    std::function<void()> changed_;
    std::unique_ptr<Worker> worker_;
};
}

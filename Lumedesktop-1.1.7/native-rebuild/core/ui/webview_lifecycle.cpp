#include "core/ui/webview_lifecycle.h"

namespace lume::ui {
namespace {
enum class Effect : std::uint32_t { None, Hide, ResumeAndSync, Suspend, Resume, Trim };
extern "C" Effect lens_webview_step(void*, std::uint32_t, std::uint32_t) noexcept;
}

std::vector<WebViewLifecycle::Action> WebViewLifecycle::Step(Event event, std::uint32_t generation) noexcept {
    static_assert(sizeof(State) == 20 && sizeof(bool) == 1);
    const auto effect = lens_webview_step(&state_, static_cast<std::uint32_t>(event), generation);
    const auto id = state_.generation;
    using Type = Action::Type;
    switch (effect) {
        case Effect::Hide: return {{Type::NotifyVisibility, id, false}};
        case Effect::ResumeAndSync: return {{Type::Resume, id}, {Type::NotifyVisibility, id, true},
                                           {Type::RequestStateSync, id}};
        case Effect::Suspend: return {{Type::TrySuspend, id}};
        case Effect::Resume: return {{Type::Resume, id}};
        case Effect::Trim: return {{Type::TrimWorkingSet, id}};
        default: return {};
    }
}
std::vector<WebViewLifecycle::Action> WebViewLifecycle::OnReady() noexcept { return Step(Event::Ready); }
std::vector<WebViewLifecycle::Action> WebViewLifecycle::OnHidden() noexcept { return Step(Event::Hidden); }
std::vector<WebViewLifecycle::Action> WebViewLifecycle::OnVisible() noexcept { return Step(Event::Visible); }
std::vector<WebViewLifecycle::Action> WebViewLifecycle::OnCleanupAcknowledged(std::uint32_t id) noexcept {
    return Step(Event::Cleanup, id);
}
std::vector<WebViewLifecycle::Action> WebViewLifecycle::OnCleanupTimeout() noexcept { return Step(Event::Timeout); }
std::vector<WebViewLifecycle::Action> WebViewLifecycle::OnSuspendCompleted(std::uint32_t id, bool success) noexcept {
    return Step(success ? Event::Success : Event::Failure, id);
}
void WebViewLifecycle::Close() noexcept { Step(Event::Close); }
} // namespace lume::ui

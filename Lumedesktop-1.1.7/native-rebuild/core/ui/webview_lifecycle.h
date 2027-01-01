#pragma once

#include <cstdint>
#include <vector>

namespace lume::ui {

// Pure intent/state boundary for the manager WebView. The platform layer owns
// COM calls; this type only decides which generation is still current.
class WebViewLifecycle final {
public:
    struct Action {
        enum class Type { NotifyVisibility, TrySuspend, TrimWorkingSet, Resume, RequestStateSync };
        Type type;
        std::uint32_t generation = 0;
        bool visible = false;
    };

    std::vector<Action> OnReady() noexcept;
    std::vector<Action> OnHidden() noexcept;
    std::vector<Action> OnVisible() noexcept;
    std::vector<Action> OnCleanupAcknowledged(std::uint32_t generation) noexcept;
    std::vector<Action> OnCleanupTimeout() noexcept;
    std::vector<Action> OnSuspendCompleted(std::uint32_t generation, bool success) noexcept;
    void Close() noexcept;

private:
    // Plain storage for lens_core::pages::lifecycle. No COM state crosses this boundary.
    struct State {
        std::uint32_t phase = 0, generation = 0, attempts = 0, inFlight = 0;
        bool pending = false, acknowledged = false;
    } state_;
    enum class Event : std::uint32_t { Ready, Hidden, Visible, Cleanup, Timeout, Failure, Success, Close };
    std::vector<Action> Step(Event, std::uint32_t generation = 0) noexcept;
};

}  // namespace lume::ui

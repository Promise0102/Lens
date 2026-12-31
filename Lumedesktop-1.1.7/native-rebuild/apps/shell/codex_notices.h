#pragma once
#include "platform/windows/dynamic_island/notification_receiver.h"
#include <memory>
#include <vector>

namespace lume::shell {
// Optional, local-only Codex alerts. The host disables this on lock or opt-out.
class CodexNotices final {
public:
    CodexNotices();
    ~CodexNotices();
    void Configure(bool enabled, bool preview = false);
    bool Ready() const;
    void Shutdown();
    std::vector<platform::windows::ReceivedIslandNotification> Drain();
private:
    struct Impl;
    std::unique_ptr<Impl> impl_;
};
}

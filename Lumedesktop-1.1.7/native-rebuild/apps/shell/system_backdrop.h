#pragma once
#include <memory>

namespace lume::shell {
// UI thread only. The shell owns one instance. Bits: 1 Start/search, 2 Explorer,
// 4 notifications/quick settings, 8 Settings. Legacy bits 1 and 4 always
// report unavailable. A full-window backdrop would fill transparent space
// around their flyouts. A selected bit present in neither status mask is
// waiting for an eligible visible window.
// "Applied" means DWM accepted and returned the requested attribute; a client
// which paints opaque content may still conceal the background.
class SystemBackdrop final {
public:
    SystemBackdrop();
    ~SystemBackdrop();
    SystemBackdrop(const SystemBackdrop&) = delete;
    SystemBackdrop& operator=(const SystemBackdrop&) = delete;
    void Configure(unsigned mask, int material = 3);
    void Shutdown();
    unsigned AppliedMask() const;
    unsigned UnavailableMask() const;
private:
    struct Impl;
    std::unique_ptr<Impl> impl_;
    unsigned unavailable_ = 0;
};
}  // namespace lume::shell

#pragma once
#include <windows.h>
#include <memory>
#include <vector>

namespace lume::shell {
// Endpoint activity only. No sample buffers, titles, or device names are read.
class RenderAudio final {
public:
    RenderAudio();
    ~RenderAudio();
    RenderAudio(const RenderAudio&) = delete;
    RenderAudio& operator=(const RenderAudio&) = delete;
    void Enable(bool);
    // Empty vector = silent. An empty rectangle means audible without a
    // locatable window, so the policy can use its foreground display.
    std::vector<RECT> Displays() const;
private:
    struct Impl;
    std::unique_ptr<Impl> impl_;
};
}  // namespace lume::shell

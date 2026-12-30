#pragma once
#include <memory>
#include <optional>
#include <string>
#include <thread>

namespace lume::shell {
// UI-thread facade. Only the latest visible player line lives in memory.
// Call Clear when changing tracks, disabling lyrics or selecting another source.
class NeteaseVisibleLyrics final {
public:
    NeteaseVisibleLyrics();
    ~NeteaseVisibleLyrics();
    NeteaseVisibleLyrics(const NeteaseVisibleLyrics&) = delete;
    NeteaseVisibleLyrics& operator=(const NeteaseVisibleLyrics&) = delete;
    std::optional<std::wstring> Snapshot();
    void Clear();
private:
    struct State;
    std::shared_ptr<State> state_;
    std::thread worker_;
};
} // namespace lume::shell

#pragma once
#include "core/dynamic_island/island_model.h"
#include <memory>
#include <optional>
#include <string_view>
#include <cstdint>
#include <thread>

namespace lume::shell {
// Passive metadata for island captions. No song lookup,
// lock-screen registration, file access or player-side component.
// A trusted minimized main-window title is sufficient for metadata. Only
// public transport controls, advancing clocks or that player's render-session
// state/peak indicate playback. A peak never advances the song position.
class NeteaseLocalPlayback final {
public:
    NeteaseLocalPlayback();
    ~NeteaseLocalPlayback();
    NeteaseLocalPlayback(const NeteaseLocalPlayback&) = delete;
    NeteaseLocalPlayback& operator=(const NeteaseLocalPlayback&) = delete;
    std::optional<dynamic_island::Media> Snapshot();
    // Queue a single explicit user action for a freshly verified playback
    // button. Never changes focus. Success means accepted, not that the
    // player has already changed state. Re-read Snapshot for authoritative state.
    bool Control(dynamic_island::Action action,std::uint64_t session,std::string_view id);
    void Clear();
private:
    struct State;
    std::shared_ptr<State> state_;
    std::thread worker_;
};
} // namespace lume::shell

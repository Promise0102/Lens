#pragma once
#include "core/dynamic_island/island_model.h"
#include <memory>
#include <optional>
#include <string_view>
#include <cstdint>
#include <thread>

namespace lume::shell {
// BrimDeck reads local playback events. UI Automation supplies accessible
// controls and remains the fallback when no player timeline is available.
// A trusted minimized main-window title is sufficient for metadata. Only
// public transport controls, advancing clocks or that player's render-session
// state/peak indicate playback. A peak never advances the song position.
class NeteaseLocalPlayback final {
public:
    NeteaseLocalPlayback();
    ~NeteaseLocalPlayback();
    NeteaseLocalPlayback(const NeteaseLocalPlayback&) = delete;
    NeteaseLocalPlayback& operator=(const NeteaseLocalPlayback&) = delete;
    std::optional<dynamic_island::Media> Snapshot(bool game=false);
    // Queue an explicit action for the same running player and recording.
    // Success means queued. Snapshot remains the authority on the result.
    bool Control(dynamic_island::Action action,const dynamic_island::Media& media);
    bool Seek(const dynamic_island::Media& media,double seconds);
    void Clear();
private:
    struct State;
    std::shared_ptr<State> state_;
    std::thread worker_,recordWorker_;
};
} // namespace lume::shell

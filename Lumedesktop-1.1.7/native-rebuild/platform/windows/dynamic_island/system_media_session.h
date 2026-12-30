#pragma once
#include "core/dynamic_island/island_model.h"
#include "platform/windows/dynamic_island/player_position.h"
#include "platform/windows/dynamic_island/system_media_filter.h"
#include <optional>
#include <memory>
#include <cstdint>
#include <string_view>
#include <thread>

namespace lume::platform::windows {
class SystemMediaSession final {
public:
    SystemMediaSession();
    ~SystemMediaSession();
    SystemMediaSession(const SystemMediaSession&) = delete;
    SystemMediaSession& operator=(const SystemMediaSession&) = delete;
    std::optional<dynamic_island::Media> Snapshot();
    // Passive, artwork-free timeline for platform media clients. Never
    // changes the active session or the target of playback controls.
    std::optional<dynamic_island::Media> NeteaseSnapshot();
    static bool IsNetease(const std::string& app);
    void Control(dynamic_island::Action);
    // True means accepted into the worker queue. The next real snapshot
    // confirms what the selected player accepted, without optimistic seeks.
    bool Control(dynamic_island::Action, std::uint64_t session, std::string_view id);
    bool Seek(std::uint64_t session, std::string_view id, double seconds);
    bool Repeat(std::uint64_t session, std::string_view id, int mode);
    system_media::Capabilities Capabilities(std::uint64_t session,std::string_view id) const;
    // Play or pause the exact session and track shown by the caller. The
    // returned snapshot includes the shared optimistic state immediately.
    std::optional<dynamic_island::Media> SetPlaying(std::uint64_t session,
        std::string_view id, bool playing);
private:
    struct Impl;
    bool EnsureWorkerLocked();
    // Shared with the worker so a WinRT call that never returns can be left
    // behind at shutdown instead of blocking the UI thread.
    std::shared_ptr<Impl> impl_;
    std::thread worker_;
    PlayerPosition position_;  // for players that report no timeline
};
}

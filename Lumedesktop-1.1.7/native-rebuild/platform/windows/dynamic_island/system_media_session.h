#pragma once
#include "core/dynamic_island/island_model.h"
#include "platform/windows/dynamic_island/system_media_filter.h"
#include <optional>
#include <memory>
#include <cstdint>
#include <string_view>

namespace lume::platform::windows {
class PlaybackWake;
class SystemMediaSession final {
public:
    SystemMediaSession();
    ~SystemMediaSession();
    SystemMediaSession(const SystemMediaSession&) = delete;
    SystemMediaSession& operator=(const SystemMediaSession&) = delete;
    void SetWake(std::shared_ptr<PlaybackWake> changes);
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
    Impl* impl_; // Rust owns the queue, session lease and MTA worker
};
}

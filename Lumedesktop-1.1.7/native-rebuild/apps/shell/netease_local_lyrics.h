#pragma once
#include "core/dynamic_island/island_model.h"
#include <memory>
#include <optional>
#include <string>

namespace lume::platform::windows { class SystemMediaSession; }

namespace lume::shell {
// Timed lyrics for the island. Only the caller's local directory
// is consulted, with no directory scanning or access to the player's cache.
class NeteaseLocalLyrics final {
public:
    explicit NeteaseLocalLyrics(std::string directory);
    ~NeteaseLocalLyrics();
    NeteaseLocalLyrics(const NeteaseLocalLyrics&) = delete;
    NeteaseLocalLyrics& operator=(const NeteaseLocalLyrics&) = delete;
    void Clear();
    bool Pending() const;
    dynamic_island::LyricCues Lookup(const dynamic_island::Media& media);
    std::optional<dynamic_island::Media> Snapshot(platform::windows::SystemMediaSession& sessions);
private:
    struct Impl;
    std::unique_ptr<Impl> impl_;
};
}  // namespace lume::shell


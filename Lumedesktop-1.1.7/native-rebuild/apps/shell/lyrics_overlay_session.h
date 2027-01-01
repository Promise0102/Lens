#pragma once
#include "core/dynamic_island/island_model.h"
#include <optional>
#include <string>
#include <string_view>
#include <cstdint>

namespace lume::shell {
struct Overlay;
struct OverlayChange {
    bool handled,folder,clearOnline,inactive,missingIsland,dropSources,clearReaders,refresh;
};
// One Rust session on the desktop UI thread. Windows owns only file I/O,
// the clock and the immutable display model.
class IslandLyrics final {
public:
    explicit IslandLyrics(std::string path);
    ~IslandLyrics();
    IslandLyrics(const IslandLyrics&) = delete;
    IslandLyrics& operator=(const IslandLyrics&) = delete;
    void Restore();
    void Shutdown();
    bool Online() const;
    bool Fullscreen() const;
    bool Enabled() const;
    bool LocalPlayer() const;
    void Style(dynamic_island::Media& media) const;
    bool SetSource(std::string_view source);
    std::wstring State(std::string_view error={}) const;
    OverlayChange HandleMessage(std::wstring_view message, bool running);
    std::optional<dynamic_island::Media> Preview(std::uint64_t now) const;
    dynamic_island::Media Live(std::wstring line) const;
    void StopPreview();
private:
    std::string path_;
    Overlay* session_;
};
}

#pragma once
#include "core/dynamic_island/island_model.h"
#include <optional>
#include <string>
#include <string_view>
#include <cstdint>

namespace lume::shell {
// Kept on the desktop UI thread. Only settings are persisted, never text,
// playback identifiers or a history of the user's songs.
class IslandLyrics final {
public:
    explicit IslandLyrics(std::string path);
    void Restore();
    void Shutdown();
    bool Online() const { return Enabled() && online_; }
    bool Fullscreen() const { return Enabled() && fullscreen_; }
    bool Enabled() const { return enabled_ && !stopped_; }
    bool LocalPlayer() const { return localPlayer_ && !stopped_; }
    void Style(dynamic_island::Media& media) const;
    bool SetSource(std::string_view source);
    std::wstring State(std::string_view error={}) const;
    bool HandleMessage(std::wstring_view message);
    std::optional<dynamic_island::Media> Preview(std::uint64_t now) const;
    void StopPreview() { previewUntil_=0; }
private:
    std::string path_,source_="waiting";
    bool enabled_=true,fullscreen_=true,online_=false,localPlayer_=true,stopped_=false,saveError_=false;
    int size_=13,offset_=0;
    std::uint64_t previewUntil_=0;
};
}

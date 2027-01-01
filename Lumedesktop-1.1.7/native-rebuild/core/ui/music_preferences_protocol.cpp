#include "core/ui/music_preferences_protocol.h"
#include "core/ui/page_wire.h"

#include <stdexcept>
#include <utility>

namespace lume::ui {
using Json = nlohmann::json;

namespace {
struct Preferences {
    MusicPreferencesAction action;
    std::uint64_t request, revision;
    wire::Text<16> mode, effect, subtitle;
    wire::Text<128> family;
    wire::Text<8> intensity;
    wire::Text<7> colors[5];
};
static_assert(music::kMusicPreferencesMaxBytes == 4096 && music::kMusicPreferencesMaxFontBytes == 128);
extern "C" bool lens_page_preferences(wire::Input, Preferences*) noexcept;
}

std::optional<MusicPreferencesCommand> ParseMusicPreferencesPageJson(std::wstring_view input) noexcept {
    Preferences result;
    if (!lens_page_preferences(input, &result)) return {};
    try {
        MusicPreferencesCommand command{result.action, result.request, result.revision, {}};
        if (command.action == MusicPreferencesAction::Apply) {
            auto& next = command.preferences.emplace();
            next.mode = result.mode.str();
            next.effectMode = result.effect.str();
            next.subtitleContentMode = result.subtitle.str();
            next.fontFamily = result.family.str();
            next.animationIntensity = result.intensity.str();
            next.lyricsFontColor = result.colors[0].str();
            next.lyricsKaraokeFillColor = result.colors[1].str();
            next.sonnetLyricsFontColor = result.colors[2].str();
            next.sonnetKaraokeFillColor = result.colors[3].str();
            next.sonnetGlowColor = result.colors[4].str();
        }
        return command;
    } catch (...) { return {}; }
}
std::optional<MusicPreferencesCommand> DecodeMusicPreferencesCommand(const Json& json, std::string* error) {
    if (error) *error = "invalid";
    try {
        const auto text = json.dump(-1, ' ', true);
        const auto result = ParseMusicPreferencesPageJson(std::wstring(text.begin(), text.end()));
        if (result && error) error->clear();
        return result;
    } catch (...) { return {}; }
}

Json EncodeMusicPreferencesMessage(const MusicPreferencesMessage& message) {
    if (message.revision > music::kMusicPreferencesMaxSafeInteger || message.request > music::kMusicPreferencesMaxSafeInteger)
        throw std::invalid_argument("music preferences counter");
    const char* error = "";
    switch (message.result) {
    case music::MusicPreferencesResult::Ready: break;
    case music::MusicPreferencesResult::Invalid: error = "invalid"; break;
    case music::MusicPreferencesResult::Save: error = "save"; break;
    case music::MusicPreferencesResult::Conflict: error = "conflict"; break;
    case music::MusicPreferencesResult::Load: error = "load"; break;
    default: throw std::invalid_argument("music preferences result");
    }
    return Json{{"version", 1}, {"type", "music-preferences-state"}, {"revision", message.revision},
        {"request", message.request}, {"status", *error ? "error" : "ready"}, {"error", error},
        {"preferences", music::EncodeMusicPreferences(message.preferences)}};
}

std::wstring EncodeMusicPreferencesPageState(const MusicPreferencesMessage& message) {
    // ASCII JSON escapes preserve Unicode families when widened for WebView delivery.
    const auto text = EncodeMusicPreferencesMessage(message).dump(-1, ' ', true);
    return std::wstring(text.begin(), text.end());
}
}  // namespace lume::ui

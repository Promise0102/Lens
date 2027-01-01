#include "core/ui/music_page_protocol.h"
#include "core/ui/page_wire.h"

#include "vendor/nlohmann/json.hpp"

#include <algorithm>
#include <cmath>

namespace lume::ui {
namespace {

using Json = nlohmann::json;

std::string Status(music::PlaybackStatus value) {
    switch (value) {
    case music::PlaybackStatus::Ready: return "ready";
    case music::PlaybackStatus::Playing: return "playing";
    case music::PlaybackStatus::Paused: return "paused";
    case music::PlaybackStatus::Error: return "error";
    case music::PlaybackStatus::Empty: return "empty";
    }
    return "empty";
}

std::string Repeat(music::RepeatMode value) {
    switch (value) {
    case music::RepeatMode::One: return "one";
    case music::RepeatMode::All: return "all";
    case music::RepeatMode::None: return "none";
    }
    return "none";
}

Json Track(const music::Track& value) {
    auto result = Json{
        {"id", value.id}, {"title", value.title}, {"artist", value.artist},
        {"album", value.album}, {"artwork", value.artwork},
        {"duration", value.duration}, {"vipRequired", value.vipRequired},
    };
    if (!value.membershipBadge.empty()) result["membershipBadge"] = value.membershipBadge;
    return result;
}

Json Snapshot(const music::MusicSnapshot& value) {
    Json queue = Json::array();
    for (const auto& track : value.queue) queue.push_back(Track(track));
    return Json{
        {"status", Status(value.status)},
        {"queue", std::move(queue)},
        {"current", value.current ? Track(*value.current) : Json(nullptr)},
        {"currentIndex", value.currentIndex},
        {"timeline", {{"position", value.position},
            {"duration", value.current ? value.current->duration : 0.0}}},
        {"playing", value.playing},
        {"repeat", Repeat(value.repeat)},
        {"shuffle", value.shuffle},
        {"volume", value.volume}, {"muted", value.muted},
        {"analysis", {{"energy", value.analysis.energy}, {"bins", value.analysis.bins}}},
        {"session", value.session},
        {"revision", value.revision},
        {"capabilities", {
            {"canPrevious", !value.queue.empty()},
            {"canNext", !value.queue.empty()},
            {"canToggle", value.current.has_value()},
            {"canSeek", value.current.has_value()},
        }},
    };
}

std::wstring Wide(std::string_view value) {
    std::wstring result;
    for (std::size_t index = 0; index < value.size();) {
        const auto first = static_cast<unsigned char>(value[index++]);
        std::uint32_t codepoint = 0;
        std::size_t continuation = 0;
        if (first <= 0x7F) codepoint = first;
        else if ((first & 0xE0) == 0xC0) { codepoint = first & 0x1F; continuation = 1; }
        else if ((first & 0xF0) == 0xE0) { codepoint = first & 0x0F; continuation = 2; }
        else if ((first & 0xF8) == 0xF0) { codepoint = first & 0x07; continuation = 3; }
        else { result.push_back(L'\uFFFD'); continue; }
        bool valid = index + continuation <= value.size();
        for (std::size_t part = 0; valid && part < continuation; ++part) {
            const auto next = static_cast<unsigned char>(value[index++]);
            if ((next & 0xC0) != 0x80) valid = false;
            else codepoint = (codepoint << 6) | (next & 0x3F);
        }
        if (!valid || codepoint > 0x10FFFF || (codepoint >= 0xD800 && codepoint <= 0xDFFF)) {
            result.push_back(L'\uFFFD');
        } else if (codepoint <= 0xFFFF) {
            result.push_back(static_cast<wchar_t>(codepoint));
        } else {
            codepoint -= 0x10000;
            result.push_back(static_cast<wchar_t>(0xD800 | (codepoint >> 10)));
            result.push_back(static_cast<wchar_t>(0xDC00 | (codepoint & 0x3FF)));
        }
    }
    return result;
}

struct Player {
    MusicAction action;
    bool flag;
    std::uint64_t session, index;
    double position, volume;
    wire::Text<128> id;
    wire::Text<8> value;
};
extern "C" bool lens_page_music(wire::Input, Player*) noexcept;
} // namespace

std::optional<MusicPageCommand> ParseMusicPageJson(std::wstring_view input) noexcept {
    Player result;
    if (!lens_page_music(input, &result)) return {};
    try {
        return MusicPageCommand{result.action, result.session, result.id.str(), result.value.str(),
                                result.position, result.index, result.flag, result.volume};
    } catch (...) { return {}; }
}

std::wstring EncodeMusicPageState(const MusicPageState& state) {
    auto json = Snapshot(state.snapshot);
    json["version"] = 1;
    json["type"] = "music-state";
    json["pageOpen"] = state.pageOpen;
    json["pageVisible"] = state.pageVisible;
    json["account"] = {{"signedIn", state.accountSignedIn}};
    json["error"] = state.error;
    if (state.audio) json["audio"] = {{"requestedQuality", state.audio->requestedQuality},
        {"quality", state.audio->quality}, {"bitrate", state.audio->bitrate}, {"switching", state.audio->switching}};
    return Wide(json.dump());
}

std::wstring EncodeMusicLyrics(const MusicLyricsMessage& lyrics) {
    Json lines = Json::array();
    const bool valid = lyrics.trackId.size() <= 128 && lyrics.trackId.find('\0') == std::string::npos &&
        lyrics.session <= 9007199254740991ull && (!lyrics.trackId.empty() || lyrics.lines.empty()) &&
        music::ValidateLyrics(lyrics.lines);
    if (valid) for (const auto& line : lyrics.lines) {
        Json words = Json::array();
        for (const auto& word : line.words)
            words.push_back({{"startTime", word.startTime}, {"endTime", word.endTime}, {"text", word.text}});
        Json value{{"startTime", line.startTime}, {"endTime", line.endTime},
            {"fullText", line.fullText}, {"words", std::move(words)}, {"translation", line.translation}};
        if (!line.romanization.empty()) value["romanization"] = line.romanization;
        lines.push_back(std::move(value));
    }
    return Wide(Json{{"version", 1}, {"type", "music-lyrics"}, {"session", lyrics.session},
        {"trackId", lyrics.trackId}, {"lines", std::move(lines)}}.dump(-1, ' ', false, Json::error_handler_t::replace));
}

std::wstring EncodeMusicScore(const MusicScoreMessage& score) {
    // Bounded like lyrics: 30 minutes of 20 ms frames, at most 4000 beats.
    const bool valid = score.trackId.size() <= 128 && score.trackId.find('\0') == std::string::npos &&
        !score.trackId.empty() && score.session <= 9007199254740991ull &&
        score.hop >= 0.005 && score.hop <= 0.1 && score.pitch.size() <= 90000 && score.beats.size() <= 4000 &&
        std::isfinite(score.tempo) && score.tempo >= 0 && score.tempo <= 400 &&
        std::all_of(score.pitch.begin(), score.pitch.end(), [](std::uint16_t value) { return value == 0 || (value >= 200 && value <= 1100); }) &&
        std::all_of(score.beats.begin(), score.beats.end(), [](double value) { return std::isfinite(value) && value >= 0 && value <= 86400; });
    const bool span = valid && std::isfinite(score.start) && std::isfinite(score.end) &&
        score.start >= 0 && score.start <= score.end && score.end <= 86400;
    Json json = {{"version", 1}, {"type", "music-score"}, {"session", score.session}, {"trackId", score.trackId},
        {"hop", valid ? score.hop : 0.02}, {"tempo", valid ? std::round(score.tempo * 100) / 100 : 0},
        {"pitch", valid ? Json(score.pitch) : Json::array()}, {"beats", Json::array()},
        {"start", span ? std::round(score.start * 1000) / 1000 : 0}, {"end", span ? std::round(score.end * 1000) / 1000 : 0}};
    if (valid) for (double beat : score.beats) json["beats"].push_back(std::round(beat * 1000) / 1000);
    return Wide(json.dump());
}

std::wstring EncodeMusicWidgetState(const music::MusicSnapshot& snapshot) {
    const auto current = snapshot.current;
    const auto json = Json{
        {"version", 1}, {"type", "music-widget-state"},
        {"session", snapshot.session}, {"revision", snapshot.revision},
        {"title", current ? current->title : ""},
        {"artist", current ? current->artist : ""},
        {"artwork", current ? current->artwork : ""},
        {"status", Status(snapshot.status)}, {"playing", snapshot.playing},
        {"volume", snapshot.volume}, {"muted", snapshot.muted},
        {"position", snapshot.position},
        {"duration", current ? current->duration : 0.0},
        {"capabilities", {
            {"canPrevious", !snapshot.queue.empty()},
            {"canNext", !snapshot.queue.empty()},
            {"canToggle", current.has_value()}, {"canSeek", current.has_value()},
        }},
    };
    return Wide(json.dump());
}

}  // namespace lume::ui

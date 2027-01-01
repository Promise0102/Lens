#pragma once
#include <cstdint>
#include <array>
#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

namespace lume::dynamic_island {
// One timed lyric line: seconds into the track; end is the next line's start
// when the line has no own end.
// Word times are true track-relative seconds, never inferred from line length.
struct LyricWord { double start = 0, end = 0; std::wstring text; };
struct LyricCue { double start = 0, end = 0; std::wstring text; std::vector<LyricWord> words{}; };
// UTF-16 cluster edges in the original line. Empty on incomplete or
// ambiguous timing, so untimed text is never presented as karaoke.
struct WordRange { std::size_t begin=0, end=0; };
std::vector<WordRange> TimedWordRanges(const LyricCue& cue,double lineEnd);
using LyricCues = std::shared_ptr<const std::vector<LyricCue>>;
// Public projection only: no file paths, credentials, playback host or Dock types.
struct Media {
    std::uint64_t session = 0;
    std::string id;
    std::string artwork;
    std::wstring title, artist;
    bool available = false, playing = false;
    double position = 0, duration = 0;
    float energy = 0;
    std::array<float, 16> spectrum{};
    std::string app;  // UTF-8 AppUserModelID of the playing program; empty for Lume's own player.
    // Timed lines of the track, shared and immutable; null without lyrics or
    // when position is not the true playback position. The island picks the
    // line itself from position, carried forward while playing.
    LyricCues lyrics;
    // An external player's position is measured, even if its total is unknown.
    // A missing timeline must never be replaced by a clock started by Lume.
    bool positionKnown = false;
    // A player may expose a current caption but no timeline. Keep that text
    // separate from measured cues so play and seek controls remain accurate.
    std::wstring liveLyric, liveLyricNext;
    bool lyricsFullscreen = true;
    int lyricOffsetMs = 0;
    int lyricFontSize = 13;
    bool canSeek = false, canRepeat = false;
    int repeatMode = -1;
    bool estimatedPosition = false;
    bool canControl = false;
    int liked = -1;
    bool canPrevious = false, canNext = false, canToggle = false;
    LyricCues untimedPreview;
    bool localLyricsMissing = false;
    // Exact recording identity from BrimDeck. Do not replace the Windows
    // session ID or command-routing key with a catalogue identifier.
    std::string neteaseSongId, neteaseCover;
};
inline bool LyricSettingsChanged(const Media& a,const Media& b){
    return a.app!=b.app||a.neteaseSongId!=b.neteaseSongId||a.localLyricsMissing!=b.localLyricsMissing||a.positionKnown!=b.positionKnown||a.canSeek!=b.canSeek||a.liked!=b.liked||a.canControl!=b.canControl||
           a.canPrevious!=b.canPrevious||a.canNext!=b.canNext||a.canToggle!=b.canToggle||a.untimedPreview!=b.untimedPreview||
           a.canRepeat!=b.canRepeat||a.repeatMode!=b.repeatMode||a.estimatedPosition!=b.estimatedPosition||
           a.lyrics!=b.lyrics||a.liveLyric!=b.liveLyric||a.liveLyricNext!=b.liveLyricNext||
           a.lyricOffsetMs!=b.lyricOffsetMs||a.lyricFontSize!=b.lyricFontSize||a.lyricsFullscreen!=b.lyricsFullscreen;
}
struct LyricLine {
    std::wstring_view text, next;
    double start = 0, end = 0;
    bool live = false;
    const LyricCue* cue = nullptr;
};
// Views borrow the supplied media. Never cache them across a media update.
// Pass the previous start only during continuous playback of the same cue list.
inline constexpr double LyricStepBack = 1.5;
LyricLine CurrentLyric(const Media& media,double playhead,double previousStart=-1);
inline bool HasLyrics(const Media& media) {
    return media.available&&(!media.liveLyric.empty()||(media.lyrics&&!media.lyrics->empty()));
}
inline bool CaptionOnly(const Media& media) {
    return media.app=="LumaDesk:preview"||media.app=="LumaDesk:caption";
}
enum class Action { Toggle, Previous, Next, ToggleFavorite, CycleRepeat, Focus, CancelFocus, Settings, Close, Tick, ExpansionChanged,
                    MaterialNone, MaterialLiquid, MaterialFrosted, Reset, WeatherSettings, PerformanceSettings, MaterialAcrylic, NotificationSettings };

// Current weather as the island needs it: a bounded projection of the weather
// component's reading. The island never fetches, locates or stores weather.
struct Weather {
    struct Hour {std::wstring label;int temperature=0,code=999;bool isDay=true;};
    bool enabled = false;    // the weather component is running
    bool available = false;  // a reading has arrived
    std::wstring city;       // display name, may already include the district
    std::wstring condition;  // provider condition text
    int temperature = 0;
    bool hasRange = false;   // today's forecast range is known
    int high = 0, low = 0;
    int code = 999;          // WMO weather code, for the glyph
    bool isDay = true;
    bool failed = false;
    std::optional<double> humidity,windSpeed,windDirection,uv,pressure,visibility,apparentTemperature,precipitation;
    std::wstring sunrise,sunset;
    std::array<Hour,6> hourly{};
    std::size_t hours = 0;
};
struct FocusState {
    std::uint64_t deadline;
    unsigned remaining;
    bool finished;
};
class Model final {
public:
    bool Update(Media); // True when the rendered playback state changed.
    const Media& Playback() const { return media_; }
    void StartFocus(std::uint64_t now);
    void CancelFocus();
    bool Tick(std::uint64_t now);
    unsigned RemainingSeconds() const { return focus_.remaining; }
    bool Focusing() const { return focus_.deadline != 0; }
    bool Finished() const { return focus_.finished; }
private:
    Media media_;
    FocusState focus_{};
};
}

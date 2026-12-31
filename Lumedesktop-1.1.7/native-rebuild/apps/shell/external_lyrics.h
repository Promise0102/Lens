#pragma once
#include "core/dynamic_island/island_model.h"
#include "core/music/music_lyrics.h"
#include <memory>
#include <string>
#include <thread>
#include <vector>

namespace lume::shell {

// The line whose time contains position; a gap shorter than a few seconds
// keeps the previous line instead of blinking empty.
std::wstring LyricLineAt(const std::vector<music::LyricLine>& lines, double position);
// The island's timed form of lyric lines (empty lines kept as gaps).
dynamic_island::LyricCues LyricCuesOf(const std::vector<music::LyricLine>& lines);

// YesPlayMusic NetEase text and album thumbnail adapter. Native callers gate
// this on the user's online preference. No player plug-in or account.
class ExternalLyrics final {
public:
    ExternalLyrics();
    ~ExternalLyrics();
    ExternalLyrics(const ExternalLyrics&) = delete;
    ExternalLyrics& operator=(const ExternalLyrics&) = delete;
    // Adds the lyrics to the snapshot (none while loading, without lyrics, or
    // when the position is unknown). Never changes the playback position.
    // Call from one thread.
    const char* Apply(dynamic_island::Media& media);
    dynamic_island::LyricCues Matched() const;
    double Duration() const;
    void ApplyCover(dynamic_island::Media& media);
    void Clear(bool keepCover=false);
private:
    struct Impl;
    std::shared_ptr<Impl> impl_;
    std::thread worker_;
};

}  // namespace lume::shell

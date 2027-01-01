#pragma once
#include "core/dynamic_island/island_ffi.h"
#include <utility>

namespace lume::shell {

// Keep only native string ownership and weak cue identity here. Rust retains
// no references when a player or cue list changes between updates.
class CaptionClock final {
    using Media = dynamic_island::Media;
    using Cues = dynamic_island::LyricCues;
    std::uint64_t session_ = 0;
    std::string app_, id_;
    std::wstring title_, artist_, line_;
    std::weak_ptr<const std::vector<dynamic_island::LyricCue>> rows_;
    dynamic_island::ffi::CaptionState state_{};

public:
    void Clear() { *this = CaptionClock{}; }

    void Apply(Media& media, Cues cues, std::wstring visible, std::uint64_t nowMs) {
        namespace ffi = dynamic_island::ffi;
        media.lyrics.reset();
        media.untimedPreview.reset();
        media.liveLyric.clear();
        media.liveLyricNext.clear();
        if (!media.available || !media.session || media.id.empty()) {
            Clear();
            media.position = 0;
            media.positionKnown = media.estimatedPosition = false;
            return;
        }
        const bool reset = session_ != media.session || id_ != media.id || app_ != media.app ||
                           title_ != media.title || artist_ != media.artist;
        if (reset) {
            session_ = media.session;
            id_ = media.id;
            app_ = media.app;
            title_ = media.title;
            artist_ = media.artist;
        }
        if (cues && cues->empty()) cues.reset();
        const auto result = ffi::lens_caption_step(&state_,
            {nowMs, media.duration, media.position, media.positionKnown, media.estimatedPosition,
             media.playing, reset, rows_.lock() != cues},
            ffi::Borrow(cues), ffi::View(line_), ffi::View(visible));
        visible.resize(result.length);
        rows_ = cues;
        if (line_ != visible) line_ = visible;
        media.position = result.position;
        media.positionKnown = result.known;
        media.estimatedPosition = result.estimated;
        if (result.known) media.lyrics = std::move(cues);
        else media.untimedPreview = std::move(cues);
        if (!media.lyrics) media.liveLyric = std::move(visible);
    }
};

}  // namespace lume::shell

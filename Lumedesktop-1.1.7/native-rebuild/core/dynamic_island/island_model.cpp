#include "core/dynamic_island/island_ffi.h"
#include <algorithm>
#include <utility>

namespace lume::dynamic_island {

std::vector<WordRange> TimedWordRanges(const LyricCue& cue, double end) {
    std::vector<WordRange> ranges(std::min<std::size_t>(cue.words.size(), 192));
    if (!ffi::lens_word_ranges({cue.start, end, ffi::View(cue.text)}, ffi::Borrow(cue.words),
                               ranges.data(), ranges.size())) return {};
    return ranges;
}

LyricLine CurrentLyric(const Media& media, double playhead, double previousStart) {
    const auto selected = ffi::lens_current_lyric(ffi::Borrow(media.lyrics), playhead, previousStart,
        media.lyricOffsetMs, media.available, !media.liveLyric.empty(),
        media.positionKnown || (media.app.empty() && media.duration > 0), media.playing);
    if (!selected.found) return {};
    if (selected.live) return {media.liveLyric, media.liveLyricNext, 0, 0, true};
    const auto& cues = *media.lyrics;
    const auto& row = cues[selected.index];
    const auto next = selected.index + 1;
    return {row.text, next < cues.size() ? std::wstring_view(cues[next].text) : std::wstring_view{},
            row.start, selected.end, false, &row};
}

bool Model::Update(Media media) {
    if (!ffi::lens_valid_media(media.available, media.session, media.id.size())) media = {};
    const auto normalized = ffi::lens_normalize_playback(
        {media.duration, media.position, media.energy, media.spectrum,
         media.lyricOffsetMs, media.lyricFontSize, media.positionKnown}, media.app.empty());
    media.position = normalized.position;
    media.duration = normalized.duration;
    media.energy = normalized.energy;
    media.spectrum = normalized.spectrum;
    media.lyricOffsetMs = normalized.offset;
    media.lyricFontSize = normalized.font;
    if (!normalized.measured) media.lyrics.reset();
    for (auto* text : {&media.title, &media.artist}) text->resize(std::min<std::size_t>(text->size(), 512));
    for (auto* line : {&media.liveLyric, &media.liveLyricNext})
        line->resize(ffi::lens_clean_line(line->data(), line->size()));
    if (media.liveLyric.empty()) media.liveLyricNext.clear();

    // C++ still owns the strings, shared cue lists and cover. Compare them
    // in place and avoid copying artwork across the language boundary.
    const auto& old = media_;
    const bool changed = old.session != media.session || old.id != media.id || old.playing != media.playing ||
        old.available != media.available || old.duration != media.duration ||
        static_cast<std::uint64_t>(old.position) != static_cast<std::uint64_t>(media.position) ||
        old.title != media.title || old.artist != media.artist || old.energy != media.energy ||
        old.spectrum != media.spectrum || LyricSettingsChanged(old, media) || old.artwork != media.artwork;
    media_ = std::move(media);
    return changed;
}

void Model::StartFocus(std::uint64_t now) { focus_ = ffi::lens_focus(focus_, now, 1); }
void Model::CancelFocus() { focus_ = ffi::lens_focus(focus_, 0, 2); }
bool Model::Tick(std::uint64_t now) {
    const auto before = focus_.remaining;
    focus_ = ffi::lens_focus(focus_, now, 0);
    return before != focus_.remaining;
}

}  // namespace lume::dynamic_island

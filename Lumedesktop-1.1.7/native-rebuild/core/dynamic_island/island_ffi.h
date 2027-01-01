#pragma once

#include "core/dynamic_island/island_model.h"

#include <cstddef>
#include <type_traits>

namespace lume::dynamic_island::ffi {

// Views are borrowed only during an FFI call. Row callbacks keep the hot
// playhead lookup logarithmic without flattening or copying the whole song.
struct Text { const wchar_t* ptr; std::size_t size; };
inline Text View(std::wstring_view s) noexcept { return {s.data(), s.size()}; }
struct Timed { double start, end; Text text; };
struct Source {
    const void* data;
    std::size_t count;
    Timed (*read)(const void*, std::size_t) noexcept;
};

template<class T>
inline Source Borrow(const std::vector<T>& rows) noexcept {
    return {rows.data(), rows.size(), [](const void* data, std::size_t i) noexcept -> Timed {
        const auto& row = static_cast<const T*>(data)[i];
        return {row.start, row.end, View(row.text)};
    }};
}
inline Source Borrow(const LyricCues& rows) noexcept {
    return rows ? Borrow(*rows) : Source{};
}

struct Selection { std::size_t index; double end; bool live, found; };
struct Playback {
    double duration, position;
    float energy;
    std::array<float,16> spectrum;
    int offset, font;
    bool measured;
};
struct CaptionState {
    std::uint64_t tick, budget;
    double position, boundary, start, end;
    bool anchored, running, fromText, matched;
};
struct Frame {
    std::uint64_t now;
    double duration, position;
    bool known, estimated, playing, reset, rowsChanged;
};
struct Caption {
    double position;
    std::size_t length;
    bool known, estimated;
};
struct Span { double start, end; float left, right; };
struct ScrollInput {
    double start, end, now;
    std::uint64_t elapsed;
    float width, textWidth, progress;
    bool playing, compact, live, motion;
};
struct Scroll { float travel, edge, progress; bool moving, sweep; };

static_assert(sizeof(wchar_t) == 2 && sizeof(Text) == 16 && sizeof(Timed) == 32);
static_assert(sizeof(Source) == 24 && sizeof(Playback) == 96 && sizeof(CaptionState) == 56);
static_assert(sizeof(Frame) == 32 && sizeof(ScrollInput) == 48 && sizeof(Scroll) == 16);
static_assert(sizeof(WordRange) == 2 * sizeof(std::size_t) && std::is_standard_layout_v<WordRange>);

extern "C" {
bool lens_word_ranges(Timed line, Source words, WordRange* output, std::size_t capacity) noexcept;
Selection lens_current_lyric(Source rows, double playhead, double previous, int offset,
                             bool available, bool live, bool measured, bool playing) noexcept;
bool lens_valid_media(bool available, std::uint64_t session, std::size_t idLength) noexcept;
Playback lens_normalize_playback(Playback input, bool local) noexcept;
std::size_t lens_clean_line(wchar_t* text, std::size_t length) noexcept;
FocusState lens_focus(FocusState state, std::uint64_t now, unsigned action) noexcept;
Caption lens_caption_step(CaptionState* state, Frame frame, Source rows, Text previous, Text visible) noexcept;
float lens_line_progress(double now, double start, double end) noexcept;
Scroll lens_caption_scroll(ScrollInput input, const Span* words, std::size_t count) noexcept;
}

}  // namespace lume::dynamic_island::ffi

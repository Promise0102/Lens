#pragma once
#include "platform/windows/text_util.h"
#include <string_view>

namespace lume::platform::windows::system_media {
// The Rust SMTC worker and the external lyric clients share the same source
// classifier. Bit 0 identifies NetEase, bit 1 permits lyric matching.
extern "C" unsigned lens_smtc_source(const char*, std::size_t);
inline bool LyricPlayer(std::wstring_view source) {
    const auto app = text::Utf8(source);
    return (lens_smtc_source(app.data(), app.size()) & 2u) != 0;
}
struct Capabilities {
    bool canSeek = false, canRepeat = false;
    int repeatMode = -1;
    bool previous = false, next = false, play = false, pause = false, toggle = false;
};
}

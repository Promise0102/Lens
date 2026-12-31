#pragma once
#include <array>
#include <string_view>

namespace lume::platform::windows {
struct OffWorkVoiceCue {
    unsigned startMs;
    std::wstring_view chinese, english;
};

// Timer ticks are one second apart. The final caption stays after the sound ends.
inline constexpr std::array<OffWorkVoiceCue, 6> OffWorkVoiceCues{{
    {0, L"5", L"5"},
    {1000, L"4", L"4"},
    {2000, L"3", L"3"},
    {3000, L"2", L"2"},
    {4000, L"1", L"1"},
    {5000, L"下班啦，今天辛苦了！", L"Time to sign off!"}
}};

inline std::wstring_view OffWorkVoiceCaption(unsigned positionMs, bool english = false) noexcept {
    const OffWorkVoiceCue* cue = &OffWorkVoiceCues.front();
    for (const auto& next : OffWorkVoiceCues) {
        if (next.startMs > positionMs) break;
        cue = &next;
    }
    return english ? cue->english : cue->chinese;
}
}

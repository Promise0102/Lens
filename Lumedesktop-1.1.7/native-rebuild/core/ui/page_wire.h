#pragma once

#include <cstddef>
#include <cstdint>
#include <string>
#include <string_view>

namespace lume::ui::wire {

// Mirrors lens_core::pages. Rust borrows input only during the call and
// writes bounded UTF-8 (or the organizer's raw title) into caller storage.
struct Input {
    const wchar_t* data;
    std::size_t len;
    Input(std::wstring_view value) noexcept : data(value.data()), len(value.size()) {}
};
static_assert(sizeof(wchar_t) == 2 && sizeof(Input) == sizeof(void*) * 2);

template<std::size_t N>
struct Text {
    std::uint16_t len;
    char bytes[N];
    std::string str() const { return {bytes, len}; }
};

} // namespace lume::ui::wire

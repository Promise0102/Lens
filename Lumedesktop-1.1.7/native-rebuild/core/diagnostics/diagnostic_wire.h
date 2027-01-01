#pragma once

#include <cstddef>
#include <string>
#include <string_view>

namespace lume::diagnostics::wire {
// Rust borrows these views only for the synchronous call. Never unwind a
// string allocation failure through the C ABI.
struct Text {
    const char* data;
    std::size_t len;
    Text(std::string_view value) noexcept : data(value.data()), len(value.size()) {}
    Text(const std::string& value) noexcept : Text(std::string_view(value)) {}
};
static_assert(sizeof(Text) == sizeof(void*) * 2);

inline void Copy(void* context, const char* data, std::size_t length) noexcept {
    auto& out = *static_cast<std::string*>(context);
    try { out.assign(data, length); } catch (...) { out.clear(); }
}
}  // namespace lume::diagnostics::wire

#include "platform/windows/organizer/organizer_text.h"
#include "core/organizer/organizer_ffi.h"

namespace lume::platform::windows {
namespace {
using namespace organizer::ffi;
using Wide = View<wchar_t>;
extern "C" {
    void lens_organizer_wide(Text, void*, void (*)(void*, Wide));
    void lens_organizer_utf8(Wide, void*, void (*)(void*, Text));
    void lens_organizer_text_key(Text, bool, void*, void (*)(void*, Text));
}
template<class T>
void Receive(void* ctx, View<T> value) noexcept {
    if (!value.len) return;
    try { static_cast<std::basic_string<T>*>(ctx)->assign(value.data, value.len); }
    catch (...) {}
}
std::string KeyOf(std::string_view input, bool search) {
    std::string result;
    lens_organizer_text_key(Bytes(input), search, &result, Receive<char>);
    return result;
}
}
std::wstring OrganizerWide(std::string_view input) {
    std::wstring result;
    lens_organizer_wide(organizer::ffi::Bytes(input), &result, Receive<wchar_t>);
    return result;
}
std::string OrganizerUtf8(std::wstring_view input) {
    std::string result;
    lens_organizer_utf8({input.data(),input.size()}, &result, Receive<char>);
    return result;
}
std::string OrganizerPathKey(std::string_view input) { return KeyOf(input, false); }
std::string OrganizerSearchKey(std::string_view input) { return KeyOf(input, true); }
}

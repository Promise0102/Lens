#include "core/ui/music_library_protocol.h"
#include "core/ui/page_wire.h"

namespace lume::ui {
namespace {
struct Library {
    std::uint64_t offset, limit;
    bool visible;
    wire::Text<10> action;
    wire::Text<96> id;
};
extern "C" bool lens_page_library(wire::Input, Library*) noexcept;
}
std::optional<MusicLibraryCommand> ParseMusicLibraryCommand(std::wstring_view message) noexcept {
    Library result;
    if (!lens_page_library(message, &result)) return {};
    try {
        return MusicLibraryCommand{result.action.str(), result.id.str(), result.offset, result.limit, result.visible};
    } catch (...) { return {}; }
}
} // namespace lume::ui

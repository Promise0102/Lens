#include "core/ui/wallpaper_page_protocol.h"
#include "core/ui/page_wire.h"
#include "core/wallpaper/wallpaper_id_policy.h"

namespace lume::ui {
namespace {
struct Wallpaper {
    WallpaperAction action;
    int volume;
    std::uint64_t display;
    bool flag;
    wire::Text<96> id;
};
extern "C" bool lens_page_wallpaper(wire::Input, Wallpaper*) noexcept;
}

bool ValidWallpaperId(std::string_view id) noexcept {
    return lume::wallpaper::IsSafeWallpaperId(id);
}

std::optional<WallpaperPageCommand> ParseWallpaperPageJson(std::wstring_view input) noexcept {
    Wallpaper result;
    if (!lens_page_wallpaper(input, &result)) return {};
    try {
        return WallpaperPageCommand{result.action, result.id.str(), result.display, result.volume, result.flag};
    } catch (...) { return {}; }
}
} // namespace lume::ui

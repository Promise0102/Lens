#include "core/ui/page_bridge.h"
#include "core/ui/page_wire.h"
#include "core/organizer/organizer_model.h"

namespace lume::ui {
namespace {
static_assert(organizer::MaxCollections == 64 && organizer::MaxTitleLength == 80);
static_assert(dynamic_island::ExpandedLayoutMaximum == 11032 && weather::SearchCityCapacity == 8192);
static_assert(int(PageCommand::Invalid) == 0 && int(PageCommand::Ready) == 1 &&
    int(PageCommand::MinimizeEnable) == 254 && int(PageCommand::IslandEnable) == 16279 &&
    int(PageCommand::WeatherSearchCityFirst) == 5897964 && int(PageCommand::ManagerHome) == 5908212,
    "PageCommand ABI has changed; update lens_core::pages::commands");

int CityIndex(const char* data, std::size_t len) noexcept {
    const auto index = weather::SearchCityIndex({data, len});
    return index ? static_cast<int>(*index) : -1;
}

struct Rename {
    wire::Text<36> id;
    wire::Text<320> title;
};
extern "C" int lens_page_command(wire::Input, bool, decltype(&CityIndex)) noexcept;
extern "C" bool lens_page_rename(wire::Input, Rename*) noexcept;
}

PageCommand ParsePageCommand(std::wstring_view message) noexcept {
    return static_cast<PageCommand>(lens_page_command(message, false, CityIndex));
}
PageCommand ParsePageJson(std::wstring_view json) noexcept {
    return static_cast<PageCommand>(lens_page_command(json, true, CityIndex));
}
std::optional<OrganizerRenamePageCommand> ParseOrganizerRenamePageJson(std::wstring_view json) noexcept {
    Rename value;
    if (!lens_page_rename(json, &value)) return {};
    try { return OrganizerRenamePageCommand{value.id.str(), value.title.str()}; }
    catch (...) { return {}; }
}

} // namespace lume::ui

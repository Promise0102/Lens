#include "core/calendar/calendar_settings.h"
namespace lume::calendar {
Profile* Preferences::Active() noexcept {
    const auto index = ThemeProfileIndex(theme);
    return index < 0 ? nullptr : &profiles[index];
}
const Profile* Preferences::Active() const noexcept {
    const auto index = ThemeProfileIndex(theme);
    return index < 0 ? nullptr : &profiles[index];
}
extern "C" {
const char* lens_material_name(Material, std::size_t*);
int lens_material_parse(const char*, std::size_t);
bool lens_color_valid(Rgba);
bool lens_profile_valid(const Profile*);
bool lens_calendar_valid(const Preferences*);
bool lens_color_parse(const char*, std::size_t, Rgba*);
std::size_t lens_color_format(Rgba, char*);
}
std::string_view MaterialName(Material material) noexcept {
    std::size_t len = 0;
    const auto* name = lens_material_name(material, &len);
    return {name, len};
}
std::optional<Material> ParseMaterial(std::string_view name) noexcept {
    int index = lens_material_parse(name.data(), name.size());
    return index < 0 ? std::nullopt : std::optional{static_cast<Material>(index)};
}
bool ValidRgba(Rgba value) noexcept { return lens_color_valid(value); }
bool ValidProfile(const Profile& p) noexcept { return lens_profile_valid(&p); }
bool ValidPreferences(const Preferences& value) noexcept { return lens_calendar_valid(&value); }
bool ParseRgba(std::string_view text, Rgba& out) noexcept {
    return lens_color_parse(text.data(), text.size(), &out);
}
std::string FormatRgba(Rgba value) {
    char buffer[9]{};
    const auto count = lens_color_format(value, buffer);
    return {buffer, count};
}
} // namespace lume::calendar

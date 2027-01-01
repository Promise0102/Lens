#pragma once

#include <array>
#include <cstddef>
#include <string_view>

namespace lume::clock {
// From AnalogClassic on they are square card clocks. CityCard shows the time,
// the time zone's city and the date.
// SevenSegment and Pixel are retired: their slots stay so that saved profiles
// keep their places, and a clock still set to one of them shows Simple.
enum class Style { Welfare, Mond, InsideDream, SevenSegment, Pixel, Simple, LargeDate,
                   AnalogClassic, DigitalCard, AnalogMinimal, AnalogSquare, CityCard };
constexpr std::size_t kStyleCount = 12;
constexpr int kMaterialNone = 0;
constexpr int kMaterialLiquid = 1;
constexpr int kMaterialFrosted = 2;
constexpr int kMaterialAcrylic = 3;
constexpr int kMinScalePercent = 40;
struct Appearance {
    int x = 789;
    int y = 348;
    int scale = 100;
    int color = 0xffffff;
    int alpha = 255;
    bool customColor = false;
    bool locked = false;
    int material = kMaterialNone;
    bool legacySize = false;
    // Both zero until the user resizes a card. Explicit dimensions are in DIP.
    int width = 0;
    int height = 0;
};
constexpr int kCardMinExtent = 76;  // A legacy 152-DIP card at the minimum 50% scale.
constexpr int kCardMaxExtent = 720;
constexpr bool ValidCardExtent(int extent) { return extent >= kCardMinExtent && extent <= kCardMaxExtent; }
constexpr float DefaultCardExtent(const Appearance& appearance) {
    return (appearance.legacySize ? 152.0f : 190.0f) * (static_cast<float>(appearance.scale) / 100.0f);
}
constexpr float CardWidth(const Appearance& appearance) {
    return appearance.width ? static_cast<float>(appearance.width) : DefaultCardExtent(appearance);
}
constexpr float CardHeight(const Appearance& appearance) {
    return appearance.height ? static_cast<float>(appearance.height) : DefaultCardExtent(appearance);
}
// Create asks for another time widget; like OpenSettings it is answered by
// the widget's session, not its controller.
enum class ActionType { Enable, SelectStyle, Scale, Position, Color, Lock, Reset, Center, OpenSettings, Material, CenterHorizontal, Create, Bounds, ScaleAndPosition };
struct Action { ActionType type; int value = 0; int secondary = 0; int width = 0; int height = 0; int scale = 0; };
using Profiles = std::array<Appearance, kStyleCount>;
constexpr std::size_t Index(Style style) { return static_cast<std::size_t>(style); }
constexpr bool IsCard(Style style) { return Index(style) >= Index(Style::AnalogClassic) && Index(style) < kStyleCount; }
constexpr int CurrentScalePercent(const Appearance& appearance, Style style) {
    const bool usesLegacyDefault = appearance.legacySize &&
        (!IsCard(style) || (appearance.width == 0 && appearance.height == 0));
    return usesLegacyDefault ? ((appearance.scale * 8 + 50) / 100) * 10 : appearance.scale;
}
constexpr bool Retired(Style style) { return style == Style::SevenSegment || style == Style::Pixel; }
// The style shown for a saved one. Names still parse to their own slot: the
// settings file lists a profile under every name, retired ones included.
constexpr Style Shown(Style style) { return Retired(style) ? Style::Simple : style; }
constexpr bool ShowsSeconds(Style style) {
    return style == Style::Simple || style == Style::LargeDate ||
        style == Style::AnalogClassic || style == Style::AnalogMinimal || style == Style::AnalogSquare;
}
constexpr bool ValidMaterial(Style style, int material) {
    return Index(style) < kStyleCount && material >= kMaterialNone && material <= kMaterialAcrylic;
}
extern "C" int lens_clock_style(const char*,std::size_t);
extern "C" const char* lens_clock_name(Style);
extern "C" void lens_clock_defaults(Appearance*);
inline bool ValidStyle(std::string_view value) {return lens_clock_style(value.data(),value.size())>=0;}
inline Profiles DefaultProfiles() {
    Profiles profiles{};
    lens_clock_defaults(profiles.data());
    return profiles;
}
inline Style ParseStyle(std::string_view value) {
    const auto index=lens_clock_style(value.data(),value.size());
    return index<0?Style::Welfare:static_cast<Style>(index);
}
inline const char* StyleName(Style style) {return lens_clock_name(style);}
extern "C" bool lens_clock_valid(const Appearance*);
inline bool ValidAppearance(const Appearance& value) {
    return lens_clock_valid(&value);
}
}  // namespace lume::clock

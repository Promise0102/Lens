#include "core/ui/application_settings_page_protocol.h"
#include "core/ui/page_wire.h"

namespace lume::ui {
namespace {
struct Settings {
    ApplicationSettingsAction action;
    int scale;
    unsigned game;
    bool flag;
    wire::Text<5> language;
    wire::Text<11> theme;
    wire::Text<7> behaviors[6];
    wire::Text<7> gameBehavior;
};
extern "C" bool lens_page_settings(wire::Input, Settings*) noexcept;
}
std::optional<ApplicationSettingsPageCommand> ParseApplicationSettingsPageJson(std::wstring_view input) noexcept {
    Settings result;
    if (!lens_page_settings(input, &result)) return {};
    try {
        ApplicationSettingsPageCommand command;
        command.action = result.action;
        command.language = result.language.str();
        command.uiTheme = result.theme.str();
        command.flag = result.flag;
        command.scalePercent = result.scale;
        command.gameIndex = result.game;
        command.gameBehavior = result.gameBehavior.str();
        if (command.action == ApplicationSettingsAction::PerformanceSettings) {
            auto& settings = command.performanceSettings;
            settings.focusBehavior = result.behaviors[0].str();
            settings.maximizedBehavior = result.behaviors[1].str();
            settings.fullscreenBehavior = result.behaviors[2].str();
            settings.audioBehavior = result.behaviors[3].str();
            settings.displayOffBehavior = result.behaviors[4].str();
            settings.batteryBehavior = result.behaviors[5].str();
        }
        return command;
    } catch (...) { return {}; }
}
} // namespace lume::ui

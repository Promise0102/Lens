#include "core/ui/application_settings_page_protocol.h"
#include "core/ui/page_wire.h"

namespace lume::ui {
namespace {
struct Settings {
    ApplicationSettingsAction action;
    int scale;
    unsigned game;
    bool flag, restart;
    wire::Text<5> language;
    wire::Text<11> theme;
    wire::Text<6> behaviors[5];
    wire::Text<11> policy;
    wire::Text<10> algorithm;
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
        if (command.action == ApplicationSettingsAction::PerformanceSettings) {
            auto& settings = command.performanceSettings;
            settings.fullscreenBehavior = result.behaviors[0].str();
            settings.focusBehavior = result.behaviors[1].str();
            settings.batteryBehavior = result.behaviors[2].str();
            settings.powerSaverBehavior = result.behaviors[3].str();
            settings.remoteDesktopBehavior = result.behaviors[4].str();
            settings.restartAfterLockScreen = result.restart;
            settings.displayPausePolicy = result.policy.str();
            settings.algorithm = result.algorithm.str();
        }
        return command;
    } catch (...) { return {}; }
}
} // namespace lume::ui

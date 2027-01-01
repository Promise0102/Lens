#pragma once
#include "core/ui/page_bridge.h"
#include "core/desktop_icons/desktop_icons_policy.h"
#include "core/taskbar/taskbar_state.h"
#include "core/minimize_animation/minimize_animation.h"
#include <cstddef>
#include <optional>

namespace lume::ui {
// Pass domain-relative ordinals only. Adding unrelated page commands leaves
// the native WebView protocol and the Rust command table unchanged.
extern "C" bool lens_taskbar_edit(taskbar::Preferences*, int);
extern "C" bool lens_icons_edit(desktop_icons::Preferences*, int);
static_assert(int(PageCommand::IconsDelayFirst)-int(PageCommand::IconsEnable)==7 &&
              int(PageCommand::IconsDelayLast)-int(PageCommand::IconsEnable)==64 &&
              int(PageCommand::TaskbarReset)-int(PageCommand::TaskbarEnable)==8);
inline std::optional<taskbar::Preferences> TaskbarPreferencesForPage(
    PageCommand command,taskbar::Preferences next) {
    if (command<PageCommand::TaskbarEnable || command>PageCommand::TaskbarReset) return {};
    if (!lens_taskbar_edit(&next,int(command)-int(PageCommand::TaskbarEnable))) return {};
    return next;
}
inline std::optional<desktop_icons::Preferences> IconsPreferencesForPage(
    PageCommand command,desktop_icons::Preferences next) {
    if (command<PageCommand::IconsEnable || command>PageCommand::IconsDelayLast) return {};
    if (!lens_icons_edit(&next,int(command)-int(PageCommand::IconsEnable))) return {};
    return next;
}
extern "C" bool lens_minimize_edit(minimize_animation::Preferences*, int);
static_assert(sizeof(minimize_animation::Preferences)==24 &&
              offsetof(minimize_animation::Preferences, durationMs)==4 &&
              offsetof(minimize_animation::Preferences, unhideDurationMs)==12 &&
              offsetof(minimize_animation::Preferences, engine)==16 &&
              offsetof(minimize_animation::Preferences, close)==21 &&
              int(PageCommand::MinimizeDurationFirst)-int(PageCommand::MinimizeEnable)==13 &&
              int(PageCommand::MinimizeUnhideDurationFirst)-int(PageCommand::MinimizeEnable)==1964 &&
              int(PageCommand::MinimizeUnhideDurationLast)-int(PageCommand::MinimizeEnable)==6964);
inline std::optional<minimize_animation::Preferences> MinimizePreferencesForPage(
    PageCommand command,minimize_animation::Preferences next) {
    if(command<PageCommand::MinimizeEnable || command>PageCommand::MinimizeUnhideDurationLast) return {};
    if(!lens_minimize_edit(&next,int(command)-int(PageCommand::MinimizeEnable))) return {};
    return next;
}
}

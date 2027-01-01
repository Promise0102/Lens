#include "core/calendar/calendar_controller.h"
#include <utility>
namespace lume::calendar {
static_assert(sizeof(Preferences) == 400 && sizeof(Action) == 24 && kThemeCount == 8);
extern "C" bool lens_calendar_edit(Preferences*, const Action*, bool, const Preferences*);
CalendarController::CalendarController(Preferences initial, ICalendarRuntime& runtime, Save save)
    : state_(std::move(initial)), runtime_(runtime), save_(std::move(save)) {}
bool CalendarController::Restore() {
    if (!ValidPreferences(state_)) { error_ = ControllerError::Invalid; return false; }
    const bool ok = runtime_.Apply(state_);
    error_ = ok ? ControllerError::None : ControllerError::Runtime;
    return ok;
}
bool CalendarController::Handle(Action action) {
    error_ = ControllerError::Invalid;
    if (!ValidPreferences(state_)) return false;
    auto next = state_;
    const bool useCurrentPosition = action.type == ActionType::SelectTheme && state_.enabled &&
        ThemeProfileIndex(static_cast<Theme>(action.value)) >= 0 && runtime_.IsRunning();
    static const Preferences defaults;
    if (!lens_calendar_edit(&next, &action, useCurrentPosition, &defaults) || !ValidPreferences(next)) return false;
    const bool applied = action.type == ActionType::Reset ? runtime_.ApplyReset(next) :
        action.type == ActionType::SelectTheme ? runtime_.ApplyTheme(next,useCurrentPosition) :
        action.type == ActionType::Bounds || action.type == ActionType::Size ? runtime_.ApplyBounds(next) : runtime_.Apply(next);
    if (!applied) {
        error_ = runtime_.ApplyRollback(state_) ? ControllerError::Runtime : ControllerError::Rollback;
        return false;
    }
    if (!save_ || !save_(next)) {
        error_ = runtime_.ApplyRollback(state_) ? ControllerError::Save : ControllerError::Rollback;
        return false;
    }
    state_ = std::move(next);
    error_ = ControllerError::None;
    return true;
}
void CalendarController::Shutdown() { runtime_.Shutdown(); }
}

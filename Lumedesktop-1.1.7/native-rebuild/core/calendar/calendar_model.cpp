#include "core/calendar/calendar_model.h"
#include <type_traits>

namespace lume::calendar {
static_assert(std::is_standard_layout_v<CalendarModel> && sizeof(CalendarModel) == 712);
enum class Change { Init, Month, Step, Select, Move, Theme, Today, Home };
extern "C" bool lens_calendar_change(CalendarModel*, Change, Date = {}, int = 0) noexcept;
extern "C" void lens_calendar_summary(const CalendarModel*, Date*) noexcept;

CalendarModel::CalendarModel(Date today, Theme theme) noexcept : theme_{} {
    lens_calendar_change(this, Change::Init, today, static_cast<int>(theme));
}
Date CalendarModel::SummaryDate() const noexcept {
    Date summary;
    lens_calendar_summary(this, &summary);
    return summary;
}
bool CalendarModel::SetMonth(int year, int month) noexcept {
    return lens_calendar_change(this, Change::Month, {year, month, 1});
}
bool CalendarModel::StepMonth(int offset) noexcept {
    return lens_calendar_change(this, Change::Step, {}, offset);
}
bool CalendarModel::SelectDate(Date date) noexcept {
    return lens_calendar_change(this, Change::Select, date);
}
bool CalendarModel::MoveSelection(int offset) noexcept {
    return lens_calendar_change(this, Change::Move, {}, offset);
}
bool CalendarModel::SetTheme(Theme theme) noexcept {
    return lens_calendar_change(this, Change::Theme, {}, static_cast<int>(theme));
}
bool CalendarModel::UpdateToday(Date today) noexcept {
    return lens_calendar_change(this, Change::Today, today);
}
void CalendarModel::ReturnToToday() noexcept { lens_calendar_change(this, Change::Home); }
}  // namespace lume::calendar

#include "platform/windows/calendar/calendar_todo_form_layout.h"
#include <algorithm>
namespace lume::platform::windows {
static_assert(sizeof(CalendarTodoFormLayout)==196);
extern "C" {
void lens_calendar_form(float,float,CalendarTodoFormLayout*) noexcept;
float lens_calendar_reveal(const CalendarTodoFormLayout*,float,CalendarRect) noexcept;
CalendarRect lens_calendar_popup(CalendarRect,CalendarRect,float,float) noexcept;
int lens_calendar_weeks(int,int) noexcept;
}
float CalendarTodoFormLayout::MaximumScroll() const noexcept { return std::max(0.f,contentHeight-viewport.height); }
float CalendarTodoFormLayout::ScrollToReveal(float scroll,CalendarRect control) const noexcept {
    return lens_calendar_reveal(this,scroll,control);
}
CalendarTodoFormLayout CalculateTodoFormLayout(float w,float h) noexcept {
    CalendarTodoFormLayout out;
    lens_calendar_form(w,h,&out);
    return out;
}
CalendarRect PlaceTodoPicker(CalendarRect host,CalendarRect anchor,float w,float h) noexcept {
    return lens_calendar_popup(host,anchor,w,h);
}
int TodoPickerWeekCount(int year,int month) noexcept {return lens_calendar_weeks(year,month);}
float TodoDatePickerHeight(int year,int month,bool monthView) noexcept {
    return monthView?243.f:161.f+29.f*static_cast<float>(TodoPickerWeekCount(year,month));
}
}

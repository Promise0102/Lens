#include "platform/windows/calendar/calendar_layout.h"
namespace lume::platform::windows {
static_assert(sizeof(CalendarLayout)==1120);
extern "C" {
void lens_calendar_layout(calendar::Theme,float,float,float,bool,calendar::BoardView,int,CalendarLayout*) noexcept;
int lens_calendar_hit(const CalendarLayout*,float,float,int*) noexcept;
CalendarRect lens_calendar_mark(const CalendarLayout*,int) noexcept;
}
CalendarLayout CalculateCalendarLayout(calendar::Theme theme,float w,float h,float title,bool agenda,calendar::BoardView view,int rows) noexcept {
    CalendarLayout out;
    lens_calendar_layout(theme,w,h,title,agenda,view,rows,&out);
    return out;
}
CalendarHit CalendarLayout::HitTest(float x,float y) const noexcept {
    CalendarHit hit;
    hit.kind=static_cast<CalendarHitKind>(lens_calendar_hit(this,x,y,&hit.day));
    return hit;
}
CalendarRect CalendarLayout::Highlight(int index) const noexcept {return lens_calendar_mark(this,index);}
}

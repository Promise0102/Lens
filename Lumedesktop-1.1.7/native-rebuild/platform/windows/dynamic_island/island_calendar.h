#pragma once
#include "core/calendar/calendar_date.h"
#include "platform/windows/dynamic_island/island_paint.h"

namespace lume::platform::windows::island_paint {
struct CalendarTransition { double start=-1; int direction=1; calendar::Date from; };
struct Calendar {
    calendar::Date selected{0,0,0},month{0,0,0};
    CalendarTransition monthMotion,dayMotion;
    double pillAt=-1,wheelAt=-1;
    bool pill=false;
};
struct LunarInfo { Text lunar,mark; bool festival; };
struct CalendarView {
    void* ctx;
    LunarInfo (*lookup)(void*,calendar::Date) noexcept;
    Text condition;
    calendar::Date today;
    int temperature,low,high,code;
    float slide,hot[32],prev,next,back;
    bool english,weather,day,range;
};
struct CalendarHit { WidgetRect area; int id; };
struct CalendarHits { CalendarHit values[35]; unsigned count; };
struct TodoText { Text title,time; unsigned color; bool completed; };
struct TodoView {
    const void* rows;
    std::size_t count,done;
    TodoText (*read)(const void*,std::size_t) noexcept;
    float scroll,newHot,toggle[6],edit[6];
    bool writable,english;
};
struct TodoHit { WidgetRect area; int id; unsigned row; };
struct TodoHits { TodoHit values[13]; unsigned count; };
static_assert(sizeof(Calendar)==96 && sizeof(CalendarView)==208 && sizeof(LunarInfo)==40 && sizeof(CalendarHits)==704);
static_assert(sizeof(TodoText)==40 && sizeof(TodoView)==96 && sizeof(TodoHits)==316);
extern "C" {
void lens_island_calendar_reset(Calendar*,calendar::Date) noexcept;
bool lens_island_calendar_action(Calendar*,calendar::Date,int hit,int wheel,double now,bool animate,bool almanac) noexcept;
bool lens_island_calendar_active(const Calendar*,double now) noexcept;
CalendarHits lens_island_calendar(Canvas,Calendar*,const CalendarView*,WidgetRect,float alpha,double now,bool animate) noexcept;
TodoHits lens_island_todos(Canvas,WidgetRect,const TodoView*,float alpha) noexcept;
float lens_island_todo_scroll(std::size_t rows,float current,int delta) noexcept;
}
} // namespace lume::platform::windows::island_paint

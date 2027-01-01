#include "core/calendar/calendar_date.h"

namespace lume::calendar {
static_assert(sizeof(Date) == 12 && sizeof(DayCell) == 16);
extern "C" {
int lens_month_length(int, int) noexcept;
bool lens_date_valid(Date) noexcept;
int lens_date_weekday(Date) noexcept;
int lens_date_day_of_year(Date) noexcept;
int lens_date_epoch(Date) noexcept;
bool lens_date_add(Date, int, Date*) noexcept;
void lens_month_grid(int, int, Date, int, DayCell*) noexcept;
}
int DaysInMonth(int year, int month) noexcept { return lens_month_length(year, month); }
bool IsValidDate(Date date) noexcept { return lens_date_valid(date); }
int Weekday(Date date) noexcept { return lens_date_weekday(date); }
int DayOfYear(Date date) noexcept { return lens_date_day_of_year(date); }
int DaysSinceUnixEpoch(Date date) noexcept { return lens_date_epoch(date); }
std::optional<Date> AddDays(Date date, int offset) noexcept {
    Date result;
    return lens_date_add(date, offset, &result) ? std::optional{result} : std::nullopt;
}
std::array<DayCell, 42> MonthGrid(int year, int month, Date today, int weekStartsOn) noexcept {
    std::array<DayCell, 42> grid{};
    lens_month_grid(year, month, today, weekStartsOn, grid.data());
    return grid;
}
}  // namespace lume::calendar

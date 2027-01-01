#include "core/todo/todo_time.h"
#include "core/todo/time_port.h"

namespace lume::todo {
using bridge::Port;
using bridge::Timing;
extern "C" {
bool lens_local_valid(const LocalDateTime*) noexcept;
bool lens_time_add(Millis, Millis, Millis*) noexcept;
bool lens_time_resolve(Port, const LocalDateTime*, Millis*);
bool lens_time_valid(Port, Millis);
bool lens_schedule_valid(Port, Schedule);
bool lens_schedule_default(Port, calendar::Date, Millis, Schedule*);
bool lens_schedule_move(Port, Schedule, Millis, Schedule*);
bool lens_schedule_day(Port, Timing, calendar::Date*);
void lens_task_reminder(Timing, ReminderDraft*);
bool lens_repeat_time(Port, Millis, Recurrence, Millis*);
}
bool operator==(const LocalDateTime &a, const LocalDateTime &b) noexcept {
    return a.date == b.date && a.hour == b.hour && a.minute == b.minute && a.second == b.second &&
           a.millisecond == b.millisecond;
}
bool ValidLocal(const LocalDateTime &x) noexcept { return lens_local_valid(&x); }
std::optional<Millis> CheckedAdd(Millis a, Millis b) noexcept {
    Millis out = 0;
    return lens_time_add(a, b, &out) ? std::optional{out} : std::nullopt;
}
std::optional<Millis> ResolveLocal(const LocalDateTime &x, const ILocalTimePort &port) {
    Millis out = 0;
    return lens_time_resolve({&port}, &x, &out) ? std::optional{out} : std::nullopt;
}
bool ValidTimestamp(Millis x, const ILocalTimePort &port) { return lens_time_valid({&port}, x); }
bool ValidSchedule(Schedule x, const ILocalTimePort &port) { return lens_schedule_valid({&port}, x); }
std::optional<Schedule> DefaultSchedule(calendar::Date date, Millis now, const ILocalTimePort &port) {
    Schedule out;
    return lens_schedule_default({&port}, date, now, &out) ? std::optional{out} : std::nullopt;
}
std::optional<Schedule> MoveScheduleStart(Schedule value, Millis start, const ILocalTimePort &port) {
    Schedule out;
    return lens_schedule_move({&port}, value, start, &out) ? std::optional{out} : std::nullopt;
}
std::optional<calendar::Date> GroupDay(const TaskView &task, const ILocalTimePort &port) {
    calendar::Date out;
    return lens_schedule_day({&port}, Timing(task), &out) ? std::optional{out} : std::nullopt;
}
ReminderDraft ReminderFor(const TaskView &task) {
    ReminderDraft out;
    lens_task_reminder(Timing(task), &out);
    return out;
}
std::optional<Millis> NextOccurrence(Millis value, Recurrence recurrence, const ILocalTimePort &port) {
    Millis out = 0;
    return lens_repeat_time({&port}, value, recurrence, &out) ? std::optional{out} : std::nullopt;
}
} // namespace lume::todo

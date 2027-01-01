#include "core/todo/todo_model.h"
#include "core/todo/todo_time.h"
#include "core/todo/task_port.h"
#include <exception>
#include <iterator>
#include <algorithm>

namespace lume::todo {
namespace {
extern "C" bool lens_task_length(const char*, std::size_t, std::size_t);
extern "C" void lens_task_trim(const char*, std::size_t, std::size_t*, std::size_t*);
} // namespace
bool ValidUtf8Length(const std::string &text, std::size_t maximum) noexcept {
    return lens_task_length(text.data(), text.size(), maximum);
}
std::string Trim(const std::string &text) {
    std::size_t start = 0, count = text.size();
    lens_task_trim(text.data(), text.size(), &start, &count);
    return text.substr(start, count);
}
void RefreshView(TaskRecord &task, const ILocalTimePort &port) {
    task.view.day = GroupDay(task.view, port);
    task.view.reminder = ReminderFor(task.view);
    task.view.recurrence = task.recurrence;
}
namespace {
using bridge::Port;
using bridge::Timing;
enum class Window { Until, Days, Reminders };
struct Projection {
    const TaskView& source;
    std::vector<TaskView> rows;
    std::exception_ptr failure;
    static bool Emit(Projection* p, const Timing* time, const calendar::Date* day, const ReminderDraft* reminder) {
        try {
            auto& row = p->rows.emplace_back(p->source);
            time->Apply(row);
            if (day) row.day = *day; else row.day.reset();
            row.reminder = *reminder;
            row.projected = true;
            return true;
        } catch (...) {
            p->failure = std::current_exception();
            return false;
        }
    }
};
extern "C" {
bool lens_next_instance(Port, Timing*, Recurrence, const Millis*);
void lens_project(Port, Timing, Recurrence, Window, Millis, std::size_t, const calendar::Date*, Projection*,
                  decltype(&Projection::Emit));

}
std::vector<TaskView> Project(const TaskView& task, const ILocalTimePort& port, Window window, Millis until,
                              std::size_t count, const calendar::Date* days = nullptr) {
    if (!task.recurrence || !task.dueAt || task.completed || task.deletedAt || task.projected) return {};
    Projection projection{task,{},{}};
    lens_project({&port}, Timing(task), *task.recurrence, window, until, count, days, &projection, Projection::Emit);
    if (projection.failure) std::rethrow_exception(projection.failure);
    return std::move(projection.rows);
}
} // namespace
std::optional<TaskView> NextInstance(const TaskView &task, const Recurrence &recurrence, const ILocalTimePort &port) {
    Timing time(task);
    if (!lens_next_instance({&port}, &time, recurrence, nullptr)) return {};
    auto next = task;
    time.Apply(next);
    next.day = GroupDay(next, port);
    next.reminder = ReminderFor(next);
    return next;
}
std::vector<TaskView> ProjectOccurrences(const TaskView& task, Millis until, std::size_t limit, const ILocalTimePort& port) {
    return Project(task, port, Window::Until, until, limit);
}
std::vector<TaskView> ProjectOccurrencesForDays(const TaskView& task, const std::vector<calendar::Date>& days, const ILocalTimePort& port) {
    return Project(task, port, Window::Days, 0, days.size(), days.data());
}
void AppendReminderOccurrences(std::vector<TaskView>& tasks, Millis now, const ILocalTimePort& port) {
    const auto count = tasks.size();
    for (std::size_t i = 0; i < count; ++i) {
        auto rows = Project(tasks[i], port, Window::Reminders, now, 0);
        tasks.insert(tasks.end(), std::make_move_iterator(rows.begin()), std::make_move_iterator(rows.end()));
    }
}
namespace {
using Output = std::vector<TaskRecord>;
bool Collect(Output* records, const bridge::Record* record) {
    try { records->push_back(record->Copy()); return true; } catch (...) { return false; }
}
extern "C" {
Error lens_todo_patch(const bridge::Record*, const bridge::Edit*, bool, Port, Output*, decltype(&Collect));
Error lens_todo_complete(const bridge::Record*, Millis, storage::Text, Port, Output*, decltype(&Collect));
}
} // namespace
Error ApplyPatch(TaskRecord& target, const TaskPatch& patch, bool creating, const ILocalTimePort& port) {
    bridge::Buffer buffer;
    const bridge::Record record(target, buffer);
    std::vector<bridge::Step> steps;
    const bridge::Edit edit(patch, steps);
    Output rows;
    const auto error = lens_todo_patch(&record, &edit, creating, {&port}, &rows, Collect);
    if (error == Error::None) target = std::move(rows.front());
    return error;
}
Error CompleteTask(TaskRecord& target, Millis now, const std::string& nextId, std::optional<TaskRecord>& next,
                   const ILocalTimePort& port) {
    bridge::Buffer buffer;
    const bridge::Record record(target, buffer);
    Output rows;
    const auto error = lens_todo_complete(&record, now, storage::Text(nextId), {&port}, &rows, Collect);
    if (error == Error::None) {
        target = std::move(rows.front());
        if (rows.size() == 2) next = std::move(rows.back());
        else next.reset();
    }
    return error;
}
} // namespace lume::todo

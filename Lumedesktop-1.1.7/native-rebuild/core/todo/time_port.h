#pragma once
#include "core/todo/todo_types.h"

// Only the injected local-time adapter crosses into the native host. All
// date arithmetic, validation and recurrence decisions live in lens-core.
namespace lume::todo::bridge {
template<class T> bool Copy(const std::optional<T>& value, T* out) {
    if (!value) return false;
    *out = *value;
    return true;
}
struct Port {
    const ILocalTimePort* context;
    bool (*toLocal)(const ILocalTimePort*, Millis, LocalDateTime*) = [](const ILocalTimePort* p, Millis t, LocalDateTime* out) {
        try { return Copy(p->ToLocal(t), out); } catch (...) { return false; }
    };
    bool (*fromLocal)(const ILocalTimePort*, const LocalDateTime*, Millis*) = [](const ILocalTimePort* p, const LocalDateTime* t, Millis* out) {
        try { return Copy(p->FromLocal(*t), out); } catch (...) { return false; }
    };
};
struct Timing {
    Millis due, reminder;
    Schedule schedule;
    bool hasDue, hasReminder, scheduled, deleted;

    explicit Timing(const TaskView& v) :
        due(v.dueAt.value_or(0)), reminder(v.reminderAt.value_or(0)), schedule(v.schedule.value_or(Schedule{})),
        hasDue(v.dueAt.has_value()), hasReminder(v.reminderAt.has_value()),
        scheduled(v.schedule.has_value()), deleted(v.deletedAt.has_value()) {}
    void Apply(TaskView& v) const {
        if (hasDue) v.dueAt = due;
        if (hasReminder) v.reminderAt = reminder; else v.reminderAt.reset();
        if (scheduled) v.schedule = schedule;
    }
};
static_assert(sizeof(Port) == 24 && sizeof(Timing) == 40 && sizeof(LocalDateTime) == 28 &&
    sizeof(Schedule) == 16 && sizeof(ReminderDraft) == 32 && sizeof(Recurrence) == 8);
} // namespace lume::todo::bridge

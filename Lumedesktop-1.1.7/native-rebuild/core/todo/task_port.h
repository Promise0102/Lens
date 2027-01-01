#pragma once
#include "core/todo/file_port.h"
#include "core/todo/time_port.h"
#include "core/todo/todo_state.h"

// Borrowed descriptors. The strings and optionals point into a live host
// object or a Rust callback. Only the descriptors for nested arrays need
// separate backing storage on the host.
namespace lume::todo::bridge {
using storage::Text;
using storage::Slice;
template<class T> const T* Ptr(const std::optional<T>& v) { return v ? &*v : nullptr; }
struct Step {
    Text id, title;
    bool completed;
};
inline Slice<Step> Steps(const std::vector<Subtask>& items, std::vector<Step>& buffer) {
    buffer.reserve(items.size());
    for (const auto& item : items)
        buffer.push_back({Text(item.id), Text(item.title), item.completed});
    return Slice<Step>(buffer);
}
inline std::vector<Subtask> CopySteps(Slice<Step> items) {
    std::vector<Subtask> out;
    out.reserve(items.count);
    for (std::size_t i = 0; i < items.count; ++i) {
        const auto& s = items.data[i];
        out.push_back({s.id.Copy(), s.title.Copy(), s.completed});
    }
    return out;
}
struct View {
    Text id, title, notes;
    Timing time;
    ReminderDraft reminder;
    Slice<Step> steps;
    Millis created, updated, revision, deleted;
    calendar::Date day;
    Color color;
    Recurrence repeat;
    bool hasDay, hasRepeat, completed, projected;

    View(const TaskView& t, std::vector<Step>& buffer)
        : id(t.id), title(t.title), notes(t.notes), time(t), reminder(t.reminder), steps(Steps(t.subtasks, buffer)),
          created(t.createdAt), updated(t.updatedAt), revision(t.revision), deleted(t.deletedAt.value_or(0)),
          day(t.day.value_or(calendar::Date{})), color(t.color), repeat(t.recurrence.value_or(Recurrence{})),
          hasDay(bool(t.day)), hasRepeat(bool(t.recurrence)), completed(t.completed), projected(t.projected) {}

    TaskView Copy() const {
        TaskView t;
        t.id = id.Copy(); t.title = title.Copy(); t.notes = notes.Copy();
        time.Apply(t);
        t.reminder = reminder;
        t.subtasks = CopySteps(steps);
        t.createdAt = created; t.updatedAt = updated; t.revision = revision;
        if (time.deleted) t.deletedAt = deleted;
        if (hasDay) t.day = day;
        t.color = color;
        if (hasRepeat) t.recurrence = repeat;
        t.completed = completed; t.projected = projected;
        return t;
    }
};
struct Buffer {
    std::vector<Step> steps;
    std::vector<Text> tags;
};
struct Record {
    View view;
    Text metadata;
    Slice<Text> tags;
    double sortKey;
    Millis completedAt;
    bool hasCompleted, resetSteps, stepsChanged, repeatChanged;

    Record(const TaskRecord& r, Buffer& buffer)
        : view(r.view, buffer.steps), metadata(r.preservedJson), sortKey(r.sortKey),
          completedAt(r.completedAt.value_or(0)), hasCompleted(bool(r.completedAt)),
          resetSteps(r.resetSubtasks), stepsChanged(r.subtasksChanged), repeatChanged(r.recurrenceChanged) {
        view.hasRepeat = bool(r.recurrence);
        view.repeat = r.recurrence.value_or(Recurrence{});
        for (const auto& tag : r.tags) buffer.tags.emplace_back(tag);
        tags = Slice<Text>(buffer.tags);
    }
    TaskRecord Copy() const {
        TaskRecord r;
        r.view = view.Copy();
        r.recurrence = r.view.recurrence;
        r.preservedJson = metadata.Copy();
        for (std::size_t i = 0; i < tags.count; ++i) r.tags.push_back(tags.data[i].Copy());
        r.sortKey = sortKey;
        if (hasCompleted) r.completedAt = completedAt;
        r.resetSubtasks = resetSteps;
        r.subtasksChanged = stepsChanged;
        r.recurrenceChanged = repeatChanged;
        return r;
    }
};
struct Edit {
    Text title, notes;
    const Schedule* schedule;
    const Color* color;
    const ReminderDraft* reminder;
    const Recurrence* repeat;
    Slice<Step> steps;
    bool hasRepeat, hasSteps;

    Edit(const TaskPatch& p, std::vector<Step>& buffer)
        : title(p.title ? Text(*p.title) : Text{}), notes(p.notes ? Text(*p.notes) : Text{}),
          schedule(Ptr(p.schedule)), color(Ptr(p.color)), reminder(Ptr(p.reminder)),
          repeat(p.recurrence ? Ptr(*p.recurrence) : nullptr), hasRepeat(bool(p.recurrence)), hasSteps(bool(p.subtasks)) {
        if (p.subtasks) steps = Steps(*p.subtasks, buffer);
    }
    void Apply(TaskPatch& p) const {
        if (title.data) p.title = title.Copy();
        if (notes.data) p.notes = notes.Copy();
        if (schedule) p.schedule = *schedule;
        if (color) p.color = *color;
        if (reminder) p.reminder = *reminder;
        if (hasRepeat) p.recurrence = repeat ? std::optional<Recurrence>(*repeat) : std::nullopt;
        if (hasSteps) p.subtasks = CopySteps(steps);
    }
};
static_assert(sizeof(Step) == 40 && sizeof(View) == 200 && sizeof(Record) == 256 && sizeof(Edit) == 88);
} // namespace lume::todo::bridge

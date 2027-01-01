#include "platform/windows/calendar/calendar_todo_draft.h"
#include "core/todo/todo_model.h"
#include "core/todo/task_port.h"
namespace lume::platform::windows {
extern "C" {
bool lens_calendar_draft_move(todo::bridge::Port,const todo::Schedule*,const todo::LocalDateTime*,const todo::LocalDateTime*,
    const todo::LocalDateTime*,todo::Schedule*) noexcept;
todo::Error lens_calendar_draft_validate(todo::bridge::Port,const todo::Schedule*,const todo::LocalDateTime*,const todo::LocalDateTime*,
    storage::Text,storage::Text,const todo::ReminderDraft*,todo::Schedule*) noexcept;
}
CalendarTodoDraft::CalendarTodoDraft(const todo::ILocalTimePort &time,todo::Command seed,todo::Millis now,
 const std::optional<todo::TaskView> &existing):time_(time),seed_(std::move(seed)) {
    if(existing) {title=existing->title;notes=existing->notes;color=existing->color;reminder=existing->reminder;previous_=existing->schedule;
        recurrence=originalRecurrence_=existing->recurrence;}
    else {reminder={todo::ReminderKind::Relative,600000,0,false};reminderChanged_=true;}
    if(seed_.patch.title)title=*seed_.patch.title;
    if(seed_.patch.notes)notes=*seed_.patch.notes;
    if(seed_.patch.color)color=*seed_.patch.color;
    if(seed_.patch.reminder){reminder=*seed_.patch.reminder;reminderChanged_=true;}
    if(seed_.patch.schedule)previous_=seed_.patch.schedule;
    if(seed_.patch.recurrence)recurrence=*seed_.patch.recurrence;
    if(!previous_) {
        const auto local=time_.ToLocal(now);
        if(local)previous_=todo::DefaultSchedule(existing&&existing->day?*existing->day:local->date,now,time_);
    }
    if(previous_){start=time_.ToLocal(previous_->startAt);end=time_.ToLocal(previous_->endAt);}
}
bool CalendarTodoDraft::SetStart(todo::LocalDateTime value) {
    using todo::bridge::Ptr;
    todo::Schedule moved;
    const bool valid=lens_calendar_draft_move({&time_},Ptr(previous_),Ptr(start),Ptr(end),&value,&moved);
    start=value;
    if(!valid)return false;
    previous_=moved;end=time_.ToLocal(moved.endAt);return true;
}
todo::Error CalendarTodoDraft::Build(todo::Command &out) const {
    using todo::bridge::Ptr;
    const auto cleanTitle=todo::Trim(title),cleanNotes=todo::Trim(notes);
    todo::Schedule timing;
    const auto error=lens_calendar_draft_validate({&time_},Ptr(previous_),Ptr(start),Ptr(end),
        storage::Text(cleanTitle),storage::Text(cleanNotes),reminderChanged_?&reminder:nullptr,&timing);
    if(error!=todo::Error::None)return error;
    out=seed_;out.patch.title=cleanTitle;out.patch.notes=cleanNotes;out.patch.color=color;out.patch.schedule=timing;
    out.patch.reminder=reminderChanged_?std::optional<todo::ReminderDraft>(reminder):std::nullopt;
    // Only an edited rule is written; an unchanged one keeps its stored form.
    if(recurrence!=originalRecurrence_)out.patch.recurrence=recurrence;
    else out.patch.recurrence.reset();
    return todo::Error::None;
}
}

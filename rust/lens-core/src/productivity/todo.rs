//! The repository owns its records, optimistic account generation, edit
//! clock and sync outbox. ABI views are borrowed only during a call.
use super::{
    Date,
    schedule::{Port, Reminder, Repeat, Schedule, Timing, edit_schedule, lens_next_instance},
    text::task_space,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

mod board;
pub(super) mod bridge;
mod codec;
mod repository;

// Numeric values shared with core/todo/todo_types.h.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Error {
    None,
    Account,
    Stale,
    NotLoaded,
    ReadOnly,
    Json,
    Version,
    Read,
    Isolation,
    Task,
    Time,
    Reminder,
    NotFound,
    Deleted,
    Id,
    Write,
    Replace,
    Limit,
}
pub(super) const COLORS: [&str; 6] = ["none", "red", "orange", "yellow", "green", "blue"];
pub(super) const REPEATS: [&str; 4] = ["daily", "weekdays", "weekly", "monthly"];
const COLOR: &str = "lume:calendar-color:";
const SCHEDULE: &str = "lume:calendar-schedule:";

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Step {
    id: String,
    title: String,
    completed: bool,
}
#[derive(Default)]
pub(super) struct Patch {
    pub title: Option<String>,
    pub notes: Option<String>,
    pub schedule: Option<Schedule>,
    pub color: Option<i32>,
    pub reminder: Option<Reminder>,
    pub repeat: Option<Option<Repeat>>,
    pub steps: Option<Vec<Step>>,
}
#[derive(Clone, Default)]
struct Task {
    id: String,
    title: String,
    notes: String,
    completed: bool,
    completed_at: Option<i64>,
    deleted_at: Option<i64>,
    created: i64,
    updated: i64,
    revision: i64,
    time: Timing,
    day: Option<Date>,
    draft: Reminder,
    color: i32,
    repeat: Option<Repeat>,
    steps: Vec<Step>,
    tags: Vec<String>,
    sort_key: f64,
    metadata: serde_json::Map<String, Value>,
    reset_steps: bool,
    steps_changed: bool,
    repeat_changed: bool,
    projected: bool,
}
fn valid(s: &str, limit: usize) -> bool {
    s.encode_utf16().count() <= limit
}
fn title(s: &str) -> Result<String, Error> {
    let value = s.trim_matches(task_space);
    if value.is_empty() || !valid(value, 500) {
        return Err(Error::Task);
    }
    Ok(value.into())
}
fn notes(s: &str) -> Result<String, Error> {
    if !valid(s, 10000) {
        return Err(Error::Task);
    }
    Ok(s.trim_matches(task_space).into())
}
impl Task {
    fn refresh(&mut self, port: Port) {
        self.time.deleted = self.deleted_at.is_some();
        self.day = self.time.day(port);
        self.draft = self.time.draft();
    }
    fn schedule_tag(&mut self) {
        let s = self.time.schedule;
        self.tags.retain(|t| !t.starts_with(SCHEDULE));
        self.tags.push(format!("{SCHEDULE}[{},{}]", s.start, s.end));
    }
    // Only called on a private candidate. Failed edits are never published.
    fn edit(&mut self, patch: Patch, creating: bool, port: Port) -> Result<(), Error> {
        if let Some(t) = patch.title {
            self.title = title(&t)?;
        }
        if let Some(n) = patch.notes {
            self.notes = notes(&n)?;
        }
        if self.title.is_empty() || !valid(&self.title, 500) {
            return Err(Error::Task);
        }
        let error = edit_schedule(
            port,
            &mut self.time,
            patch.schedule.as_ref(),
            patch.reminder.as_ref(),
            creating,
            patch.color.is_none_or(|c| COLORS.get(c as usize).is_some()),
        );
        if error != Error::None {
            return Err(error);
        }
        if patch.schedule.is_some() {
            self.schedule_tag()
        }
        if let Some(color) = patch.color {
            self.color = color;
            self.tags.retain(|t| !t.starts_with(COLOR));
            if color != 0 {
                self.tags.push(format!("{COLOR}{}", COLORS[color as usize]));
            }
        }
        if let Some(rule) = patch.repeat {
            if rule.is_some_and(|r| !(1..=365).contains(&r.interval) || !self.time.scheduled) {
                return Err(Error::Task);
            }
            self.repeat = rule;
            self.repeat_changed = true;
        }
        if let Some(mut steps) = patch.steps {
            if steps.len() > 100 {
                return Err(Error::Limit);
            }
            let mut ids = std::collections::HashSet::new();
            for step in &mut steps {
                if step.id.is_empty() || !valid(&step.id, 200) || !ids.insert(&step.id) {
                    return Err(Error::Task);
                }
                step.title = title(&step.title)?;
            }
            self.steps = steps;
            self.steps_changed = true;
        }
        if self.tags.len() > 30 {
            return Err(Error::Limit);
        }
        self.refresh(port);
        Ok(())
    }
    fn complete(&mut self, now: i64, next_id: String, port: Port) -> Result<Option<Self>, Error> {
        if self.completed {
            return Ok(None);
        }
        let mut next = None;
        if let Some(rule) = self.repeat.filter(|_| self.time.has_due) {
            let mut following = self.clone();
            if !lens_next_instance(port, &mut following.time, rule, Some(&now)) {
                return Err(Error::Time);
            }
            following.id = next_id;
            following.created = now;
            following.updated = now;
            following.revision = 0;
            following.completed_at = None;
            following.deleted_at = None;
            following.reset_steps = true;
            for step in &mut following.steps {
                step.completed = false
            }
            if following.time.scheduled {
                following.schedule_tag()
            }
            following.refresh(port);
            next = Some(following);
        }
        self.completed = true;
        self.updated = now;
        self.completed_at = Some(now);
        self.refresh(port);
        Ok(next)
    }
}

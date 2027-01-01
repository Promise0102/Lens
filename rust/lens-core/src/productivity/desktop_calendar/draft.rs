//! A task edit owns its fields. Only its clock is a borrowed service, valid
//! until the editor closes. The host receives a patch after validation, with
//! no mutable draft borrow held during a possibly synchronous save callback.
use super::*;
use crate::productivity::{
    schedule::{Port, Reminder, Repeat, Schedule},
    text::task_space,
    todo::{
        Error, Patch,
        bridge::{Edit, View, with_edit},
    },
};

pub struct Draft {
    clock: Port,
    previous: Option<Schedule>,
    pub title: String,
    pub notes: String,
    pub color: i32,
    pub start: Option<Local>,
    pub end: Option<Local>,
    reminder: Reminder,
    changed: bool,
    repeat: Option<Repeat>,
    original: Option<Repeat>,
}

fn rule(index: i32) -> Option<Repeat> {
    match index {
        1 => Some(Repeat {
            frequency: 0,
            interval: 1,
        }),
        2 | 3 => Some(Repeat {
            frequency: index,
            interval: 1,
        }),
        _ => None,
    }
}
fn key(value: Option<Repeat>) -> Option<(i32, i32)> {
    value.map(|r| (r.frequency, r.interval))
}
fn repeat_text(value: Option<Repeat>) -> String {
    let Some(rule) = value else {
        return "不重复".into();
    };
    let (once, unit) = match rule.frequency {
        0 => ("每天", "天"),
        1 => ("工作日", "个工作日"),
        2 => ("每周", "周"),
        3 => ("每月", "个月"),
        _ => return "重复".into(),
    };
    if rule.interval == 1 {
        once.into()
    } else {
        format!("每 {} {}", rule.interval, unit)
    }
}
impl Draft {
    fn new(clock: Port, seed: Patch, now: i64, existing: Option<(Patch, Option<Date>)>) -> Self {
        let changed = existing.is_none() || seed.reminder.is_some();
        let (old, day) = existing.unwrap_or_default();
        let previous = seed.schedule.or(old.schedule).or_else(|| {
            let current = clock.local(now)?;
            clock.default_schedule(day.unwrap_or(current.date), now)
        });
        let original = old.repeat.flatten();
        Self {
            clock,
            previous,
            changed,
            original,
            title: seed.title.or(old.title).unwrap_or_default(),
            notes: seed.notes.or(old.notes).unwrap_or_default(),
            color: seed.color.or(old.color).unwrap_or_default(),
            start: previous.and_then(|p| clock.local(p.start)),
            end: previous.and_then(|p| clock.local(p.end)),
            reminder: seed.reminder.or(old.reminder).unwrap_or(Reminder {
                kind: 1,
                lead: 600000,
                ..Default::default()
            }),
            repeat: seed.repeat.unwrap_or(original),
        }
    }
    pub fn local(&self, when: i64) -> Option<Local> {
        self.clock.local(when)
    }
    pub fn set_date(&mut self, start: bool, value: Local) -> bool {
        if !start {
            self.end = Some(value);
            return self.clock.resolve(value).is_some();
        }
        let mut result = Schedule::default();
        let valid = session::lens_calendar_draft_move(
            self.clock,
            self.previous.as_ref(),
            self.start.as_ref(),
            self.end.as_ref(),
            &value,
            &mut result,
        );
        self.start = Some(value);
        if valid {
            self.previous = Some(result);
            self.end = self.clock.local(result.end);
        }
        valid
    }
    pub fn reminder(&self) -> (i32, i64) {
        (self.reminder.kind, self.reminder.lead)
    }
    pub fn set_reminder(&mut self, none: bool, lead: i64) {
        self.reminder = Reminder {
            kind: i32::from(!none),
            lead,
            ..Default::default()
        };
        self.changed = true;
    }
    pub fn recurrence(&self) -> i32 {
        (0..=3)
            .find(|&i| key(rule(i)) == key(self.repeat))
            .unwrap_or(-1)
    }
    pub fn set_recurrence(&mut self, index: i32) {
        if (0..=3).contains(&index) {
            self.repeat = rule(index)
        }
    }
    pub fn labels(&self) -> [String; 4] {
        let date = |v: Option<Local>| {
            v.map_or_else(
                || "未设置".into(),
                |v| {
                    format!(
                        "{:04}/{:02}/{:02} {:02}:{:02}",
                        v.date.year, v.date.month, v.date.day, v.hour, v.minute
                    )
                },
            )
        };
        let reminder = match self.reminder.kind {
            0 => "不提醒".into(),
            1 if !self.reminder.legacy => format!("{} 分钟前", self.reminder.lead / 60000),
            _ => "保留原提醒".into(),
        };
        [
            date(self.start),
            date(self.end),
            reminder,
            repeat_text(self.repeat),
        ]
    }
    pub fn prepare(&self, title: &str, notes: &str) -> Result<Pending, &'static str> {
        let title = title.trim_matches(task_space);
        let notes = notes.trim_matches(task_space);
        let mut result = Schedule::default();
        let reminder = self.changed.then_some(self.reminder);
        let error = session::lens_calendar_draft_validate(
            self.clock,
            self.previous.as_ref(),
            self.start.as_ref(),
            self.end.as_ref(),
            Span::new(title),
            Span::new(notes),
            reminder.as_ref(),
            &mut result,
        );
        match error {
            Error::Time => Err("时间无效，结束时间必须晚于开始时间"),
            Error::Reminder => Err("请输入 0～525600 的整数提醒分钟数"),
            Error::None => Ok(Pending(Patch {
                title: Some(title.to_owned()),
                notes: Some(notes.to_owned()),
                schedule: Some(result),
                color: Some(self.color),
                reminder,
                repeat: (key(self.repeat) != key(self.original)).then_some(self.repeat),
                steps: None,
            })),
            _ => Err("标题不能为空且不超过500字；备注不超过10000字"),
        }
    }
}
pub struct Pending(Patch);
impl Pending {
    pub fn dispatch(&self, send: impl FnOnce(*const c_void) -> bool) -> bool {
        with_edit(&self.0, |v| send((v as *const Edit<'_>).cast()))
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_calendar_editor_seed(
    clock: Port,
    seed: &Edit<'_>,
    now: i64,
    existing: Option<&View>,
) -> *mut Draft {
    let Ok(patch) = seed.read() else {
        return std::ptr::null_mut();
    };
    Box::into_raw(Box::new(Draft::new(
        clock,
        patch,
        now,
        existing.map(View::calendar_fields),
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn custom_repeat_labels_survive_unchanged_choices() {
        assert_eq!(repeat_text(None), "不重复");
        assert_eq!(repeat_text(rule(1)), "每天");
        assert_eq!(repeat_text(rule(2)), "每周");
        assert_eq!(repeat_text(rule(3)), "每月");
        assert_eq!(
            repeat_text(Some(Repeat {
                frequency: 1,
                interval: 3
            })),
            "每 3 个工作日"
        );
    }
}

//! The board and popup share the same full and partial schedule edits.
use super::{
    Date,
    schedule::{Local, Port, Schedule},
};

struct Edit {
    start: i32,
    end: i32,
    days: i32,

    all_day: bool,
}
impl Edit {
    fn full(&self, port: Port, day: Date) -> Option<Schedule> {
        if !(1..=366).contains(&self.days) {
            return None;
        }
        let (from, to) = if self.all_day {
            (Local::at(day, 0), Local::at(day.add(self.days)?, 0))
        } else {
            if !(0..1440).contains(&self.start) {
                return None;
            }
            let end = if self.end < 0 {
                (self.start + 60).min(1439)
            } else {
                self.end
            };
            let overnight = self.days == 1 && end <= self.start;
            let last = day.add(if overnight { 1 } else { self.days - 1 })?;
            (Local::at(day, self.start), Local::at(last, end))
        };
        port.schedule(port.resolve(from)?, port.resolve(to)?)
    }
    fn reschedule(
        &self,
        port: Port,
        previous: Option<Schedule>,
        day: Option<Date>,
        now: i64,
    ) -> Option<Schedule> {
        let original = previous.and_then(|s| port.local(s.start));
        let day = day.or_else(|| original.map(|t| t.date))?;
        let mut local = match self.start {
            -2 if original.is_some() => original?,
            -2 | -1 => {
                let fallback = port.default_schedule(day, now)?;
                if previous.is_none() {
                    return Some(fallback);
                }
                port.local(fallback.start)?
            }
            minutes => Local::at(day, minutes),
        };
        local.date = day;
        let start = port.resolve(local)?;
        let duration = match previous {
            Some(s) => s.end.checked_sub(s.start)?,
            None => 3_600_000,
        };
        port.schedule(start, start.checked_add(duration)?)
    }
}
use super::schedule::{Reminder, Repeat};
use super::todo::{COLORS, Patch, REPEATS, Step};
use serde::Deserialize;
use serde_json::{Value, json};

pub(super) fn date_text(d: Date) -> String {
    format!("{:04}-{:02}-{:02}", d.year, d.month, d.day)
}
pub(super) fn clock_text(t: Local) -> String {
    format!("{:02}:{:02}", t.hour, t.minute)
}
pub(super) fn date(value: &Value) -> Option<Date> {
    let s = value.as_str()?;
    if s.len() != 10 {
        return None;
    }
    let mut fields = s.split('-');
    let d = Date::new(
        fields.next()?.parse().ok()?,
        fields.next()?.parse().ok()?,
        fields.next()?.parse().ok()?,
    );
    (fields.next().is_none() && (1970..=2999).contains(&d.year) && d.valid() && date_text(d) == s)
        .then_some(d)
}
pub(super) fn clock(value: &Value) -> Option<i32> {
    let s = value.as_str()?;
    let (h, m) = s.split_once(':')?;
    if h.len() != 2 || m.len() != 2 {
        return None;
    }
    let h: i32 = h.parse().ok()?;
    let m: i32 = m.parse().ok()?;
    ((0..24).contains(&h) && (0..60).contains(&m)).then_some(h * 60 + m)
}
type Invalid = &'static str;
const INVALID: Invalid = "invalid";
fn text(v: &Value, limit: usize) -> Result<String, Invalid> {
    v.as_str()
        .filter(|s| s.len() <= limit * 4)
        .map(str::to_owned)
        .ok_or(INVALID)
}
pub(super) fn patch(
    fields: &Value,
    previous: Option<Schedule>,
    creating: bool,
    port: Port,
    now: i64,
) -> Result<Patch, Invalid> {
    let mut p = Patch::default();
    if let Some(v) = fields.get("title") {
        p.title = Some(text(v, 500)?)
    } else if creating {
        return Err(INVALID);
    }
    if let Some(v) = fields.get("notes") {
        p.notes = Some(text(v, 10000)?)
    }
    if let Some(v) = fields.get("color") {
        p.color = Some(COLORS.iter().position(|c| v == *c).ok_or(INVALID)? as i32)
    }
    let day = match fields.get("date") {
        Some(v) => Some(date(v).ok_or(INVALID)?),
        None if creating => return Err(INVALID),
        _ => None,
    };
    let mut edit = Edit {
        start: match fields.get("time") {
            None => -2,
            Some(v) if v == "" => -1,
            Some(v) => clock(v).ok_or(INVALID)?,
        },
        end: -1,
        days: 1,
        all_day: false,
    };
    p.schedule = if let Some(v) = fields.get("allDay") {
        edit.all_day = v.as_bool().ok_or(INVALID)?;
        let d = day.ok_or(INVALID)?;
        edit.days = fields["days"]
            .as_i64()
            .ok_or(INVALID)?
            .try_into()
            .map_err(|_| "invalid-time")?;
        if !edit.all_day {
            if edit.start < 0 {
                return Err(INVALID);
            }
            if let Some(end) = fields.get("end") {
                edit.end = clock(end).ok_or(INVALID)?
            }
        }
        Some(edit.full(port, d).ok_or("invalid-time")?)
    } else if day.is_some() || edit.start != -2 {
        Some(
            edit.reschedule(port, previous, day, now)
                .ok_or("invalid-time")?,
        )
    } else {
        None
    };
    if let Some(v) = fields.get("reminder") {
        p.reminder = Some(match v.as_i64() {
            Some(-1) => Reminder::default(),
            Some(n @ 0..=525600) => Reminder {
                kind: 1,
                lead: n * 60000,
                ..Reminder::default()
            },
            _ => return Err(INVALID),
        })
    }
    if let Some(v) = fields.get("subtasks") {
        let items = v.as_array().filter(|a| a.len() <= 100).ok_or(INVALID)?;
        p.steps = Some(
            items
                .iter()
                .map(|s| {
                    if !s.is_object() {
                        return Err(INVALID);
                    }
                    Step::deserialize(s).map_err(|_| INVALID)
                })
                .collect::<Result<_, _>>()?,
        )
    }
    if let Some(v) = fields.get("frequency") {
        p.repeat = Some(if v == "none" {
            None
        } else {
            Some(Repeat {
                frequency: REPEATS.iter().position(|s| v == *s).ok_or(INVALID)? as i32,
                interval: 1,
            })
        })
    }
    Ok(p)
}

pub(super) fn display(row: &mut Value, port: Port, s: Schedule) {
    let start = port.local(s.start);
    let end = port.local(s.end);
    let mut all_day = false;
    if let (Some(start), Some(end)) = (start, end) {
        let span = end.date.ordinal() - start.date.ordinal();
        let exclusive = end.midnight() && span > 0;
        all_day = start.midnight() && exclusive;
        row["allDay"] = json!(all_day);
        row["days"] = json!((span + i32::from(!exclusive)).clamp(1, 366));
        let end_date = if all_day {
            end.date.add(-1).unwrap_or(end.date)
        } else {
            end.date
        };
        row["endDate"] = json!(date_text(end_date));
    }
    if let Some(t) = start {
        row["date"] = json!(date_text(t.date));
        if !all_day {
            row["time"] = json!(clock_text(t))
        }
    }
    if !all_day && let Some(t) = end {
        row["end"] = json!(clock_text(t))
    }
}

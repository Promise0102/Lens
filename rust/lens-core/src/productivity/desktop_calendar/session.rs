//! Diff native field snapshots, validate the editor envelope and build all
//! commands before returning to the host. The host dispatches after Rust has
//! released its borrows, since saving can synchronously close the sheet.
use super::super::{
    schedule::{Port, Reminder, Schedule},
    sheet,
    todo::{
        COLORS, Error, Patch, REPEATS,
        bridge::{Edit, View, with_edit},
    },
};
use super::*;
use serde_json::{Value, json};
fn changes(old: &Value, fields: &Value, id: Option<&str>, appearance: bool) -> Vec<Value> {
    let changed = |k: &str| id.is_none() || fields[k] != old[k];
    let mut patch = json!({});
    for k in ["title", "notes", "color", "frequency", "subtasks"] {
        if changed(k) || (k == "title" && appearance) {
            patch[k] = fields[k].clone();
        }
    }
    if changed("reminder") && fields["reminder"] != -2 {
        patch["reminder"] = fields["reminder"].clone();
    }
    let keys: &[&str] = if fields["allDay"] == true {
        &["date", "allDay", "days"]
    } else {
        &["date", "allDay", "days", "time", "end"]
    };
    if keys.iter().any(|k| changed(k)) {
        for &k in keys {
            patch[k] = fields[k].clone();
        }
    }
    let Some(id) = id else {
        return vec![json!({"action":"add","fields":patch})];
    };
    let mut commands = Vec::new();
    if patch != json!({}) {
        patch["id"] = json!(id);
        commands.push(json!({"action":"update","fields":patch}));
    }
    if changed("completed") {
        let action = if fields["completed"] == true {
            "complete"
        } else {
            "restore"
        };
        commands.push(json!({"action":action,"fields":{"id":id}}));
    }
    commands
}
fn parse(
    command: &Value,
    id: Option<&str>,
    previous: Option<Schedule>,
    port: Port,
    now: i64,
) -> Result<(i32, Patch), Error> {
    let fields = &command["fields"];
    if !fields.is_object() {
        return Err(Error::Task);
    }
    let kind = match (command["action"].as_str(), id) {
        (Some("add"), None) => 0,
        (_, Some(id)) if fields["id"] != id => return Err(Error::Task),
        (Some("update"), Some(_)) => 1,
        (Some("complete"), Some(_)) => 2,
        (Some("restore"), Some(_)) => 3,
        _ => return Err(Error::Task),
    };
    let patch = if kind < 2 {
        sheet::patch(fields, previous, kind == 0, port, now).map_err(|e| {
            if e == "invalid-time" {
                Error::Time
            } else {
                Error::Task
            }
        })?
    } else {
        Patch::default()
    };
    Ok((kind, patch))
}
/// A sheet owns the baseline used for all edits. Native controls never generate a
/// command envelope, nor can they replace the account, ID or validation clock.
pub struct SheetModel {
    old: Value,
    id: Option<String>,
    previous: Option<Schedule>,
    port: Port,
}
#[derive(Clone, Default)]
pub struct StepField {
    pub id: String,
    pub title: String,
    pub completed: bool,
}
pub const REMINDERS: [i32; 9] = [-1, 0, 5, 10, 15, 30, 60, 1440, -2];
pub struct SheetFields {
    pub title: String,
    pub notes: String,
    pub day: Local,
    pub start: Local,
    pub end: Local,
    pub days: i32,
    pub reminder: i32,
    pub repeat: i32,
    pub steps: Vec<StepField>,
}
pub struct SheetCommand(i32, Patch);
impl SheetCommand {
    pub fn dispatch(&self, send: impl FnOnce(i32, *const c_void) -> i32) -> i32 {
        with_edit(&self.1, |v| send(self.0, (v as *const Edit<'_>).cast()))
    }
}
#[derive(Debug, PartialEq)]
pub enum SheetError {
    Time,
    Invalid,
}
impl SheetModel {
    fn new(port: Port, now: i64, start: Option<i64>, existing: Option<&View>) -> Option<Self> {
        let date = start
            .and_then(|v| port.local(v))
            .or_else(|| port.local(now))
            .map(|t| t.date)
            .unwrap_or_default();
        let mut old = if let Some(view) = existing {
            view.calendar_row(port).ok()?
        } else {
            json!({"id":"","title":"","notes":"","completed":false,"color":"none","date":"","allDay":true,"days":1,
            "time":"09:00","end":"10:00","reminder":-1,"frequency":"none","subtasks":[]})
        };
        if old["date"] == "" {
            old["date"] = json!(sheet::date_text(date));
        }
        if old["time"] == "" {
            old["time"] = json!("09:00");
        }
        if old["end"] == "" {
            old["end"] = json!("10:00");
        }
        let id = existing.map(|_| old["id"].as_str().unwrap_or_default().to_owned());
        let previous = existing.and_then(|v| v.calendar_fields().0.schedule);
        Some(Self {
            old,
            id,
            previous,
            port,
        })
    }
    pub fn today(&self, now: i64) -> Option<Local> {
        self.port.local(now)
    }
    pub fn quick(today: Date, id: i32) -> Option<Local> {
        let mut day = Date::default();
        editor::lens_calendar_quick_day(today, id, &mut day).then_some(Local::at(day, 0))
    }
    pub fn clean(text: &str) -> &str {
        text.trim_matches(super::super::text::task_space)
    }
    pub fn initial(&self) -> (Sheet, SheetFields) {
        let old = &self.old;
        let text = |k: &str| old[k].as_str().unwrap_or_default().to_owned();
        let day = sheet::date(&old["date"]).unwrap_or_default();
        let steps: Vec<_> = old["subtasks"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|v| StepField {
                id: v["id"].as_str().unwrap_or_default().into(),
                title: v["title"].as_str().unwrap_or_default().into(),
                completed: v["completed"] == true,
            })
            .collect();
        let fields = SheetFields {
            title: text("title"),
            notes: text("notes"),
            steps,
            day: Local::at(day, 0),
            start: Local::at(day, sheet::clock(&old["time"]).unwrap_or(540)),
            end: Local::at(day, sheet::clock(&old["end"]).unwrap_or(600)),
            days: old["days"].as_i64().unwrap_or(1) as i32,
            reminder: old["reminder"].as_i64().unwrap_or(-1) as i32,
            repeat: REPEATS
                .iter()
                .position(|&s| old["frequency"] == s)
                .map_or(0, |n| n as i32 + 1),
        };
        let state = Sheet {
            steps: fields.steps.len() as i32,
            existing: self.id.is_some(),
            expanded: !fields.steps.is_empty() || !fields.notes.is_empty(),
            color: COLORS
                .iter()
                .position(|&s| old["color"] == s)
                .unwrap_or_default() as i32,
            all_day: old["allDay"] == true,
            completed: old["completed"] == true,
            reminder: fields.reminder != -1,
            ..Sheet::default()
        };
        (state, fields)
    }
    fn fields(&self, s: Sheet, f: &SheetFields) -> Value {
        let mut v = self.old.clone();
        v["title"] = json!(f.title);
        v["date"] = json!(sheet::date_text(f.day.date));
        if s.countdown {
            v["reminder"] = json!(if s.reminder { 0 } else { -1 });
            return v;
        }
        v["allDay"] = json!(s.all_day);
        v["completed"] = json!(s.completed);
        v["color"] = json!(COLORS.get(s.color as usize).copied().unwrap_or("none"));
        v["notes"] = json!(f.notes);
        v["days"] = json!(f.days);
        v["time"] = json!(sheet::clock_text(f.start));
        v["end"] = json!(sheet::clock_text(f.end));
        v["reminder"] = json!(f.reminder);
        v["frequency"] = json!(
            REPEATS
                .get((f.repeat - 1) as usize)
                .copied()
                .unwrap_or("none")
        );
        v["subtasks"] = Value::Array(
            f.steps
                .iter()
                .map(|t| json!({"id":t.id,"title":t.title,"completed":t.completed}))
                .collect(),
        );
        v
    }
    fn plan(&self, commands: &[Value], now: i64) -> Result<Vec<SheetCommand>, SheetError> {
        commands
            .iter()
            .map(|item| {
                parse(item, self.id.as_deref(), self.previous, self.port, now)
                    .map(|(kind, patch)| SheetCommand(kind, patch))
                    .map_err(|e| {
                        if e == Error::Time {
                            SheetError::Time
                        } else {
                            SheetError::Invalid
                        }
                    })
            })
            .collect()
    }
    pub fn submit(
        &self,
        s: Sheet,
        f: &SheetFields,
        appearance: bool,
        now: i64,
    ) -> Result<Vec<SheetCommand>, SheetError> {
        let batch = changes(
            &self.old,
            &self.fields(s, f),
            self.id.as_deref(),
            appearance,
        );
        self.plan(&batch, now)
    }
    pub fn delete(&self) -> Option<Vec<SheetCommand>> {
        self.id
            .as_ref()
            .map(|_| vec![SheetCommand(4, Patch::default())])
    }
    pub fn receive(&self, input: &[u8], now: i64) -> Option<Result<Vec<SheetCommand>, SheetError>> {
        let v: Value = serde_json::from_slice(input).ok()?;
        if v["version"] != 1 || v["scope"] != "todo-editor" {
            return None;
        }
        match v["action"].as_str()? {
            "close" => Some(Ok(Vec::new())),
            "delete" => self.delete().map(Ok),
            "save" => Some(match v["commands"].as_array() {
                Some(commands) if (1..=4).contains(&commands.len()) => self.plan(commands, now),
                _ => Err(SheetError::Invalid),
            }),
            _ => None,
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_calendar_sheet_seed(
    port: Port,
    now: i64,
    start: Option<&Schedule>,
    existing: Option<&View>,
) -> *mut SheetModel {
    SheetModel::new(port, now, start.map(|s| s.start), existing)
        .map_or(std::ptr::null_mut(), |m| Box::into_raw(Box::new(m)))
}

fn resolve(port: Port, day: Local, previous: Option<i64>) -> Option<i64> {
    // A wall time can occur twice on a DST transition. Retain the previous
    // instant for an unchanged endpoint, even when the port chooses the other.
    previous
        .filter(|&t| port.local(t) == Some(day))
        .or_else(|| port.resolve(day))
}
#[unsafe(no_mangle)]
pub(super) extern "C" fn lens_calendar_draft_move(
    port: Port,
    previous: Option<&Schedule>,
    from: Option<&Local>,
    until: Option<&Local>,
    value: &Local,
    out: &mut Schedule,
) -> bool {
    let old = from.and_then(|&x| resolve(port, x, previous.map(|s| s.start)));
    let end = until.and_then(|&x| resolve(port, x, previous.map(|s| s.end)));
    let Some(start) = resolve(port, *value, previous.map(|s| s.start)) else {
        return false;
    };
    let duration = match (old, end) {
        (Some(a), Some(b)) if b > a => {
            if port.schedule(a, b).is_none() {
                return false;
            }
            b - a
        }
        _ => 3600000,
    };
    let Some(next) = start
        .checked_add(duration)
        .and_then(|b| port.schedule(start, b))
    else {
        return false;
    };
    *out = next;
    true
}
#[unsafe(no_mangle)]
pub(super) extern "C" fn lens_calendar_draft_validate(
    port: Port,
    previous: Option<&Schedule>,
    from: Option<&Local>,
    until: Option<&Local>,
    title: Span,
    notes: Span,
    reminder: Option<&Reminder>,
    out: &mut Schedule,
) -> Error {
    if title.text().is_empty()
        || title.text().encode_utf16().count() > 500
        || notes
            .read()
            .is_none_or(|s| s.encode_utf16().count() > 10000)
    {
        return Error::Task;
    }
    let Some(start) = from.and_then(|&x| resolve(port, x, previous.map(|s| s.start))) else {
        return Error::Time;
    };
    let Some(end) = until.and_then(|&x| resolve(port, x, previous.map(|s| s.end))) else {
        return Error::Time;
    };
    let Some(next) = port.schedule(start, end) else {
        return Error::Time;
    };
    if let Some(r) = reminder
        && r.kind == 1
        && (!(0..=525600 * 60000i64).contains(&r.lead) || r.lead % 60000 != 0)
    {
        return Error::Reminder;
    }
    *out = next;
    Error::None
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_changed_fields_are_submitted() {
        let old = json!({"title":"A","reminder":-2,"allDay":true,"completed":false,"days":1,"date":"2027-01-01"});
        let mut fields = old.clone();
        fields["time"] = json!("07:30");
        assert!(changes(&old, &fields, Some("original"), false).is_empty());
        fields["completed"] = json!(true);
        fields["date"] = json!("2027-01-03");
        let cmds = changes(&old, &fields, Some("original"), false);
        assert_eq!(
            cmds[0],
            json!({"action":"update","fields":{"id":"original","date":"2027-01-03","allDay":true,"days":1}})
        );
        assert_eq!(
            cmds[1],
            json!({"action":"complete","fields":{"id":"original"}})
        );
        assert_eq!(
            changes(&old, &old, Some("original"), true)[0]["fields"]["title"],
            "A"
        );
    }
}

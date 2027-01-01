//! Board snapshots are shared by the calendar, island and desktop to-do list.
//! Keep task data only in the open board and resolve rows by stable task ID.
use super::*;
use std::collections::HashSet;

pub(super) const SCOPE: Id = "todo-board";
fn valid_title(s: &str) -> bool {
    !s.trim().is_empty() && s.encode_utf16().count() <= 500 && !s.chars().any(char::is_control)
}
pub(super) fn valid_notes(s: &str) -> bool {
    s.encode_utf16().count() <= 10_000 && !s.contains('\0')
}
fn valid_rows(rows: &[Value]) -> bool {
    let mut seen = HashSet::new();
    rows.len() <= 1000
        && rows.iter().all(|row| {
            row["id"]
                .as_str()
                .is_some_and(|s| !s.is_empty() && s.encode_utf16().count() <= 500 && seen.insert(s))
                && row["title"].is_string()
                && row
                    .get("notes")
                    .is_none_or(|v| v.as_str().is_some_and(valid_notes))
                && row["completed"].is_boolean()
                && row["subtasks"].as_array().is_some_and(|v| {
                    let mut steps = HashSet::new();
                    v.len() <= 100
                        && v.iter().all(|s| {
                            s["id"].as_str().is_some_and(|id| {
                                !id.is_empty()
                                    && id.encode_utf16().count() <= 200
                                    && steps.insert(id)
                            }) && s["title"].as_str().is_some_and(|title| {
                                !title.trim().is_empty() && title.encode_utf16().count() <= 500
                            }) && s["completed"].is_boolean()
                        })
                })
        })
}
fn task_time(row: &Value, key: Id) -> bool {
    row[key].as_str().is_some_and(schedule::clock)
}
fn date(row: &Value) -> &str {
    row["date"].as_str().unwrap_or("")
}
fn days(row: &Value) -> Option<u64> {
    row["days"].as_u64().filter(|d| (1..=366).contains(d))
}

impl Ui {
    pub(super) fn clear_board(&mut self) {
        self.states.remove(SCOPE);
        self.pending.remove(SCOPE);
        self.task = None;
        self.board_query.clear();
        self.board_day = None;
    }
    pub(crate) fn board_queue_failed(&mut self) {
        self.pending.remove(SCOPE);
        self.error = Some((
            self.t(
                "待办操作未发送，请重试",
                "Task request not sent. Try again.",
            )
            .into(),
            self.tick,
        ));
    }
    pub(super) fn step_allowed(&self, index: Option<usize>) -> bool {
        self.board_writable()
            && self.edit_state(SCOPE)["subtasks"]
                .as_array()
                .is_some_and(|steps| index.map_or(steps.len() < 100, |i| i < steps.len()))
    }
    pub(super) fn step_patch(
        &mut self,
        index: Option<usize>,
        title: Option<&str>,
    ) -> Option<Action> {
        if !self.step_allowed(index) || title.is_some_and(|s| !valid_title(s)) {
            return None;
        }
        let row = self.edit_state(SCOPE);
        let mut steps = row["subtasks"].as_array()?.clone();
        match (index, title) {
            (None, Some(title)) => {
                let id = (0..=steps.len())
                    .map(|n| format!("step-{}-{n}", self.board_request))
                    .find(|id| steps.iter().all(|s| s["id"] != *id))?;
                steps.push(json!({"id":id,"title":title,"completed":false}));
            }
            (Some(i), Some(title)) => steps[i]["title"] = json!(title),
            (Some(i), None) => {
                steps.remove(i);
            }
            _ => return None,
        }
        self.post_task(
            json!({"version":1,"scope":SCOPE,"action":"update","id":row["id"],"subtasks":steps}),
        )
    }
    fn on_board(&self) -> bool {
        !self.hidden && self.point.page == "todayTodo" && self.point.tab == "board"
    }
    pub(super) fn apply_board(&mut self, data: &Value) {
        if !self.on_board() {
            return;
        }
        let awaiting = self.pending.contains_key(SCOPE);
        let reply = matches!(data["result"].as_str(), Some("applied" | "error"));
        if !matches!(
            data["result"].as_str(),
            Some("snapshot" | "applied" | "error")
        ) || (reply && (!awaiting || data["requestId"] != self.board_request))
            || (!reply && data.get("requestId").is_some())
        {
            return;
        }
        let Some(rows) = data["tasks"].as_array().filter(|v| valid_rows(v)) else {
            self.clear_board();
            self.reset_focus();
            self.error = Some((
                self.t("待办列表无法读取", "Could not load tasks").into(),
                self.tick,
            ));
            return;
        };
        if reply {
            self.pending.remove(SCOPE);
        }
        let old = self.state(SCOPE);
        let selected = self.edit_state(SCOPE);
        let next = self
            .task
            .and_then(|_| rows.iter().position(|r| r["id"] == selected["id"]));
        let changed = old["tasks"] != data["tasks"]
            || old["today"] != data["today"]
            || old["available"] != data["available"]
            || old["writable"] != data["writable"];
        if changed {
            let invalidate = self.task.is_some() && next.is_none_or(|i| &rows[i] != selected)
                || old["today"] != data["today"]
                || data["writable"] != true
                || data["available"] != true;
            if old["today"] != data["today"]
                && self.board_day.is_some()
                && self.board_day == old["today"].as_str().and_then(schedule::parse_day)
            {
                self.board_day = data["today"].as_str().and_then(schedule::parse_day);
            }
            self.hits.clear();
            self.pressed = None;
            self.task = next;
            if invalidate {
                self.reset_focus();
            }
        }
        if data["available"] != true {
            self.clear_board();
            self.states
                .insert(SCOPE.into(), json!({"available":false,"writable":false}));
        } else {
            self.states.insert(SCOPE.into(), data.clone());
        }
    }
    pub(super) fn board_writable(&self) -> bool {
        self.on_board()
            && !self.busy(SCOPE)
            && self.state(SCOPE)["writable"] == true
            && self.state(SCOPE)["available"] == true
    }
    pub(super) fn task_editable(&self, key: Id) -> bool {
        let state = self.state(SCOPE);
        if key == "query" {
            return self.on_board() && self.task.is_none() && state["available"] == true;
        }
        if key == "notes" {
            return self.on_board() && self.task.is_some() && !self.busy(SCOPE);
        }
        if !self.board_writable() {
            return false;
        }
        if key == "add" {
            return self.task.is_none()
                && state["today"].as_str().is_some_and(schedule::task_date)
                && state["tasks"]
                    .as_array()
                    .is_some_and(|rows| rows.len() < 1000);
        }
        let row = self.edit_state(SCOPE);
        if row.is_null() {
            return false;
        }
        let scheduled = schedule::task_date(date(row));
        match key {
            "title" => row["title"].as_str().is_some_and(valid_title),
            "date" => true,
            "time" => scheduled,
            "end" => scheduled && task_time(row, "time") && days(row).is_some(),
            "days" => {
                scheduled
                    && days(row).is_some()
                    && (row["allDay"] == true || (task_time(row, "time") && task_time(row, "end")))
            }
            "reminder" => scheduled,
            _ => false,
        }
    }
    pub(super) fn board_action(&mut self, key: Id, value: Value) -> Option<Action> {
        if !self.on_board() || self.busy(SCOPE) {
            return None;
        }
        if key == "list" || key == "detail" {
            self.task = if key == "detail" {
                let i = usize::try_from(value.as_u64()?).ok()?;
                self.state(SCOPE)["tasks"].get(i)?;
                Some(i)
            } else {
                None
            };
            self.filter();
            self.reset_focus();
            return None;
        }
        if !self.board_writable() {
            return None;
        }
        let row = self.edit_state(SCOPE);
        let mut out = json!({"version":1,"scope":SCOPE,"action":"update"});
        if key != "add" {
            out["id"] = json!(row["id"].as_str()?);
        }
        match key {
            "remove" => {
                self.reset_focus();
                self.prompt = Some(Prompt::DropTodo);
                self.focus = "dialog/cancel".into();
                return None;
            }
            "newStep" | "renameStep" | "removeStep" => {
                let i = if key == "newStep" {
                    None
                } else {
                    Some(usize::try_from(value.as_u64()?).ok()?)
                };
                if !self.step_allowed(i) {
                    return None;
                }
                let title = i
                    .and_then(|i| row["subtasks"][i]["title"].as_str())
                    .unwrap_or("");
                let name = collections::Name::selected(title, 500);
                self.reset_focus();
                if key == "removeStep" {
                    self.prompt = Some(Prompt::DropStep(i?));
                    self.focus = "dialog/cancel".into();
                } else {
                    self.prompt = Some(Prompt::Step(i));
                    self.name = name;
                    self.focus = "dialog/name".into();
                }
                return None;
            }
            "open" => {
                out["action"] = json!("open");
                return Some(Action::Post(out));
            }
            "complete" if row["completed"] == false => out["action"] = json!("complete"),
            "restore" if row["completed"] == true => out["action"] = json!("restore"),
            "delete" => out["action"] = json!("delete"),
            "add" if self.task_editable(key) && valid_title(value.as_str()?) => {
                out["action"] = json!("add");
                out["title"] = value;
                out["date"] = match self.board_day {
                    Some(day) => json!(calendar::wire_date(day)),
                    None => self.state(SCOPE)["today"].clone(),
                };
                self.point.filter = 0;
                self.board_query.clear();
                self.offset = 0;
                self.filter();
            }
            "title" if self.task_editable(key) && valid_title(value.as_str()?) => out[key] = value,
            "notes" if self.task_editable(key) && valid_notes(value.as_str()?) => out[key] = value,
            "date" if schedule::task_date(value.as_str()?) => {
                out[key] = value;
                if row["allDay"] == true {
                    out["allDay"] = json!(true);
                    out["days"] = json!(days(row)?);
                }
            }
            "time" if self.task_editable(key) && schedule::clock(value.as_str()?) => {
                out[key] = value;
                if row["allDay"] == true || !task_time(row, "time") {
                    out["date"] = row["date"].clone();
                    out["allDay"] = json!(false);
                    out["days"] = json!(days(row)?);
                }
            }
            "allDay" if schedule::task_date(date(row)) && row["allDay"] == false => {
                out["allDay"] = json!(true);
                out["date"] = row["date"].clone();
                out["days"] = json!(days(row)?);
            }
            "days" | "end" if self.task_editable(key) => {
                out["date"] = row["date"].clone();
                out["allDay"] = row["allDay"].clone();
                out["days"] = if key == "days" {
                    json!(value.as_u64().filter(|d| (1..=366).contains(d))?)
                } else {
                    json!(days(row)?)
                };
                if row["allDay"] == false {
                    out["time"] = row["time"].clone();
                    out["end"] = if key == "end" {
                        json!(value.as_str().filter(|s| schedule::clock(s))?)
                    } else {
                        row["end"].clone()
                    };
                }
            }
            "frequency"
                if matches!(
                    value.as_str(),
                    Some("none" | "daily" | "weekdays" | "weekly" | "monthly")
                ) =>
            {
                out[key] = value
            }
            "color"
                if matches!(
                    value.as_str(),
                    Some("none" | "red" | "orange" | "yellow" | "green" | "blue")
                ) =>
            {
                out[key] = value
            }
            "reminder" if (-1..=525600).contains(&value.as_i64()?) => out[key] = value,
            "step" => {
                let index = usize::try_from(value.as_u64()?).ok()?;
                let mut steps = row["subtasks"].as_array()?.clone();
                let step = steps.get_mut(index)?;
                step["completed"] = json!(!step["completed"].as_bool()?);
                out["subtasks"] = Value::Array(steps);
            }
            _ => return None,
        }
        self.post_task(out)
    }
    fn post_task(&mut self, mut out: Value) -> Option<Action> {
        self.board_request = self.board_request.wrapping_add(1).max(1);
        out["requestId"] = json!(self.board_request);
        if out.to_string().encode_utf16().count() > BOARD_MAX_UNITS {
            self.error = Some((
                self.t(
                    "待办内容过长，请缩短后重试",
                    "Task data is too long. Shorten it and try again.",
                )
                .into(),
                self.tick,
            ));
            return None;
        }
        self.pending.insert(SCOPE.into(), self.tick);
        Some(Action::Post(out))
    }
}

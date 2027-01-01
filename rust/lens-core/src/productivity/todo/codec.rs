//! Version 1 storage. Only remove fields we own. In particular, unknown
//! recurrence rules and subtask fields must survive unrelated edits.
use super::*;
use serde_json::{Map, json};
use std::collections::HashSet;

#[derive(Clone, Default)]
pub(super) struct State {
    pub revision: i64,
    pub tasks: Vec<Task>,
    pub operations: Vec<Value>,
    pub inline: bool,
    pub metadata: Map<String, Value>,
}
fn bounded(bytes: &[u8]) -> Result<(), Error> {
    if bytes.len() > 8 * 1024 * 1024 {
        return Err(Error::Limit);
    }
    let mut depth = 0;
    let mut quoted = false;
    let mut escape = false;
    for &c in bytes {
        match c {
            _ if escape => escape = false,
            b'\\' if quoted => escape = true,
            b'"' => quoted = !quoted,
            b'[' | b'{' if !quoted => {
                depth += 1;
                if depth > 48 {
                    return Err(Error::Limit);
                }
            }
            b']' | b'}' if !quoted => depth -= 1,
            _ => {}
        }
    }
    Ok(())
}
fn object(bytes: &[u8]) -> Result<Map<String, Value>, Error> {
    bounded(bytes)?;
    serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))
        .map_err(|_| Error::Json)
}
pub(super) fn dump(value: &Value) -> Result<String, Error> {
    let text = value.to_string();
    bounded(text.as_bytes())?;
    Ok(text)
}
fn integer(v: &Value) -> Option<i64> {
    if let Some(n) = v.as_i64() {
        return Some(n);
    }
    if !v.is_f64() {
        return None;
    }
    let x = v.as_f64()?;
    (x.fract() == 0. && x >= i64::MIN as f64 && x < -(i64::MIN as f64)).then_some(x as i64)
}
fn revision(source: &Value, error: Error) -> Result<i64, Error> {
    match source.get("revision") {
        None => Ok(0),
        Some(n) => integer(n).filter(|n| *n >= 0).ok_or(error),
    }
}
fn recurrence(v: &Value) -> Option<Repeat> {
    let name = v.get("frequency")?.as_str()?;
    let frequency = REPEATS.iter().position(|s| *s == name)? as i32;
    let interval = v
        .get("interval")
        .and_then(Value::as_f64)
        .unwrap_or(1.)
        .clamp(1., 365.) as i32;
    Some(Repeat {
        frequency,
        interval,
    })
}
fn schedule(text: &str, port: Port) -> Option<Schedule> {
    let [start, end]: [Value; 2] =
        serde_json::from_str(text.strip_prefix('\u{feff}').unwrap_or(text)).ok()?;
    port.schedule(integer(&start)?, integer(&end)?)
}
fn read_task(mut source: Value, port: Port) -> Result<Task, Error> {
    let text = |key: &str| match source.get(key) {
        None => Ok(""),
        Some(v) => v.as_str().ok_or(Error::Task),
    };
    let id = text("id")?;
    if id.is_empty() || !valid(id, 500) {
        return Err(Error::Task);
    }
    let stamp = |key: &str| match source.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => integer(v)
            .filter(|n| port.local(*n).is_some())
            .map(Some)
            .ok_or(Error::Time),
    };
    let mut t = Task {
        id: id.into(),
        title: title(text("title")?)?,
        notes: notes(text("notes")?)?,
        completed: text("status")? == "completed",
        ..Task::default()
    };
    if let Some(due) = stamp("dueAt")? {
        t.time.has_due = true;
        t.time.due = due
    }
    if let Some(reminder) = stamp("reminderAt")? {
        t.time.has_reminder = true;
        t.time.reminder = reminder
    }
    t.deleted_at = stamp("deletedAt")?;
    t.completed_at = stamp("completedAt")?;
    t.created = stamp("createdAt")?.unwrap_or_default();
    t.updated = stamp("updatedAt")?.unwrap_or(t.created);
    t.revision = revision(&source, Error::Task)?;
    let mut seen_schedule = false;
    if let Some(tags) = source.get("tags") {
        for v in tags
            .as_array()
            .filter(|a| a.len() <= 30)
            .ok_or(Error::Limit)?
        {
            let tag = v.as_str().filter(|s| valid(s, 10000)).ok_or(Error::Task)?;
            if let Some(s) = tag.strip_prefix(SCHEDULE) {
                bounded(s.as_bytes())?;
                if !seen_schedule {
                    seen_schedule = true;
                    if let Some(value) = schedule(s, port) {
                        t.time.scheduled = true;
                        t.time.schedule = value
                    }
                }
            } else if t.color == 0
                && let Some(name) = tag.strip_prefix(COLOR)
            {
                t.color = COLORS.iter().position(|c| *c == name).unwrap_or(0) as i32;
            }
            t.tags.push(tag.into());
        }
    }
    if let Some(steps) = source.get("subtasks") {
        for v in steps
            .as_array()
            .filter(|a| a.len() <= 100)
            .ok_or(Error::Limit)?
        {
            if let (Some(id), Some(title)) = (v["id"].as_str(), v["title"].as_str()) {
                t.steps.push(Step {
                    id: id.into(),
                    title: title.into(),
                    completed: v["completed"].as_bool().unwrap_or(false),
                });
            }
        }
    }
    t.repeat = recurrence(&source["recurrence"]);
    t.sort_key = source["sortKey"].as_f64().unwrap_or(t.created as f64);
    let metadata = source.as_object_mut().ok_or(Error::Task)?;
    for k in [
        "id",
        "title",
        "notes",
        "status",
        "dueAt",
        "reminderAt",
        "deletedAt",
        "completedAt",
        "createdAt",
        "updatedAt",
        "revision",
        "tags",
        "sortKey",
    ] {
        metadata.remove(k);
    }
    t.metadata = std::mem::take(metadata);
    t.refresh(port);
    Ok(t)
}
fn write_task(t: &Task) -> Value {
    let mut v = t.metadata.clone();
    v.insert("id".into(), json!(t.id));
    v.insert("title".into(), json!(t.title));
    v.insert("notes".into(), json!(t.notes));
    v.insert(
        "status".into(),
        json!(if t.completed { "completed" } else { "open" }),
    );
    v.insert("dueAt".into(), json!(t.time.has_due.then_some(t.time.due)));
    v.insert(
        "reminderAt".into(),
        json!(t.time.has_reminder.then_some(t.time.reminder)),
    );
    v.insert("deletedAt".into(), json!(t.deleted_at));
    v.insert("completedAt".into(), json!(t.completed_at));
    v.insert("createdAt".into(), json!(t.created));
    v.insert("updatedAt".into(), json!(t.updated));
    v.insert("revision".into(), json!(t.revision));
    v.insert("tags".into(), json!(t.tags));
    v.entry("sortKey").or_insert_with(|| json!(t.sort_key));
    v.entry("priority").or_insert_with(|| json!("none"));
    v.entry("listId").or_insert_with(|| json!("default"));
    let rule = v.entry("recurrence").or_insert(Value::Null);
    if t.repeat_changed {
        *rule = t.repeat.map_or(
            Value::Null,
            |r| json!({"frequency":REPEATS[(r.frequency as usize).min(3)],"interval":r.interval}),
        );
    }
    let steps = v
        .entry("subtasks")
        .or_insert_with(|| Value::Array(Vec::new()));
    if t.steps_changed {
        let old = steps.as_array().map_or(&[][..], Vec::as_slice);
        *steps = Value::Array(
            t.steps
                .iter()
                .map(|step| {
                    let mut item = old
                        .iter()
                        .rev()
                        .find(|s| s["id"] == step.id)
                        .cloned()
                        .unwrap_or(Value::Null);
                    item["id"] = json!(step.id);
                    item["title"] = json!(step.title);
                    item["completed"] = json!(step.completed);
                    item
                })
                .collect(),
        );
    }
    if t.reset_steps
        && let Some(items) = steps.as_array_mut()
    {
        for item in items.iter_mut().filter(|s| s.is_object()) {
            item["completed"] = Value::Bool(false)
        }
    }
    Value::Object(v)
}
pub(super) fn operation(task: &Task, id: &str, deleted: bool, now: i64) -> Value {
    let mut op = json!({"id":id,"type":if deleted{"delete"}else{"upsert"},"createdAt":now});
    op["task"] = write_task(task);
    op
}
pub(super) fn sidecar(bytes: &[u8]) -> Result<Vec<Value>, Error> {
    let mut root = object(bytes)?;
    let Some(Value::Array(items)) = root.remove("operations") else {
        return Err(Error::Json);
    };
    if root.get("version").is_some_and(|v| integer(v) != Some(1)) {
        return Err(Error::Version);
    }
    Ok(items)
}
impl State {
    pub fn decode(bytes: &[u8], port: Port) -> Result<Self, Error> {
        let mut root = object(bytes)?;
        if root
            .remove("version")
            .as_ref()
            .and_then(integer)
            .ok_or(Error::Json)?
            != 1
        {
            return Err(Error::Version);
        }
        let Some(Value::Array(rows)) = root.remove("tasks") else {
            return Err(Error::Json);
        };
        let revision = match root.remove("revision") {
            None => 0,
            Some(n) => integer(&n).filter(|v| *v >= 0).ok_or(Error::Json)?,
        };
        let mut ids = HashSet::new();
        let mut tasks = Vec::with_capacity(rows.len());
        for row in rows {
            let t = read_task(row, port)?;
            if !ids.insert(t.id.clone()) {
                return Err(Error::Task);
            }
            tasks.push(t);
        }
        let inline = root.contains_key("outbox");
        let operations = match root.remove("outbox") {
            None => vec![],
            Some(Value::Array(a)) => a,
            _ => return Err(Error::Json),
        };
        Ok(Self {
            revision,
            tasks,
            operations,
            inline,
            metadata: root,
        })
    }
    pub fn encode(&self) -> Result<String, Error> {
        let mut root = self.metadata.clone();
        root.insert("version".into(), json!(1));
        root.insert("revision".into(), json!(self.revision));
        root.insert(
            "tasks".into(),
            Value::Array(self.tasks.iter().map(write_task).collect()),
        );
        root.insert("outbox".into(), Value::Array(self.operations.clone()));
        dump(&Value::Object(root))
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn depth_counts_containers_outside_escaped_strings() {
        let nested = format!(r#"{}"\"[{{"{}"#, "[".repeat(48), "]".repeat(48));
        assert_eq!(bounded(nested.as_bytes()), Ok(()));
        assert_eq!(bounded(format!("[{nested}]").as_bytes()), Err(Error::Limit));
    }

    #[test]
    fn stored_revision_must_be_exactly_representable_in_i64() {
        assert_eq!(integer(&json!(i64::MAX)), Some(i64::MAX));
        assert_eq!(integer(&json!(i64::MAX as f64)), None);
        assert_eq!(integer(&json!(1.0)), Some(1));
        assert_eq!(integer(&json!(1.5)), None);
        assert_eq!(integer(&json!(u64::MAX)), None);
    }

    #[test]
    fn edit_preserves_unknown_rule_and_only_retained_step_fields() {
        let t = Task {
            metadata: serde_json::from_value(json!({
                "recurrence":{"frequency":"future","offsets":[1,2]},
                "subtasks":[{"id":"drop","extra":1},{"id":"keep","extra":2}]
            }))
            .unwrap(),
            steps: vec![Step {
                id: "keep".into(),
                title: "new".into(),
                completed: true,
            }],
            steps_changed: true,
            ..Task::default()
        };
        let value = write_task(&t);
        assert_eq!(value["recurrence"], t.metadata["recurrence"]);
        assert_eq!(
            value["subtasks"],
            json!([{"id":"keep","title":"new","completed":true,"extra":2}])
        );
    }
}

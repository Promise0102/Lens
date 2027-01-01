//! Typed, synchronous projections for the existing TaskView/TaskRecord API.
//! No host pointer lives in the Rust repository. Views produced below are
//! valid only within their callback and are copied by the recipient.
use super::super::{
    storage::{Files, Output, Slice},
    text::Text,
};
use super::*;
use codec::State;
use repository::{Command, Repository, Source, Warning};
use std::ffi::c_void;

fn string(s: Text) -> Result<String, Error> {
    s.read().map(str::to_owned).ok_or(Error::Task)
}
#[repr(C)]
struct StepView {
    id: Text,
    title: Text,
    completed: bool,
}
fn steps(source: &[Step]) -> Vec<StepView> {
    source
        .iter()
        .map(|s| StepView {
            id: Text::new(&s.id),
            title: Text::new(&s.title),
            completed: s.completed,
        })
        .collect()
}
fn read_steps(slice: &Slice<StepView>) -> Result<Vec<Step>, Error> {
    slice
        .get()
        .iter()
        .map(|s| {
            Ok(Step {
                id: string(s.id)?,
                title: string(s.title)?,
                completed: s.completed,
            })
        })
        .collect()
}
#[repr(C)]
pub(in crate::productivity) struct View {
    id: Text,
    title: Text,
    notes: Text,
    time: Timing,
    draft: Reminder,
    steps: Slice<StepView>,
    created: i64,
    updated: i64,
    revision: i64,
    deleted: i64,
    day: Date,
    color: i32,
    repeat: Repeat,
    has_day: bool,
    has_repeat: bool,
    completed: bool,
    projected: bool,
}
impl View {
    pub(in crate::productivity) fn calendar_row(&self, port: Port) -> Result<Value, Error> {
        self.read().map(|t| super::board::row(&t, port))
    }
    pub(in crate::productivity) fn calendar_fields(&self) -> (Patch, Option<Date>) {
        (
            Patch {
                title: Some(self.title.read().unwrap_or_default().to_owned()),
                notes: Some(self.notes.read().unwrap_or_default().to_owned()),
                schedule: self.time.scheduled.then_some(self.time.schedule),
                color: Some(self.color),
                reminder: Some(self.draft),
                repeat: Some(self.has_repeat.then_some(self.repeat)),
                steps: None,
            },
            self.has_day.then_some(self.day),
        )
    }

    fn from(t: &Task, steps: &[StepView]) -> Self {
        Self {
            id: Text::new(&t.id),
            title: Text::new(&t.title),
            notes: Text::new(&t.notes),
            time: t.time,
            draft: t.draft,
            steps: Slice::new(steps),
            created: t.created,
            updated: t.updated,
            revision: t.revision,
            deleted: t.deleted_at.unwrap_or(0),
            day: t.day.unwrap_or_default(),
            color: t.color,
            repeat: t.repeat.unwrap_or(Repeat {
                frequency: 0,
                interval: 1,
            }),
            has_day: t.day.is_some(),
            has_repeat: t.repeat.is_some(),
            completed: t.completed,
            projected: t.projected,
        }
    }
    pub(super) fn read(&self) -> Result<Task, Error> {
        Ok(Task {
            id: string(self.id)?,
            title: string(self.title)?,
            notes: string(self.notes)?,
            time: self.time,
            draft: self.draft,
            steps: read_steps(&self.steps)?,
            created: self.created,
            updated: self.updated,
            revision: self.revision,
            deleted_at: self.time.deleted.then_some(self.deleted),
            day: self.has_day.then_some(self.day),
            color: self.color,
            repeat: self.has_repeat.then_some(self.repeat),
            completed: self.completed,
            projected: self.projected,
            ..Task::default()
        })
    }
}
#[repr(C)]
struct Record {
    view: View,
    metadata: Text,
    tags: Slice<Text>,
    sort_key: f64,
    completed_at: i64,
    has_completed: bool,
    reset_steps: bool,
    steps_changed: bool,
    repeat_changed: bool,
}
impl Record {
    fn read(&self) -> Result<Task, Error> {
        Ok(Task {
            metadata: serde_json::from_slice(self.metadata.bytes()).map_err(|_| Error::Json)?,
            tags: self
                .tags
                .get()
                .iter()
                .copied()
                .map(string)
                .collect::<Result<_, _>>()?,
            sort_key: self.sort_key,
            completed_at: self.has_completed.then_some(self.completed_at),
            reset_steps: self.reset_steps,
            steps_changed: self.steps_changed,
            repeat_changed: self.repeat_changed,
            ..self.view.read()?
        })
    }
}
type RecordFn = extern "C" fn(*mut c_void, &Record) -> bool;
fn send_record(ctx: *mut c_void, send: RecordFn, t: &Task) -> Result<(), Error> {
    let steps = steps(&t.steps);
    let metadata = serde_json::to_string(&t.metadata).map_err(|_| Error::Json)?;
    let tags: Vec<_> = t.tags.iter().map(|s| Text::new(s)).collect();
    send(
        ctx,
        &Record {
            view: View::from(t, &steps),
            metadata: Text::new(&metadata),
            tags: Slice::new(&tags),
            sort_key: t.sort_key,
            completed_at: t.completed_at.unwrap_or(0),
            has_completed: t.completed_at.is_some(),
            reset_steps: t.reset_steps,
            steps_changed: t.steps_changed,
            repeat_changed: t.repeat_changed,
        },
    )
    .then_some(())
    .ok_or(Error::Json)
}
#[repr(C)]
pub(in crate::productivity) struct Edit<'a> {
    title: Text,
    notes: Text,
    schedule: Option<&'a Schedule>,
    color: Option<&'a i32>,
    reminder: Option<&'a Reminder>,
    repeat: Option<&'a Repeat>,
    steps: Slice<StepView>,
    has_repeat: bool,
    has_steps: bool,
}
impl Edit<'_> {
    pub(in crate::productivity) fn read(&self) -> Result<Patch, Error> {
        Ok(Patch {
            title: (!self.title.data.is_null())
                .then(|| string(self.title))
                .transpose()?,
            notes: (!self.notes.data.is_null())
                .then(|| string(self.notes))
                .transpose()?,
            schedule: self.schedule.copied(),
            color: self.color.copied(),
            reminder: self.reminder.copied(),
            repeat: self.has_repeat.then_some(self.repeat.copied()),
            steps: self
                .has_steps
                .then(|| read_steps(&self.steps))
                .transpose()?,
        })
    }
}
pub(in crate::productivity) fn with_edit<T>(p: &Patch, f: impl FnOnce(&Edit<'_>) -> T) -> T {
    let items = steps(p.steps.as_deref().unwrap_or_default());
    f(&Edit {
        title: p.title.as_deref().map(Text::new).unwrap_or_default(),
        notes: p.notes.as_deref().map(Text::new).unwrap_or_default(),
        schedule: p.schedule.as_ref(),
        color: p.color.as_ref(),
        reminder: p.reminder.as_ref(),
        repeat: p.repeat.as_ref().and_then(Option::as_ref),
        steps: Slice::new(&items),
        has_repeat: p.repeat.is_some(),
        has_steps: p.steps.is_some(),
    })
}

fn status(f: impl FnOnce() -> Result<(), Error>) -> Error {
    f().err().unwrap_or(Error::None)
}
#[unsafe(no_mangle)]
extern "C" fn lens_todo_patch(
    r: &Record,
    p: &Edit<'_>,
    creating: bool,
    port: Port,
    ctx: *mut c_void,
    send: RecordFn,
) -> Error {
    status(|| {
        let mut task = r.read()?;
        task.edit(p.read()?, creating, port)?;
        send_record(ctx, send, &task)
    })
}
#[unsafe(no_mangle)]
extern "C" fn lens_todo_complete(
    r: &Record,
    now: i64,
    id: Text,
    port: Port,
    ctx: *mut c_void,
    send: RecordFn,
) -> Error {
    status(|| {
        let mut task = r.read()?;
        let next = task.complete(now, string(id)?, port)?;
        send_record(ctx, send, &task)?;
        if let Some(next) = next {
            send_record(ctx, send, &next)?
        }
        Ok(())
    })
}
type OperationFn = extern "C" fn(*mut c_void, Text, Text) -> bool;
fn send_operations(ops: &[Value], ctx: *mut c_void, send: OperationFn) -> Result<(), Error> {
    for op in ops {
        let id = op["id"].as_str().map(Text::new).unwrap_or_default();
        if !send(ctx, Text::new(&op.to_string()), id) {
            return Err(Error::Json);
        }
    }
    Ok(())
}
#[unsafe(no_mangle)]
extern "C" fn lens_todo_decode(
    input: Text,
    port: Port,
    ctx: *mut c_void,
    root: extern "C" fn(*mut c_void, i64, bool, Text) -> bool,
    send: RecordFn,
    op: OperationFn,
) -> Error {
    status(|| {
        let s = State::decode(input.bytes(), port)?;
        let metadata = serde_json::to_string(&s.metadata).map_err(|_| Error::Json)?;
        if !root(ctx, s.revision, s.inline, Text::new(&metadata)) {
            return Err(Error::Json);
        }
        for task in &s.tasks {
            send_record(ctx, send, task)?
        }
        send_operations(&s.operations, ctx, op)
    })
}
#[unsafe(no_mangle)]
extern "C" fn lens_todo_sidecar(input: Text, ctx: *mut c_void, send: OperationFn) -> Error {
    status(|| send_operations(&codec::sidecar(input.bytes())?, ctx, send))
}
fn output(ctx: *mut c_void, send: Output, text: &str) -> Result<(), Error> {
    send(ctx, Text::new(text)).then_some(()).ok_or(Error::Json)
}
#[unsafe(no_mangle)]
extern "C" fn lens_todo_encode(
    revision: i64,
    metadata: Text,
    rows: Slice<Record>,
    ops: Slice<Text>,
    ctx: *mut c_void,
    send: Output,
) -> Error {
    status(|| {
        let state = State {
            revision,
            inline: true,
            metadata: serde_json::from_slice(metadata.bytes()).map_err(|_| Error::Json)?,
            tasks: rows
                .get()
                .iter()
                .map(Record::read)
                .collect::<Result<_, _>>()?,
            operations: ops
                .get()
                .iter()
                .map(|s| s.json().ok_or(Error::Json))
                .collect::<Result<_, _>>()?,
        };
        output(ctx, send, &state.encode()?)
    })
}
#[unsafe(no_mangle)]
extern "C" fn lens_todo_operation(
    r: &Record,
    id: Text,
    deleted: bool,
    now: i64,
    ctx: *mut c_void,
    send: Output,
) -> Error {
    status(|| {
        let op = codec::operation(&r.read()?, id.read().ok_or(Error::Json)?, deleted, now);
        output(ctx, send, &codec::dump(&op)?)
    })
}
#[unsafe(no_mangle)]
extern "C" fn lens_todo_account(key: Text) -> bool {
    key.read().is_some_and(repository::account)
}
#[unsafe(no_mangle)]
extern "C" fn lens_todo_new(base: Text, sync: bool) -> *mut Repository {
    Box::into_raw(Box::new(Repository::new(
        base.read().unwrap_or_default().into(),
        sync,
    )))
}
#[unsafe(no_mangle)]
extern "C" fn lens_todo_free(ptr: *mut Repository) {
    // SAFETY: the C++ Impl is the unique owner of the box returned by lens_todo_new.
    unsafe { drop(Box::from_raw(ptr)) }
}
#[unsafe(no_mangle)]
extern "C" fn lens_todo_switch(
    repo: &mut Repository,
    key: Text,
    files: &mut Files,
    port: Port,
    source: &mut Source,
) -> Error {
    status(|| repo.switch(key.read().unwrap_or_default(), files, port, source))
}
#[repr(C)]
struct Request<'a> {
    key: Text,
    generation: u64,
    kind: i32,
    id: Text,
    patch: Edit<'a>,
}
#[unsafe(no_mangle)]
extern "C" fn lens_todo_dispatch(
    repo: &mut Repository,
    r: &Request<'_>,
    now: i64,
    port: Port,
    files: &Files,
    ctx: *mut c_void,
    generate: extern "C" fn(*mut c_void, &mut Text) -> bool,
    committed: &mut bool,
) -> Error {
    let c = Command {
        key: r.key.read().unwrap_or_default(),
        generation: r.generation,
        kind: r.kind,
        id: r.id.read().unwrap_or_default(),
        patch: r.patch.read(),
    };
    *committed = false;
    status(|| {
        *committed = repo.dispatch(c, now, port, files, || {
            let mut id = Text::default();
            generate(ctx, &mut id)
                .then(|| id.read().map(str::to_owned))
                .flatten()
        })?;
        Ok(())
    })
}
#[repr(C)]
struct Header {
    key: Text,
    generation: u64,
    revision: i64,
    outbox: usize,
    count: usize,
    warning: Warning,
    writable: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_todo_snapshot(
    repo: &Repository,
    ctx: *mut c_void,
    header: extern "C" fn(*mut c_void, &Header) -> bool,
    send: extern "C" fn(*mut c_void, &View) -> bool,
) -> bool {
    header(
        ctx,
        &Header {
            key: Text::new(&repo.key),
            generation: repo.generation,
            revision: repo.state.revision,
            outbox: repo.state.operations.len(),
            count: repo.state.tasks.len(),
            warning: repo.warning,
            writable: repo.writable,
        },
    ) && repo
        .state
        .tasks
        .iter()
        .all(|t| send(ctx, &View::from(t, &steps(&t.steps))))
}
impl View {
    pub(super) fn visible(&self) -> bool {
        !self.time.deleted && !self.projected
    }
    pub(super) fn order(&self) -> (bool, std::cmp::Reverse<i64>) {
        (
            self.completed,
            std::cmp::Reverse(if self.completed { self.updated } else { 0 }),
        )
    }
    pub(super) fn matches(&self, id: &str) -> bool {
        !self.time.deleted && self.id.bytes() == id.as_bytes()
    }
    pub(super) fn schedule(&self) -> Option<Schedule> {
        self.time.scheduled.then_some(self.time.schedule)
    }
    pub(super) fn day(&self) -> Date {
        if self.has_day {
            self.day
        } else {
            Date::default()
        }
    }
}

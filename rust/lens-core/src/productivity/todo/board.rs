//! The board and native popup share row serialization and edit validation.
//! Take a fresh snapshot after dispatch: the host may run change listeners.
use super::super::{
    sheet,
    storage::{Output, Slice},
    text::Text,
};
use super::{
    bridge::{Edit, View, with_edit},
    *,
};
use serde_json::json;
use std::ffi::{CStr, c_char, c_void};

fn error_name(code: i32) -> &'static CStr {
    match code {
        0 => c"",
        2 => c"stale",
        3 | 4 => c"read-only",
        9 => c"invalid-task",
        10 => c"invalid-time",
        12 | 13 => c"not-found",
        17 => c"limit",
        _ => c"save",
    }
}
pub(super) fn row(t: &Task, port: Port) -> Value {
    let mut row = json!({
        "id":t.id,"title":t.title,"notes":t.notes,"completed":t.completed,
        "color":COLORS[(t.color as usize).min(COLORS.len()-1)],
        "repeat":t.repeat.is_some(),"date":"","time":"","end":"","allDay":false,"days":1,"endDate":"",
        "subtasks":t.steps,
        "frequency":t.repeat.map_or("none",|r|REPEATS[(r.frequency as usize).min(3)]),
        "reminder":match t.draft.kind{0=>-1,1=>t.draft.lead/60000,_=>-2},
    });
    if t.time.scheduled {
        sheet::display(&mut row, port, t.time.schedule)
    } else if let Some(day) = t.day {
        row["date"] = json!(sheet::date_text(day))
    }
    row
}

#[unsafe(no_mangle)]
extern "C" fn lens_sheet_error(code: i32) -> *const c_char {
    error_name(code).as_ptr()
}
#[unsafe(no_mangle)]
extern "C" fn lens_sheet_date(day: Date, ctx: *mut c_void, send: Output) -> bool {
    send(ctx, Text::new(&sheet::date_text(day)))
}
#[unsafe(no_mangle)]
extern "C" fn lens_sheet_row(view: &View, port: Port, ctx: *mut c_void, send: Output) -> bool {
    view.read()
        .is_ok_and(|task| send(ctx, Text::new(&row(&task, port).to_string())))
}
#[unsafe(no_mangle)]
extern "C" fn lens_sheet_patch(
    fields: Text,
    previous: Option<&Schedule>,
    creating: bool,
    port: Port,
    now: i64,
    ctx: *mut c_void,
    send: extern "C" fn(*mut c_void, &Edit<'_>) -> bool,
) -> *const c_char {
    match fields
        .json()
        .ok_or("invalid")
        .and_then(|v| sheet::patch(&v, previous.copied(), creating, port, now))
    {
        Ok(p) => {
            if with_edit(&p, |e| send(ctx, e)) {
                c"".as_ptr()
            } else {
                c"invalid".as_ptr()
            }
        }
        Err("invalid-time") => c"invalid-time".as_ptr(),
        _ => c"invalid".as_ptr(),
    }
}
#[repr(C)]
struct Board<'a> {
    rows: Slice<View>,
    port: Option<&'a Port>,
    now: i64,
    writable: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_board_state(
    b: &Board<'_>,
    result: Text,
    error: Text,
    request: u32,
    ctx: *mut c_void,
    send: Output,
) -> bool {
    let mut message = json!({
        "version":1,"type":"todo-board-state","result":result.read().unwrap_or_default(),
        "error":error.read().unwrap_or_default(),"available":b.port.is_some(),"writable":b.port.is_some()&&b.writable,
        "today":b.port.and_then(|p|p.local(b.now)).map(|t|sheet::date_text(t.date)).unwrap_or_default(),
        "tasks":[]
    });
    if request != 0 {
        message["requestId"] = json!(request)
    }
    if let Some(port) = b.port {
        let mut rows: Vec<_> = b.rows.get().iter().filter(|v| v.visible()).collect();
        rows.sort_by_key(|v| v.order());
        let tasks = rows
            .into_iter()
            .take(1000)
            .map(|v| v.read().map(|t| row(&t, *port)))
            .collect::<Result<Vec<_>, _>>();
        let Ok(tasks) = tasks else { return false };
        message["tasks"] = Value::Array(tasks);
    }
    send(ctx, Text::new(&message.to_string()))
}
#[repr(C)]
struct Reply {
    result: Text,
    error: Text,
    request: u32,
}
impl Reply {
    fn new(result: &'static str, error: &'static str, request: u32) -> Self {
        Self {
            result: Text::new(result),
            error: Text::new(error),
            request,
        }
    }
}
type Open = extern "C" fn(*mut c_void, Text, Date) -> bool;
type Dispatch = extern "C" fn(*mut c_void, i32, Text, &Edit<'_>) -> i32;
fn command(b: &Board<'_>, v: &Value, ctx: *mut c_void, open: Open, dispatch: Dispatch) -> Reply {
    let snapshot = Reply::new("snapshot", "", 0);
    let action = v["action"].as_str().unwrap_or_default();
    if action == "snapshot" {
        return snapshot;
    }
    let request = match v.get("requestId") {
        None => 0,
        Some(id) => match id.as_u64().and_then(|n| u32::try_from(n).ok()) {
            Some(n) if n > 0 => n,
            _ => return Reply::new("error", "invalid", 0),
        },
    };
    let reject = |s| Reply::new("error", s, request);
    let Some(port) = b.port.filter(|_| b.writable) else {
        return reject("read-only");
    };
    let mut id = "";
    let mut previous = None;
    if action != "add" {
        let Some(key) = v["id"].as_str() else {
            return reject("invalid");
        };
        let Some(t) = b.rows.get().iter().find(|t| t.matches(key)) else {
            return reject("not-found");
        };
        id = key;
        previous = t.schedule();
        if action == "open" {
            let day = previous
                .and_then(|s| port.local(s.start))
                .map_or_else(|| t.day(), |t| t.date);
            return if open(ctx, Text::new(id), day) {
                snapshot
            } else {
                reject("invalid")
            };
        }
    }
    let mut patch = Patch::default();
    let kind = match action {
        "add" | "update" => {
            let creating = action == "add";
            patch = match sheet::patch(v, previous, creating, *port, b.now) {
                Ok(p) => p,
                Err(error) => return reject(error),
            };
            i32::from(!creating)
        }
        "complete" => 2,
        "restore" => 3,
        "delete" => 4,
        _ => return reject("invalid"),
    };
    let error = with_edit(&patch, |e| dispatch(ctx, kind, Text::new(id), e));
    if error == 0 {
        Reply::new("applied", "", request)
    } else {
        reject(error_name(error).to_str().unwrap_or("save"))
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_board_command(
    b: &Board<'_>,
    input: Text,
    ctx: *mut c_void,
    open: Open,
    dispatch: Dispatch,
    out: &mut Reply,
) -> bool {
    let Some(v) = input.json() else { return false };
    if v["version"] != 1 || v["scope"] != "todo-board" {
        return false;
    }
    *out = command(b, &v, ctx, open, dispatch);
    true
}

use super::{controls_tests::press, *};

fn enter(ui: &mut Ui, text: &str) -> Vec<Action> {
    ui.input(Event::Key(0x20041));
    for c in text.chars() {
        ui.input(Event::Text(c));
    }
    ui.input(Event::Key(13))
}
fn tasks() -> Value {
    json!({"version":1,"type":"todo-board-state","available":true,"writable":true,"error":"","result":"snapshot","today":"2028-02-29",
        "tasks":[{"id":"one","title":"汇报 🦀","notes":"第一个任务","date":"2028-02-29","allDay":false,"time":"17:45","end":"18:45","days":1,
            "frequency":"none","color":"blue","reminder":-2,"completed":false,"subtasks":[{"id":"s","title":"校对","completed":false}]},
            {"id":"two","title":"晨练","date":"2028-03-01","completed":false,"allDay":true,"days":2,"subtasks":[]}]})
}
fn board() -> Ui {
    let mut ui = ready();
    ui.apply_snapshot(&tasks());
    assert!(ui.state(board::SCOPE).is_null());
    ui.open("todayTodo", "");
    assert_eq!(
        press(&mut ui, "tab/board"),
        vec![Action::Post(
            json!({"version":1,"scope":"todo-board","action":"snapshot"})
        )]
    );
    ui.apply_snapshot(&tasks());
    ui
}
fn details() -> Ui {
    let mut ui = board();
    assert!(press(&mut ui, "tasks/detail/0").is_empty());
    ui
}
fn posted(actions: Vec<Action>) -> Value {
    let [Action::Post(data)] = actions.as_slice() else {
        panic!("{actions:?}")
    };
    data.clone()
}
#[test]
fn board_snapshots_do_not_acknowledge_and_late_replies_never_retarget_tasks() {
    let mut ui = details();
    let mut reply = tasks();
    reply["result"] = json!("applied");
    reply["tasks"][0]["completed"] = json!(true);
    let wire = posted(press(&mut ui, "tasks/complete"));
    assert_eq!(wire["id"], "one");
    assert_eq!(wire["action"], "complete");
    let id = wire["requestId"].as_u64().unwrap();
    for wrong in [
        Value::Null,
        json!(id - 1),
        json!(id + 1),
        json!(-1),
        json!(0),
    ] {
        if wrong.is_number() {
            reply["requestId"] = wrong;
        }
        ui.apply_snapshot(&reply);
        assert!(ui.busy(board::SCOPE));
        assert_eq!(ui.edit_state(board::SCOPE)["completed"], false);
    }
    ui.apply_snapshot(&tasks());
    assert!(ui.busy(board::SCOPE));
    reply["requestId"] = json!(id);
    reply["tasks"].as_array_mut().unwrap().reverse();
    ui.apply_snapshot(&reply);
    assert!(!ui.busy(board::SCOPE));
    assert_eq!(ui.task, Some(1));
    assert_eq!(ui.edit_state(board::SCOPE)["completed"], true);
    let restore = posted(press(&mut ui, "tasks/restore"));
    assert_eq!(restore["id"], "one");
    assert_eq!(restore["action"], "restore");
    reply["tasks"][1]["title"] = json!("过时");
    ui.apply_snapshot(&reply);
    assert_ne!(ui.edit_state(board::SCOPE)["title"], "过时");
    assert!(ui.busy(board::SCOPE));
    ui.open("home", "");
    assert!(ui.state(board::SCOPE).is_null());
    assert!(ui.task.is_none());
    ui.open("todayTodo", "board");
    reply["requestId"] = restore["requestId"].clone();
    ui.apply_snapshot(&reply);
    assert!(ui.state(board::SCOPE).is_null());
    ui.apply_snapshot(&tasks());
    press(&mut ui, "tasks/detail/0");
    press(&mut ui, "tasks/remove");
    assert_eq!(ui.prompt, Some(Prompt::DropTodo));
    let mut changed = tasks();
    changed["tasks"][0]["title"] = json!("更新");
    ui.apply_snapshot(&changed);
    assert!(ui.prompt.is_none() && ui.input(Event::Key(13)).is_empty());
    press(&mut ui, "tasks/remove");
    changed["tasks"].as_array_mut().unwrap().remove(0);
    ui.apply_snapshot(&changed);
    assert!(ui.task.is_none() && ui.answer(true).is_none());
}
#[test]
fn board_delete_add_filter_search_and_privacy() {
    let mut ui = board();
    press(&mut ui, "tasks/filter/2");
    press(&mut ui, "tasks/detail/0");
    assert_eq!(ui.task, Some(1));
    press(&mut ui, "tasks/remove");
    assert!(ui.input(Event::Key(27)).is_empty());
    assert!(press(&mut ui, "tasks/remove").is_empty());
    let delete = posted(press(&mut ui, "dialog/allow"));
    assert_eq!(delete["action"], "delete");
    assert_eq!(delete["id"], "two");
    let mut ui = board();
    press(&mut ui, "tasks/search");
    assert!(enter(&mut ui, "第一个").is_empty());
    press(&mut ui, "tasks/add");
    let add = posted(enter(&mut ui, "计划 🎵｜测试"));
    assert_eq!(add["date"], "2028-02-29");
    assert_eq!(add["title"], "计划 🎵｜测试");
    assert_eq!(add["action"], "add");
    assert!(add.get("id").is_none());
    ui.frame(660., 480., ui.tick + 10001);
    assert!(!ui.busy(board::SCOPE) && ui.error.is_some());
    press(&mut ui, "tasks/search");
    enter(&mut ui, "明天");
    ui.apply_snapshot(&json!({"type":"visibility","version":1,"visible":false}));
    ui.apply_snapshot(&tasks());
    assert!(ui.state(board::SCOPE).is_null() && ui.board_query.is_empty());
    ui.apply_snapshot(&json!({"type":"visibility","version":1,"visible":true}));
    assert!(ui.current_request().is_some());
    let mut readonly = tasks();
    readonly["writable"] = json!(false);
    ui.apply_snapshot(&readonly);
    press(&mut ui, "tasks/detail/0");
    draw(&mut ui);
    assert_eq!(ui.task, Some(0));
    assert!(
        !ui.hits
            .iter()
            .any(|h| matches!(h.action,Control::Set(board::SCOPE,key,_) if key!="list"))
    );
}
#[test]
fn board_schedule_patches_keep_unrelated_fields_and_reject_stale_edits() {
    for (key, txt, expected) in [
        ("date", "2028-03-01", json!({"date":"2028-03-01"})),
        ("time", "19:05", json!({"time":"19:05"})),
        (
            "end",
            "19:15",
            json!({"date":"2028-02-29","time":"17:45","end":"19:15","allDay":false,"days":1}),
        ),
        (
            "days",
            "2",
            json!({"date":"2028-02-29","time":"17:45","end":"18:45","allDay":false,"days":2}),
        ),
        ("reminder", "15", json!({"reminder":15})),
        ("title", "整理 🐾", json!({"title":"整理 🐾"})),
    ] {
        let mut ui = details();
        let id = if matches!(key, "title" | "reminder") {
            format!("tasks/{key}")
        } else {
            format!("edit/todo-board/{key}")
        };
        press(&mut ui, &id);
        let mut wire = posted(enter(&mut ui, txt));
        assert_eq!(wire["id"], "one");
        assert_eq!(wire["action"], "update");
        for key in ["version", "scope", "id", "action", "requestId"] {
            wire.as_object_mut().unwrap().remove(key).unwrap();
        }
        assert_eq!(wire, expected);
    }
    let mut ui = details();
    let steps = posted(press(&mut ui, "tasks/step/0"));
    assert_eq!(
        steps["subtasks"],
        json!([{"id":"s","title":"校对","completed":true}])
    );
    let mut ui = details();
    press(&mut ui, "edit/todo-board/date");
    for bad in [
        "2027-02-29",
        "3000-01-01",
        "1969-12-31",
        "2028-2-29",
        "２０２８",
    ] {
        assert!(enter(&mut ui, bad).is_empty());
        assert!(ui.editing_name());
    }
    let mut data = tasks();
    data["writable"] = json!(false);
    ui.apply_snapshot(&data);
    assert!(!ui.editing_name() && ui.answer(true).is_none());
}
#[test]
fn notification_edits_and_countdown_dates_guard_values_and_instances() {
    let mut ui = ready();
    ui.open("dynamicIsland", "notifications");
    let mut prefs = json!({"version":1,"type":"island-notifications-state","preferences":{"sleepEnabled":true,"sleepTime":"23:00","sleepLeadMinutes":15,"offWorkEnabled":true,"offWorkTime":"18:00","offWorkStyle":"default"}});
    ui.apply_snapshot(&prefs);
    for (key, txt) in [("sleepTime", "00:00"), ("offWorkTime", "23:59")] {
        press(&mut ui, &format!("edit/island-notifications/{key}"));
        for bad in ["24:00", "18:60", "8:00", "aa:aa", "08.35", "-1:20", "08:🕰"] {
            assert!(enter(&mut ui, bad).is_empty() && ui.editing_name());
        }
        assert_eq!(
            posted(enter(&mut ui, txt)),
            json!({"version":1,"scope":"island-notifications","action":"set","key":key,"value":txt})
        );
        prefs["preferences"][key] = json!(txt);
        prefs["result"] = json!("applied");
        ui.apply_snapshot(&prefs);
    }
    press(&mut ui, "edit/island-notifications/offWorkTime");
    prefs["preferences"]["offWorkEnabled"] = json!(false);
    ui.apply_snapshot(&prefs);
    assert!(!ui.editing_name());
    ui.open("countdown", "");
    let mut state =
        json!({"version":1,"type":"countdown-state","preset":"custom","date":0,"instance":1});
    ui.apply_snapshot(&state);
    press(&mut ui, "edit/countdown/date");
    for bad in [
        "1970-01-01",
        "1900-02-29",
        "2100-02-29",
        "2026-04-31",
        "2000-02-30",
    ] {
        assert!(enter(&mut ui, bad).is_empty() && ui.editing_name());
    }
    state["instance"] = json!(2);
    ui.apply_snapshot(&state);
    assert!(ui.prompt.is_none());
    press(&mut ui, "edit/countdown/date");
    assert_eq!(
        enter(&mut ui, "9999-12-31"),
        post("v1|countdown|date|2932896")
    );
    ui.apply_snapshot(
        &json!({"version":1,"type":"dynamicIsland-state","expandedLayout":8,"countdownDate":0}),
    );
    ui.open("dynamicIsland", "expanded");
    ui.point.style = "countdown";
    press(&mut ui, "edit/dynamicIsland/countdownDate");
    assert_eq!(
        enter(&mut ui, "1970-01-02"),
        post("v1|dynamicIsland|countdownDate|1")
    );
}
#[test]
fn city_search_and_pagination_only_send_packaged_geo_keys() {
    let mut ui = ready();
    ui.apply_snapshot(&json!({"version":1,"type":"weather-state","city":"auto"}));
    ui.open("weather", "");
    press(&mut ui, "tab/cities");
    press(&mut ui, "page/next");
    assert_eq!(ui.offset, 12);
    press(&mut ui, "cities/search");
    enter(&mut ui, "哈尔滨");
    assert_eq!(ui.offset, 0);
    assert_eq!(
        press(&mut ui, "cities/0"),
        post("v1|weather|city|geo-2037013")
    );
    ui.apply_snapshot(&json!({"version":1,"type":"weather-state","city":"geo-2037013"}));
    press(&mut ui, "cities/search");
    enter(&mut ui, "|v1|");
    draw(&mut ui);
    assert!(!ui.hits.iter().any(|hit| hit.id == "cities/0"));
    ui.open("home", "");
    assert!(ui.cities.is_none());
}

#[test]
fn board_changes_never_act_on_a_stale_mouse_press_or_wrong_id() {
    let mut ui = board();
    draw(&mut ui);
    let b = hit(&ui, "tasks/detail/0");
    ui.input(Event::Down(b.x + 5., b.mid()));
    let mut data = tasks();
    data["tasks"].as_array_mut().unwrap().reverse();
    ui.apply_snapshot(&data);
    ui.input(Event::Up(b.x + 5., b.mid()));
    assert!(ui.task.is_none());
    press(&mut ui, "tasks/detail/0");
    assert_eq!(ui.task, Some(1));
    let wire = posted(press(&mut ui, "tasks/complete"));
    data["result"] = json!("error");
    data["requestId"] = wire["requestId"].clone();
    data["error"] = json!("read-only");
    data["writable"] = json!(false);
    ui.apply_snapshot(&data);
    assert!(!ui.busy(board::SCOPE));
    assert!(!ui.board_writable());
    assert_eq!(ui.edit_state(board::SCOPE)["completed"], false);
    ui.apply_snapshot(&tasks());
    press(&mut ui, "tasks/remove");
    let mut duplicate = tasks();
    duplicate["tasks"][1]["id"] = json!("one");
    ui.apply_snapshot(&duplicate);
    assert!(ui.task.is_none() && ui.prompt.is_none() && ui.answer(true).is_none());
}

#[test]
fn board_repeat_color_full_editor_and_multiday_schedules_match_sheet_fields() {
    for (id, key, value) in [
        (
            "choice/todo-board/frequency/2",
            "frequency",
            json!("weekdays"),
        ),
        ("choice/todo-board/color/3", "color", json!("yellow")),
        ("tasks/disable", "reminder", json!(-1)),
        ("cmd/todo-board/allDay", "allDay", json!(true)),
    ] {
        let mut ui = details();
        let wire = posted(press(&mut ui, id));
        assert_eq!(wire["action"], "update");
        assert_eq!(wire["id"], "one");
        assert_eq!(wire[key], value);
        assert!(wire.get("notes").is_none());
        if key == "allDay" {
            assert_eq!(wire["date"], "2028-02-29");
            assert_eq!(wire["days"], 1);
        }
    }
    let mut ui = details();
    assert_eq!(
        posted(press(&mut ui, "tasks/open")),
        json!({"version":1,"scope":"todo-board","action":"open","id":"one"})
    );
    assert!(!ui.busy(board::SCOPE));
    let mut ui = board();
    press(&mut ui, "tasks/detail/1");
    press(&mut ui, "edit/todo-board/date");
    let wire = posted(enter(&mut ui, "2030-08-10"));
    assert_eq!(wire["allDay"], true);
    assert_eq!(wire["days"], 2);
    assert_eq!(wire["date"], "2030-08-10");
    assert!(wire.get("time").is_none());
}

#[test]
fn task_notes_use_multiline_controls_and_preserve_literal_text() {
    let mut ui = details();
    press(&mut ui, "tasks/notes");
    ui.input(Event::Key(0x20041));
    for c in "第一行 🐾".chars() {
        ui.input(Event::Text(c));
    }
    assert!(ui.input(Event::Key(13)).is_empty());
    for c in "v1|todo-board|delete".chars() {
        ui.input(Event::Text(c));
    }
    ui.input(Event::Key(38));
    ui.input(Event::Key(36));
    ui.input(Event::Text('※'));
    let wire = posted(ui.input(Event::Key(0x2000d)));
    assert_eq!(wire["action"], "update");
    assert_eq!(wire["id"], "one");
    assert_eq!(wire["notes"], "※第一行 🐾\nv1|todo-board|delete");
    assert!(wire.get("subtasks").is_none());
    let mut ui = details();
    press(&mut ui, "tasks/notes");
    ui.input(Event::Key(0x20041));
    ui.input(Event::Key(8));
    assert_eq!(posted(press(&mut ui, "dialog/allow"))["notes"], "");
}
#[test]
fn memo_capacity_tracks_utf16_and_read_only_blocks_every_edit() {
    let mut ui = details();
    let mut state = tasks();
    let text = "雪".repeat(9999);
    state["tasks"][0]["notes"] = json!(text);
    ui.apply_snapshot(&state);
    press(&mut ui, "tasks/notes");
    ui.input(Event::Key(0x20023));
    ui.input(Event::Text('🌐'));
    assert_eq!(ui.name.raw(), text);
    ui.input(Event::Text('！'));
    let wire = posted(press(&mut ui, "dialog/allow"));
    assert_eq!(
        wire["notes"].as_str().unwrap().encode_utf16().count(),
        10000
    );
    assert!(wire.to_string().encode_utf16().count() > 8192);
    let mut ui = details();
    state["writable"] = json!(false);
    ui.apply_snapshot(&state);
    press(&mut ui, "tasks/notes");
    for key in [0x20041, 8, 13, 46, 0x2000d] {
        assert!(ui.input(Event::Key(key)).is_empty());
    }
    ui.input(Event::Text('X'));
    assert_eq!(ui.name.raw(), text);
    assert!(ui.answer(true).is_none());
    ui.apply_snapshot(&json!({"version":1,"type":"visibility","visible":false}));
    assert!(!ui.memo() && ui.name.raw().is_empty());
}
#[test]
fn subtasks_add_rename_remove_only_after_confirmation_and_invalidate_on_change() {
    let mut ui = details();
    press(&mut ui, "tasks/newStep");
    assert!(enter(&mut ui, "  ").is_empty());
    let wire = posted(enter(&mut ui, "第二步"));
    assert_eq!(wire["subtasks"][0], tasks()["tasks"][0]["subtasks"][0]);
    assert_eq!(wire["subtasks"][1]["title"], "第二步");
    assert_eq!(wire["subtasks"][1]["completed"], false);
    assert_ne!(wire["subtasks"][1]["id"], "s");
    let mut state = tasks();
    state["result"] = json!("applied");
    state["requestId"] = wire["requestId"].clone();
    state["tasks"][0]["subtasks"] = wire["subtasks"].clone();
    ui.apply_snapshot(&state);
    press(&mut ui, "tasks/renameStep/1");
    let rename = posted(enter(&mut ui, "校对表格"));
    assert_eq!(rename["subtasks"][1]["id"], wire["subtasks"][1]["id"]);
    assert_eq!(rename["subtasks"][1]["title"], "校对表格");
    state["requestId"] = rename["requestId"].clone();
    state["tasks"][0]["subtasks"] = rename["subtasks"].clone();
    ui.apply_snapshot(&state);
    press(&mut ui, "tasks/removeStep/0");
    assert!(ui.input(Event::Key(13)).is_empty());
    assert_eq!(ui.prompt, Some(Prompt::DropStep(0)));
    draw(&mut ui);
    assert!(ui.input(Event::Key(13)).is_empty());
    assert!(ui.prompt.is_none());
    press(&mut ui, "tasks/removeStep/0");
    state["tasks"][0]["subtasks"]
        .as_array_mut()
        .unwrap()
        .reverse();
    state["result"] = json!("snapshot");
    state.as_object_mut().unwrap().remove("requestId");
    ui.apply_snapshot(&state);
    assert!(ui.prompt.is_none() && ui.answer(true).is_none());
    press(&mut ui, "tasks/removeStep/1");
    let remove = posted(press(&mut ui, "dialog/allow"));
    assert_eq!(remove["subtasks"], json!([rename["subtasks"][1]]));
    assert_eq!(remove["action"], "update");
}
#[test]
fn long_subtask_arrays_are_whole_and_bounded() {
    let mut ui = details();
    let mut state = tasks();
    let items: Vec<_> = (0..100)
        .map(|i| json!({"id":format!("{i:0200}"),"title":"χ".repeat(500),"completed":false}))
        .collect();
    state["tasks"][0]["subtasks"] = Value::Array(items.clone());
    ui.apply_snapshot(&state);
    draw(&mut ui);
    assert!(ui.hits.iter().all(|hit| hit.id != "tasks/newStep"));
    let update = posted(press(&mut ui, "tasks/step/99"));
    assert!(update.to_string().encode_utf16().count() > 8192);
    assert_eq!(update["subtasks"].as_array().unwrap().len(), 100);
    assert_eq!(update["subtasks"][98], items[98]);
    assert_eq!(update["subtasks"][99]["completed"], true);
}
#[test]
fn month_grid_accepts_cross_month_drops_only_from_live_writable_cards() {
    let mut ui = board();
    press(&mut ui, "tasks/month");
    ui.frame(660., 480., ui.tick + 17);
    let task = hit(&ui, "month/task/0");
    let day = hit(&ui, "month/2028-03-01");
    let drag = |ui: &mut Ui| {
        ui.input(Event::Down(task.x + 5., task.mid()));
        ui.input(Event::Move(day.x + 5., day.mid()));
    };
    drag(&mut ui);
    let mut data = tasks();
    data["tasks"].as_array_mut().unwrap().reverse();
    ui.apply_snapshot(&data);
    assert!(ui.input(Event::Up(day.x + 5., day.mid())).is_empty());
    ui.frame(660., 480., ui.tick + 17);
    drag(&mut ui);
    let wire = posted(ui.input(Event::Up(day.x + 5., day.mid())));
    assert_eq!(wire["id"], "one");
    assert_eq!(wire["date"], "2028-03-01");
    assert!(wire.get("time").is_none());
    let mut ui = board();
    data["writable"] = json!(false);
    ui.apply_snapshot(&data);
    press(&mut ui, "tasks/month");
    ui.frame(660., 480., ui.tick + 17);
    drag(&mut ui);
    assert!(ui.input(Event::Up(day.x + 5., day.mid())).is_empty());
}
#[test]
fn week_overdue_filters_and_month_selection_respect_day_boundaries() {
    let mut ui = board();
    let mut state = tasks();
    let mut old = state["tasks"][0].clone();
    old["id"] = json!("old");
    old["date"] = json!("2028-02-27");
    state["tasks"].as_array_mut().unwrap().push(old);
    ui.apply_snapshot(&state);
    press(&mut ui, "tasks/filter/4");
    draw(&mut ui);
    let visible = |u: &Ui| {
        u.hits
            .iter()
            .filter(|h| h.id.starts_with("tasks/detail/"))
            .count()
    };
    assert_eq!(visible(&ui), 2);
    press(&mut ui, "tasks/filter/5");
    draw(&mut ui);
    assert_eq!(visible(&ui), 1);
    press(&mut ui, "tasks/month");
    press(&mut ui, "month/next");
    press(&mut ui, "month/2028-03-02");
    press(&mut ui, "month/task/0");
    assert_eq!(ui.task, Some(1));
    press(&mut ui, "tasks/list");
    press(&mut ui, "tasks/add");
    let wire = posted(enter(&mut ui, "周四"));
    assert_eq!(wire["date"], "2028-03-02");
}
#[test]
fn city_breadcrumbs_select_packaged_keys_and_clear_stale_regions() {
    let mut ui = ready();
    ui.apply_snapshot(&json!({"version":1,"type":"weather-state","city":"auto"}));
    ui.apply_snapshot(&json!({"version":1,"type":"navigate","page":"weather","section":"cities"}));
    press(&mut ui, "cities/browse");
    for label in ["黑龙江", "哈尔滨市"] {
        let frame = ui.frame(660., 480., ui.tick + 17);
        let rect = frame
            .commands
            .iter()
            .find_map(|cmd| match cmd {
                Draw::Text { x, y, text, .. } if text == label => Some((*x, *y)),
                _ => None,
            })
            .unwrap();
        let id = ui
            .hits
            .iter()
            .find(|h| h.r.x == rect.0 && h.r.y == rect.1)
            .unwrap()
            .id
            .clone();
        assert!(press(&mut ui, &id).is_empty());
    }
    assert_eq!(
        press(&mut ui, "cities/0"),
        post("v1|weather|city|geo-2037013")
    );
    ui.apply_snapshot(&json!({"version":1,"type":"weather-state","city":"geo-2037013"}));
    press(&mut ui, "cities/crumb/0");
    press(&mut ui, "cities/search");
    enter(&mut ui, "北京");
    draw(&mut ui);
    assert!(!ui.hits.iter().any(|h| h.id.starts_with("cities/crumb/")));
}

#[test]
fn migrated_editors_use_native_routes_and_leave_no_browser_button() {
    let mut ui = ready();
    for (page, section) in [
        ("todayTodo", "board"),
        ("weather", "cities"),
        ("calendar", ""),
        ("clipboard", "history"),
        ("clipboard", "appearance"),
        ("link", "devices"),
    ] {
        let message = json!({"version":1,"type":"navigate","page":page,"section":section});
        assert_eq!(ui.apply_snapshot(&message), None);
        draw(&mut ui);
        assert!(!ui.hits.iter().any(|h| h.id == "more"));
        assert_eq!(ui.point.page, page);
        assert_eq!(ui.point.tab, section);
    }
    ui.open("calendar", "");
    assert_eq!(
        posted(press(&mut ui, "calendar/board"))["scope"],
        "todo-board"
    );
}

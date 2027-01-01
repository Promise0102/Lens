use super::*;
use serde_json::json;

fn view(text: &str) -> Text {
    Text {
        data: text.as_ptr(),
        len: text.len(),
    }
}

#[test]
fn only_strict_versioned_commands_are_accepted() {
    let parse = |text| lens_diagnostic_command(view(text));
    assert_eq!(
        parse(r#"{"version":1,"scope":"diagnostics","action":"snapshot"}"#),
        0
    );
    assert_eq!(
        parse(r#"{"scope":"diagnostics","version":1,"action":"clear"}"#),
        1
    );
    for input in [
        r#"[1,"diagnostics","clear"]"#,
        r#"{"scope":"diagnostics","version":1,"version":1,"action":"clear"}"#,
        r#"{"scope":"diagnostics","version":1,"action":"clear","path":"x"}"#,
        r#"{"scope":"diagnostics","version":1.1,"action":"clear"}"#,
        r#"{"scope":"diagnostics","version":1,"action":"扩展"}"#,
        r#"{"scope":"diagnostics","version":1,"action":{"name":"clear"}}"#,
    ] {
        assert_eq!(parse(input), -1);
    }
    assert_eq!(
        parse(&(" ".repeat(512) + r#"{"version":1,"scope":"diagnostics","action":"clear"}"#)),
        -1
    );
}

#[test]
fn hidden_inputs_are_never_copied_to_snapshot_or_health() {
    let mut state = State::default();
    let message = json!({"type":"wallpaper-state","enabled":true,"count":3,
        "title":"not-for-display","mode":"private path","error":"",
        "displays":[{"state":"failed","error":"decoder","title":"not-for-display"}],
        "actual":"https://example.invalid", "expected":"c:\\fixture"});
    assert_eq!(
        state.observe(message.clone(), false, 10, |_| true),
        Some(true)
    );
    assert_eq!(state.observe(message, false, 11, |_| true), Some(false));
    let snapshot = state.snapshot();
    assert_eq!(
        snapshot["health"]["wallpaper"],
        json!({"at":10,"enabled":true,"count":3,"mode":"redacted"})
    );
    let event = &snapshot["events"][0];
    assert_eq!(event["error"], "decoder");
    assert_eq!(event["expected"], "[redacted]");
    assert_eq!(event["actual"], "[redacted]");
    assert_eq!(event["kind"], "error");
    assert!(!snapshot.to_string().contains("not-for-display"));
    assert_eq!(bounded(&("a".repeat(239) + "中")), "a".repeat(239));
    assert_eq!(bounded("a\r\n\tb\0"), "a   b");
    assert_eq!(redacted("SeSsIoN"), "[redacted]");
}

#[test]
fn restore_is_atomic_bounded_and_reapplies_privacy_filters() {
    let restore = |doc: Value| State::restore(doc.to_string().as_bytes());
    assert!(restore(json!({"schemaVersion":1,"revision":9_007_199_254_740_992_u64})).is_none());
    assert!(restore(json!({"schemaVersion":1,"events":[{"kind":"error"},{"at":"bad"}]})).is_none());
    assert!(State::restore(&vec![b' '; 256 * 1024 + 1]).is_none());
    let doc = json!({"schemaVersion":1,"revision":23,
        "events":[{"kind":"operation","module":"x y","expected":"/fixture"},
            {"kind":"error","error":"WALLPAPER_CATALOG_CACHED"},
            {"kind":"error","module":"taskbar","error":"cancelled"},{"kind":"other"}],
        "health":{"test":{"error":"x y","unknown":"discard","running":true,"pinned":-1},"bad key":{"at":1}},
        "mismatches":[{"component":"dock","expected":"a","actual":"b","reason":"bad reason"}]});
    let snapshot = restore(doc).unwrap().snapshot();
    assert_eq!(snapshot["revision"], 23);
    assert_eq!(snapshot["events"].as_array().unwrap().len(), 1);
    assert_eq!(snapshot["events"][0]["expected"], "[redacted]");
    assert_eq!(snapshot["events"][0]["module"], "redacted");
    assert_eq!(
        snapshot["health"],
        json!({"test":{"error":"redacted","running":true}})
    );
    assert_eq!(snapshot["mismatches"][0]["reason"], "redacted");
    assert_eq!(restore(snapshot.clone()).unwrap().snapshot(), snapshot);
}

#[test]
fn repeat_boundary_and_snapshot_limits_hold_after_reload() {
    let mut state = State::default();
    let event = |at| Event {
        at,
        kind: "error".into(),
        ..Default::default()
    };
    assert!(state.record(event(10)));
    assert!(!state.record(event(9)));
    assert!(!state.record(event(60_009)));
    assert!(state.record(event(60_010)));
    assert_eq!(latest_event(&state.snapshot()), "|error|10||2");
    for i in 0..81 {
        let value =
            json!({"type":"dock-state","module":format!("m{i}"),"expected":true,"actual":false});
        state.observe(value, false, i, |_| true);
    }
    let snapshot = state.snapshot();
    assert_eq!(snapshot["events"].as_array().unwrap().len(), 80);
    assert_eq!(snapshot["events"][0]["module"], "m1");
    assert_eq!(snapshot["health"].as_object().unwrap().len(), 64);
    assert_eq!(snapshot["mismatches"].as_array().unwrap().len(), 64);
    assert_eq!(
        State::restore(snapshot.to_string().as_bytes())
            .unwrap()
            .snapshot(),
        snapshot
    );
}

#[test]
fn benign_and_unsettled_messages_do_not_raise_failures() {
    let mut state = State::default();
    for input in [
        json!({"type":"weather-state","weatherError":"retry-delayed"}),
        json!({"type":"weather-state","weatherError":"cancelled"}),
        json!({"type":"wallpaper-state","catalogError":"WALLPAPER_CATALOG_CACHED"}),
        json!({"type":"taskbar-state","error":"cancelled"}),
        json!({"type":"dock-state","expected":[1],"actual":[1.0]}),
    ] {
        state.observe(input, false, 1, |_| true);
    }
    let mut taskbar = json!({"type":"taskbar-state","enabled":true,"taskbars":1,
        "transparentTaskbar":true,"applying":true,"pendingRecovery":false,"running":false});
    state.observe(taskbar.clone(), false, 2, |_| true);
    assert_eq!(state.snapshot()["events"], json!([]));
    taskbar["applying"] = false.into();
    state.observe(taskbar.clone(), false, 3, |_| true);
    assert_eq!(
        state.snapshot()["mismatches"][0]["reason"],
        "taskbar-runtime-not-running"
    );
    taskbar["running"] = true.into();
    state.observe(taskbar, false, 4, |_| true);
    assert_eq!(state.snapshot()["mismatches"], json!([]));
    assert_eq!(state.snapshot()["events"].as_array().unwrap().len(), 1);
}

#[test]
fn revisions_pair_only_current_configuration_and_clear_cancels_pending_ids() {
    let mut state = State::default();
    state.begin_configuration("taskbar", 1);
    state.begin_configuration("taskbar", 10);
    let mut msg = json!({"type":"taskbar-state","revision":10,"error":"stale"});
    state.observe(msg.clone(), true, 1, |_| true);
    msg["revision"] = 11.into();
    msg["error"] = "current".into();
    state.observe(msg.clone(), true, 2, |_| true);
    msg["error"] = "other".into();
    state.observe(msg, true, 3, |_| true);
    let snapshot = state.snapshot();
    let events = &snapshot["events"];
    assert!(events[0].get("operationId").is_none());
    assert!(
        events[1]["operationId"]
            .as_str()
            .unwrap()
            .starts_with("op-")
    );
    assert_eq!(events[1]["action"], "configure");
    assert!(events[2].get("operationId").is_none());
    state.begin_configuration("clock", 0);
    state.clear();
    state.observe(
        json!({"type":"settings","error":"after-clear"}),
        true,
        4,
        |_| true,
    );
    let snapshot = state.snapshot();
    assert_eq!(snapshot["events"].as_array().unwrap().len(), 1);
    assert!(snapshot["events"][0].get("operationId").is_none());
}

#[test]
fn failed_operation_uses_start_fields_once() {
    let mut state = State::default();
    let operation_id = state.start("dock", "apply");
    let failure = Event {
        operation_id,
        at: 10,
        expected: "visible".into(),
        actual: "hidden".into(),
        ..Default::default()
    };
    assert!(state.complete(failure.clone()));
    assert!(state.complete(failure));
    let snapshot = state.snapshot();
    assert_eq!(snapshot["events"][0]["kind"], "effect-mismatch");
    assert_eq!(snapshot["events"][0]["module"], "dock");
    assert_eq!(snapshot["events"][0]["action"], "apply");
    assert!(snapshot["events"][1].get("module").is_none());
}

#[test]
fn native_signed_fields_do_not_become_health_counters_after_serialization() {
    let mut state = State::default();
    let message = json!({"type":"taskbar-state", "taskbars":1, "count":0,"pinned":2,
        "enabled":true,"transparentTaskbar":true,"applying":false,"pendingRecovery":false,"running":false});
    state.observe(message, false, 1, |name| name == "pinned");
    let snapshot = state.snapshot();
    let health = &snapshot["health"]["taskbar"];
    assert!(health.get("taskbars").is_none());
    assert!(health.get("count").is_none());
    assert_eq!(health["pinned"], 2);
    assert_eq!(
        snapshot["mismatches"][0]["reason"],
        "taskbar-runtime-not-running"
    );
}

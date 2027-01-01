use super::*;
use serde_json::json;

fn view(text: &str) -> Text {
    Text {
        data: text.as_ptr(),
        len: text.len(),
    }
}

#[test]
fn requires_main_thread_and_a_public_event_kind() {
    let mut meta =
        json!({"type":"session_meta","payload":{"source":"desktop","thread_source":"user"}});
    assert!(main_thread(&meta));
    for source in [
        json!("subagent"),
        json!("internal"),
        json!({"internal":false}),
        json!({"subagent":{}}),
        Value::Null,
    ] {
        meta["payload"]["source"] = source;
        assert!(!main_thread(&meta));
    }
    meta["payload"]["source"] = "desktop".into();
    meta["payload"]["parent_thread_id"] = "parent".into();
    assert!(!main_thread(&meta));
    let mut call = json!({"type":"response_item","payload":{"type":"function_call",
        "namespace":"functions","name":"request_user_input_async","call_id":"q"}});
    assert_eq!(classify(&call), Some((Kind::Request, "q")));
    call["payload"]["namespace"] = "unrelated".into();
    assert!(classify(&call).is_none());
    call["payload"]["type"] = "function_call_output".into();
    assert!(classify(&call).is_none());
    let item = json!({"type":"event_msg","timestamp":"stamp","payload":{"type":"item_completed",
        "item":{"type":"AgentMessage","delivery":"async","questions":[{}]}}});
    assert_eq!(classify(&item), Some((Kind::ItemDelivery, "stamp")));
}

#[test]
fn freshness_id_dedup_and_reset_are_scoped_to_the_watch() {
    let mut history = History::default();
    let mut event = json!({"type":"event_msg","payload":{"type":"task_complete","turn_id":"a"}});
    assert_eq!(history.accept(&event, 1, 9, 10, 10), Kind::Reject);
    assert_eq!(history.accept(&event, 1, 10, 10, 180_011), Kind::Reject);
    assert_eq!(history.accept(&event, 1, 2011, 10, 10), Kind::Reject);
    assert_eq!(history.accept(&event, 1, 10, 10, 180_010), Kind::Done);
    assert_eq!(history.accept(&event, 1, 10, 10, 10), Kind::Reject);
    assert_eq!(history.accept(&event, 2, 2010, 10, 10), Kind::Done);
    lens_notice_reset(&mut history);
    assert_eq!(history.accept(&event, 1, 10, 10, 10), Kind::Done);
    event["payload"]["error"] = "failed".into();
    assert_eq!(history.accept(&event, 3, 10, 10, 10), Kind::Reject);
    event["payload"]["error"] = Value::Null;
    for i in 0..513 {
        event["payload"]["turn_id"] = format!("id-{i}").into();
        assert_eq!(history.accept(&event, 1, 10, 10, 10), Kind::Done);
    }
    assert_eq!(history.seen.len(), 512);
}

#[test]
fn preview_off_and_unsafe_bodies_only_return_status() {
    let mut history = History::default();
    let status = Some(("Codex", "任务已完成".into()));
    assert_eq!(
        history.render(Kind::Done, 1, 0, false, &view("not public")),
        status
    );
    for hidden in [
        "<analysis>omitted",
        "Bearer …",
        "验证码：…",
        "ToKeN = …",
        "密码为…",
        "api-key: …",
    ] {
        assert_eq!(
            history.render(Kind::Done, 1, 0, true, &view(hidden)),
            status
        );
    }
    assert_eq!(
        preview("ok\t\u{202a}!\r\n<oai-mem-citation>omitted"),
        "ok  !"
    );
    assert_eq!(preview(&"😀".repeat(4097)), "😀".repeat(4095) + "…");
    assert_eq!(preview(&"😀".repeat(4096)), "😀".repeat(4096));
}

#[test]
fn questions_allow_only_public_labels_and_pair_deliveries_once() {
    let body = view(
        r#"[{"question":"A","isSecret":false,"options":[{"title":"omitted"}]},
        {"title":"B"},{"question":"hidden","is_secret":true},{"title":"hidden","isSecret":null},
        {"question":"hidden","isSecret":false,"is_secret":true},{"answer":"omitted"}]"#,
    );
    assert_eq!(questions(body.bytes()), "A\nB");
    let mut history = History::default();
    assert_eq!(
        history.render(Kind::Request, 1, 0, true, &body),
        Some(("Codex · 需要你选择", "A\nB".into()))
    );
    assert!(
        history
            .render(Kind::Delivery, 1, 5000, true, &body)
            .is_none()
    );
    assert!(
        history
            .render(Kind::ItemDelivery, 1, 5000, true, &body)
            .is_some()
    );
    assert!(
        history
            .render(Kind::Request, 1, 10001, true, &body)
            .is_some()
    );
    assert_eq!(
        history.render(Kind::Request, 2, 10001, false, &body),
        Some(("Codex", "需要你选择，请在 Codex 中查看".into()))
    );
    for i in 0..33 {
        history.render(Kind::Request, i, 10002, false, &body);
    }
    assert_eq!(history.recent.len(), 32);
}

#[test]
fn metadata_projection_excludes_bodies_before_parsing() {
    for key in [
        "arguments",
        "last_agent_message",
        "last_assistant_message",
        "title",
        "question",
        "options",
        "answers",
        "output",
    ] {
        for depth in 1..=7 {
            assert!(!lens_notice_field(depth, false, false, view(key)));
            assert!(!lens_notice_field(depth, false, true, view(key)));
        }
    }
    assert!(lens_notice_field(
        2,
        true,
        false,
        view("last_agent_message")
    ));
    assert!(!lens_notice_field(
        3,
        true,
        false,
        view("last_agent_message")
    ));
    assert!(lens_notice_field(1, true, true, view("questions")));
    for key in ["title", "question", "isSecret", "is_secret"] {
        assert!(lens_notice_field(3, true, true, view(key)));
        assert!(lens_notice_field(4, true, false, view(key)));
        assert!(!lens_notice_field(7, true, false, view(key)));
    }
    for key in [
        "output",
        "options",
        "description",
        "answers",
        "value",
        "message",
    ] {
        for depth in 1..=7 {
            assert!(!lens_notice_field(depth, true, true, view(key)));
            assert!(!lens_notice_field(depth, true, false, view(key)));
        }
    }
}

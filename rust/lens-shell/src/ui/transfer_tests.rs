use super::{controls_tests::press, *};

fn link() -> Value {
    json!({"type":"link-state","version":1,"enabled":true,"channel":"ready","codex":false,
        "phones":[{"name":"示例手机","online":true,"token":"omit-peer"}],"error":"",
        "progress":[{"name":"示例应用  #1","id":"abcd1234567890ef","percent":67}],"watching":"","progressStatus":"",
        "addresses":[{"ip":"omit-ip"}],"receiveFolder":"omit-folder","receivePending":false,
        "pasteHistory":true,"pasteCount":4,"pasteLimit":5,"pasteAppearance":{
            "position":0,"material":1,"offsetX":-4,"offsetY":8,"radius":10,"fontSize":12,"width":316,"opacity":85,"accent":0x123456}})
}
fn tools() -> Value {
    json!({"type":"island-tools-state","version":1,"revision":64,"result":"snapshot","error":"","saved":false,
        "preferences":{"clipboardEnabled":true,"clipboardLimit":20,"stashEnabled":true,"ignored":"omit-preference"},
        "items":[{"kind":"text","id":"18446744073709551615","label":"示例 🌤","text":"omit-body","detail":"omit-path"},
        {"kind":"image","id":"99","label":"图片 16 × 16","text":"","previewDataUrl":"omit-image","detail":"16 × 16"}]})
}
fn live() -> Ui {
    let mut ui = ready();
    ui.apply_snapshot(&link());
    ui.open("link", "");
    assert_eq!(
        press(&mut ui, "tab/devices"),
        vec![Action::Post(
            json!({"version":1,"scope":"link","action":"snapshot"})
        )]
    );
    ui.apply_snapshot(&link());
    ui
}
fn history() -> Ui {
    let mut ui = ready();
    ui.apply_snapshot(&link());
    ui.apply_snapshot(&tools());
    assert!(ui.details.is_null());
    assert!(!ui.state("island-tools").to_string().contains("omit"));
    ui.open("clipboard", "");
    assert_eq!(
        press(&mut ui, "tab/history"),
        vec![Action::Post(
            json!({"version":1,"scope":"island-tools","action":"snapshot"})
        )]
    );
    ui.apply_snapshot(&tools());
    ui
}
fn sent(actions: Vec<Action>) -> Value {
    let [Action::Post(v)] = actions.as_slice() else {
        panic!("{actions:?}")
    };
    v.clone()
}
#[test]
fn devices_and_progress_are_scoped_and_watch_requires_current_consent() {
    let mut ui = live();
    assert!(!ui.state("link").to_string().contains("示例"));
    assert!(!ui.details.to_string().contains("omit"));
    assert_eq!(ui.details["phones"][0]["name"], "示例手机");
    assert!(ui.dispatch("link", "send", json!("synthetic")).is_none());
    press(&mut ui, "cmd/link/scanProgress");
    assert_eq!(ui.focus, "dialog/cancel");
    assert_eq!(
        sent(press(&mut ui, "dialog/allow")),
        json!({"version":1,"scope":"link","action":"scanProgress"})
    );
    let mut data = link();
    data["progressStatus"] = json!("scanning");
    ui.apply_snapshot(&data);
    assert_eq!(
        sent(press(&mut ui, "cmd/link/stopProgress"))["action"],
        "stopProgress"
    );
    ui.apply_snapshot(&link());
    press(&mut ui, "progress/0");
    data = link();
    data["progress"][0]["id"] = json!("ffeeddccbbaa0011");
    ui.apply_snapshot(&data);
    assert!(ui.prompt.is_none() && ui.answer(true).is_none());
    press(&mut ui, "progress/0");
    assert_eq!(
        sent(press(&mut ui, "dialog/allow")),
        json!({"version":1,"scope":"link","action":"watchProgress","value":"ffeeddccbbaa0011"})
    );
    data["progress"][0]["percent"] = json!(100);
    ui.apply_snapshot(&data);
    assert!(ui.dispatch("link", "watchProgress", json!(0)).is_none() && ui.prompt.is_none());
    data["progress"][0]["id"] = json!("invalid");
    ui.apply_snapshot(&data);
    assert!(ui.details.is_null());
    ui.apply_snapshot(&link());
    press(&mut ui, "tab/");
    assert!(ui.details.is_null());
    press(&mut ui, "switch/link/codex");
    assert!(ui.prompt.is_some());
    assert!(ui.input(Event::Key(27)).is_empty());
    assert!(!ui.busy("link"));
}
#[test]
fn clipboard_ids_are_private_and_invalid_or_changed_rows_cancel_actions() {
    let mut ui = history();
    assert!(!ui.details.to_string().contains("omit"));
    assert!(ui.state("island-tools").get("items").is_none());
    press(&mut ui, "clip/remove/0");
    let mut reordered = tools();
    reordered["revision"] = json!(65);
    reordered["items"].as_array_mut().unwrap().reverse();
    ui.apply_snapshot(&reordered);
    assert!(ui.prompt.is_none() && ui.answer(true).is_none());
    press(&mut ui, "clip/remove/0");
    ui.apply_snapshot(&tools()); // Older revision cannot change the confirmed target.
    assert_eq!(
        sent(press(&mut ui, "dialog/allow")),
        json!({"version":1,"scope":"island-tools","action":"remove","id":"99"})
    );
    assert!(ui.busy("island-tools"));
    reordered["revision"] = json!(66);
    reordered["result"] = json!("removed");
    reordered["items"].as_array_mut().unwrap().remove(0);
    ui.apply_snapshot(&reordered);
    assert!(!ui.busy("island-tools"));
    press(&mut ui, "clip/copy/0");
    assert_eq!(
        sent(press(&mut ui, "dialog/allow")),
        json!({"version":1,"scope":"island-tools","action":"copy","id":"18446744073709551615"})
    );
    ui.apply_snapshot(&json!({"version":1,"type":"visibility","visible":false}));
    ui.apply_snapshot(&reordered);
    assert!(ui.details.is_null());
    let mut ui = history();
    for bad in ["99", "0", "001", "+3", "18446744073709551616", "1.2"] {
        let mut data = tools();
        data["items"][0]["id"] = json!(bad);
        ui.apply_snapshot(&data);
        assert!(ui.details.is_null());
    }
    ui.apply_snapshot(&tools());
    press(&mut ui, "clip/remove/1");
    ui.open("home", "");
    ui.apply_snapshot(&tools());
    assert!(ui.details.is_null() && ui.prompt.is_none() && ui.answer(true).is_none());
}
#[test]
fn quick_paste_clear_disable_limit_and_popup_are_separate_commands() {
    let mut ui = ready();
    ui.apply_snapshot(&link());
    ui.open("clipboard", "");
    for id in ["cmd/link/clearPasteHistory", "switch/clipboard/enabled"] {
        press(&mut ui, id);
        assert!(ui.prompt.is_some());
        ui.apply_snapshot(&link());
        assert!(ui.prompt.is_none() && ui.answer(true).is_none());
    }
    press(&mut ui, "cmd/link/clearPasteHistory");
    assert_eq!(
        sent(press(&mut ui, "dialog/allow")),
        json!({"version":1,"scope":"link","action":"clearPasteHistory"})
    );
    ui.apply_snapshot(&link());
    assert!(ui.dispatch("link", "pasteLimit", json!(2)).is_none());
    assert_eq!(
        sent(press(&mut ui, "dialog/allow")),
        json!({"version":1,"scope":"link","action":"pasteLimit","value":2})
    );
    ui.apply_snapshot(&link());
    press(&mut ui, "tab/appearance");
    let command = sent(press(&mut ui, "choice/paste-appearance/position/3"));
    let mut expected = link()["pasteAppearance"].clone();
    expected["position"] = json!(3);
    assert_eq!(
        command,
        json!({"version":1,"scope":"link","action":"pasteAppearance","value":expected})
    );
    assert!(ui.busy("link"));
    ui.apply_snapshot(&link());
    assert_eq!(ui.slider_value(paste::SCOPE, "green"), Some(0x34));
    assert_eq!(
        ui.paste_wire("green", json!(255)).unwrap()["accent"],
        0x12ff56
    );
    assert!(ui.paste_wire("width", json!(481)).is_none());
    press(&mut ui, "cmd/paste-appearance/reset");
    let reset = sent(press(&mut ui, "dialog/allow"));
    assert_eq!(reset["value"]["accent"], 0x6769ee);
    assert_eq!(reset["value"]["material"], 0);
    ui.apply_snapshot(&link());
    press(&mut ui, "tab/");
    press(&mut ui, "switch/clipboard/enabled");
    assert_eq!(
        sent(press(&mut ui, "dialog/allow")),
        json!({"version":1,"scope":"link","action":"pasteHistory","value":false})
    );
}
#[test]
fn material_group_changes_only_dirty_keys_and_commits_last() {
    for component in ["mifi", "controlCenter"] {
        let mut ui = ready();
        ui.open(component, "");
        ui.apply_snapshot(
            &json!({"type":format!("{component}-state"),"version":1,"material":"liquid-glass"}),
        );
        let mut snap =
            json!({"type":"glass-settings-state","version":1,"saved":true,"components":{}});
        snap["components"][component] = json!({"cornerRadius":7,"refFactor":2.0,"shadowFactor":21,"shadowExpand":25,"shadowX":0,"shadowY":4});
        ui.apply_snapshot(&snap);
        press(&mut ui, "glass/expand");
        press(&mut ui, "glass/tab/4");
        press(&mut ui, "cmd/glass-settings/resetGroup");
        snap["components"][component]["shadowY"] = json!(3);
        ui.apply_snapshot(&snap);
        assert!(ui.prompt.is_none() && ui.answer(true).is_none());
        press(&mut ui, "cmd/glass-settings/resetGroup");
        let actions = press(&mut ui, "dialog/allow");
        let [Action::GlassGroup(changes)] = actions.as_slice() else {
            panic!()
        };
        assert_eq!(
            changes,
            &vec![
                json!({"version":1,"scope":"glass-settings","component":component,"action":"set","key":"shadowFactor","value":15,"final":false}),
                json!({"version":1,"scope":"glass-settings","component":component,"action":"set","key":"shadowY","value":-10,"final":true})
            ]
        );
        assert!(ui.busy(glass::SCOPE));
        ui.apply_snapshot(&snap);
        assert_eq!(ui.group_changes(true).unwrap()[0]["key"], "cornerRadius");
        assert!(ui.glass_wire("reset", Value::Null).is_none());
        ui.apply_snapshot(
            &json!({"type":format!("{component}-state"),"version":1,"material":"acrylic"}),
        );
        snap["components"][component] =
            json!({"acrylicColor":42,"acrylicOpacity":100,"acrylicBlur":60,"acrylicGrain":12});
        ui.apply_snapshot(&snap);
        let changes = ui.group_changes(false).unwrap();
        assert_eq!(changes.len(), 2);
        assert_eq!(changes[0]["key"], "acrylicColor");
        assert_eq!(changes[0]["value"], 0x203942);
        assert_eq!(changes[1]["value"], 66);
    }
}

#[test]
fn address_copy_requires_a_current_lan_ip_and_explicit_consent() {
    let mut ui = live();
    let mut data = link();
    data["port"] = json!(6779);
    for ip in [
        "127.0.0.1",
        "8.8.8.8",
        "100.128.0.1",
        "192.168.0.1\nx",
        "::1",
    ] {
        data["addresses"] = json!([{"name":"WLAN","ip":ip}]);
        ui.apply_snapshot(&data);
        draw(&mut ui);
        assert!(ui.hits.iter().all(|h| h.id != "address/0"));
    }
    let address = "100.85.0.4";
    data["addresses"] = json!([{"name":"Private","ip":address}]);
    ui.apply_snapshot(&data);
    assert!(!ui.state("link").to_string().contains(address));
    assert!(press(&mut ui, "address/0").is_empty());
    assert_eq!(ui.focus, "dialog/cancel");
    data["addresses"][0]["ip"] = json!("10.12.0.2");
    ui.apply_snapshot(&data);
    assert!(ui.prompt.is_none() && ui.answer(true).is_none());
    assert!(press(&mut ui, "address/0").is_empty());
    assert_eq!(
        press(&mut ui, "dialog/allow"),
        vec![Action::CopyAddress("10.12.0.2".parse().unwrap())]
    );
    ui.open("home", "");
    assert!(ui.details.is_null());
}
#[test]
fn preview_keys_and_wheel_only_select_synthetic_rows() {
    let mut ui = live();
    ui.open("clipboard", "appearance");
    press(&mut ui, "sample/0");
    for key in [0x56, 40, 38] {
        assert!(ui.input(Event::Key(key)).is_empty());
    }
    assert_eq!(ui.paste_sample, 1);
    let item = hit(&ui, "sample/1");
    assert!(
        ui.input(Event::Wheel(item.x + 10., item.mid(), 120.))
            .is_empty()
    );
    assert_eq!(ui.paste_sample, 0);
    assert!(ui.input(Event::Key(38)).is_empty());
    assert_eq!(ui.paste_sample, 4);
    assert!(ui.pending.is_empty());
}
#[test]
fn clip_details_reject_stale_replies_and_release_on_hide_or_history_change() {
    let mut ui = history();
    assert_eq!(
        press(&mut ui, "clip/detail/0"),
        vec![Action::ClipPreview {
            id: u64::MAX,
            revision: 64,
            request: 1
        }]
    );
    let mut reply = json!({"version":1,"type":"island-clip-preview","id":u64::MAX.to_string(),
        "revision":64,"requestId":1,"kind":"text","text":"仅在详情中\n第二行"});
    let displayed = |u: &mut Ui| {
        draw(u)
            .commands
            .iter()
            .any(|d| matches!(d, Draw::Text{text,..} if text=="仅在详情中"))
    };
    ui.input(Event::Key(27));
    press(&mut ui, "clip/detail/0");
    ui.apply_snapshot(&reply);
    assert!(!displayed(&mut ui));
    reply["requestId"] = json!(2);
    ui.apply_snapshot(&reply);
    assert!(displayed(&mut ui));
    let mut data = tools();
    data["revision"] = json!(65);
    ui.apply_snapshot(&data);
    assert!(ui.clip.is_none() && !displayed(&mut ui));
    press(&mut ui, "clip/detail/0");
    reply["requestId"] = json!(3);
    ui.apply_snapshot(&reply);
    assert!(!displayed(&mut ui));
    press(&mut ui, "clip/back");
    press(&mut ui, "clip/detail/0");
    reply["requestId"] = json!(4);
    reply["revision"] = json!(65);
    ui.apply_snapshot(&reply);
    assert!(displayed(&mut ui));
    ui.apply_snapshot(&json!({"version":1,"type":"visibility","visible":false}));
    ui.apply_snapshot(&reply);
    assert!(ui.clip.is_none() && ui.details.is_null() && !displayed(&mut ui));
}
#[test]
fn thumbnail_only_accepts_bounded_pixels_and_drops_on_navigation() {
    let mut ui = history();
    let mut image = json!({"version":1,"type":"island-clip-preview","id":"99","revision":64,"requestId":1,
        "kind":"image","text":"2 × 2","width":2,"height":2,"pixels":[1,2,3,4]});
    let pixels = |u: &mut Ui| {
        draw(u).commands.into_iter().find_map(|d| match d {
            Draw::Thumbnail { pixels, .. } => Some(pixels),
            _ => None,
        })
    };
    for (i, (w, h)) in [(65, 1), (2, 0), (2, 3), (2, 2)].into_iter().enumerate() {
        press(&mut ui, "clip/detail/1");
        image["requestId"] = json!(i + 1);
        image["width"] = json!(w);
        image["height"] = json!(h);
        ui.apply_snapshot(&image);
        if i < 3 {
            assert!(pixels(&mut ui).is_none());
            press(&mut ui, "clip/back");
        }
    }
    let pix = pixels(&mut ui).unwrap();
    assert_eq!(&*pix, &[1, 2, 3, 4]);
    ui.open("clipboard", "appearance");
    assert_eq!(std::sync::Arc::strong_count(&pix), 1);
    assert!(ui.clip.is_none() && pixels(&mut ui).is_none());
}

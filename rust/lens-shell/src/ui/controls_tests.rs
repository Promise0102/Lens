use super::*;

const GROUP: &str = "01234567-89ab-cdef-0123-456789abcdef";

fn collections() -> Value {
    json!({"version":1,"type":"organizer-state","enabled":true,
        "selectedCollectionId":GROUP,"title":"分类 🧰","collections":[
        {"id":"default","hostId":"default","title":"收纳","count":0,"visible":true},
        {"id":GROUP,"hostId":"default","title":"分类 🧰","count":3,"visible":true}]})
}
fn narrow(ui: &mut Ui) -> Frame {
    ui.frame(660., 480., ui.tick + 17)
}
pub(super) fn press(ui: &mut Ui, id: &str) -> Vec<Action> {
    narrow(ui);
    let b = hit(ui, id);
    if b.end() > ui.body.end() || b.y < ui.body.y {
        ui.target = (ui.point.scroll + b.y - ui.body.y - 8.).clamp(0., ui.limit);
        narrow(ui);
    }
    let b = hit(ui, id);
    assert!(
        (0.0..660.).contains(&b.x) && b.right() <= 660. && b.y >= 0. && b.end() <= 480.,
        "{id} {b:?}"
    );
    click(ui, id)
}
fn organizer() -> Ui {
    let mut u = ready();
    u.apply_snapshot(&collections());
    u.open("organizer", "");
    u
}
#[test]
fn collection_names_are_validated_as_scalars_and_encoded_as_utf8() {
    let mut u = organizer();
    assert!(press(&mut u, "cmd/organizer/rename").is_empty());
    for ch in " 分|类🎵 ".chars() {
        u.input(Event::Text(ch));
    }
    let wire = format!("v1|organizer|rename|{GROUP}|e588867ce7b1bbf09f8eb5");
    assert_eq!(u.input(Event::Key(13)), post(&wire));
    assert!(u.busy("organizer"));
    assert_eq!(u.state("organizer")["title"], "分类 🧰");
    let mut ack = collections();
    ack["result"] = json!("applied");
    ack["saved"] = json!(true);
    u.apply_snapshot(&ack);
    assert!(!u.busy("organizer"));
    assert!(press(&mut u, "cmd/organizer/create").is_empty());
    u.input(Event::Text(' '));
    assert!(u.input(Event::Key(13)).is_empty());
    assert!(u.editing_name());
    u.input(Event::Key(0x20041));
    for _ in 0..81 {
        u.input(Event::Text('🦀'));
    }
    assert_eq!(u.name.text().chars().count(), 80);
    u.input(Event::Key(8));
    u.input(Event::Key(36));
    u.input(Event::Text('新'));
    assert_eq!(
        press(&mut u, "dialog/allow"),
        vec![Action::Post(json!({
            "version":1,"scope":"organizerWindows","action":"create","title":format!("新{}","🦀".repeat(79))
        }))]
    );
}
#[test]
fn collection_actions_bind_to_live_tabs_and_removal_needs_consent() {
    for (control, action, id) in [
        ("cmd/organizer/detach", "detach", GROUP),
        ("group/0", "select", "default"),
        ("visibility/1", "hide", GROUP),
    ] {
        let mut u = organizer();
        assert_eq!(
            press(&mut u, control),
            vec![Action::Post(
                json!({"version":1,"scope":"organizerWindows","action":action,"id":id})
            )]
        );
    }
    let mut u = organizer();
    assert!(press(&mut u, "cmd/organizer/remove").is_empty());
    narrow(&mut u);
    assert!(u.input(Event::Key(13)).is_empty());
    assert!(u.prompt.is_none());
    press(&mut u, "cmd/organizer/remove");
    assert_eq!(
        press(&mut u, "dialog/allow"),
        vec![Action::Post(
            json!({"version":1,"scope":"organizerWindows","action":"remove","id":GROUP})
        )]
    );
    for name in ["cmd/organizer/remove", "cmd/organizer/rename"] {
        let mut u = organizer();
        press(&mut u, name);
        let mut state = collections();
        state["selectedCollectionId"] = json!("default");
        state["title"] = json!("收纳");
        u.apply_snapshot(&state);
        assert!(u.prompt.is_none());
        assert!(u.answer(true).is_none());
        narrow(&mut u);
        assert!(
            !u.hits
                .iter()
                .any(|h| h.id == "cmd/organizer/remove" || h.id == "dialog/allow")
        );
        assert!(
            u.dispatch("organizer", "remove", json!("default"))
                .is_none()
        );
    }
}
#[test]
fn empty_and_full_organizer_stay_native_and_never_overflow() {
    let mut u = organizer();
    let mut state = collections();
    state["collections"] = json!([]);
    state["enabled"] = json!(false);
    u.apply_snapshot(&state);
    assert!(press(&mut u, "switch/organizer/enabled").is_empty());
    assert_eq!(u.prompt, Some(Prompt::Create));
    u.input(Event::Key(27));
    state["collections"]=Value::Array((0..16).map(|i|json!({"id":format!("01234567-89ab-cdef-0123-{:012x}",i),"title":"超长中文分类名".repeat(10)})).collect());
    u.apply_snapshot(&state);
    narrow(&mut u);
    assert!(!u.hits.iter().any(|h| h.id == "cmd/organizer/create"));
    assert!(u.hits.iter().all(|h| h.r.right() <= 660.));
}
#[test]
fn media_removal_is_one_based_and_list_or_instance_changes_cancel() {
    let mut u = ready();
    let state = json!({"version":1,"type":"moments-state","enabled":true,"items":[{"name":"海.jpg","video":false},{"name":"林.mp4","video":true}],"instances":2,"instance":1});
    u.open("moments", "");
    for change in ["instance", "items"] {
        u.apply_snapshot(&state);
        assert!(press(&mut u, "media/remove/1").is_empty());
        let mut changed = state.clone();
        changed[change] = if change == "instance" {
            json!(2)
        } else {
            json!([])
        };
        u.apply_snapshot(&changed);
        assert!(u.prompt.is_none());
        assert!(u.answer(true).is_none());
    }
    u.apply_snapshot(&state);
    press(&mut u, "media/remove/1");
    assert_eq!(press(&mut u, "dialog/allow"), post("v1|moments|remove|2"));
    u.apply_snapshot(&state);
    press(&mut u, "cmd/moments/clear");
    assert_eq!(press(&mut u, "dialog/allow"), post("v1|moments|clear"));
    u.apply_snapshot(&state);
    assert_eq!(
        press(&mut u, "choice/moments/instance/1"),
        post("v1|moments|instance|2")
    );
    assert_eq!(u.state("moments")["instance"], 1);
}
#[test]
fn radial_and_dock_validate_separate_accelerators_and_commit_on_key_up_only() {
    let mut u = ready();
    u.apply_snapshot(
        &json!({"type":"radial-state","version":1,"enabled":true,"shortcutCode":2093}),
    );
    assert_eq!(
        u.apply_snapshot(
            &json!({"type":"navigate","version":1,"page":"radial","section":"shortcut"})
        ),
        None
    );
    assert_eq!(u.capture_command(), Some("radial|capture"));
    u.input(Event::Key(0x40009)); // Alt+Tab
    assert_eq!(u.shortcut, Some(0));
    assert!(u.input(Event::KeyUp(9)).is_empty());
    u.input(Event::Key(0x30052)); // Ctrl+Shift+R
    assert_eq!(u.shortcut, Some(1618));
    assert!(u.input(Event::KeyUp(16)).is_empty());
    assert_eq!(u.input(Event::KeyUp(82)), post("v1|radial|shortcut|1618"));
    assert!(!u.recording());
    let dock = json!({"type":"dock-state","version":1,"enabled":true,"summonEnabled":true,"summonMode":"shortcut","summonShortcutCode":2093});
    u.apply_snapshot(&dock);
    u.open("dock", "behavior");
    assert!(press(&mut u, "cmd/dock/record").is_empty());
    assert_eq!(u.capture_command(), Some("dock|summonCapture"));
    for vk in [65, 0x10041, 0x40073, 0x80052, 0x2007b] {
        u.input(Event::Key(vk));
        assert_eq!(u.shortcut, Some(0));
        assert!(u.input(Event::KeyUp(vk & 255)).is_empty());
    }
    u.input(Event::Key(0x20052));
    u.input(Event::Blur);
    assert!(u.input(Event::KeyUp(82)).is_empty());
    assert!(!u.recording());
    press(&mut u, "cmd/dock/record");
    u.input(Event::Key(0x20052));
    assert_eq!(
        u.input(Event::KeyUp(82)),
        post("v1|dock|summonShortcut|594")
    );
    u.apply_snapshot(&dock);
    assert_eq!(
        press(&mut u, "cmd/dock/summonShortcut"),
        post("v1|dock|summonShortcut|0")
    );
}
fn glass_settings() -> Value {
    json!({"type":"glass-settings-state","version":1,"saved":true,"components":{"dock":{
        "refDistance":0.05,"cornerRadius":22.0,"shadowY":-10.0,"acrylicColor":0x203942,
        "blurEdge":true,"frostBrightness":50.0
    }}})
}
#[test]
fn glass_targets_only_the_active_component_and_waits_for_storage() {
    let mut u = ready();
    u.open("dock", "");
    u.apply_snapshot(&glass_settings());
    assert!(press(&mut u, "glass/expand").is_empty());
    let mut state = glass_settings();
    for (key, k, expected) in [
        ("refDistance", 39, json!(0.051)),
        ("cornerRadius", 35, json!(48)),
    ] {
        narrow(&mut u);
        u.focus = format!("range/glass-settings/{key}");
        assert!(u.hits.iter().any(|hit| hit.id == u.focus));
        assert_eq!(
            u.input(Event::Key(k)),
            vec![Action::Post(
                json!({"version":1,"scope":"glass-settings","action":"set","component":"dock","key":key,"value":expected,"final":true})
            )]
        );
        assert!(u.busy(glass::SCOPE));
        assert_ne!(u.state(glass::SCOPE)["components"]["dock"][key], expected);
        state["components"]["dock"][key] = expected;
        u.apply_snapshot(&state);
        assert!(!u.busy(glass::SCOPE));
    }
    assert_eq!(
        press(&mut u, "switch/glass-settings/blurEdge"),
        vec![Action::Post(
            json!({"version":1,"scope":"glass-settings","action":"set","component":"dock","key":"blurEdge","value":false,"final":true})
        )]
    );
    state["saved"] = json!(false);
    u.apply_snapshot(&state);
    assert!(u.error.is_some());
    press(&mut u, "glass/tab/4");
    assert_eq!(u.slider_value(glass::SCOPE, "shadowY"), Some(-100));
    assert!(u.glass_wire("refDistance", json!(1)).is_none());
    u.apply_snapshot(&json!({"type":"dock-state","version":1,"material":"acrylic"}));
    assert_eq!(
        u.glass_wire("acrylicGreen", json!(255)).unwrap()["value"],
        0x20ff42
    );
    assert!(u.glass_wire("acrylicGreen", json!(256)).is_none());
    assert_eq!(
        u.glass_wire("reset", Value::Null).unwrap()["target"],
        "acrylic"
    );
    u.apply_snapshot(&json!({"type":"dock-state","version":1,"material":"frosted-glass"}));
    assert_eq!(
        u.glass_wire("frostBrightness", json!(77)).unwrap()["value"],
        77
    );
    assert_eq!(
        u.glass_wire("reset", Value::Null).unwrap()["target"],
        "glass"
    );
}
#[test]
fn performance_sampling_is_explicit_and_keeps_only_aggregate_values() {
    let mut u = ready();
    u.open("applicationSettings", "performance");
    let state = json!({"type":"resource-snapshot","version":1,"schemaVersion":1,"shell":{"processCount":1,"workingSetBytes":1572864,"privateBytes":1048576,"coverage":"partial","processes":[{"pid":1,"name":"discard"}]}});
    u.apply_snapshot(&state);
    assert!(u.state("resources").is_null());
    assert_eq!(
        press(&mut u, "cmd/applicationSettings/resources"),
        post("v1|performance|resource-snapshot")
    );
    u.apply_snapshot(&state);
    assert!(!u.state("resources").to_string().contains("discard"));
    let frame = narrow(&mut u);
    assert!(frame.commands.iter().any(
        |p| matches!(p,Draw::Text{text,..} if text.contains("1.5 MiB") && text.contains("部分"))
    ));
}

#[test]
fn timer_reset_is_confirmed_for_the_same_instance_and_clears_daily_total() {
    let mut u = ready();
    let mut timer =
        json!({"version":1,"type":"pomodoro-state","instance":1,"instances":2,"running":true});
    u.apply_snapshot(&timer);
    u.open("pomodoro", "");
    assert!(press(&mut u, "cmd/pomodoro/restart").is_empty());
    timer["instance"] = json!(2);
    u.apply_snapshot(&timer);
    assert!(u.answer(true).is_none());
    press(&mut u, "cmd/pomodoro/restart");
    assert_eq!(press(&mut u, "dialog/allow"), post("v1|pomodoro|restart"));
    assert!(!u.busy("pomodoro"));
}
#[test]
fn expanded_widget_routes_reorder_and_limit_without_a_browser() {
    let mut u = ready();
    let mut state = json!({"version":1,"type":"dynamicIsland-state","expandedLayout":8,"clockStyle":"flip","expanded":false,"running":true});
    u.apply_snapshot(&state);
    for section in [
        "music",
        "clock",
        "calendar-weather",
        "todos",
        "system",
        "countdown",
    ] {
        assert_eq!(
            u.apply_snapshot(
                &json!({"version":1,"type":"navigate","page":"dynamicIsland","section":section})
            ),
            None
        );
        assert_eq!(u.point.tab, "expanded");
        assert_eq!(u.point.style, section);
        let frame = narrow(&mut u);
        let expected = match section {
            "music" => "island-preview/cover.png",
            "clock" => "island-styles/clock-flip.png",
            "calendar-weather" => "island-styles/calendar-weather.png",
            "todos" => "island-styles/todos.png",
            "system" => "island-styles/system.png",
            "countdown" => "",
            _ => unreachable!(),
        };
        if section == "countdown" {
            assert!(frame.commands.iter().any(
                |d| matches!(d,Draw::Text{text,color,..} if text=="新年" && *color==0xffff7868)
            ));
        } else {
            assert!(
                frame.commands.iter().any(
                    |d| matches!(d,Draw::Image{path,radius,..} if path==expected && *radius>0.)
                )
            );
        }
        assert!(frame.commands.iter().all(|d|!matches!(d,Draw::Image{path,radius,..} if path.starts_with("island-styles/") && *radius==0.)));
    }
    assert_eq!(
        press(&mut u, "layout/calendar-weather/0"),
        post("v1|dynamicIsland|expandedLayout|13")
    );
    assert_eq!(u.state("dynamicIsland")["expandedLayout"], 8);
    state["result"] = json!("applied");
    state["expandedLayout"] = json!(13);
    u.apply_snapshot(&state);
    assert_eq!(
        press(&mut u, "layout/music/toggle"),
        post("v1|dynamicIsland|expandedLayout|2")
    );
    state["expandedLayout"] = json!(3706);
    u.apply_snapshot(&state);
    narrow(&mut u);
    assert!(!u.hits.iter().any(|h| h.id == "layout/countdown/toggle"));
    assert_eq!(
        press(&mut u, "cmd/dynamicIsland/expand"),
        post("v1|dynamicIsland|expand")
    );
    assert!(!u.busy("dynamicIsland"));
}

#[test]
fn final_settings_links_cover_public_tabs_and_do_not_launch_a_browser() {
    let mut ui = ready();
    for (page, section, view, tab) in [
        (
            "applicationSettings",
            "general",
            "applicationSettings",
            "general",
        ),
        (
            "applicationSettings",
            "autostart",
            "applicationSettings",
            "general",
        ),
        (
            "applicationSettings",
            "performance",
            "applicationSettings",
            "performance",
        ),
        (
            "applicationSettings",
            "background",
            "applicationSettings",
            "background",
        ),
        ("dock", "dock", "dock", ""),
        ("dock", "settings", "dock", "behavior"),
        ("dock", "launchpad", "dock", "launchpad"),
        ("dock", "effects", "dock", "effects"),
        ("dock", "controlCenter", "controlCenter", ""),
        ("dock", "details", "dock", "details"),
        ("dynamicIsland", "home", "dynamicIsland", ""),
        ("dynamicIsland", "settings", "dynamicIsland", ""),
        ("dynamicIsland", "details", "dynamicIsland", "details"),
        ("dynamicIsland", "tools", "dynamicIsland", "tools"),
        ("dynamicIsland", "todo", "todayTodo", "board"),
    ] {
        assert_eq!(
            ui.apply_snapshot(
                &json!({"version":1,"type":"navigate","page":page,"section":section})
            ),
            None
        );
        let frame = narrow(&mut ui);
        assert_eq!((ui.point.page, ui.point.tab), (view, tab));
        assert!(!ui.hits.iter().any(|h| h.id == "more"));
        assert!(
            !frame
                .commands
                .iter()
                .any(|d| matches!(d,Draw::Text{text,..} if text=="完整设置"))
        );
    }
    assert_eq!(
        ui.current_request(),
        Some(Action::Post(
            json!({"version":1,"scope":"todo-board","action":"snapshot"})
        ))
    );
    let old = ui.point.page;
    assert!(
        ui.apply_snapshot(&json!({"version":1,"type":"navigate","page":"unsupported"}))
            .is_some()
    );
    assert_eq!(ui.point.page, old);
    assert!(ui.error.is_some());
}

#[test]
fn app_preferences_keep_full_performance_state_and_directory_choice_host_owned() {
    let mut ui = ready();
    ui.open("applicationSettings", "general");
    assert_eq!(
        press(&mut ui, "switch/mifi/showButton"),
        vec![Action::Post(
            json!({"version":1,"scope":"mifi","action":"hideButton"})
        )]
    );
    let mut app = ui.state("applicationSettings").clone();
    app["pendingDataDirectory"] = json!("D:\\Codex\\Synthetic\\Pending");
    app["dataDirectoryError"] = json!("data-directory-conflict");
    ui.apply_snapshot(&app);
    let frame = narrow(&mut ui);
    for word in [
        "D:\\Codex\\Fixture",
        "D:\\Codex\\Synthetic\\Pending",
        "同名数据",
        "取消迁移",
    ] {
        assert!(
            frame
                .commands
                .iter()
                .any(|d| matches!(d,Draw::Text{text,..} if text.contains(word))),
            "{word}"
        );
    }
    assert_eq!(
        press(&mut ui, "cmd/applicationSettings/chooseDataDirectory"),
        vec![Action::Post(
            json!({"version":1,"scope":"app-settings","action":"chooseDataDirectory"})
        )]
    );
    ui.apply_snapshot(&app);
    ui.open("applicationSettings", "performance");
    let mut performance = app["performanceSettings"].clone();
    performance["fullscreenBehavior"] = json!("ignore");
    assert_eq!(
        press(&mut ui, "choice/applicationSettings/fullscreenBehavior/0"),
        vec![Action::Post(
            json!({"version":1,"scope":"app-settings","action":"performanceSettings","value":performance})
        )]
    );
    assert_eq!(
        ui.state("applicationSettings")["fullscreenBehavior"],
        "monitor"
    );
    assert!(
        narrow(&mut ui)
            .commands
            .iter()
            .any(|d| matches!(d,Draw::Text{text,..} if text.contains("保留画面和内存")))
    );
}

#[test]
fn numeric_controls_accept_exact_units_and_reject_invalid_or_stale_values() {
    let mut ui = ready();
    ui.open("dock", "effects");
    let id = "number/dock/animationDuration";
    for value in ["49", "2001", "1e3", "800.1", "--1"] {
        press(&mut ui, id);
        for c in value.chars() {
            ui.input(Event::Text(c));
        }
        assert!(ui.input(Event::Key(13)).is_empty());
        assert!(ui.prompt.is_some());
        ui.answer(false);
    }
    press(&mut ui, id);
    for c in "1375".chars() {
        ui.input(Event::Text(c));
    }
    assert_eq!(
        ui.input(Event::Key(13)),
        post("v1|dock|animationDuration|1375")
    );
    let mut dock = ui.state("dock").clone();
    dock["animationDuration"] = json!(1375);
    ui.apply_snapshot(&dock);
    press(&mut ui, id);
    dock["animationDuration"] = json!(800);
    ui.apply_snapshot(&dock);
    assert!(ui.prompt.is_none());
    ui.open("dock", "");
    ui.apply_snapshot(&glass_settings());
    press(&mut ui, "glass/expand");
    press(&mut ui, "number/glass-settings/refDistance");
    for c in "0.051".chars() {
        ui.input(Event::Text(c));
    }
    assert_eq!(
        ui.input(Event::Key(13)),
        vec![Action::Post(
            json!({"version":1,"scope":"glass-settings","action":"set","component":"dock","key":"refDistance","value":0.051,"final":true})
        )]
    );
}
#[test]
fn native_widgets_preview_all_styles_drag_in_order_and_invalidate_old_drags() {
    let mut ui = ready();
    ui.open("dynamicIsland", "expanded");
    let frame = narrow(&mut ui);
    assert_eq!(
        frame
            .commands
            .iter()
            .filter(
                |c| matches!(c,Draw::Image{path,h,..} if path.starts_with("island-styles/clock-") && *h<=92.)
            )
            .count(),
        6
    );
    assert_eq!(
        press(&mut ui, "choice/dynamicIsland/clockStyle/4"),
        post("v1|dynamicIsland|clockStyle|flip")
    );
    let mut island = ui.state("dynamicIsland").clone();
    island["clockStyle"] = json!("flip");
    ui.apply_snapshot(&island);
    let start = |ui: &mut Ui| {
        narrow(ui);
        let a = hit(ui, "layout/music/drag");
        ui.target = (ui.point.scroll + a.y - ui.body.y - 8.).clamp(0., ui.limit);
        narrow(ui);
        let (a, b) = (
            hit(ui, "layout/music/drag"),
            hit(ui, "layout/calendar-weather/drag"),
        );
        ui.input(Event::Down(a.x + 30., a.mid()));
        ui.input(Event::Move(b.x + 30., b.mid()));
        b
    };
    let b = start(&mut ui);
    assert_eq!(
        ui.input(Event::Up(b.x + 30., b.mid())),
        post("v1|dynamicIsland|expandedLayout|13")
    );
    ui.apply_snapshot(&island);
    let b = start(&mut ui);
    island["expandedLayout"] = json!(13);
    ui.apply_snapshot(&island);
    assert!(ui.input(Event::Up(b.x + 30., b.mid())).is_empty());
    assert_eq!(press(&mut ui, "style/calendar-weather"), vec![]);
    assert_eq!(
        press(&mut ui, "choice/dynamicIsland/calendarStyle/1"),
        post("v1|dynamicIsland|calendarStyle|chinese-almanac")
    );
}
#[test]
fn windows_notification_access_requires_current_source_and_host_status() {
    let mut ui = ready();
    let mut state = notifications(true, true, true, false);
    state["preferences"]["messagesQQ"] = json!(true);
    state["runtime"]["qq"] = json!("access-required");
    state["runtime"]["text"] = json!("discard");
    ui.open("dynamicIsland", "notifications");
    ui.apply_snapshot(&state);
    assert!(
        !ui.state("island-notifications")
            .to_string()
            .contains("discard")
    );
    assert_eq!(
        press(&mut ui, "cmd/island-notifications/authorize"),
        vec![Action::Post(
            json!({"version":1,"scope":"island-notifications","action":"authorize"})
        )]
    );
    state["runtime"]["qq"] = json!("denied");
    ui.apply_snapshot(&state);
    assert!(
        ui.dispatch("island-notifications", "authorize", Value::Null)
            .is_none()
    );
    assert_eq!(
        press(&mut ui, "cmd/island-notifications/open-system-settings"),
        vec![Action::Post(
            json!({"version":1,"scope":"island-notifications","action":"open-system-settings"})
        )]
    );
    state["preferences"]["messagesQQ"] = json!(false);
    ui.apply_snapshot(&state);
    assert_eq!(ui.access_action(), None);
    assert!(
        ui.dispatch("island-notifications", "open-system-settings", Value::Null)
            .is_none()
    );
}
#[test]
fn wechat_alone_can_request_access_but_never_requests_automatically() {
    let mut ui = ready();
    let mut state = notifications(true, true, true, false);
    state["preferences"]["messagesWeChat"] = json!(true);
    ui.open("dynamicIsland", "notifications");
    for (status, action) in [
        ("attention", Some("authorize")),
        ("denied", Some("open-system-settings")),
        ("requesting", None),
        ("listening", None),
    ] {
        state["runtime"]["wechat"] = json!(status);
        ui.apply_snapshot(&state);
        assert_eq!(ui.access_action(), action);
        if let Some(action) = action {
            let key = format!("cmd/island-notifications/{action}");
            assert_eq!(
                press(&mut ui, &key),
                vec![Action::Post(
                    json!({"version":1,"scope":"island-notifications","action":action})
                )]
            );
        }
    }
    state["preferences"]["messagesWeChat"] = json!(false);
    state["runtime"]["wechat"] = json!("attention");
    ui.apply_snapshot(&state);
    assert_eq!(ui.access_action(), None);
}
#[test]
fn tray_panel_choice_uses_the_center_scope_and_keeps_its_material() {
    let mut ui = ready();
    ui.open("controlCenter", "");
    let mut state = json!({"version":1,"type":"controlCenter-state","material":"liquid-glass"});
    ui.apply_snapshot(&state);
    assert_eq!(ui.state("controlCenter")["trayPanel"], "follow");
    for (index, value, action) in [(1, "system", "tray-system"), (0, "follow", "tray-follow")] {
        assert_eq!(
            press(&mut ui, &format!("choice/controlCenter/trayPanel/{index}")),
            vec![Action::Post(
                json!({"version":1,"scope":"controlCenter","action":action})
            )]
        );
        assert!(ui.busy("controlCenter"));
        state["trayPanel"] = json!(value);
        ui.apply_snapshot(&state);
        assert!(!ui.busy("controlCenter"));
        assert_eq!(ui.state("controlCenter")["material"], "liquid-glass");
        assert_eq!(ui.state("controlCenter")["trayPanel"], value);
    }
    assert!(
        ui.dispatch("controlCenter", "trayPanel", json!("other"))
            .is_none()
    );
}

#[test]
fn dock_and_island_controls_keep_distinct_scopes_and_stop_animating() {
    let mut ui = ready();
    ui.open("controlCenter", "");
    ui.apply_snapshot(&json!({"version":1,"type":"controlCenter-state","material":"follow"}));
    assert_eq!(
        press(&mut ui, "switch/dock/systemTray"),
        post("v1|dock|systemTray|false")
    );
    assert_eq!(
        press(&mut ui, "choice/controlCenter/material/3"),
        vec![Action::Post(
            json!({"version":1,"scope":"controlCenter","action":"acrylic"})
        )]
    );
    let mut dock = ui.state("dock").clone();
    dock["screen"] = json!(7);
    dock["reflection"] = json!(true);
    ui.apply_snapshot(&dock);
    for page in ["dock", "dynamicIsland"] {
        ui.open(page, "");
        let frame = draw(&mut ui);
        if page == "dock" {
            assert!(
                frame
                    .commands
                    .iter()
                    .any(|d| matches!(d,Draw::Text{text,..} if text.contains("断开")))
            );
            assert!(frame.commands.iter().any(|d| matches!(
                d,
                Draw::Image {
                    reflection: Some(_),
                    ..
                }
            )));
        }
        assert!(!ui.hits.iter().any(|h| h.id == "sample/replay"));
        ui.set_motion(true);
        draw(&mut ui);
        assert!(click(&mut ui, "sample/replay").is_empty());
        let start = ui.tick;
        assert!(ui.frame(1280., 720., start + 100).animate);
        assert!(!ui.frame(1280., 720., start + 2400).animate);
        ui.set_motion(false);
    }
    assert_eq!(
        press(&mut ui, "cmd/dynamicIsland/reset"),
        post("v1|dynamicIsland|reset")
    );
}

#[test]
fn render_rules_submit_only_the_six_live_fields_after_host_confirmation() {
    let mut ui = ready();
    ui.open("applicationSettings", "performance");
    let fields = [
        "focusBehavior",
        "maximizedBehavior",
        "fullscreenBehavior",
        "audioBehavior",
        "displayOffBehavior",
        "batteryBehavior",
    ];
    for key in fields {
        let mut original = ui.state("applicationSettings").clone();
        let policy = &original["performanceSettings"];
        assert_eq!(policy.as_object().unwrap().len(), 6);
        assert!(fields.iter().all(|key| policy[*key].is_string()));
        let previous = policy[key].clone();
        let (index, next) = if previous == "ignore" {
            (1, "monitor")
        } else {
            (0, "ignore")
        };
        let cmd = press(
            &mut ui,
            &format!("choice/applicationSettings/{key}/{index}"),
        );
        original["performanceSettings"][key] = json!(next);
        assert_eq!(
            cmd,
            vec![Action::Post(
                json!({"version":1,"scope":"app-settings","action":"performanceSettings","value":original["performanceSettings"]})
            )]
        );
        assert_eq!(ui.state("applicationSettings")[key], previous);
        assert!(
            ui.dispatch("applicationSettings", key, json!("pause"))
                .is_none()
        );
        ui.apply_snapshot(&original);
        assert_eq!(ui.state("applicationSettings")[key], next);
        assert!(
            ui.dispatch("applicationSettings", key, json!("stop"))
                .is_none()
        );
    }
    for retired in [
        "powerSaverBehavior",
        "remoteDesktopBehavior",
        "displayPausePolicy",
        "algorithm",
        "restartAfterLockScreen",
    ] {
        assert!(
            ui.dispatch("applicationSettings", retired, json!("pause"))
                .is_none()
        );
    }
    let mut bad = ui.state("applicationSettings").clone();
    bad["performanceSettings"]["algorithm"] = json!("grid");
    ui.apply_snapshot(&bad);
    assert!(
        ui.dispatch("applicationSettings", "audioBehavior", json!("pause"))
            .is_none()
    );
}

#[test]
fn app_rule_picker_is_owned_by_the_host_and_stale_indices_cannot_modify_another_entry() {
    let mut ui = ready();
    ui.open("applicationSettings", "performance");
    let mut app = ui.state("applicationSettings").clone();
    assert!(press(&mut ui, "render/rules").is_empty());
    assert_eq!(ui.point.tab, "appRules");
    assert_eq!(
        press(&mut ui, "cmd/applicationSettings/chooseGame"),
        vec![Action::Post(
            json!({"version":1,"scope":"app-settings","action":"chooseGame"})
        )]
    );
    app["gamePrograms"] = json!(["C:/Test/one.exe", "D:/Other/two.exe"]);
    app["gameBehaviors"] = json!(["pause", "ignore"]);
    ui.apply_snapshot(&app);
    assert_eq!(
        press(&mut ui, "rule/0/1"),
        vec![Action::Post(
            json!({"version":1,"scope":"app-settings","action":"gameBehavior","value":{"index":0,"behavior":"monitor"}})
        )]
    );
    assert_eq!(ui.state("applicationSettings")["gameBehaviors"][0], "pause");
    ui.apply_snapshot(&app);
    for invalid in [
        json!({"index":2,"behavior":"pause"}),
        json!({"index":0,"behavior":"stop"}),
        json!({"index":1,"behavior":"pause","path":"test"}),
    ] {
        assert!(
            ui.dispatch("applicationSettings", "gameBehavior", invalid)
                .is_none()
        );
    }
    let frame = draw(&mut ui);
    assert!(
        frame
            .commands
            .iter()
            .any(|d| matches!(d,Draw::Text{text,..} if text=="one.exe"))
    );
    let r = hit(&ui, "rule/0/remove");
    assert!(ui.input(Event::Down(r.x + 2., r.mid())).is_empty());
    app["gamePrograms"] = json!(["D:/Other/two.exe"]);
    app["gameBehaviors"] = json!(["ignore"]);
    ui.apply_snapshot(&app);
    assert!(ui.input(Event::Up(r.x + 2., r.mid())).is_empty());
    assert_eq!(
        press(&mut ui, "rule/0/remove"),
        vec![Action::Post(
            json!({"version":1,"scope":"app-settings","action":"removeGame","value":0})
        )]
    );
    app["gamePrograms"] = json!(
        (0..16)
            .map(|i| format!("X:/Test/{i}.exe"))
            .collect::<Vec<_>>()
    );
    app["gameBehaviors"] = json!(vec!["monitor"; 16]);
    ui.apply_snapshot(&app);
    assert!(!ui.available("applicationSettings", "chooseGame"));
    assert!(
        ui.dispatch("applicationSettings", "chooseGame", Value::Null)
            .is_none()
    );
    assert_eq!(
        press(&mut ui, "rule/15/2"),
        vec![Action::Post(
            json!({"version":1,"scope":"app-settings","action":"gameBehavior","value":{"index":15,"behavior":"pause"}})
        )]
    );
    ui.apply_snapshot(&app);
    assert!(ui.input(Event::Key(27)).is_empty());
    assert_eq!(ui.point.tab, "performance");
    assert!(
        ui.dispatch("applicationSettings", "removeGame", json!(0))
            .is_none()
    );
}

#[test]
fn render_policy_is_responsive_and_contains_no_wallpaper_controls() {
    let mut ui = ready();
    ui.open("applicationSettings", "performance");
    for language in ["zh-CN", "zh-TW", "en"] {
        let mut app = ui.state("applicationSettings").clone();
        app["language"] = json!(language);
        ui.apply_snapshot(&app);
        for (w, h) in [(660., 480.), (1280., 720.), (1440., 810.)] {
            let frame = ui.frame(w, h, ui.tick + 17);
            let buttons: Vec<_> = ui
                .hits
                .iter()
                .filter(|hit| hit.id.starts_with("choice/applicationSettings/"))
                .collect();
            assert_eq!(buttons.len(), 18);
            for button in buttons {
                assert!(
                    button.r.w >= 100.
                        && button.r.x >= ui.body.x
                        && button.r.right() <= ui.body.right()
                );
            }
            assert!(frame.commands.iter().all(|part| !matches!(part,Draw::Text{text,..} if text.contains("壁纸") || text.contains("壁紙") || text.to_lowercase().contains("wallpaper"))));
        }
    }
}

#[test]
fn island_previews_change_on_the_next_frame_without_modifying_the_layout() {
    let mut ui = ready();
    ui.open("dynamicIsland", "expanded");
    let mut data = ui.state("dynamicIsland").clone();
    data["clockStyle"] = json!("progress");
    data["calendarStyle"] = json!("chinese-almanac");
    data["countdownStyle"] = json!("violet");
    ui.apply_snapshot(&data);
    for (key, expected) in [
        ("system", "island-styles/system.png"),
        ("music", "island-preview/cover.png"),
        ("clock", "island-styles/clock-progress.png"),
        ("todos", "island-styles/todos.png"),
        (
            "calendar-weather",
            "island-styles/calendar-chinese-almanac.png",
        ),
        ("countdown", ""),
    ] {
        draw(&mut ui);
        assert!(click(&mut ui, &format!("style/{key}")).is_empty());
        let frame = draw(&mut ui);
        if key == "countdown" {
            assert!(frame.commands.iter().any(
                |d| matches!(d,Draw::Text{text,color,..} if text=="新年"&&*color==0xffc4a3ff)
            ));
        } else {
            assert!(
                frame
                    .commands
                    .iter()
                    .any(|d| matches!(d,Draw::Image{path,radius,..} if path==expected&&*radius>0.))
            );
        }
        assert_eq!(
            ui.state("dynamicIsland")["expandedLayout"],
            data["expandedLayout"]
        );
        assert!(!ui.busy("dynamicIsland"));
    }
}

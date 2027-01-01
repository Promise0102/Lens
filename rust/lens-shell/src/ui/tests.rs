use super::*;

fn ready() -> Ui {
    let mut u = Ui::new();
    fixture(&mut u);
    u.set_motion(false);
    draw(&mut u);
    u
}
fn draw(u: &mut Ui) -> Frame {
    u.frame(1280., 720., u.tick + 17)
}
fn hit(u: &Ui, id: &str) -> Box2 {
    u.hits
        .iter()
        .find(|h| h.id == id)
        .unwrap_or_else(|| panic!("missing {id}"))
        .r
}
fn click(u: &mut Ui, id: &str) -> Vec<Action> {
    let r = hit(u, id);
    let x = r.x + r.w / 2.;
    assert!(u.input(Event::Down(x, r.mid())).is_empty());
    u.input(Event::Up(x, r.mid()))
}
fn post(wire: &str) -> Vec<Action> {
    vec![Action::Post(json!(wire))]
}

fn notifications(wechat: bool, preview: bool, island: bool, summaries: bool) -> Value {
    json!({"version":1,"type":"island-notifications-state",
        "preferences":{"messagesWeChat":wechat,"messagePreview":preview,"wechatSummaries":summaries},
        "runtime":{"islandEnabled":island}})
}

#[test]
fn summaries_require_live_dependencies_and_a_separate_explicit_click() {
    let mut u = ready();
    let switch = "switch/island-notifications/wechatSummaries";
    u.open("dynamicIsland", "notifications");
    for (wechat, preview, island) in [
        (false, true, true),
        (true, false, true),
        (true, true, false),
    ] {
        u.apply_snapshot(&notifications(wechat, preview, island, false));
        draw(&mut u);
        assert!(!u.hits.iter().any(|h| h.id == switch));
        assert!(
            u.dispatch("island-notifications", "wechatSummaries", json!(true))
                .is_none()
        );
        assert!(u.prompt.is_none());
    }
    u.apply_snapshot(&notifications(true, true, true, false));
    draw(&mut u);
    assert!(click(&mut u, switch).is_empty());
    assert!(u.pending.is_empty());
    draw(&mut u);
    assert_eq!(u.hits.len(), 2);
    assert_eq!(u.focus, "dialog/cancel");
    assert!(u.input(Event::Key(13)).is_empty());
    assert!(u.prompt.is_none());
    draw(&mut u);
    assert!(click(&mut u, switch).is_empty());
    u.frame(660., 480., 160);
    assert_eq!(
        click(&mut u, "dialog/allow"),
        vec![Action::Post(json!({
            "version":1,"scope":"island-notifications","action":"set","key":"wechatSummaries","value":true
        }))]
    );
    assert!(u.answer(true).is_none());
    u.apply_snapshot(&notifications(false, false, false, true));
    draw(&mut u);
    assert_eq!(
        click(&mut u, switch),
        vec![Action::Post(json!({
            "version":1,"scope":"island-notifications","action":"set","key":"wechatSummaries","value":false
        }))]
    );
}

#[test]
fn consent_cancels_on_escape_outside_click_navigation_hide_and_lost_access() {
    for way in 0..5 {
        let mut u = ready();
        u.apply_snapshot(&notifications(true, true, true, false));
        assert!(
            u.dispatch("island-notifications", "wechatSummaries", json!(true))
                .is_none()
        );
        draw(&mut u);
        assert_eq!(u.prompt, Some(Prompt::WeChat));
        match way {
            0 => assert!(u.input(Event::Key(27)).is_empty()),
            1 => {
                assert!(u.input(Event::Down(4., 4.)).is_empty());
                assert!(u.input(Event::Up(4., 4.)).is_empty());
            }
            2 => {
                u.apply_snapshot(&json!({"version":1,"type":"navigate","page":"dock"}));
            }
            3 => {
                u.apply_snapshot(&json!({"version":1,"type":"visibility","visible":false}));
            }
            _ => {
                u.apply_snapshot(&notifications(true, false, true, false));
            }
        }
        assert!(u.prompt.is_none() && u.pending.is_empty());
        assert!(u.answer(true).is_none());
    }
}

#[test]
fn link_stop_and_restart_require_consent_without_caching_device_details() {
    let mut u = ready();
    let state = json!({"version":1,"type":"link-state","enabled":true,"receiveFolder":"mock-folder",
        "receivePending":true,"phones":["mock-phone"],"progress":["mock-row"],"pasteHistory":false,"codex":false});
    u.apply_snapshot(&state);
    assert!(!u.state("link").to_string().contains("mock"));
    assert!(u.dispatch("link", "restartLink", Value::Null).is_none());
    assert_eq!(u.prompt, Some(Prompt::RestartLink));
    u.apply_snapshot(&state);
    assert!(u.answer(true).is_none());
    for (key, v, expected) in [
        ("restartLink", Value::Null, "restartLink"),
        ("enabled", json!(false), "disable"),
    ] {
        assert!(u.dispatch("link", key, v).is_none());
        draw(&mut u);
        assert!(u.input(Event::Key(9)).is_empty());
        assert_eq!(
            u.input(Event::Key(13)),
            vec![Action::Post(
                json!({"version":1,"scope":"link","action":expected})
            )]
        );
        u.apply_snapshot(&state);
    }
    u.apply_snapshot(&json!({"version":1,"type":"link-state","enabled":false,"codex":false}));
    assert!(u.dispatch("link", "codex", json!(true)).is_none());
    assert!(u.dispatch("link", "restartLink", Value::Null).is_none());
    assert!(u.prompt.is_none());
}

#[test]
fn unsupported_music_fields_are_never_exposed_or_sent_and_provider_is_opt_in() {
    let mut u = ready();
    u.apply_snapshot(&json!({"version":1,"type":"music-desktop-state","enabled":true,"scale":100,"instances":2,"instance":1}));
    u.open("music", "");
    draw(&mut u);
    assert!(!u.hits.iter().any(|h| matches!(
        h.action,
        Control::Range("music", ..) | Control::Set("music", "instance", _)
    )));
    assert!(u.dispatch("music", "instance", json!(2)).is_none());
    assert!(u.dispatch("music", "scale", json!(80)).is_none());
    u.apply_snapshot(&json!({"version":1,"type":"lyric-overlay-state","enabled":true}));
    assert!(u.dispatch("lyricOverlay", "online", json!(true)).is_none());
    u.apply_snapshot(&json!({"version":1,"type":"manager-change","saved":true}));
    assert!(u.error.is_none());
    u.apply_snapshot(&json!({"version":1,"type":"manager-change","saved":false}));
    assert!(u.error.is_some());
}

#[test]
fn first_frame_does_not_invent_states_or_send_actions() {
    let mut u = Ui::new();
    let f = draw(&mut u);
    assert!(u.hits.iter().any(|h| h.id == "card/dock"));
    assert!(!u.hits.iter().any(|h| h.id.starts_with("switch/")));
    assert!(
        !f.commands
            .iter()
            .any(|c| matches!(c,Draw::Text{text,..}if text=="17:33:30"))
    );
    assert_eq!(u.dispatch("dock", "enabled", json!(true)), None);
}
#[test]
fn transparent_means_no_window_tint_or_gradient_on_liquid_and_frosted_glass() {
    let mut u = ready();
    for name in ["liquid-glass", "frosted-glass", "none", "acrylic"] {
        for opacity in [0, 50, 100] {
            u.apply_snapshot(&json!({"version":1,"type":"home-backdrop-state","material":name,"transparency":opacity,"error":""}));
            let frame = draw(&mut u);
            let mut alphas = Vec::new();
            for cmd in frame.commands {
                match cmd {
                    Draw::Rect { w, h, fill, .. } if w >= 1279. && h >= 719. && fill != 0 => {
                        alphas.push(fill >> 24)
                    }
                    Draw::Gradient { w, h, .. } if w >= 1279. && h >= 719. => {
                        panic!("full-window gradient")
                    }
                    _ => {}
                }
            }
            let mut expected = vec![match opacity {
                0 => 255,
                50 => 128,
                _ => 0,
            }];
            if name == "acrylic" {
                expected.push(((opacity as f32) * 99. / 100.).round() as u32);
            }
            assert_eq!(alphas, expected, "{name} at {opacity}%");
        }
    }
}
#[test]
fn twelve_cards_fit_desktop_and_only_scroll_on_narrow_displays() {
    let mut u = ready();
    for (w, h) in [(1280., 720.), (1920., 1080.), (820., 580.), (660., 480.)] {
        let f = u.frame(w, h, 200);
        let cards: Vec<_> = u
            .hits
            .iter()
            .filter(|h| h.id.starts_with("card/"))
            .collect();
        assert_eq!(cards.len(), 11);
        assert!(!cards.iter().any(|c| c.id == "card/middleClose"));
        assert_eq!(u.limit > 0., w < 1000.);
        for c in cards {
            assert!(c.r.right() <= w);
            if w >= 1000. {
                assert!(c.r.end() < h);
            }
        }
        assert!(
            f.commands
                .iter()
                .any(|c| matches!(c,Draw::Text{text,..}if text=="BongoCat 桌宠"))
        );
        assert_eq!(
            f.commands
                .iter()
                .filter(|c| matches!(c, Draw::Clip { .. }))
                .count(),
            f.commands
                .iter()
                .filter(|c| matches!(c, Draw::PopClip))
                .count()
        );
    }
}
#[test]
fn a_switch_is_not_the_card_and_only_host_acknowledgement_commits_the_change() {
    let mut u = ready();
    assert_eq!(
        click(&mut u, "switch/dock/enabled"),
        post("v1|dock|enabled|false")
    );
    assert_eq!(u.point.page, "home");
    assert_eq!(u.enabled("dock"), Some(true));
    assert!(click(&mut u, "switch/dock/enabled").is_empty());
    u.apply_snapshot(&json!({"version":1,"type":"dock-state","result":"snapshot","enabled":true}));
    assert!(u.busy("dock"));
    u.apply_snapshot(
        &json!({"version":1,"type":"dock-state","result":"applied","enabled":false,"saved":true}),
    );
    assert!(!u.busy("dock"));
    assert_eq!(u.enabled("dock"), Some(false));
    draw(&mut u);
    assert!(click(&mut u, "card/dock").is_empty());
    assert_eq!(u.point.page, "dock");
}
#[test]
fn taskbar_uses_real_wire_aliases_and_rejects_late_revisions() {
    let mut u = ready();
    u.open("taskbar", "");
    draw(&mut u);
    assert_eq!(
        click(&mut u, "switch/taskbar/transparentTaskbar"),
        post("v1|taskbar|transparent|false")
    );
    u.apply_snapshot(&json!({"type":"taskbar-state","version":1,"revision":3,"enabled":false}));
    assert_eq!(u.enabled("taskbar"), Some(true));
    assert!(u.busy("taskbar"));
    u.apply_snapshot(
        &json!({"type":"taskbar-state","version":1,"revision":5,"enabled":true,"applying":true}),
    );
    assert!(u.busy("taskbar"));
    u.apply_snapshot(&json!({"type":"taskbar-state","version":1,"revision":6,"enabled":true,"applying":false,"transparentTaskbar":false}));
    assert!(!u.busy("taskbar"));
    assert_eq!(u.state("taskbar")["transparentTaskbar"], false);
}
#[test]
fn island_switch_keeps_independent_choices_and_collapses_to_a_small_bar() {
    let mut u = ready();
    let route = json!({"version":1,"type":"navigate","page":"dynamicIsland","section":"time"});
    assert_eq!(u.apply_snapshot(&route), None);
    draw(&mut u);
    assert_eq!(
        u.hits.iter().filter(|h| h.id.starts_with("pick/")).count(),
        14
    );
    assert_eq!(
        click(&mut u, "switch/dynamicIsland/compactTimeEnabled"),
        post("v1|dynamicIsland|compactTimeEnabled|false")
    );
    u.apply_snapshot(&json!({"version":1,"type":"dynamicIsland-state","result":"applied","enabled":true,"compactTimeEnabled":false,"compactFace":2,"compactTimeFont":5}));
    let f = draw(&mut u);
    assert!(!u.hits.iter().any(|h| h.id.starts_with("pick/")));
    assert_eq!(u.state("dynamicIsland")["compactFace"], 2);
    assert_eq!(u.state("dynamicIsland")["compactTimeFont"], 5);
    assert!(
        f.commands
            .iter()
            .any(|c| matches!(c,Draw::Rect{h,w,..}if *h==18. && *w==108.))
    );
}
#[test]
fn each_face_and_clock_including_none_sends_its_actual_native_ordinal() {
    let mut u = ready();
    u.open("dynamicIsland", "time");
    draw(&mut u);
    for key in ["compactFace", "compactTimeFont"] {
        for value in 0..7 {
            let id = format!("pick/{key}/{value}");
            assert_eq!(
                click(&mut u, &id),
                post(&format!("v1|dynamicIsland|{key}|{value}"))
            );
            let mut state = u.state("dynamicIsland").clone();
            state[key] = json!(value);
            state["result"] = json!("applied");
            u.apply_snapshot(&state);
            draw(&mut u);
        }
    }
}
#[test]
fn drag_is_a_preview_until_release_and_clamps_to_the_original_bounds() {
    let mut u = ready();
    u.open("applicationSettings", "background");
    draw(&mut u);
    let b = hit(&u, "range/homeBackdrop/transparency");
    assert!(u.input(Event::Down(b.x + 4., b.mid())).is_empty());
    assert!(u.input(Event::Move(b.x - 50., b.mid())).is_empty());
    let f = draw(&mut u);
    assert!(matches!(f.commands[0],Draw::Rect{fill,..}if fill>>24==255));
    assert_eq!(u.state("homeBackdrop")["transparency"], 100);
    assert_eq!(
        u.input(Event::Up(b.x - 50., b.mid())),
        vec![Action::Post(json!({
        "version":1,"scope":"homeBackdrop","action":"set","value":0,"material":"liquid-glass"}))]
    );
}
#[test]
fn narrow_keyboard_focus_moves_into_view_and_does_not_click_obscured_rows() {
    let mut u = ready();
    u.frame(660., 480., 66);
    let last = hit(&u, "card/bongoCat");
    assert!(last.y > 480.);
    assert!(u.find(last.x, last.mid()).is_none());
    for tick in 100..175 {
        u.input(Event::Key(9));
        u.frame(660., 480., tick);
        let field = u.hits.iter().find(|h| h.id == u.focus).unwrap();
        if field.in_body {
            assert!(
                field.r.y >= u.body.y && field.r.end() <= u.body.end(),
                "{} at {}",
                field.id,
                field.r.y
            );
        }
        if u.focus == "card/bongoCat" {
            break;
        }
    }
    assert_eq!(u.focus, "card/bongoCat");
    assert!(u.input(Event::Key(13)).is_empty());
    assert_eq!(u.point.page, "bongoCat");
}
#[test]
fn immediate_search_enter_uses_the_latest_text_even_before_the_next_paint() {
    for (query, target) in [
        ("粘贴", "clipboard"),
        ("TaSkBar", "taskbar"),
        ("找不到这个词", "home"),
    ] {
        let mut u = ready();
        u.input(Event::Key(0x20046));
        for c in query.chars() {
            u.input(Event::Text(c));
        }
        for _ in 0..2 {
            assert!(u.input(Event::Key(13)).is_empty());
            assert_eq!(u.point.page, target);
        }
        assert_eq!(u.history.len(), usize::from(target != "home"));
    }
}

#[test]
fn immediate_enter_respects_backspace_widgets_and_the_latest_enabled_filter() {
    let mut u = ready();
    u.input(Event::Key(0x20046));
    for c in "粘贴多".chars() {
        u.input(Event::Text(c));
    }
    draw(&mut u);
    u.input(Event::Key(8));
    u.input(Event::Key(13));
    assert_eq!(u.point.page, "clipboard");
    u.open("widgets", "");
    u.input(Event::Key(0x20046));
    for c in "calendar".chars() {
        u.input(Event::Text(c));
    }
    u.input(Event::Key(13));
    assert_eq!(u.point.page, "calendar");
    u.open("home", "");
    draw(&mut u);
    assert!(click(&mut u, "filter/1").is_empty());
    u.input(Event::Key(0x20046));
    for c in "启动台".chars() {
        u.input(Event::Text(c));
    }
    draw(&mut u);
    u.apply_snapshot(&json!({"version":1,"type":"dock-state","enabled":false}));
    assert!(u.input(Event::Key(13)).is_empty());
    assert_eq!(u.point.page, "home");
    u.apply_snapshot(&json!({"version":1,"type":"dock-state","enabled":true}));
    u.input(Event::Key(13));
    assert_eq!(u.point.page, "dock");
}

#[test]
fn search_keyboard_filters_aliases_and_enter_opens_the_first_result() {
    let mut u = ready();
    u.input(Event::Key(0x20046));
    for c in "粘贴".chars() {
        u.input(Event::Text(c));
    }
    draw(&mut u);
    assert_eq!(
        u.hits.iter().filter(|h| h.id.starts_with("card/")).count(),
        1
    );
    u.input(Event::Key(13));
    assert_eq!(u.point.page, "clipboard");
    u.input(Event::Key(27));
    assert_eq!(u.point.query, "粘贴");
}
#[test]
fn reduce_motion_skips_transitions_and_idle_frames_do_not_spin() {
    let mut u = ready();
    u.set_motion(true);
    u.frame(1280., 720., 100);
    let b = hit(&u, "card/dock");
    u.input(Event::Move(b.x + 50., b.mid()));
    assert!(u.frame(1280., 720., 120).animate);
    assert!(!u.frame(1280., 720., 310).animate);
    u.input(Event::Leave);
    u.set_motion(false);
    assert!(!u.frame(1280., 720., 320).animate);
}
#[test]
fn unsupported_sections_do_not_open_another_renderer() {
    let mut u = ready();
    let message =
        json!({"version":1,"type":"navigate","page":"applicationSettings","section":"diagnostics"});
    assert_eq!(
        u.apply_snapshot(&message),
        Some("applicationSettings".into())
    );
    u.open("dynamicIsland", "time");
    draw(&mut u);
    assert!(!u.hits.iter().any(|hit| hit.id == "more"));
    u.apply_snapshot(&json!({"version":1,"type":"island-tools-state","preferences":{"stashEnabled":true},"items":[{"label":"synthetic"}]}));
    assert!(u.state("island-tools").get("items").is_none());
}

#[path = "controls_tests.rs"]
mod controls_tests;

#[path = "schedule_tests.rs"]
mod schedule_tests;

#[path = "transfer_tests.rs"]
mod transfer_tests;

#[test]
fn middle_click_search_leads_to_the_dock_interaction_controls() {
    for search in ["中键关闭窗口", "中鍵關閉視窗", "middle-click"] {
        let mut u = ready();
        u.focus = "search".to_owned();
        u.point.query = search.to_owned();
        draw(&mut u);
        assert_eq!(u.matching_cards().first().unwrap().0, "dock");
        u.input(Event::Key(13));
        assert_eq!((u.point.page, u.point.tab), ("dock", "behavior"));
        draw(&mut u);
        assert!(u.hits.iter().any(|h| h.id == "switch/middleClose/enabled"));
    }
}

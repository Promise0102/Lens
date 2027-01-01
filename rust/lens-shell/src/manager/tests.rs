use super::*;
use crate::ui::{self, Draw};
use std::path::{Path, PathBuf};

#[test]
fn dip_scale_and_hit_testing() {
    let bounds = RECT {
        right: 1920,
        bottom: 1080,
        ..Default::default()
    };
    assert_eq!(scale_for(bounds, 144, 75), 1.5);
    assert_eq!(scale_for(bounds, 144, 50), 1.);
    assert_eq!(scale_for(bounds, 288, 75), 2.25);
    assert_eq!(
        edge(POINT { x: 1914, y: 6 }, bounds, 1.5) as i32,
        HTTRANSPARENT
    );
    assert_eq!(edge(POINT { x: 1902, y: 17 }, bounds, 1.5), HTTOPRIGHT);
    assert_eq!(edge(POINT { x: 960, y: 1 }, bounds, 1.5), HTTOP);
    assert_eq!(edge(POINT { x: 160, y: 251 }, bounds, 1.5), HTCLIENT);
    assert_eq!(point(-1).x, -1);
    assert_eq!(point(-1).y, -1);
}

#[test]
fn utf16_input() {
    let manager = Manager::new(PathBuf::new()).unwrap();
    assert_eq!(manager.text(0x4e2d), Some('中'));
    assert_eq!(manager.text(0xd83c), None);
    assert_eq!(manager.text(0xdf24), Some('🌤'));
    assert_eq!(manager.text(0xdf24), None);
    assert_eq!(manager.text(0x0d), None);
}

fn renderer() -> Renderer {
    Renderer::new(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../Lumedesktop-1.1.7/native-rebuild/ui/assets"),
    )
    .unwrap()
}

pub(super) fn with_hidden_hwnd(check: impl FnOnce(HWND)) {
    // The STATIC remains invisible and dispatches no messages to other windows.
    unsafe {
        let hwnd = CreateWindowExW(
            0,
            windows_sys::w!("STATIC"),
            null(),
            WS_POPUP,
            0,
            0,
            960,
            600,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            null(),
        );
        assert!(!hwnd.is_null());
        check(hwnd);
        assert_eq!(IsWindowVisible(hwnd), 0);
        DestroyWindow(hwnd);
    }
}

fn with_hidden_window(check: impl FnOnce(&Manager, HWND)) {
    with_hidden_hwnd(|hwnd| {
        let manager = &Manager::new(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../Lumedesktop-1.1.7/native-rebuild/ui/assets"),
        )
        .unwrap();
        ui::fixture(&mut manager.ui.borrow_mut());
        assert!(set_visible(manager, hwnd, true));
        assert!(!set_visible(manager, hwnd, true));
        check(manager, hwnd);
        assert!(set_visible(manager, hwnd, false));
        assert!(!manager.animating.get());
    });
}

#[test]
fn hidden_hwnd_search_enter_uses_pending_text_without_a_paint() {
    with_hidden_window(|manager, hwnd| unsafe {
        let send = |msg, wp| assert!(input_message(manager, hwnd, msg, wp, 0, 75, false, &mut 0));
        send(WM_PAINT, 0);
        // Inject the logical shortcut without synthesizing a global keystroke.
        // Ctrl+F can also produce U+0006. The OS may coalesce all repaints
        // until after both Chinese characters and Enter have been delivered.
        manager.input(hwnd, Event::Key(0x20046));
        send(WM_CHAR, 6);
        for word in "粘贴".encode_utf16() {
            send(WM_CHAR, word as usize);
        }
        send(WM_KEYDOWN, VK_RETURN as usize);
        send(WM_CHAR, 13);
        let frame = manager.ui.borrow_mut().frame(960., 600., 250);
        let has_label = |label: &str| {
            frame
                .commands
                .iter()
                .any(|cmd| matches!(cmd,Draw::Text{text,..} if text==label))
        };
        assert!(has_label("剪贴板") && has_label("快捷粘贴") && has_label("灵动岛历史"));
        assert!(!has_label("完整设置"));
        assert!(manager.pending.borrow().is_empty());
    });
}

#[test]
fn hidden_hwnd_paints_and_posts_commands_without_a_desktop_session() {
    with_hidden_window(|manager, hwnd| unsafe {
        let mut result = 0;
        for (msg, wp) in [
            (WM_PAINT, 0),
            (WM_KEYDOWN, 9),
            (WM_CHAR, 0x6d4b),
            (WM_TIMER, CLOCK),
        ] {
            assert!(input_message(
                manager,
                hwnd,
                msg,
                wp,
                0,
                75,
                false,
                &mut result
            ));
        }
        assert!(manager.pending.borrow().is_empty());
        assert_eq!(
            manager.renderer.borrow().pixel(480, 16),
            0,
            "untinted title bar"
        );
        let string = json!("v1|dock|enabled|true");
        let object = json!({"version":1,"scope":"app-settings","action":"snapshot"});
        for value in [string, object] {
            manager.queue(hwnd, Action::Post(value.clone()));
            let mut posted = MSG::default();
            assert_ne!(
                PeekMessageW(&mut posted, hwnd, ACTION, ACTION, PM_REMOVE),
                0
            );
            let Some(Pending::Post(wire)) = manager.next() else {
                panic!()
            };
            assert_eq!(String::from_utf16(&wire).unwrap(), value.to_string());
        }
    });
}

#[test]
fn export_synthetic_frames() {
    let Some(folder) = std::env::var_os("LENS_MANAGER_VERIFY_DIR") else {
        return;
    };
    let folder = PathBuf::from(folder);
    let mut draw = renderer();
    for (w, h, scale) in [(1920, 1080, 1.5), (1280, 720, 1.), (820, 580, 1.)] {
        for (page, section) in [
            ("", ""),
            ("dynamicIsland", "time"),
            ("dock", ""),
            ("dock", "behavior"),
            ("dock", "effects"),
            ("dock", "launchpad"),
            ("applicationSettings", "background"),
            ("taskbar", ""),
        ] {
            if scale > 1. && !page.is_empty() {
                continue;
            }
            let mut ui = Ui::new();
            ui::fixture(&mut ui);
            ui.set_time(10, 24, 36);
            if !page.is_empty() {
                assert!(
                    ui.apply_snapshot(
                        &json!({"version":1,"type":"navigate","page":page,"section":section})
                    )
                    .is_none()
                );
            }
            if page == "dock" && section.is_empty() {
                ui.apply_snapshot(
                    &json!({"type":"glass-settings-state","version":1,"saved":true,
                    "components":{"dock":{"cornerRadius":22,"refThickness":20}}}),
                );
            }
            let width = w as f32 / scale;
            let height = h as f32 / scale;
            ui.frame(width, height, 0);
            let mut frame = ui.frame(width, height, 250);
            assert!(!frame.commands.is_empty());
            let desktop = |fill| Draw::Rect {
                x: 0.,
                y: 0.,
                w: width,
                h: height,
                r: 34.,
                fill,
                stroke: 0,
                thickness: 0.,
            };
            if page.is_empty() && w == 1280 {
                assert!(draw.paint(w, h, scale, &frame.commands));
                assert_eq!(draw.pixel(640, 20), 0);
                draw.save(&folder.join("lens-manager-alpha-1280x720.png"));
                frame.commands.insert(0, desktop(0xffedf1f8));
                assert!(draw.paint(w, h, scale, &frame.commands));
                draw.save(&folder.join("lens-manager-light-desktop-1280x720.png"));
                frame.commands.remove(0);
            }
            frame.commands.insert(0, desktop(0xff161923));
            assert!(draw.paint(w, h, scale, &frame.commands));
            let prefix = if page.is_empty() {
                String::new()
            } else if page == "dock" && !section.is_empty() {
                format!("dock-{section}-")
            } else {
                format!("{page}-")
            };
            draw.save(&folder.join(format!("lens-manager-{prefix}{w}x{h}.png")));
        }
    }
}

fn sample(manager: &Manager, hwnd: HWND, data: Value) {
    let text: Vec<_> = data.to_string().encode_utf16().collect();
    snapshot(manager, hwnd, &text);
}
fn next_command(manager: &Manager) -> Value {
    let Some(Pending::Post(wire)) = manager.next() else {
        panic!()
    };
    assert!(wire.len() <= 8192);
    serde_json::from_str(&String::from_utf16(&wire).unwrap()).unwrap()
}
fn synthetic_frame(manager: &Manager, name: &str) -> ui::Frame {
    // Showing the hidden harness refreshes the clock from Windows. Pin it
    // again before recording so time and the Island face are reproducible.
    manager.ui.borrow_mut().set_time(10, 24, 36);
    manager.ui.borrow_mut().set_motion(false);
    let mut frame = manager.ui.borrow_mut().frame(660., 480., 250);
    if let Some(dir) = std::env::var_os("LENS_MANAGER_VERIFY_DIR") {
        let mut draw = renderer();
        frame.commands.insert(
            0,
            Draw::Rect {
                x: 0.,
                y: 0.,
                w: 660.,
                h: 480.,
                r: 0.,
                fill: 0xff161923,
                stroke: 0,
                thickness: 0.,
            },
        );
        assert!(draw.paint(660, 480, 1., &frame.commands));
        draw.save(&PathBuf::from(dir).join(format!("controls-{name}-660x480.png")));
    }
    frame
}
fn activate_label(manager: &Manager, hwnd: HWND, frame: ui::Frame, target: &str) {
    let (x, y) = frame
        .commands
        .iter()
        .find_map(|draw| match draw {
            Draw::Text {
                x, y, w, h, text, ..
            } if text == target => Some((x + w / 2., y + h / 2.)),
            _ => None,
        })
        .unwrap();
    assert!(x < 660. && y < 480.);
    manager.input(hwnd, Event::Down(x, y));
    manager.input(hwnd, Event::Up(x, y));
}
#[test]
fn hidden_manager_ime_composition_does_not_submit_and_utf16_survives() {
    with_hidden_window(|manager, hwnd| unsafe {
        let send = |msg, wp| input_message(manager, hwnd, msg, wp, 0, 75, false, &mut 0);
        sample(
            manager,
            hwnd,
            json!({"type":"organizer-state","version":1,"collections":[],"enabled":false}),
        );
        sample(
            manager,
            hwnd,
            json!({"type":"navigate","version":1,"page":"organizer"}),
        );
        activate_label(manager, hwnd, synthetic_frame(manager, "empty"), "新建窗口");
        assert!(!send(WM_IME_STARTCOMPOSITION, 0));
        for ch in "工作🧰".encode_utf16() {
            assert!(send(WM_CHAR, ch as usize));
        }
        assert!(!send(WM_KEYDOWN, VK_RETURN as usize));
        assert!(manager.pending.borrow().is_empty());
        assert!(!send(WM_IME_ENDCOMPOSITION, 0));
        let frame = synthetic_frame(manager, "editor");
        assert!(
            frame
                .commands
                .iter()
                .any(|d| matches!(d,Draw::Text{text,..} if text.starts_with("工作🧰")))
        );
        manager.input(hwnd, Event::Key(13));
        assert_eq!(
            next_command(manager),
            json!({"version":1,"scope":"organizerWindows","action":"create","title":"工作🧰"})
        );
    });
}
#[test]
fn hidden_manager_releases_capture_before_shortcut_save_or_blur() {
    with_hidden_window(|manager, hwnd| unsafe {
        sample(
            manager,
            hwnd,
            json!({"type":"radial-state","version":1,"enabled":true,"shortcutCode":2093}),
        );
        for blur in [true, false] {
            sample(
                manager,
                hwnd,
                json!({"type":"navigate","version":1,"page":"radial","section":"shortcut"}),
            );
            assert_eq!(next_command(manager), "v1|radial|capture|true");
            manager.input(hwnd, Event::Key(0x20052));
            if blur {
                assert!(!input_message(
                    manager,
                    hwnd,
                    WM_KILLFOCUS,
                    0,
                    0,
                    75,
                    false,
                    &mut 0
                ));
            } else {
                synthetic_frame(manager, "record");
                assert!(input_message(
                    manager, hwnd, WM_KEYUP, 82, 0, 75, false, &mut 0
                ));
            }
            assert_eq!(next_command(manager), "v1|radial|capture|false");
            if !blur {
                assert_eq!(next_command(manager), "v1|radial|shortcut|594");
            }
            assert!(manager.pending.borrow().is_empty());
        }
    });
}
#[test]
fn hidden_manager_collection_and_material_panels_render_at_minimum_size() {
    with_hidden_window(|manager, hwnd| {
        let id = "01234567-89ab-cdef-0123-456789abcdef";
        sample(
            manager,
            hwnd,
            json!({"type":"organizer-state","version":1,"enabled":true,"selectedCollectionId":id,"title":"学习资料",
          "collections":[{"title":"快捷方式","id":"default","hostId":"default","count":3,"visible":true},
          {"title":"学习资料","id":id,"hostId":"default","count":4,"visible":true}]}),
        );
        sample(
            manager,
            hwnd,
            json!({"type":"navigate","version":1,"page":"organizer"}),
        );
        activate_label(
            manager,
            hwnd,
            synthetic_frame(manager, "collections"),
            "移除分类",
        );
        synthetic_frame(manager, "confirm");
        manager.input(hwnd, Event::Key(27));
        sample(
            manager,
            hwnd,
            json!({"type":"glass-settings-state","version":1,"saved":true,"components":{"controlCenter":{
                "refDistance":0.05,"cornerRadius":22,"refThickness":20.0,"refDispersion":7.0,"refFactor":1.4,"blurEdge":true
            }}}),
        );
        sample(
            manager,
            hwnd,
            json!({"type":"controlCenter-state","version":1,"material":"liquid-glass"}),
        );
        sample(
            manager,
            hwnd,
            json!({"type":"navigate","version":1,"page":"controlCenter"}),
        );
        activate_label(manager, hwnd, synthetic_frame(manager, "center"), "展开");
        manager.input(hwnd, Event::Wheel(300., 240., -240.));
        let frame = synthetic_frame(manager, "glass");
        assert!(
            frame
                .commands
                .iter()
                .any(|d| matches!(d,Draw::Text{text,..} if text=="0.05"))
        );
        sample(
            manager,
            hwnd,
            json!({"type":"dynamicIsland-state","version":1,"expandedLayout":8,"clockStyle":"flip"}),
        );
        sample(
            manager,
            hwnd,
            json!({"type":"navigate","version":1,"page":"dynamicIsland","section":"clock"}),
        );
        synthetic_frame(manager, "island");
        manager.input(hwnd, Event::Wheel(300., 240., -530.));
        synthetic_frame(manager, "layout");
        assert!(manager.pending.borrow().is_empty());
    });
}

#[test]
fn hidden_manager_deep_links_request_their_native_state_only() {
    with_hidden_window(|manager, hwnd| {
        for (section, scope) in [
            ("lyrics", "lyricOverlay"),
            ("notifications", "island-notifications"),
        ] {
            sample(
                manager,
                hwnd,
                json!({"type":"navigate","version":1,"page":"dynamicIsland","section":section}),
            );
            assert_eq!(
                next_command(manager),
                json!({"version":1,"scope":scope,"action":"snapshot"})
            );
        }
        sample(
            manager,
            hwnd,
            json!({"type":"navigate","version":1,"page":"dynamicIsland","section":"todos"}),
        );
        let frame = manager.ui.borrow_mut().frame(960., 600., 100);
        assert!(
            frame
                .commands
                .iter()
                .any(|c| matches!(c, Draw::Text{text,..} if text=="管理待办"))
        );
        assert!(manager.pending.borrow().is_empty());
    });
}

#[test]
fn hidden_board_posts_native_commands_and_drops_hidden_data() {
    with_hidden_window(|manager, hwnd| unsafe {
        sample(
            manager,
            hwnd,
            json!({"type":"navigate","version":1,"page":"todayTodo","section":"board"}),
        );
        let request = json!({"version":1,"scope":"todo-board","action":"snapshot"});
        assert_eq!(next_command(manager), request);
        sample(
            manager,
            hwnd,
            json!({"type":"todo-board-state","version":1,"available":true,"writable":true,
            "today":"2028-02-29","result":"snapshot","tasks":[
                {"id":"first","title":"准备演示稿 🐾","date":"2028-02-28","color":"red","completed":false,"time":"18:45","days":1,"allDay":false,"end":"20:00","subtasks":[]},
                {"id":"later","title":"整理会议纪要","date":"2028-03-01","color":"blue","completed":false,"allDay":true,"days":1,"subtasks":[]}
            ]}),
        );
        activate_label(manager, hwnd, synthetic_frame(manager, "board"), "详情");
        activate_label(
            manager,
            hwnd,
            synthetic_frame(manager, "board-task"),
            "删除",
        );
        synthetic_frame(manager, "board-confirm");
        manager.input(hwnd, Event::Key(27));
        manager.input(hwnd, Event::Key(27));
        activate_label(manager, hwnd, synthetic_frame(manager, "board"), "添加待办");
        for c in "练习演讲 🎤".encode_utf16() {
            assert!(input_message(
                manager, hwnd, WM_CHAR, c as usize, 0, 75, false, &mut 0
            ));
        }
        synthetic_frame(manager, "board-add");
        manager.input(hwnd, Event::Key(13));
        let add = next_command(manager);
        assert_eq!(add["action"], "add");
        assert_eq!(add["title"], "练习演讲 🎤");
        assert_eq!(add["date"], "2028-02-29");
        assert!(set_visible(manager, hwnd, false));
        assert!(set_visible(manager, hwnd, true));
        assert_eq!(next_command(manager), request);
        assert!(
            !synthetic_frame(manager, "board-refresh")
                .commands
                .iter()
                .any(|cmd| matches!(cmd,Draw::Text{text,..} if text.contains("演示稿")))
        );
        assert!(manager.pending.borrow().is_empty());
    });
}
#[test]
fn hidden_city_picker_and_notification_inputs_in_two_languages() {
    with_hidden_window(|manager, hwnd| {
        sample(
            manager,
            hwnd,
            json!({"version":1,"type":"weather-state","city":"auto","style":"1"}),
        );
        sample(
            manager,
            hwnd,
            json!({"version":1,"type":"navigate","page":"weather"}),
        );
        activate_label(
            manager,
            hwnd,
            synthetic_frame(manager, "weather"),
            "选择城市",
        );
        activate_label(
            manager,
            hwnd,
            synthetic_frame(manager, "cities"),
            "查找城市",
        );
        for c in "哈尔滨".chars() {
            manager.input(hwnd, Event::Text(c));
        }
        manager.input(hwnd, Event::Key(13));
        let frame = synthetic_frame(manager, "harbin");
        activate_label(manager, hwnd, frame, "选择");
        assert_eq!(next_command(manager), "v1|weather|city|geo-2037013");
        sample(
            manager,
            hwnd,
            json!({"version":1,"type":"weather-state","city":"geo-2037013","style":"1"}),
        );
        sample(
            manager,
            hwnd,
            json!({"version":1,"type":"app-settings-state","language":"en"}),
        );
        synthetic_frame(manager, "harbin-en");
        sample(
            manager,
            hwnd,
            json!({"version":1,"type":"navigate","page":"dynamicIsland","section":"notifications"}),
        );
        assert_eq!(next_command(manager)["scope"], "island-notifications");
        sample(
            manager,
            hwnd,
            json!({"version":1,"type":"island-notifications-state","preferences":{"offWorkTime":"18:15","offWorkStyle":"default","offWorkEnabled":true}}),
        );
        activate_label(
            manager,
            hwnd,
            synthetic_frame(manager, "alerts-en"),
            "18:15",
        );
        for c in "16:30".chars() {
            manager.input(hwnd, Event::Text(c));
        }
        synthetic_frame(manager, "clock-en");
        manager.input(hwnd, Event::Key(13));
        assert_eq!(
            next_command(manager),
            json!({"version":1,"scope":"island-notifications","action":"set","key":"offWorkTime","value":"16:30"})
        );
    });
}

#[test]
fn synthetic_wide_picker_uses_only_demo_rows() {
    let mut ui = Ui::new();
    ui::fixture(&mut ui);
    ui.set_motion(false);
    ui.set_time(10, 24, 36);
    ui.apply_snapshot(&json!({"version":1,"type":"link-state","enabled":false,
        "pasteCount":0,"pasteHistory":true,"pasteLimit":18,
        "pasteAppearance":{"position":2,"material":1,"offsetX":0,"offsetY":0,
            "radius":15,"fontSize":13,"width":316,"opacity":85,"accent":0x6769ee}}));
    ui.apply_snapshot(
        &json!({"version":1,"type":"navigate","page":"clipboard","section":"appearance"}),
    );
    let mut frame = ui.frame(1280., 720., 250);
    assert!(
        frame
            .commands
            .iter()
            .any(|c| matches!(c, Draw::Text{text,..} if text=="1 / 18"))
    );
    assert!(
        frame
            .commands
            .iter()
            .any(|c| matches!(c, Draw::Text{text,..} if text=="#6769EE"))
    );
    if let Some(path) = std::env::var_os("LENS_MANAGER_VERIFY_DIR") {
        let mut draw = renderer();
        frame.commands.insert(
            0,
            Draw::Rect {
                x: 0.,
                y: 0.,
                w: 1280.,
                h: 720.,
                r: 0.,
                fill: 0xff161923,
                stroke: 0,
                thickness: 0.,
            },
        );
        assert!(draw.paint(1280, 720, 1., &frame.commands));
        draw.save(&PathBuf::from(path).join("controls-appearance-1280x720.png"));
    }
}

#[test]
fn hidden_manager_transfer_and_clip_panels_post_only_confirmed_commands() {
    with_hidden_window(|manager, hwnd| {
        let link = json!({"version":1,"type":"link-state","enabled":true,"error":"","channel":"ready","phones":[{"name":"示例手机","online":true}],
            "progressStatus":"","progress":[{"name":"示例应用  #1","id":"1234abcd1234abcd","percent":67}],"watching":"",
            "pasteCount":5,"pasteHistory":true,"pasteLimit":10,
            "pasteAppearance":{"position":0,"material":1,"offsetX":0,"offsetY":0,"radius":15,"fontSize":13,"width":316,"opacity":85,"accent":0x6769ee}});
        sample(manager, hwnd, link.clone());
        sample(
            manager,
            hwnd,
            json!({"version":1,"type":"navigate","page":"link"}),
        );
        activate_label(
            manager,
            hwnd,
            synthetic_frame(manager, "link"),
            "设备与提醒",
        );
        assert_eq!(
            next_command(manager),
            json!({"version":1,"scope":"link","action":"snapshot"})
        );
        sample(manager, hwnd, link);
        activate_label(manager, hwnd, synthetic_frame(manager, "devices"), "监测");
        assert!(manager.pending.borrow().is_empty());
        synthetic_frame(manager, "watch");
        manager.input(hwnd, Event::Key(27));
        sample(
            manager,
            hwnd,
            json!({"version":1,"type":"navigate","page":"clipboard"}),
        );
        activate_label(manager, hwnd, synthetic_frame(manager, "quick"), "浮窗外观");
        activate_label(
            manager,
            hwnd,
            synthetic_frame(manager, "appearance"),
            "灵动岛历史",
        );
        assert_eq!(
            next_command(manager),
            json!({"version":1,"scope":"island-tools","action":"snapshot"})
        );
        sample(
            manager,
            hwnd,
            json!({"version":1,"type":"island-tools-state","revision":5,"preferences":{"clipboardEnabled":true,"clipboardLimit":20,"stashEnabled":true},"saved":false,"result":"snapshot","error":"",
            "items":[{"id":"701","kind":"text","label":"示例笔记 📚","text":"omit-here","detail":""},{"id":"702","kind":"files","label":"文件 · 资料.pdf","text":"","detail":"omit-path"}]}),
        );
        let history = synthetic_frame(manager, "clips");
        assert!(
            !history
                .commands
                .iter()
                .any(|c| matches!(c,Draw::Text{text,..} if text.contains("omit-")))
        );
        activate_label(manager, hwnd, history, "移除");
        assert!(manager.pending.borrow().is_empty());
        activate_label(
            manager,
            hwnd,
            synthetic_frame(manager, "clip-confirm"),
            "确认移除",
        );
        assert_eq!(
            next_command(manager),
            json!({"version":1,"scope":"island-tools","action":"remove","id":"701"})
        );
        assert!(manager.pending.borrow().is_empty());
    });
}
#[test]
fn hidden_manager_enqueues_whole_glass_group_or_nothing() {
    with_hidden_window(|manager, hwnd| {
        let fields = vec![
            json!({"version":1,"scope":"glass-settings","component":"controlCenter","action":"set","key":"shadowX","value":0,"final":false}),
            json!({"version":1,"scope":"glass-settings","component":"controlCenter","action":"set","key":"shadowY","value":-10,"final":true}),
        ];
        manager.queue(hwnd, Action::GlassGroup(fields.clone()));
        assert_eq!(next_command(manager), fields[0]);
        assert_eq!(next_command(manager), fields[1]);
        for _ in 0..31 {
            manager.queue(hwnd, Action::Post(json!("test")));
        }
        manager.queue(hwnd, Action::GlassGroup(fields));
        for _ in 0..31 {
            assert_eq!(next_command(manager), "test");
        }
        assert!(manager.pending.borrow().is_empty());
    });
}

#[test]
fn board_queue_handles_full_patches_without_widening_other_commands() {
    with_hidden_window(|manager, hwnd| {
        let steps: Vec<_> = (0..100)
            .map(|i| {
                json!({
                    "id":format!("step-{i}"), "title":"🧰".repeat(250),"completed":i%2==0
                })
            })
            .collect();
        let update = json!({"scope":"todo-board","version":1,"action":"update","id":"sample","subtasks":steps});
        manager.queue(hwnd, Action::Post(update.clone()));
        let Some(Pending::Post(wire)) = manager.next() else {
            panic!()
        };
        assert!(wire.len() > 8192);
        assert_eq!(wire.len(), update.to_string().encode_utf16().count());
        assert_eq!(String::from_utf16(&wire).unwrap(), update.to_string());
        assert!(manager.next().is_none());
        manager.queue(
            hwnd,
            Action::Post(json!({"scope":"link","value":"X".repeat(8192)})),
        );
        assert!(manager.pending.borrow().is_empty());
        manager.queue(
            hwnd,
            Action::Post(json!({"scope":"todo-board","notes":"X".repeat(ui::BOARD_MAX_UNITS)})),
        );
        assert!(manager.pending.borrow().is_empty());
        let frame = manager.ui.borrow_mut().frame(660., 480., 10);
        assert!(
            frame
                .commands
                .iter()
                .any(|c| matches!(c, Draw::Text{text,..} if text.contains("未发送")))
        );
    });
}
#[test]
fn hidden_hwnd_month_memo_and_district_picker() {
    with_hidden_window(|manager, hwnd| unsafe {
        sample(
            manager,
            hwnd,
            json!({"version":1,"type":"navigate","page":"todayTodo","section":"board"}),
        );
        assert_eq!(next_command(manager)["action"], "snapshot");
        sample(
            manager,
            hwnd,
            json!({"version":1,"type":"todo-board-state","writable":true,"available":true,
                 "result":"snapshot","today":"2028-02-29","tasks":[
                 {"id":"first","date":"2028-02-29","title":"准备展示","time":"13:30","completed":false,"notes":"记录讨论要点\n","subtasks":[{"id":"step1","title":"检查排版","completed":false}]},
                 {"id":"second","date":"2028-02-29","title":"发送会议纪要","time":"17:30","completed":true,"subtasks":[]},
                 {"id":"third","date":"2028-03-01","title":"拍摄","allDay":true,"days":2,"completed":false,"subtasks":[]}
            ]}),
        );
        activate_label(manager, hwnd, synthetic_frame(manager, "task-list"), "月历");
        activate_label(
            manager,
            hwnd,
            synthetic_frame(manager, "task-month"),
            "准备展示",
        );
        activate_label(
            manager,
            hwnd,
            synthetic_frame(manager, "task-details"),
            "编辑备注",
        );
        manager.input(hwnd, Event::Key(0x20023));
        let send = |msg, wp| input_message(manager, hwnd, msg, wp, 0, 75, false, &mut 0);
        assert!(!send(WM_IME_STARTCOMPOSITION, 0));
        assert!(!send(WM_KEYDOWN, VK_RETURN as usize));
        assert!(!send(WM_IME_ENDCOMPOSITION, 0));
        for text in [
            "先讲结果，再演示操作。",
            "准备离线样本 🧰",
            "提醒大家核对上次会议里记录的三个问题，随后逐项确认修改是否符合要求。",
        ] {
            for ch in text.encode_utf16() {
                assert!(send(WM_CHAR, ch as usize));
            }
            assert!(send(WM_KEYDOWN, VK_RETURN as usize));
            assert!(send(WM_CHAR, 13));
        }
        assert!(manager.pending.borrow().is_empty());
        activate_label(manager, hwnd, synthetic_frame(manager, "task-memo"), "保存");
        let value = next_command(manager);
        assert_eq!(value["action"], "update");
        assert_eq!(
            value["notes"],
            "记录讨论要点\n先讲结果，再演示操作。\n准备离线样本 🧰\n提醒大家核对上次会议里记录的三个问题，随后逐项确认修改是否符合要求。\n"
        );
        sample(
            manager,
            hwnd,
            json!({"version":1,"type":"weather-state","city":"auto"}),
        );
        sample(
            manager,
            hwnd,
            json!({"version":1,"type":"navigate","page":"weather","section":"cities"}),
        );
        activate_label(
            manager,
            hwnd,
            synthetic_frame(manager, "city-search"),
            "按地区浏览",
        );
        activate_label(manager, hwnd, synthetic_frame(manager, "region"), "上海");
        synthetic_frame(manager, "prefecture");
        assert!(manager.pending.borrow().is_empty());
    });
}

#[test]
fn native_preview_request_uses_a_non_json_envelope_and_draws_only_cached_pixels() {
    with_hidden_window(|manager, hwnd| {
        sample(
            manager,
            hwnd,
            json!({"version":1,"type":"navigate","page":"clipboard","section":"history"}),
        );
        assert_eq!(next_command(manager)["scope"], "island-tools");
        sample(
            manager,
            hwnd,
            json!({"version":1,"type":"island-tools-state","revision":1,
            "preferences":{"clipboardEnabled":true,"clipboardLimit":20,"stashEnabled":true},
            "items":[{"kind":"image","id":"4","label":"示例图片","detail":"omit","text":"omit"}]}),
        );
        activate_label(
            manager,
            hwnd,
            synthetic_frame(manager, "history-list"),
            "详情",
        );
        let Some(Pending::Preview(wire)) = manager.next() else {
            panic!()
        };
        let text = String::from_utf16(&wire).unwrap();
        assert!(serde_json::from_str::<Value>(&text).is_err());
        assert_eq!(
            serde_json::from_str::<Value>(text.strip_prefix('@').unwrap()).unwrap(),
            json!({"version":1,"scope":"island-tools","action":"preview","id":"4","requestId":1,"revision":1})
        );
        let pixels: Vec<u32> = (0..64 * 40)
            .map(|n| {
                let (x, y) = (n % 64, n / 64);
                if (x - 47i32).pow(2) + (y - 10i32).pow(2) < 25 {
                    0xffffc880
                } else if y > 22 + (x - 41).abs() / 3 {
                    0xff274872
                } else if y > 15 + (x - 17).abs() / 2 {
                    0xff50af9a
                } else {
                    0xff9fd1ec
                }
            })
            .collect();
        sample(
            manager,
            hwnd,
            json!({"version":1,"type":"island-clip-preview","revision":1,
             "requestId":1,"id":"4","kind":"image","text":"640 × 400","width":64,"height":40,"pixels":pixels}),
        );
        let frame = synthetic_frame(manager, "history-thumbnail");
        let mut draw = renderer();
        assert!(draw.paint(660, 480, 1., &frame.commands));
        assert_eq!(draw.pixel(364, 304), 0xff9fd1ec); // sky
        assert_eq!(draw.pixel(327, 312), 0xff50af9a); // hill
        assert_eq!(draw.pixel(399, 285), 0xffffc880); // sun
        activate_label(manager, hwnd, frame, "返回历史");
        assert!(manager.pending.borrow().is_empty());
        let frame = manager.ui.borrow_mut().frame(660., 480., 250);
        activate_label(manager, hwnd, frame, "详情");
        manager.input(hwnd, Event::Key(27));
        assert!(matches!(
            manager.pending.borrow().front(),
            Some(Pending::Preview(_))
        ));
        assert!(manager.next().is_none());
        assert!(manager.pending.borrow().is_empty());
        sample(
            manager,
            hwnd,
            json!({"version":1,"type":"navigate","page":"link","section":"devices"}),
        );
        assert_eq!(next_command(manager)["scope"], "link");
        sample(
            manager,
            hwnd,
            json!({"version":1,"type":"link-state","enabled":true,"channel":"ready",
            "port":6779,"addresses":[{"name":"示例局域网","ip":"192.168.12.34"}],"phones":[],
            "progressStatus":"","progress":[],"watching":""}),
        );
        manager.ui.borrow_mut().frame(660., 480., 250);
        manager.input(hwnd, Event::Wheel(400., 250., -405.));
        activate_label(
            manager,
            hwnd,
            synthetic_frame(manager, "addresses"),
            "复制地址",
        );
        synthetic_frame(manager, "address-confirm");
        manager.input(hwnd, Event::Key(27));
        assert!(manager.pending.borrow().is_empty());
    });
}

#[test]
fn only_explicit_scale_changes_commit_and_cancel_restores_the_host() {
    with_hidden_window(|manager, hwnd| {
        sample(
            manager,
            hwnd,
            json!({"type":"navigate","version":1,"page":"applicationSettings","section":"general"}),
        );
        manager.ui.borrow_mut().set_motion(false);
        let frame = manager.ui.borrow_mut().frame(1280., 900., 250);
        let (x, y, w) = frame
            .commands
            .iter()
            .find_map(|d| match *d {
                Draw::Rect { x, y, w, h, .. } if h == 4. && w > 150. => Some((x, y + 2., w)),
                _ => None,
            })
            .unwrap();
        let preview = |val| json!({"version":1,"scope":"app-settings","action":"previewInterfaceScale","value":val});
        manager.input(hwnd, Event::Down(x, y));
        assert_eq!(next_command(manager), preview(50));
        manager.input(hwnd, Event::Move(x, y));
        assert!(manager.pending.borrow().is_empty());
        manager.input(hwnd, Event::Blur);
        assert_eq!(next_command(manager), preview(75));
        manager.input(hwnd, Event::Down(x + w * 0.4, y));
        assert_eq!(next_command(manager), preview(60));
        manager.input(hwnd, Event::Up(x + w * 0.4, y));
        assert_eq!(
            next_command(manager),
            json!({"version":1,"scope":"app-settings","action":"interfaceScale","value":60})
        );
        assert!(manager.pending.borrow().is_empty());
    });
}
#[test]
fn failed_manager_paint_disables_timer_and_input_until_manual_retry() {
    with_hidden_window(|manager, hwnd| unsafe {
        manager.render_failed.set(true);
        let send = |msg, wp| input_message(manager, hwnd, msg, wp, 0, 75, false, &mut 0);
        assert!(send(WM_PAINT, 0));
        assert!(!manager.animating.get());
        assert!(send(WM_TIMER, CLOCK));
        assert!(send(WM_LBUTTONDOWN, 0));
        assert!(send(WM_LBUTTONUP, 0));
        assert!(manager.render_failed.get());
        assert!(manager.pending.borrow().is_empty());
        assert!(send(WM_KEYDOWN, VK_F5 as usize));
        assert!(send(WM_PAINT, 0));
        assert!(!manager.render_failed.get());
        assert!(manager.pending.borrow().is_empty());
    });
}
#[test]
fn hidden_manager_final_tabs_render_with_only_synthetic_state() {
    with_hidden_window(|manager, hwnd| {
        sample(
            manager,
            hwnd,
            json!({"version":1,"type":"dock-state","enabled":true,"reflection":true,"reflectionRatio":64,
            "reflectionTransparency":28,"iconScale":103,"iconSpacing":12,"animation":true,"animateLaunch":true,"animateRestore":true,"animateClose":true,
            "animationDuration":480,"edge":"bottom","material":"liquid-glass","launchpadEnabled":true,"launchpadScale":112,"launchpadIconScale":90,
            "showRunning":true,"showNotificationArea":true,"systemTray":true,"screen":2,"screenCount":1}),
        );
        sample(
            manager,
            hwnd,
            json!({"version":1,"type":"controlCenter-state","material":"follow"}),
        );
        for (page, tab, name) in [
            ("applicationSettings", "general", "general"),
            ("applicationSettings", "background", "backdrop"),
            ("applicationSettings", "performance", "presets"),
            ("dock", "layout", "dock-layout"),
            ("dock", "effects", "dock-motion"),
            ("dock", "launchpad", "launchpad"),
            ("dock", "controlCenter", "center-follow"),
            ("dynamicIsland", "settings", "island-appearance"),
            ("dynamicIsland", "clock", "clock-gallery"),
            ("dynamicIsland", "calendar-weather", "calendar-gallery"),
            ("dynamicIsland", "details", "island-guide"),
        ] {
            sample(
                manager,
                hwnd,
                json!({"version":1,"type":"navigate","page":page,"section":tab}),
            );
            let frame = synthetic_frame(manager, name);
            assert!(!frame.commands.iter().any(|d|matches!(d,Draw::Text{text,..} if text=="完整设置"||text.contains("正在读取模块"))));
        }
        sample(
            manager,
            hwnd,
            json!({"version":1,"type":"navigate","page":"applicationSettings","section":"diagnostics"}),
        );
        assert!(manager.pending.borrow().is_empty());
    });
}

#[test]
fn dock_reflection_is_below_the_original_and_respects_opacity() {
    let mut draw = renderer();
    let image = |reflection| Draw::Image {
        x: 8.,
        y: 4.,
        w: 48.,
        h: 48.,
        path: "icons/island-expanded/clock.png".into(),
        radius: 0.,
        reflection,
    };
    assert!(draw.paint(64, 104, 1., &[image(None)]));
    let before = draw.pixel(32, 44);
    assert!(before >> 24 > 200);
    assert_eq!(draw.pixel(32, 60), 0);
    assert!(draw.paint(64, 104, 1., &[image(Some((0.5, 0.55)))]));
    assert_eq!(draw.pixel(32, 44), before);
    let reflected = draw.pixel(32, 60);
    assert!((95..=145).contains(&(reflected >> 24)), "{reflected:#x}");
    assert_eq!(draw.pixel(32, 85), 0);
}

#[test]
fn glass_compositor_preserves_user_tint_and_hit_region_across_dpi() {
    let mut draw = renderer();
    let mut ui = Ui::new();
    ui::fixture(&mut ui);
    ui.set_time(10, 24, 36);
    let mut command_time = 1000;
    let directory = std::env::var_os("LENS_MANAGER_VERIFY_DIR").map(PathBuf::from);
    for (width, height, scale) in [
        (1440, 810, 1.0f32),
        (1280, 720, 1.25),
        (1920, 1080, 1.5),
        (1320, 960, 2.),
    ] {
        for (transparency, expected) in [(0, 255u32), (50, 128), (100, 1)] {
            ui.apply_snapshot(&json!({"version":1,"type":"home-backdrop-state","material":"liquid-glass","transparency":transparency}));
            command_time += 300;
            let w = width as f32 / scale;
            let h = height as f32 / scale;
            let mut frame = ui.frame(w, h, command_time);
            prepare_layer(&mut frame.commands);
            assert!(draw.paint(width, height, scale, &frame.commands));
            for (x, y) in [
                (0, 0),
                (width - 1, 0),
                (0, height - 1),
                (width - 1, height - 1),
            ] {
                assert_eq!(draw.pixel(x, y) >> 24, 0, "corner {x} {y} at {scale}");
            }
            assert_eq!(draw.pixel(width / 2, (18. * scale) as i32) >> 24, expected);
            assert!(draw.pixel(width / 2, height - 4) >> 24 > 0);
            if width == 1440
                && transparency == 50
                && let Some(dir) = &directory
            {
                draw.save(&dir.join("manager-1440x810-layer.png"));
                // Known, synthetic wallpaper tones. No screen pixels or user
                // wallpaper files are read by this compositor test.
                for (name, first, last) in [
                    ("dusk", 0xff467c94, 0xff643d65),
                    ("day", 0xffd2e5ec, 0xff809bc3),
                ] {
                    frame.commands.insert(
                        0,
                        Draw::Gradient {
                            x: 0.,
                            y: 0.,
                            w,
                            h,
                            r: 0.,
                            first,
                            last,
                            angle: 29.,
                        },
                    );
                    assert!(draw.paint(width, height, scale, &frame.commands));
                    draw.save(&dir.join(format!("manager-1440x810-{name}.png")));
                    frame.commands.remove(0);
                }
            }
        }
    }
}

#[test]
fn render_rule_pages_on_both_desktop_sizes_and_a_narrow_window() {
    let Some(folder) = std::env::var_os("LENS_MANAGER_VERIFY_DIR") else {
        return;
    };
    let folder = PathBuf::from(folder);
    let mut draw = renderer();
    for (w, h) in [(660, 480), (1280, 720), (1440, 810)] {
        for lang in ["zh-CN", "en"] {
            let mut ui = Ui::new();
            ui::fixture(&mut ui);
            ui.set_motion(false);
            ui.apply_snapshot(&json!({"version":1,"type":"app-settings-state","language":lang,"uiTheme":"dark-violet",
                "gamePrograms":["C:/Example/Games/Example.exe","D:/Apps/Video/Player.exe"],"gameBehaviors":["pause","ignore"],
                "performanceSettings":{"focusBehavior":"ignore","maximizedBehavior":"monitor","fullscreenBehavior":"monitor","audioBehavior":"ignore","displayOffBehavior":"pause","batteryBehavior":"ignore"}}));
            ui.apply_snapshot(&json!({"version":1,"type":"navigate","page":"applicationSettings","section":"performance"}));
            for name in ["performance", "programs"] {
                let mut frame = ui.frame(
                    w as f32,
                    h as f32,
                    if name == "performance" { 300 } else { 470 },
                );
                frame.commands.insert(
                    0,
                    Draw::Rect {
                        x: 0.,
                        y: 0.,
                        w: w as f32,
                        h: h as f32,
                        r: 34.,
                        fill: 0xff161923,
                        stroke: 0,
                        thickness: 0.,
                    },
                );
                assert!(draw.paint(w, h, 1., &frame.commands));
                draw.save(&folder.join(format!("rules-{name}-{lang}-{w}x{h}.png")));
                if name == "performance" {
                    // Exercise normal UI hit testing with the actual localized label.
                    let title = if lang == "en" { "Edit" } else { "编辑" };
                    let pick = |frame: &ui::Frame| {
                        frame.commands.iter().find_map(|d| match d {
                            Draw::Text {
                                text, x, y, w, h, ..
                            } if text == title => Some((x + w / 2., y + h / 2.)),
                            _ => None,
                        })
                    };
                    let mut pt = pick(&frame).unwrap();
                    if pt.1 >= h as f32 {
                        ui.input(Event::Wheel(w as f32 * 0.6, 300., -480.));
                        pt = pick(&ui.frame(w as f32, h as f32, 360)).unwrap();
                    }
                    assert!(ui.input(Event::Down(pt.0, pt.1)).is_empty());
                    assert!(ui.input(Event::Up(pt.0, pt.1)).is_empty());
                } else {
                    assert!(
                        frame
                            .commands
                            .iter()
                            .any(|d| matches!(d,Draw::Text{text,..} if text=="Example.exe"))
                    );
                }
            }
        }
    }
}

#[test]
fn island_cards_use_rounded_alpha_without_cropping_the_preview() {
    let mut draw = renderer();
    let image = Draw::Image {
        x: 10.,
        y: 10.,
        w: 160.,
        h: 160.,
        radius: 18.,
        reflection: None,
        path: "island-preview/cover.png".to_owned(),
    };
    for scale in [1., 1.25, 1.5] {
        let w = (180. * scale) as i32;
        assert!(draw.paint(w, w, scale, std::slice::from_ref(&image)));
        let edge = (10. * scale) as i32;
        assert_eq!(draw.pixel(edge + 1, edge + 1) >> 24, 0);
        assert_eq!(draw.pixel(w / 2, w / 2) >> 24, 255);
        assert_eq!(draw.pixel(w - edge - 2, w - edge - 2) >> 24, 0);
        assert!((edge..w / 2).any(|i| (1..255).contains(&(draw.pixel(i, edge + 4) >> 24))));
    }
    let Some(folder) = std::env::var_os("LENS_MANAGER_VERIFY_DIR") else {
        return;
    };
    let folder = PathBuf::from(folder);
    for (w, h, language) in [(1440, 810, "zh-CN"), (660, 480, "en")] {
        for (section, choice) in [
            ("music", ""),
            ("calendar-weather", "default"),
            ("calendar-weather", "chinese-almanac"),
            ("todos", ""),
            ("clock", "simple"),
            ("clock", "flip"),
            ("system", ""),
            ("countdown", "standard"),
            ("countdown", "violet"),
        ] {
            let mut ui = Ui::new();
            ui::fixture(&mut ui);
            ui.set_motion(false);
            ui.apply_snapshot(&json!({"version":1,"type":"app-settings-state","language":language,"uiTheme":"dark-violet"}));
            ui.apply_snapshot(&json!({"version":1,"type":"dynamicIsland-state","expandedLayout":8,
                "clockStyle":choice,"countdownStyle":choice,"calendarStyle":choice,"running":true,"enabled":true}));
            ui.apply_snapshot(
                &json!({"type":"navigate","version":1,"page":"dynamicIsland","section":section}),
            );
            let mut frame = ui.frame(w as f32, h as f32, 320);
            frame.commands.insert(
                0,
                Draw::Rect {
                    x: 0.,
                    y: 0.,
                    w: w as f32,
                    h: h as f32,
                    r: 34.,
                    fill: 0xff161923,
                    stroke: 0,
                    thickness: 0.,
                },
            );
            assert!(draw.paint(w, h, 1., &frame.commands));
            draw.save(&folder.join(format!("sample-{section}-{choice}-{w}.png")));
        }
    }
}

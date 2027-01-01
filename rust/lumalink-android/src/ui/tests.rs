use super::*;
use serde_json::json;

fn device() -> Value {
    json!({"kind":"device","open":true,"title":"设计工作站","detail":"192.0.2.8:6779",
        "status":"灵动岛已连接", "connected":true, "hint":"仅在应用前台接收文件，不同步剪贴板",
        "actions":[["open","",true],["more","",true],["text","",true],["connect","暂停",true],
                   ["files","文件",true],["push","推送",true],["copy","复制",true]]})
}

const STILL: [f32; 8] = [360., 1., -1., 0., 0., -1., 0., -1.];

#[test]
fn notice_reservations_cover_wrapped_commands_and_fading_controls_stay_inert() {
    let mut model = json!({"kind":"notice","title":"1","shaped":true,"leading":true,"fields":["8"],
        "actions":[["content_copy","1",true],["open_in_new","1",true],["share","1",true],
                   ["bug_report","1",true],["warning","1",true],["close","1",true]]});
    for width in [144, 175, 208, 229, 230, 248, 320, 568] {
        for (scale, line) in [(1., 20), (1.25, 25), (2., 40)] {
            let mut m = STILL;
            m[0] = width as f32;
            m[1] = scale;
            model["heights"] = json!([line * 3 + 8]);
            for rtl in [true, false] {
                model["rtl"] = json!(rtl);
                let frame = layout(&model, &m);
                check_targets(&frame, m[0]);
                assert_eq!(frame.targets.len(), 6);
                assert_eq!(frame.constraints(10)[2] as i32, 3 << 4);
                for density in [1, 2, 3] {
                    let reserved = sheets::build(
                        28,
                        &[
                            (width + 32) * density,
                            line * density,
                            4,
                            1,
                            density * 1000,
                            0,
                        ],
                    )[0];
                    assert!(reserved >= (frame.height.ceil() as i32 + 20) * density);
                }
                for op in &frame.ops {
                    if let Op::Text(content, [x, _, w, _], _, _) = op {
                        assert!(*content == "" || *content == "8");
                        assert!(*x >= -0.01 && x + w <= m[0] + 0.01);
                    }
                }
            }
        }
    }
    for row in model["actions"].as_array_mut().unwrap() {
        row[2] = json!(false);
    }
    let exiting = layout(&model, &STILL);
    assert!(exiting.targets.is_empty());
    assert_eq!(exiting.disabled.len(), 6);
}

#[test]
fn shaped_panels_offer_host_text_slots_and_disabled_bounds_without_private_labels() {
    let mut card = device();
    card["shaped"] = json!(true);
    card["actions"][5][2] = json!(false);
    card["heights"] = json!([114, 31, 68, 94, 0, 0, 0, 40, 100, 35, 64]);
    for w in [136., 184., 220., 252., 290., 360., 530., 680.] {
        for scale in [0.85, 1., 1.25, 1.7, 2.2] {
            let mut metrics = STILL;
            metrics[0] = w;
            metrics[1] = scale;
            for rtl in [false, true] {
                card["rtl"] = json!(rtl);
                let frame = layout(&card, &metrics);
                check_targets(&frame, w);
                assert_eq!(frame.targets.len(), 6);
                assert_eq!(frame.disabled.len(), 1);
                let probe = frame.constraints(11);
                assert!(probe[0] > 0. && probe[0] <= w && probe[1] == 17.);
                for op in &frame.ops {
                    if let Op::Text(content, [x, _, width, _], _, style) = op {
                        assert_eq!(*content, "");
                        assert!(*style >= 0x10000);
                        assert!(*x >= -0.01 && x + width <= w + 0.01);
                    }
                }
                let bounds = frame.bounds(7);
                for (i, b) in bounds.chunks_exact(4).enumerate() {
                    assert!(b[2] >= 48. && b[3] >= 48.);
                    assert_eq!(
                        frame.hit(b[0] + b[2] / 2., b[1] + b[3] / 2.),
                        if i == 5 { 0 } else { i as i32 + 1 }
                    );
                }
            }
        }
    }
    card["open"] = json!(false);
    let collapsed = layout(&card, &STILL);
    assert_eq!(&collapsed.bounds(7)[16..], &[0.; 12]);
}

#[test]
fn private_feed_slots_keep_avatars_and_controls_visible_in_narrow_and_rtl_layouts() {
    for (kind, left, lh, right, rh) in [(0, 60, 60, 102, 48), (1, 28, 28, 0, 0), (2, 0, 0, 28, 28)]
    {
        for w in [106, 156, 212, 238, 288, 316, 512, 1048] {
            for scale in [800, 1000, 1300, 1800, 2500] {
                let sample = |rtl| {
                    let mut p = [kind, w, scale, rtl, left, lh, right, rh, 296, 0];
                    interaction::place(30, 1., &mut p);
                    let cw = p[0];
                    assert!(cw > 0 && cw <= w);
                    let band = p[1].max(87);
                    let total = band + p[2];
                    let bounds = [
                        (p[3], (band - lh) * p[7] / 2, left, lh),
                        (p[4] - p[5] * cw, (band - 87) * p[7] / 2 + p[8], cw, 87),
                        (p[6], (band - rh) * p[9] / 2 + p[2], right, rh),
                    ];
                    for (i, &(x, y, width, height)) in bounds.iter().enumerate() {
                        if width == 0 {
                            continue;
                        }
                        assert!(x >= 0 && y >= 0 && x + width <= w && y + height <= total);
                        for &(u, v, a, b) in &bounds[i + 1..] {
                            assert!(
                                a == 0
                                    || x + width <= u
                                    || y + height <= v
                                    || u + a <= x
                                    || v + b <= y
                            );
                        }
                    }
                    bounds
                };
                for ((x, y, width, h), (u, v, a, b)) in sample(0).into_iter().zip(sample(1)) {
                    assert_eq!((w - width - x, y, width, h), (u, v, a, b));
                }
            }
        }
    }
}

#[test]
fn history_window_preserves_per_item_actions_and_bounds() {
    let mut rows = Vec::new();
    let mut expected = Vec::new();
    for kind in 0..4 {
        for flags in 0..4 {
            for (count, total) in [(0, 0), (5, 9)] {
                let permissions = controls::history(kind, flags);
                let plan = views::entry(&[
                    kind,
                    count,
                    total,
                    i32::from(permissions & 7 == 4),
                    i32::from(permissions & 64 != 0),
                ]);
                rows.extend([kind, count, total, flags]);
                expected.push(plan.len() as i32);
                expected.extend(plan);
            }
        }
    }
    assert_eq!(lists::cards(&rows), expected);
    rows.push(1);
    assert!(lists::cards(&rows).is_empty());
    assert!(lists::cards(&[4, 0, 0, 0]).is_empty());
}

#[test]
fn list_sections_and_wrapped_states_expose_only_active_controls() {
    for kind in [
        "history_filter",
        "history_empty",
        "history_error",
        "sync_empty",
    ] {
        let model = json!({"kind":kind,"title":"Long\nheading","fields":["Line 1", "Line 2"],
            "actions":[["retry","Retry",false]]});
        let frame = layout(&model, &STILL);
        assert!(frame.targets.is_empty());
        assert_eq!(
            frame
                .ops
                .iter()
                .filter(|op| matches!(op, Op::Text(..)))
                .count(),
            5
        );
    }
    let pin = json!({"kind":"history_pinned","title":"Pinned 1","actions":[["toggle","",true]]});
    check_targets(&layout(&pin, &STILL), 360.);
    assert_eq!(layout(&pin, &STILL).hit(35., 16.), 1);
    let date = json!({"kind":"history_date","title":"Today"});
    assert_eq!(layout(&date, &STILL).hit(35., 16.), 0);
}

#[test]
fn sync_timeline_batches_two_hundred_entries_with_independent_commands() {
    let mut input = vec![0, 2, 1, 1, 1, -2, 1];
    for flags in 0..200 {
        input.extend([1 | (flags << 1), 301, 2, -1, 1]);
    }
    let nodes = lists::timeline(&input);
    let start = 4 + nodes[3] as usize;
    assert_eq!(nodes[start], 200);
    let mut cursor = start + 1;
    for flags in (0..200).rev() {
        assert_eq!(nodes[cursor], flags);
        let n = nodes[cursor + 1] as usize;
        let current_catchup = flags & 0b1100_0001 == 0b1100_0001;
        assert_eq!(nodes[cursor + 2], if current_catchup { 2 } else { 0 });
        assert_eq!(nodes[cursor + 3], i32::MAX);
        let tap = nodes[cursor + 4];
        assert_eq!(
            tap,
            if flags & 2 == 0 {
                2
            } else if flags & 4 == 0 {
                0
            } else {
                1
            }
        );
        cursor += 4 + n;
        let actions = nodes[cursor] as usize;
        assert_eq!(actions, if flags & 4 == 0 { 1 } else { 3 });
        cursor += actions + 1;
    }
    assert_eq!(nodes.len(), cursor);
    input.pop();
    assert!(lists::timeline(&input).is_empty());
}

#[test]
fn home_menu_current_color_and_closing_window_never_accept_taps() {
    let mut data = json!({
        "kind":"home_menu", "enabled":true,
        "actions":[["system","动态取色",true],["seed0","基线",false],["seed1","深紫色",true]],
        "fields":["","-12032000","-13023000"]
    });
    for width in [220., 248., 272.] {
        for scale in [0.9, 1., 1.3] {
            let mut m = STILL;
            m[0] = width;
            m[1] = scale;
            let f = layout(&data, &m);
            check_targets(&f, width);
            assert_eq!(f.targets.len(), 2);
            assert_eq!(f.hit(100., 25.), 1);
            assert_eq!(f.hit(100., 79.), 0);
            assert_eq!(f.hit(100., 132.), 3);
            assert!(
                f.ops
                    .iter()
                    .any(|op| matches!(op, Op::Box(_, _, c) if *c == -12032000_i32 as u32))
            );
        }
    }
    data["enabled"] = false.into();
    let closing = layout(&data, &STILL);
    assert!(closing.targets.is_empty());
    assert!(!closing.ops.is_empty());
}

#[test]
fn home_status_keeps_all_wrapped_lines_and_recovery_targets_within_the_card() {
    for (kind, commands) in [
        ("empty", vec!["add", "restore"]),
        ("home_error", vec!["retry", "restore", "diagnostics"]),
    ] {
        let actions = commands
            .iter()
            .map(|c| json!([c, c, true]))
            .collect::<Vec<_>>();
        for lines in [
            vec!["一行"],
            vec!["本地设备", "连接失败", "请重试", "中英文混排 hello 👍"],
        ] {
            let data = json!({"kind":kind, "title":"暂无设备", "actions":actions, "fields":lines});
            for width in [200., 320., 600.] {
                let mut m = STILL;
                m[0] = width;
                m[1] = 1.3;
                let f = layout(&data, &m);
                check_targets(&f, width);
                assert_eq!(f.targets.len(), commands.len());
                for line in &lines {
                    assert!(
                        f.ops
                            .iter()
                            .any(|op| matches!(op, Op::Text(text,_,_,_) if text == line))
                    );
                }
            }
        }
    }
}

#[test]
fn home_page_batches_every_peer_without_crossing_permission_boundaries() {
    let mut input = vec![2048, 1, 360, 1000, 0, 0, 1, 33, 18, 0, 0];
    input.extend(0..2048);
    let p = home::scene(&input);
    let mut at = 12;
    for _ in 0..4 {
        at += p[at] as usize + 1;
    }
    assert_eq!(p[at], 2048);
    at += 1;
    for flags in 0..2048 {
        let state: [i32; 10] = std::array::from_fn(|i| (flags >> i) & 1);
        let expected = views::device(&state);
        assert_eq!(&p[at..at + 4], &expected[..4]);
        assert_eq!(p[at + 4] == 140, flags & 1027 == 1);
        assert_eq!(p[at + 5], state[7]);
        assert_eq!(p[at + 6], state[9]);
        let n = p[at + 7] as usize;
        at += 8;
        let buttons = &p[at..at + n];
        assert_eq!(
            buttons.iter().map(|n| n / 2).collect::<Vec<_>>(),
            &expected[4..]
        );
        for &button in buttons {
            let allowed = match button / 2 {
                1 | 5 | 6 => flags & 1 == 0,
                7 => flags & 3 == 0,
                _ => true,
            };
            assert_eq!(button & 1 != 0, allowed);
        }
        at += n;
    }
    assert_eq!(at, p.len());
    input.pop();
    assert!(home::scene(&input).is_empty());
    assert!(home::scene(&input[..10]).is_empty());
}

#[test]
fn edit_rows_and_history_keep_actions_separate_across_reflows() {
    for kind in ["connection", "action", "actions"] {
        for w in [165., 300., 310., 440., 720.] {
            for count in 1..=5 {
                if kind == "action" && count != 1 {
                    continue;
                }
                let actions: Vec<_> = ["edit", "screen", "ping", "key", "cert"]
                    .iter()
                    .take(count)
                    .enumerate()
                    .map(|(i, k)| json!([k, "设备", i != 1]))
                    .collect();
                let data = json!({"kind":kind,"actions":actions,"fields":["A","B","C","D","E"]});
                let mut m = STILL;
                m[0] = w;
                let frame = layout(&data, &m);
                check_targets(&frame, w);
                assert_eq!(frame.targets.len(), count - usize::from(count > 1));
                assert!(frame.targets.iter().all(|(_, id)| *id != 2));
            }
        }
    }
}

fn check_targets(frame: &Frame<'_>, width: f32) {
    for (i, &(r, id)) in frame.targets.iter().enumerate() {
        assert!(r.2 >= 48. && r.3 >= 48.);
        assert!(
            r.0 >= 0.
                && r.1 >= 0.
                && r.0 + r.2 <= width + 0.001
                && r.1 + r.3 <= frame.height + 0.001
        );
        assert_eq!(frame.hit(r.0 + r.2 * 0.5, r.1 + r.3 * 0.5), id);
        for &(other, _) in &frame.targets[i + 1..] {
            assert!(
                r.0 + r.2 <= other.0
                    || other.0 + other.2 <= r.0
                    || r.1 + r.3 <= other.1
                    || other.1 + other.3 <= r.1
            );
        }
    }
    assert_eq!(frame.hit(0., frame.height), 0);
}

#[test]
fn narrow_tablet_and_retry_controls_keep_full_non_overlapping_touch_targets() {
    for scale in [0.9, 1., 1.3] {
        for width in [224., 268., 289., 290., 320., 331., 335., 375., 520., 780.] {
            let mut m = STILL;
            m[0] = width;
            m[1] = scale;
            let mut data = device();
            let frame = layout(&data, &m);
            assert_eq!(frame.targets.len(), 7);
            check_targets(&frame, width);
            data["actions"]
                .as_array_mut()
                .unwrap()
                .push(json!(["retry", "重试", true]));
            let frame = layout(&data, &m);
            assert_eq!(frame.targets.len(), 8);
            check_targets(&frame, width);
        }
    }
}

#[test]
fn selection_and_backup_directory_reset_do_not_share_taps() {
    let row = json!({"kind":"row","title":"保存目录","detail":"树目录","actions":[["main","",true],["reset","重置",true]]});
    let frame = layout(&row, &STILL);
    check_targets(&frame, 360.);
    assert_eq!(frame.hit(196., 25.), 1);
    assert_eq!(frame.hit(301., 24.), 2);
    assert_eq!(frame.hit(276., 24.), 0);

    let options = json!({"kind":"segments","selection":1,"actions":[["0","自动",true],["1","直连",true],["2","手动",false]]});
    for width in [166., 206., 237., 272., 360.] {
        let mut m = STILL;
        m[0] = width;
        let frame = layout(&options, &m);
        assert_eq!(frame.targets.len(), 2);
        check_targets(&frame, width);
        assert!(!frame.animate);
        m[2] = 15.;
        let moving = layout(&options, &m);
        assert!(moving.animate);
        assert_eq!(moving.targets.len(), 2);
    }
}

#[test]
fn device_context_menu_preserves_unavailable_rows_and_delete_at_end() {
    let commands = json!({"kind":"commands","actions":[["files","文件夹",false],["media","媒体",false],["ping","检查",true],["sync","同步",true],["live","实时同步",true],["edit","编辑",true],["delete","删除",true]]});
    let frame = layout(&commands, &STILL);
    check_targets(&frame, 360.);
    assert_eq!(frame.targets.len(), 5);
    assert_eq!(frame.hit(160., 95.), 0);
    assert_eq!(frame.hit(160., 152.), 0);
    assert_eq!(frame.hit(160., 203.), 3);
    assert_eq!(frame.hit(160., frame.height - 25.), 7);
}

#[test]
fn only_a_requested_dark_mode_action_changes_the_feedback_header_glyph() {
    let menu = json!({"kind":"header","title":"Home","actions":[["theme","",true]]});
    let mut normal = menu.clone();
    let mut alternate = menu.clone();
    normal["open"] = json!(false);
    alternate["open"] = json!(true);
    let original = layout(&menu, &STILL);
    let sun = layout(&normal, &STILL);
    let moon = layout(&alternate, &STILL);
    assert_eq!(original.ops.len(), sun.ops.len());
    assert_eq!(sun.ops.len(), moon.ops.len() + 8);
    for frame in [original, sun, moon] {
        check_targets(&frame, STILL[0]);
        assert_eq!(frame.hit(STILL[0] - 24., 24.), 1);
    }
}

#[test]
fn narrow_header_displays_title_and_commands_without_overflow() {
    let menu = json!({"kind":"header","title":"棱光互联","actions":[["more","",true],["theme","",true],["colors","",true]]});
    for width in [232., 270., 306., 320.] {
        let mut m = STILL;
        m[0] = width;
        let frame = layout(&menu, &m);
        check_targets(&frame, width);
        assert_eq!(frame.targets.len(), 3);
        assert!(
            frame
                .ops
                .iter()
                .any(|op| matches!(op,Op::Text(_, [_,_,w,_],_,_) if *w>=80.))
        );
    }
}

#[test]
fn busy_files_disabled_clipboard_still_available_and_collapsed_actions_absent() {
    let mut data = device();
    data["actions"][4][2] = json!(false);
    let frame = layout(&data, &STILL);
    assert_eq!(frame.hit(305., 188.), 0);
    assert_eq!(frame.hit(53., 188.), 7);
    data["open"] = json!(false);
    let closed = layout(&data, &STILL);
    assert_eq!(closed.hit(53., 188.), 0);
    assert_eq!(closed.targets.len(), 4);
    data["actions"] = json!([["open", "", true], ["more", "", true], ["text", "", false]]);
    let background = layout(&data, &STILL);
    assert_eq!(background.targets.len(), 2);
    assert_eq!(background.hit(320., 102.), 0);
}

#[test]
fn disclosure_progress_and_release_follow_motion_preferences() {
    let mut data = device();
    let end = layout(&data, &STILL);
    assert!(!end.animate);
    let mut m = STILL;
    m[2] = 0.;
    let start = layout(&data, &m);
    assert!(start.animate);
    m[2] = 60.;
    let between = layout(&data, &m);
    assert!(start.height < between.height && between.height < end.height);
    assert_eq!(between.targets.len(), 4);
    m[2] = 210.;
    assert!(!layout(&data, &m).animate);
    data["busy"] = json!(true);
    assert!(!layout(&data, &STILL).animate);
    m[7] = 0.4;
    assert!(layout(&data, &m).animate);
    m = STILL;
    m[4] = 2.;
    m[5] = 40.;
    assert!(layout(&data, &m).animate);
    m[5] = 260.;
    assert!(!layout(&data, &m).animate);
}

#[test]
fn menus_connection_settings_and_transfer_actions_respect_disabled_state() {
    for (kind, role) in [
        ("plus", "add"),
        ("empty", "add"),
        ("toggle", "main"),
        ("row", "main"),
        ("progress", "cancel"),
        ("tool", "back"),
    ] {
        for enabled in [false, true] {
            let data = json!({"kind":kind,"progress":0.4,"actions":[[role,"",enabled]]});
            let frame = layout(&data, &STILL);
            check_targets(&frame, 360.);
            assert_eq!(frame.targets.len(), usize::from(enabled));
            assert!(!frame.animate);
        }
    }
    let menu = json!({"kind":"header","actions":[["more","",true],["colors","",true],["history","",true],["settings","",true],["theme","",true]]});
    let header = layout(&menu, &STILL);
    check_targets(&header, 360.);
    assert_eq!(header.hit(336., 24.), 1);
    assert_eq!(header.hit(288., 24.), 4);
}

#[test]
fn partial_or_unknown_models_produce_no_accidental_action() {
    for data in [
        json!({}),
        json!({"kind":"tool"}),
        json!({"kind":"unknown","actions":[["main","",true]]}),
        json!({"kind":"row","actions":[["main"]]}),
        json!({"kind":"device","actions":[]}),
    ] {
        assert!(layout(&data, &STILL).targets.is_empty());
    }
}

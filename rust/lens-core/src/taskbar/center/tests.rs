use super::{draw::*, input::*, *};

fn fixture() -> Value {
    json!({
        "wifi":{"available":true,"on":true,"ssid":"🗼测试"},
        "bluetooth":{"available":true,"on":true},"airplane":{"available":true,"on":false},
        "audio":{"available":true,"volume":35,"output":"a","outputs":[{"id":"a","name":"Speaker"},{"id":"b","name":"Headphones"}]},
        "networks":[{"ssid":"test","secured":true,"known":false,"signal":85}],
        "brightness":{"level":65,"display":"a","displays":[{"id":"a","name":"A","internal":true},{"id":"b","name":"B","level":50},{"id":"c","name":"C","level":40}]},
        "accent":"#5b7bea"
    })
}
fn paint(c: &mut Center) {
    let item = || Accessory {
        name: Wide {
            data: std::ptr::null(),
            len: 0,
        },
        state: 3,
        percent: -1,
        receiver: 65,
        last: -1,
    };
    let power = Power {
        mouse: item(),
        keyboard: item(),
        checked: 200,
        loading: false,
    };
    lens_center_draw(c, &Panel::probe(), &power, 1000, c.height() as f32, true);
    for h in &c.ui.hits {
        let [x, y, w, height] = h.area;
        assert!(
            w > 0.
                && height > 0.
                && x >= 0.
                && y >= 0.
                && x + w <= 372.
                && y + height <= c.height() as f32
        );
    }
}
type Jobs = Vec<(String, Value)>;
fn event(c: &mut Center, msg: Input, x: f32, y: f32, code: i32) -> (Effects, Jobs, String) {
    extern "C" fn push(ctx: Ptr, key: Str, value: Str) -> bool {
        // SAFETY: the test keeps the job vector live until the call returns.
        unsafe { &mut *ctx.cast::<Jobs>() }.push((
            key.owned().unwrap(),
            serde_json::from_str(value.get().unwrap()).unwrap(),
        ));
        true
    }
    let mut jobs = Jobs::new();
    let mut result = Effects::default();
    let ssid = Sink::receive(|ssid| {
        let q = Queue {
            ctx: (&raw mut jobs).cast(),
            push,
            ssid,
        };
        result = lens_center_input(c, &q, msg, x, y, code, false, 1000);
        true
    })
    .unwrap();
    if result.redraw {
        paint(c)
    }
    (result, jobs, ssid)
}
fn click(c: &mut Center, x: f32, y: f32) -> (Effects, Jobs, String) {
    event(c, Input::Down, x, y, 0);
    event(c, Input::Up, x, y, 0)
}
fn center() -> Center {
    let mut c = Center::default();
    c.snapshot(fixture(), &mut Effects::default());
    lens_center_show(&mut c, true, true, false);
    paint(&mut c);
    c
}

#[test]
fn controls_route_input_and_keep_password_out_of_the_snapshot() {
    let mut c = center();
    assert_eq!(c.height(), 432);
    assert_eq!(click(&mut c, 60., 95.).1[0], ("wifi".into(), json!(false)));
    assert_eq!(click(&mut c, 233., 246.).1[0].1, 75);
    assert_eq!(event(&mut c, Input::Key, 0., 0., 39).1[0].1, 76);
    assert_eq!(click(&mut c, 36., 246.).1[0], ("mute".into(), json!(true)));
    assert_eq!(
        click(&mut c, 160., 95.).1[0],
        ("view".into(), json!("wifi"))
    );
    let (e, jobs, ssid) = click(&mut c, 308., 73.);
    assert!(e.password && jobs.is_empty() && ssid == "test");
    assert_eq!(click(&mut c, 100., 353.).0.settings, 1);
    click(&mut c, 32., 32.);
    click(&mut c, 90., 398.);
    assert!(c.ui.picker);
    assert_eq!(click(&mut c, 90., 359.).1[0], ("output".into(), json!("b")));
    click(&mut c, 100., 170.);
    assert!(c.page == Page::Power);
}
#[test]
fn bluetooth_results_are_discarded_after_navigation_and_cannot_retarget_clicks() {
    let mut c = center();
    click(&mut c, 337., 95.);
    let raw = |id: &str| json!({"devices":[{"name":"Device","id":id,"canPair":true}]}).to_string();
    lens_center_snapshot(&mut c, Str::new(&raw("old")), 1000, true);
    paint(&mut c);
    event(&mut c, Input::Down, 308., 73., 0);
    lens_center_snapshot(&mut c, Str::new(&raw("new")), 1000, true);
    paint(&mut c);
    assert!(event(&mut c, Input::Up, 308., 73., 0).1.is_empty());
    assert_eq!(click(&mut c, 308., 73.).1[0], ("pair".into(), json!("new")));
    event(&mut c, Input::Key, 0., 0., 27);
    assert!(!lens_center_snapshot(&mut c, Str::new(&raw("late")), 1000, true).redraw);
    assert!(c.devices.is_null());
}
#[test]
fn cable_change_cancels_captured_drag_and_never_redirects_to_builtin() {
    let mut c = center();
    click(&mut c, 230., 398.);
    click(&mut c, 60., 80.);
    let (e, jobs, _) = event(&mut c, Input::Down, 233., 231., 0);
    assert!(e.capture && c.link);
    assert_eq!(
        jobs.iter().map(|(_, v)| id(v)).collect::<Vec<_>>(),
        ["b", "c"]
    );
    assert!(event(&mut c, Input::Display, 0., 0., 0).0.release);
    assert!(event(&mut c, Input::Up, 250., 231., 0).1.is_empty());
    let mut late = fixture();
    late["brightnessTopology"] = json!(0);
    late["wifi"]["on"] = json!(false);
    c.snapshot(late, &mut Effects::default());
    assert_eq!(screens(&c.state).len(), 1);
    assert!(!c.link && !c.on("wifi") && c.pending.is_empty());
}
#[test]
fn reopening_reserves_height_without_stale_targets_and_motion_stops() {
    let mut c = center();
    lens_center_close(&mut c);
    lens_center_show(&mut c, false, true, true);
    paint(&mut c);
    assert_eq!(c.height(), 432);
    assert!(c.hit(200., 298.).is_none());
    assert!(event(&mut c, Input::Refresh, 0., 0., 0).0.place);
    assert_eq!(c.height(), 328);
    assert!(lens_center_step(&mut c, 0.01, false).moving);
    assert!(!lens_center_step(&mut c, 1., false).moving);
    assert_eq!(c.motion.opacity, 1.);
    assert!(lens_center_step(&mut c, 1., true).done);
}

#[test]
fn high_resolution_scroll_is_bound_to_one_monitor_and_rejected_levels_clear() {
    let mut c = center();
    assert!(event(&mut c, Input::Wheel, 210., 298., 60).1.is_empty());
    assert!(event(&mut c, Input::Wheel, 210., 350., 60).1.is_empty());
    let (_, jobs, _) = event(&mut c, Input::Wheel, 210., 350., 60);
    assert_eq!(
        jobs,
        [("brightness".to_owned(), json!({"id":"b","level":55}))]
    );
    assert_eq!(c.level("light:b"), 55);
    let mut rejected = fixture();
    rejected["brightness"]["failed"] = json!(["b"]);
    lens_center_snapshot(&mut c, Str::new(&rejected.to_string()), 1100, false);
    assert_eq!(c.level("light:b"), 50);
}

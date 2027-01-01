use super::*;

#[derive(Default)]
struct Probe {
    result: Cell<i32>,
    root: Vec<u16>,
    polls: Cell<u32>,
    changes: RefCell<Vec<bool>>,
    commands: RefCell<Vec<i32>>,
    messages: RefCell<Vec<String>>,
    close_on_command: Cell<*const c_void>,
}

// All callbacks run synchronously inside the test that owns this probe.
fn services(probe: &Probe) -> Services {
    extern "C" fn start(_: Context) -> bool {
        false
    }
    extern "C" fn poll(ctx: Context, data: *mut *const u16, len: *mut usize) -> i32 {
        let probe = unsafe { &*ctx.cast::<Probe>() };
        probe.polls.set(probe.polls.get() + 1);
        unsafe {
            *data = probe.root.as_ptr();
            *len = probe.root.len();
        }
        probe.result.get()
    }
    extern "C" fn log(_: Context, _: *const c_char) {}
    extern "C" fn paint_error(_: HDC, _: RECT, _: *const u16, _: usize, _: f32) {}
    extern "C" fn round(_: HWND, _: f32) {}
    extern "C" fn glass(_: Context, _: HWND, _: f32, _: bool, _: bool) {}
    extern "C" fn wake(_: Context) {}
    extern "C" fn ignore() {}
    extern "C" fn visibility(ctx: Context, show: bool) {
        let probe = unsafe { &*ctx.cast::<Probe>() };
        probe.changes.borrow_mut().push(show);
    }
    extern "C" fn parse(data: *const u16, len: usize) -> i32 {
        let input = unsafe { std::slice::from_raw_parts(data, len) };
        match String::from_utf16_lossy(input).as_str() {
            r#""v1|ready""# => 1,
            r#""v1|wallpaper|dropFiles""# => 9,
            r#""v1|clock|enabled|true""# => 11,
            _ => 0,
        }
    }
    extern "C" fn page(ctx: Context, code: i32) {
        let probe = unsafe { &*ctx.cast::<Probe>() };
        probe.commands.borrow_mut().push(code);
        if let Some(host) = unsafe { probe.close_on_command.get().cast::<Host>().as_ref() } {
            host.close();
        }
    }
    extern "C" fn application(ctx: Context, data: *const u16, len: usize) {
        let probe = unsafe { &*ctx.cast::<Probe>() };
        let input = unsafe { std::slice::from_raw_parts(data, len) };
        probe
            .messages
            .borrow_mut()
            .push(String::from_utf16_lossy(input));
    }
    Services {
        context: std::ptr::from_ref(probe).cast_mut().cast(),
        start,
        poll,
        log,
        paint_error,
        round,
        glass,
        selected: ignore,
        restack: ignore,
        wake,
        visibility,
        parse,
        page,
        application,
    }
}

fn make_host(api: &Services) -> Host<'_> {
    let work = RECT {
        right: 1920,
        bottom: 1040,
        ..Default::default()
    };
    Host::new(api, Geometry::open(bounds(work), 96, 75).0, Material::None)
}

fn fixture(check: impl FnOnce(&Host, &Probe, &Manager, HWND)) {
    crate::manager::tests::with_hidden_hwnd(|hwnd| {
        let probe = Probe::default();
        let api = services(&probe);
        let host = make_host(&api);
        host.hwnd.set(hwnd);
        let manager = Manager::new(PathBuf::new()).unwrap();
        host.manager.set(manager).ok().unwrap();
        let manager = host.active().unwrap();
        assert!(set_visible(manager, hwnd, true));
        check(&host, &probe, manager, hwnd);
        host.close();
    });
}

#[test]
fn integrity_is_mandatory_and_stale_timers_cannot_reopen_a_failed_host() {
    let probe = Probe {
        root: r"D:\synthetic\ui".encode_utf16().collect(),
        ..Default::default()
    };
    let api = services(&probe);
    let host = make_host(&api);
    assert_eq!(host.checked_assets(), None);
    probe.result.set(-1);
    assert!(host.checked_assets().unwrap().is_err());
    probe.result.set(1);
    assert_eq!(
        host.checked_assets(),
        Some(Ok(PathBuf::from(r"D:\synthetic\ui\assets")))
    );
    host.poll();
    assert_eq!(probe.polls.get(), 3);
    host.start(); // Synthetic resource task fails before timers are registered.
    assert!(host.failed());
    host.poll();
    assert!(!lens_manager_ready(&host));
    assert_eq!(probe.polls.get(), 3);
    assert!(probe.commands.borrow().is_empty());
    let empty = Probe::default();
    let api = services(&empty);
    empty.result.set(1);
    assert!(make_host(&api).checked_assets().unwrap().is_err());
}

#[test]
fn scale_contract_and_missing_material_are_safe_before_create() {
    for i in 48..78 {
        assert_eq!(lens_manager_scale(None, i), (50..=75).contains(&i));
    }
    unsafe {
        assert_eq!(Material::read(null(), 0), Material::None);
        assert_eq!(Material::read(null(), 1), Material::None);
        assert_eq!(Material::read(b"".as_ptr(), 0), Material::None);
        assert_eq!(
            Material::read(b"liquid-glass".as_ptr(), 12),
            Material::Liquid
        );
        assert_eq!(Material::read(b"acrylic".as_ptr(), 7), Material::Frosted);
    }
}

#[test]
fn game_resume_invalidates_once_and_minimize_still_pauses() {
    fixture(|host, probe, manager, _| {
        lens_manager_covered(host, true);
        lens_manager_covered(host, true);
        assert!(!manager.visible.get());
        assert!(probe.changes.borrow().is_empty());
        lens_manager_covered(host, false);
        host.visibility(false);
        host.visibility(true);
        host.visibility(true);
        host.visibility(false);
        assert_eq!(*probe.changes.borrow(), [true, false, true]);
        host.close();
        host.visibility(false);
        assert!(!manager.visible.get());
        assert!(!lens_manager_ready(host));
        assert_eq!(*probe.changes.borrow(), [true, false, true]);
    });
}

#[test]
fn browser_opcodes_and_spoofed_wparams_cannot_inject_native_commands() {
    fixture(|host, probe, manager, hwnd| unsafe {
        let dispatch = |msg| lens_manager_proc(host, hwnd, msg, 11, 0);
        for msg in (WM_APP + 23..=WM_APP + 28).chain([ACTION]) {
            dispatch(msg);
        }
        for key in [
            "v1|ready",
            "v1|wallpaper|dropFiles",
            "v1|clock|enabled|true",
        ] {
            manager.queue(hwnd, Action::Post(json!(key)));
            dispatch(ACTION);
        }
        let board = json!({"scope":"todo-board","notes":"X".repeat(10000)});
        manager.queue(hwnd, Action::Post(board.clone()));
        dispatch(ACTION);
        assert_eq!(*probe.commands.borrow(), [11]);
        assert_eq!(*probe.messages.borrow(), [board.to_string()]);
        assert!(manager.pending.borrow().is_empty());
    });
}

#[test]
fn nested_close_drops_late_actions_and_snapshots() {
    fixture(|host, probe, manager, hwnd| unsafe {
        probe.close_on_command.set(std::ptr::from_ref(host).cast());
        for _ in 0..2 {
            manager.queue(hwnd, Action::Post(json!("v1|clock|enabled|true")));
        }
        host.action();
        probe.close_on_command.set(null());
        assert!(!lens_manager_ready(host));
        assert!(manager.pending.borrow().is_empty());
        host.destroyed();
        assert!(host.hwnd.get().is_null());
        lens_manager_proc(host, hwnd, ACTION, 11, 0);
        let late: Vec<_> =
            r#"{"version":1,"type":"navigate","page":"link"}"#.encode_utf16().collect();
        lens_manager_post(host, late.as_ptr(), late.len());
        assert!(manager.pending.borrow().is_empty());
        assert_eq!(*probe.commands.borrow(), [11]);
    });
}

#[test]
fn outer_quit_ends_the_nested_loop_without_posting_another_quit() {
    std::thread::spawn(|| {
        let probe = Probe::default();
        let api = services(&probe);
        let host = make_host(&api);
        unsafe {
            PostQuitMessage(0);
            assert_eq!(host.pump(0), 0);
            assert!(host.ending.get() && host.closing.get());
            assert_eq!(
                PeekMessageW(&mut MSG::default(), null_mut(), WM_QUIT, WM_QUIT, PM_REMOVE),
                0
            );
        }
    })
    .join()
    .unwrap();
}

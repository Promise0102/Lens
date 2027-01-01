use super::*;
use image::{Frame, Source};
use std::{cell::RefCell, sync::atomic::Ordering};
use windows::Win32::{
    Foundation::{GetHandleInformation, INVALID_HANDLE_VALUE},
    System::{
        Memory::{CreateFileMappingW, PAGE_READWRITE},
        Threading::CreateEventW,
        WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOTE},
    },
};

fn args(list: &[&str]) -> Vec<Wide> {
    list.iter().map(|s| Wide::from_str(s)).collect()
}

#[test]
fn modes_inherited_handles_and_bounded_coordinates() {
    assert!(matches!(
        parse(&args(&["1", "2", "3", "4"])),
        Some(Mode::Worker([1, 2, 3, 4], false))
    ));
    assert!(matches!(
        parse(&args(&["--CONTEXT-menu-server", "10", "20", "30", "40"])),
        Some(Mode::Worker([10, 20, 30, 40], true))
    ));
    for bad in [
        "",
        "0",
        "-5",
        "5.5",
        " 9",
        "+9",
        "18446744073709551616",
        "18446744073709551615",
        "2",
    ] {
        assert!(parse(&args(&[bad, "2", "3", "4"])).is_none());
    }
    let Some(Mode::Menu(req)) = parse(&args(&[
        "--context-menu",
        "123",
        "-3021",
        "115",
        "资料 1",
        "资料2",
    ])) else {
        panic!()
    };
    assert_eq!(
        (req.owner, req.x, req.y, req.paths.len()),
        (123, -3021, 115, 2)
    );
    assert!(parse(&args(&["--context-menu", "1", "-2147483649", "0", "a"])).is_none());
    let mut paths = args(&["--context-menu", "1", "0", "0"]);
    paths.extend((0..256).map(|_| Wide::from_str("a")));
    assert!(parse(&paths).is_some());
    paths.push(Wide::from_str("b"));
    assert!(parse(&paths).is_none());
    assert!(matches!(
        parse(&args(&["--open", "ms-settings:"])),
        Some(Mode::Open(_))
    ));
    for probe in ["--probe-context-menu", "--probe-dock-context-menu"] {
        assert_eq!(
            parse(&args(&[probe, "mock"])).is_some(),
            cfg!(feature = "fixture")
        );
    }
}

#[test]
fn v4_mapping_and_malformed_requests() {
    let mut h = ipc::Header {
        magic: 0x4c554943,
        version: 4,
        side: 256,
        length: 3,
        ..Default::default()
    };
    let path = Wide::new(&[65, 0xd800, 67]);
    assert_eq!(h.icon(&path.0), Some(path.clone()));
    assert!(h.icon(&[65, 0, 67, 0]).is_none());
    assert!(h.icon(&[65, 66, 67, 1]).is_none());
    for length in [0, 1, 2, 32768, u32::MAX] {
        assert!(ipc::Header { length, ..h }.icon(&path.0).is_none());
    }
    for side in [0, 257, u32::MAX] {
        assert!(ipc::Header { side, ..h }.icon(&path.0).is_none());
    }
    h.operation = 1;
    h.owner = 123;
    h.count = 2;
    h.menu_length = 4;
    let data = [65, 0, 66, 0];
    assert_eq!(h.menu(&data).unwrap().paths, args(&["A", "B"]));
    for invalid in [[65, 0, 0, 0], [0, 65, 66, 0], [65, 0, 66, 1]] {
        assert!(h.menu(&invalid).is_none());
    }
    for count in [0, 1, 3, 257, u32::MAX] {
        assert!(ipc::Header { count, ..h }.menu(&data).is_none());
    }
    for invalid in [
        ipc::Header { version: 3, ..h },
        ipc::Header { magic: 0, ..h },
        ipc::Header { owner: 0, ..h },
        ipc::Header { operation: 3, ..h },
        ipc::Header {
            menu_length: 32768,
            ..h
        },
    ] {
        assert!(invalid.menu(&data).is_none());
    }
    h.operation = 2;
    h.actions = 1 << 5;
    assert!(h.menu(&data).is_none());
    h.count = 1;
    h.menu_length = 2;
    assert!(h.menu(&data).unwrap().dock.is_some());
}

#[test]
fn dock_action_masks_labels_and_atomic_cancellation() {
    let mut all = 0;
    let fallback = include_str!(
        "../../../Lumedesktop-1.1.7/native-rebuild/platform/windows/organizer/dock_shell_menu.h"
    );
    for &(id, zh, en) in menu::ACTIONS
        .iter()
        .chain(menu::MATERIAL)
        .chain(menu::SETTINGS)
    {
        assert!(fallback.contains(&format!("L\"{zh}\",L\"{en}\"")));
        let action = 1 << id;
        assert_eq!(all & action, 0);
        all |= action;
        let dock = menu::Dock::new(action, 0, false).unwrap();
        assert_eq!(dock.selection(0x8000 + id), id);
        for unknown in [0, 1, 0x7fff, 0x8000, 0x8001, 0x8013, u32::MAX] {
            assert_eq!(dock.selection(unknown), 0);
        }
    }
    assert_eq!(all, (1 << 19) - 4);
    for bit in 0..32 {
        assert_eq!(
            menu::Dock::new(1 << bit, 0, false).is_some(),
            (2..=18).contains(&bit)
        );
        assert_eq!(
            menu::Dock::new(all, bit, true).is_some(),
            matches!(bit, 0 | 11..=14)
        );
    }
    for old in [0, 1, 2, -1] {
        let phase = AtomicI32::new(old);
        assert_eq!(menu::claim(&phase), old == 0);
        assert!(!menu::claim(&phase));
        assert_eq!(phase.load(Ordering::SeqCst), if old == 0 { 1 } else { old });
    }
}

#[test]
fn read_only_resource_and_launch_path_rules() {
    let w = Wide::from_str;
    for p in [
        r"\\server\icon.ico",
        r"\\?\D:\icon.ico",
        r"D:relative.ico",
        "folder/file.ico",
        "",
    ] {
        assert!(!shell::local_resource(&w(p), |_| panic!(
            "non-local paths rejected before drive lookup"
        )));
    }
    assert!(shell::local_resource(&w("D:/image.ico"), |root| {
        assert_eq!(root, &w("D:\\"));
        DRIVE_FIXED
    }));
    assert!(!shell::local_resource(&w("D:/image.ico"), |_| DRIVE_REMOTE));
    assert_eq!(w("-2147483648").number(), Some(i32::MIN));
    for bad in ["12q", "-", "2147483648", "-2147483649", "12 "] {
        assert!(w(bad).number().is_none());
    }
    for p in [r"D:\测试 123\file.EXE", r"D:\测试 123\app.LnK"] {
        assert_eq!(
            shell::working_directory(&w(p), |_| Some(false)),
            Some(w(r"D:\测试 123"))
        );
        assert!(shell::working_directory(&w(p), |_| Some(true)).is_none());
        assert!(shell::working_directory(&w(p), |_| None).is_none());
    }
    for p in ["relative.exe", "ms-settings:", r"D:\foo\image.ico"] {
        assert!(shell::working_directory(&w(p), |_| panic!()).is_none());
    }
}

struct Mock {
    custom: bool,
    success: usize,
    calls: RefCell<Vec<String>>,
}
fn pixel() -> Frame {
    Frame {
        width: 1,
        height: 1,
        data: vec![8, 7, 6, 8],
    }
}
impl Mock {
    fn attempt(&self, op: String) -> Option<Frame> {
        let mut log = self.calls.borrow_mut();
        log.push(op);
        (log.len() == self.success).then(pixel)
    }
}
impl Source for Mock {
    fn settings(&self, p: &Wide) -> bool {
        p.matches("settings.exe")
    }
    fn shortcut(&self, _: &Wide) -> Option<shell::Shortcut> {
        Some(shell::Shortcut {
            target: Some(Wide::from_str("app.exe")),
            custom: self.custom.then(|| (Wide::from_str("lib.dll"), -42)),
        })
    }
    fn internet(&self, _: &Wide) -> Option<(Wide, i32)> {
        Some((Wide::from_str("game.ico"), 17))
    }
    fn resource(&self, p: &Wide, index: i32, local_only: bool) -> Option<Frame> {
        self.attempt(format!(
            "resource {} {index} {local_only}",
            String::from_utf16_lossy(p.units())
        ))
    }
    fn shell(&self, p: &Wide) -> Option<Frame> {
        self.attempt(format!("shell {}", String::from_utf16_lossy(p.units())))
    }
}

#[test]
fn custom_index_target_fallback_and_settings_do_not_drop_precedence() {
    let check = |filename, custom, expected: &[&str]| {
        for success in 0..=expected.len() {
            let mock = Mock {
                custom,
                success,
                calls: RefCell::new(Vec::new()),
            };
            assert_eq!(
                image::lookup(&mock, &Wide::from_str(filename)).is_some(),
                success != 0
            );
            let end = if success == 0 {
                expected.len()
            } else {
                success
            };
            assert_eq!(mock.calls.into_inner(), &expected[..end]);
        }
    };
    check(
        "link.LNK",
        true,
        &[
            "resource lib.dll -42 false",
            "shell link.LNK",
            "shell app.exe",
            "resource app.exe 0 false",
        ],
    );
    check(
        "link.lnk",
        false,
        &[
            "resource app.exe 0 false",
            "shell link.lnk",
            "shell app.exe",
            "resource app.exe 0 false",
        ],
    );
    check(
        "steam.URL",
        false,
        &[
            "resource game.ico 17 true",
            "shell steam.URL",
            "resource steam.URL 0 false",
        ],
    );
    check(
        "folder",
        false,
        &["shell folder", "resource folder 0 false"],
    );
    check(
        "settings.exe",
        false,
        &[
            "shell shell:AppsFolder\\windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel",
            "resource settings.exe 0 false",
            "shell settings.exe",
            "resource settings.exe 0 false",
        ],
    );
}

#[test]
fn rejects_transparent_out_of_bounds_and_invalid_premultiplication() {
    let mut f = pixel();
    assert!(f.valid());
    for i in 0..3 {
        let mut bad = pixel();
        bad.data[i] = 9;
        assert!(!bad.valid());
    }
    f.data.fill(0);
    assert!(!f.valid());
    f.data[3] = 47;
    assert!(f.valid());
    assert!(f.crop(64).is_none());
    f.width = 257;
    assert!(!f.valid());
    f.width = 0;
    assert!(!f.valid());
}

#[test]
fn memory_only_wic_preserves_transparency_and_scales_artwork_at_each_dpi() {
    let _sta = Apartment::init(false).unwrap();
    let mut frame = Frame {
        width: 128,
        height: 128,
        data: vec![0; 128 * 128 * 4],
    };
    for y in 40..88 {
        for x in 40..88 {
            let start = (y * 128 + x) * 4;
            frame.data[start..start + 4].copy_from_slice(&[0, 200, 0, 200]);
        }
    }
    for side in [64, 88, 132, 256] {
        let decoder = image::Decoder::new(side).unwrap();
        let result = decoder.normalize(&frame).unwrap();
        assert_eq!((result.width, result.height), (side, side));
        assert!(result.valid());
        assert_eq!(&result.data[..4], &[0, 0, 0, 0]);
        let line = &result.data[(side * side * 2) as usize..][..(side * 4) as usize];
        assert!(line.chunks_exact(4).filter(|p| p[3] >= 48).count() * 100 >= 90 * side as usize);
        let center = (side * 2) as usize;
        assert_eq!(&line[center..center + 4], &[0, 200, 0, 200]);
    }
    frame.data.fill(255);
    assert!(frame.crop(64).is_none());
}

#[test]
fn anonymous_maps_close_all_handles_on_quit_invalid_header_and_map_failure() {
    // No child process or Shell operation. Both request and quit are already
    // signaled when testing priority, so entering a decoder would fail the case.
    for (menus, quit, bad_map, expected) in [
        (false, true, false, 0),
        (true, true, false, 0),
        (false, false, false, 6),
        (true, true, true, 3),
    ] {
        unsafe {
            let mapping = CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                None,
                PAGE_READWRITE,
                0,
                if bad_map { 1024 } else { 393296 },
                None,
            )
            .unwrap();
            let event = |set| CreateEventW(None, true, set, None).unwrap();
            let handles = [mapping, event(true), event(false), event(quit)];
            assert_eq!(ipc::serve(handles.map(|h| h.0 as usize), menus), expected);
            for h in handles {
                assert!(GetHandleInformation(h, &mut 0).is_err());
            }
        }
    }
}

#[cfg(feature = "fixture")]
#[test]
fn disposable_faults_are_recognized_without_running_them() {
    use ipc::{Fault, fixture};
    for (s, f) in [
        (r"C:\blocked", Fault::Block),
        (r"C:\crash", Fault::Crash),
        (r"C:\malformed", Fault::Malformed),
    ] {
        assert_eq!(fixture(&Wide::from_str(s)), Some(f));
    }
    assert_eq!(fixture(&Wide::from_str(r"D:\test\blocked")), None);
}

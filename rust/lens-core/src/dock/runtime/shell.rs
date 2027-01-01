//! Dock file drops permit real local files only. Probe first, then ask the
//! Shell to recycle each distinct source. A failed recycle stays failed:
//! there is deliberately no delete operation in this interface.
use super::{HashSet, Text, View};
use std::ffi::c_void;

#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq)]
enum Call {
    OpenBin,
    Check,
    CheckShortcut,
    Recycle,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn GetFileAttributesW(path: *const u16) -> u32;
}
fn attributes(path: &str) -> (u32, u32) {
    let root = [u16::from(path.as_bytes()[0]), 58, 92, 0];
    // The local path validator has checked the drive letter and excluded
    // embedded NUL. Avoid even probing attributes on remote drives.
    let drive = unsafe { GetDriveTypeW(root.as_ptr()) };
    if !matches!(drive, 2 | 3) {
        return (drive, u32::MAX);
    }
    let file: Vec<_> = path.encode_utf16().chain([0]).collect();
    (drive, unsafe { GetFileAttributesW(file.as_ptr()) })
}
fn run(
    paths: &[String],
    check_only: bool,
    probe: impl Fn(&str) -> (u32, u32),
    mut call: impl FnMut(Call, &str) -> bool,
) -> bool {
    let mut seen = HashSet::new();
    if paths.is_empty() || (!check_only && !call(Call::OpenBin, "")) {
        return false;
    }
    let mut moved = false;
    for path in paths {
        if path.len() <= 3 || crate::link::local_path(path).as_deref() != Some(path.as_str()) {
            continue;
        }
        let (drive, attributes) = probe(path);
        const SYSTEM: u32 = 4;
        if !matches!(drive, 2 | 3) || attributes == u32::MAX || attributes & SYSTEM != 0 {
            continue;
        }
        let Some(key) = crate::organizer::path_key(path) else {
            continue;
        };
        if seen.contains(&key) {
            continue;
        }
        let check = if key.ends_with(".lnk") {
            Call::CheckShortcut
        } else {
            Call::Check
        };
        if !call(check, path) {
            continue;
        }
        if check_only {
            return true;
        }
        seen.insert(key);
        moved |= call(Call::Recycle, path);
    }
    moved
}
#[unsafe(no_mangle)]
extern "C" fn lens_dock_recycle_sources(
    paths: View<Text>,
    check_only: bool,
    ctx: *mut c_void,
    callback: extern "C" fn(*mut c_void, Call, Text) -> bool,
) -> bool {
    // Snapshot input before entering COM. Neither a nested drop nor a refresh
    // can invalidate the buffer currently being checked.
    let paths: Vec<_> = paths
        .slice()
        .iter()
        .filter_map(|s| std::str::from_utf8(s.slice()).ok().map(str::to_owned))
        .collect();
    run(&paths, check_only, attributes, |action, path| {
        callback(
            ctx,
            action,
            Text {
                data: path.as_ptr(),
                len: path.len(),
            },
        )
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use Call::*;
    #[test]
    fn invalid_dock_paths_are_rejected_before_probing_the_target() {
        for path in [
            r"C:\",
            r"\\server\share\folder",
            r"D:\bad.\x",
            r"D:\dir\..\file",
            r"D:\CON.txt",
            r"D:\*.lnk",
            r"D:\file:stream",
            r"D:/file",
            r"D:\nul",
            r"D:\a ",
            r"D:\x?",
        ] {
            assert!(
                !run(
                    &[path.into()],
                    true,
                    |_| panic!("unexpected probe"),
                    |_, _| panic!("unexpected shell")
                ),
                "{path}"
            );
        }
        for status in [(4, 0), (3, 4), (3, u32::MAX), (1, 0)] {
            assert!(!run(
                &[r"D:\file".into()],
                true,
                |_| status,
                |_, _| panic!("unexpected shell")
            ));
        }
    }
    #[test]
    fn bin_and_managed_shortcuts_are_never_recycled() {
        let mut events = Vec::new();
        let paths = [
            r"D:\bin.LNK",
            r"D:\Settings",
            r"D:\item.txt",
            r"d:\ITEM.txt",
            r"D:\keep.lnk",
        ]
        .map(String::from);
        assert!(run(
            &paths,
            false,
            |_| (3, 0),
            |op, path| {
                events.push((op, path.to_owned()));
                match op {
                    OpenBin => true,
                    Check => !path.ends_with("Settings"),
                    CheckShortcut => path.ends_with("keep.lnk"),
                    Recycle => path.ends_with("keep.lnk"),
                }
            }
        ));
        assert_eq!(
            events
                .iter()
                .filter(|(a, _)| *a == Recycle)
                .map(|(_, p)| p.as_str())
                .collect::<Vec<_>>(),
            vec![r"D:\item.txt", r"D:\keep.lnk"]
        );
        assert!(run(
            &paths[2..3],
            true,
            |_| (2, 0),
            |op, _| {
                assert_eq!(op, Check);
                true
            }
        ));
        assert!(!run(
            &paths,
            false,
            |_| panic!("missing bin"),
            |op, _| {
                assert_eq!(op, OpenBin);
                false
            }
        ));
    }
}

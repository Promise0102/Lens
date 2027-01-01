//! Windows desktop roots and single-level scan. COM shortcut reads and Shell
//! operations run on their original host threads. No shortcut target is opened.
mod text;
use super::{
    Kind, display,
    ffi::{Text, View, bytes},
    normalize,
};
use std::{
    collections::HashSet,
    ffi::{OsString, c_void},
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
};
pub(crate) fn path_key(path: &str) -> Option<String> {
    text::key(path, false)
}
type Wide = View<u16>;
type Roots = View<Wide>;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetFileAttributesW(path: *const u16) -> u32;
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_application(extension: Text) -> bool {
    matches!(
        extension.text(),
        Some(".exe" | ".com" | ".bat" | ".cmd" | ".msi" | ".appref-ms" | ".url")
    )
}
struct Row {
    sort: String,
    path: String,
    kind: Kind,
    application: bool,
}
struct Scan {
    seen: HashSet<String>,
    rows: Vec<Row>,
    remaining: usize,
    entry_size: usize,
    complete: bool,
}
impl Scan {
    fn add(&mut self, path: &Path, attributes: u32) -> bool {
        const HIDDEN: u32 = 2;
        const SYSTEM: u32 = 4;
        const DIRECTORY: u32 = 16;
        if attributes == u32::MAX {
            self.complete = false;
            return true;
        }
        if attributes & (HIDDEN | SYSTEM) != 0 {
            return true;
        }
        let Some(normalized) = path.to_str().and_then(normalize) else {
            return true;
        };
        let Some(key) = path_key(&normalized) else {
            self.complete = false;
            return true;
        };
        if !self.seen.insert(key) {
            return true;
        }
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .and_then(|s| text::key(&format!(".{s}"), false))
            .unwrap_or_default();
        let kind = if attributes & DIRECTORY != 0 {
            Kind::Folder
        } else if ext == ".lnk" {
            Kind::Shortcut
        } else {
            Kind::File
        };
        let name = display(&normalized, kind);
        // Mirror the host's quota including its native DesktopEntry and GUID.
        let cost = self
            .entry_size
            .saturating_add(normalized.len() + name.len() + 36);
        let Some(rest) = self.remaining.checked_sub(cost) else {
            self.complete = false;
            return false;
        };
        self.remaining = rest;
        let sort = text::key(name, true).unwrap_or_default();
        self.rows.push(Row {
            sort,
            path: normalized,
            kind,
            application: kind == Kind::File && lens_organizer_application(bytes(&ext)),
        });
        true
    }
}

// The organizer needs a complete snapshot, stable sort and deduplication.
// Dock reads the same direct children but preserves filesystem order and
// permits partial results. Neither consumer descends into a folder.
fn visit(root: &Path, stopped: impl Fn() -> bool, mut add: impl FnMut(&Path, u32) -> bool) -> bool {
    if matches!(root.try_exists(), Ok(false)) {
        return true;
    }
    let Ok(dir) = root.read_dir() else {
        return false;
    };
    for item in dir {
        if stopped() {
            return false;
        }
        let Ok(entry) = item else {
            return false;
        };
        let path = entry.path();
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        // Inspect the entry itself, never a remote shortcut's target.
        let attributes = unsafe { GetFileAttributesW(wide.as_ptr()) };
        if !add(&path, attributes) {
            return false;
        }
    }
    true
}
#[unsafe(no_mangle)]
extern "C" fn lens_dock_desktop_paths(
    roots: Roots,
    ctx: *mut c_void,
    emit: extern "C" fn(*mut c_void, Text) -> bool,
) {
    for root in roots.slice() {
        if root.slice().is_empty() {
            continue;
        }
        let path = PathBuf::from(OsString::from_wide(root.slice()));
        visit(
            &path,
            || false,
            |file, att| {
                if att != u32::MAX
                    && att & (2 | 4) == 0
                    && let Some(path) = file.to_str().and_then(normalize)
                {
                    return emit(ctx, bytes(&path));
                }
                true
            },
        );
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_scan_desktop(
    roots: Roots,
    budget: usize,
    entry_size: usize,
    ctx: *mut c_void,
    stopped: extern "C" fn(*mut c_void) -> bool,
    emit: extern "C" fn(*mut c_void, Text, Text, Kind, bool) -> bool,
) -> bool {
    let mut scan = Scan {
        seen: HashSet::new(),
        rows: Vec::new(),
        remaining: budget,
        entry_size,
        complete: true,
    };
    for root in roots.slice() {
        if stopped(ctx) {
            return false;
        }
        let path = PathBuf::from(OsString::from_wide(root.slice()));
        if !visit(
            &path,
            || stopped(ctx),
            |file, attributes| scan.add(file, attributes),
        ) {
            scan.complete = false;
        }
    }
    scan.rows.sort_by(|a, b| a.sort.cmp(&b.sort));
    for row in scan.rows {
        if stopped(ctx)
            || !emit(
                ctx,
                bytes(&row.path),
                bytes(display(&row.path, row.kind)),
                row.kind,
                row.application,
            )
        {
            return false;
        }
    }
    scan.complete
}

// Select only canonical direct children of the supplied desktop roots. No
// server paths, stream names, embedded NUL, trailing dots or spaces.
fn permitted(roots: Roots, paths: View<Text>) -> bool {
    !paths.slice().is_empty()
        && paths.slice().iter().all(|row| {
            let Some(path) = row.text() else {
                return false;
            };
            // Reuse the transfer path validator for reserved DOS devices and
            // wildcard, control and bidi characters. Reject even a successful
            // normalization if it changed the path the user actually chose.
            if crate::link::local_path(path).as_deref() != Some(path) {
                return false;
            }
            let Some(parent) = Path::new(path).parent() else {
                return false;
            };
            let parent: Vec<_> = parent.as_os_str().encode_wide().collect();
            roots
                .slice()
                .iter()
                .any(|root| text::equal(&parent, root.slice()))
        })
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_desktop_permits(roots: Roots, paths: View<Text>) -> bool {
    permitted(roots, paths)
}
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq)]
enum Shell {
    Begin,
    Queue,
    Perform,
    Probe,
    Removed,
}
fn recycle(count: usize, mut run: impl FnMut(Shell, usize) -> u32) {
    use Shell::*;
    if count == 0 || run(Begin, 0) == 0 {
        return;
    }
    let queued: Vec<_> = (0..count).filter(|&i| run(Queue, i) != 0).collect();
    if queued.is_empty() {
        return;
    }
    // The user can cancel halfway. Only an explicit file/path-not-found
    // result confirms a removal, never failure to read attributes alone.
    run(Perform, 0);
    for i in queued {
        if matches!(run(Probe, i), 2 | 3) {
            run(Removed, i);
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_desktop_recycle(
    roots: Roots,
    paths: View<Text>,
    ctx: *mut c_void,
    run: extern "C" fn(*mut c_void, Shell, usize) -> u32,
) {
    if permitted(roots, paths) {
        recycle(paths.slice().len(), |op, index| run(ctx, op, index));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn folder_and_shortcut_names_respect_hidden_items_and_budget() {
        let mut scan = Scan {
            seen: HashSet::new(),
            rows: Vec::new(),
            remaining: 4096,
            entry_size: 64,
            complete: true,
        };
        for (name, attr) in [
            (r"D:\桌面\猫.LNK", 0),
            (r"d:\桌面\猫.lnk", 0),
            (r"D:\桌面\Folder.exe", 16),
            (r"D:\桌面\app.EXE", 0),
            (r"D:\桌面\hidden", 2),
            (r"D:\桌面\system", 4),
        ] {
            assert!(scan.add(Path::new(name), attr));
        }
        assert_eq!(scan.rows.len(), 3);
        assert_eq!(scan.rows[0].kind, Kind::Shortcut);
        assert_eq!(scan.rows[1].kind, Kind::Folder);
        assert!(!scan.rows[1].application && scan.rows[2].application);
        assert!(scan.complete);
        scan.remaining = 4;
        assert!(!scan.add(Path::new(r"D:\桌面\too-long"), 0));
        assert!(!scan.complete);
    }
    #[test]
    fn reject_entire_batch_if_one_path_is_not_a_direct_child() {
        let base: Vec<_> = r"D:\桌面".encode_utf16().collect();
        let roots = [Wide::new(&base)];
        let roots = Roots::new(&roots);
        let ok = bytes(r"d:\桌面\😀.lnk");
        assert!(permitted(roots, View::new(&[ok])));
        assert!(!permitted(roots, View::new(&[])));
        for bad in [
            r"D:\桌面",
            r"D:\桌面\..\else",
            r"D:\桌面\sub\file",
            r"D:\桌面\bad ",
            r"D:\桌面\bad.",
            r"D:\桌面\bad:ads",
            r"D:\桌面\*.lnk",
            r"D:\桌面\un?nown",
            r"D:\桌面\cOn.ini",
            r"D:\桌面\LPT¹.lnk",
            r"D:\桌面\com3 .ini",
            r"D:\桌面\NUL",
            r"D:\桌面\aux",
            r"D:\桌面\CONOUT$",
            "D:\\桌面\\bad\u{202e}name",
            "D:\\桌面\\bad\u{7f}",
            r"D:\",
            r"D:\桌面\.",
            r"D:\桌面/file",
            r"\\host\桌面\file",
            r"D:\桌面2\file",
            "D:\\桌面\\nul\0name",
        ] {
            assert!(!permitted(roots, View::new(&[ok, bytes(bad)])), "{bad}");
        }
    }
    #[test]
    fn cancelled_shell_operation_reports_only_confirmed_absences() {
        use Shell::*;
        let mut removed = Vec::new();
        recycle(6, |op, i| match op {
            Begin => 1,
            Queue => u32::from(i != 2),
            Perform => 0,
            Probe => [0, 2, 2, 5, 3, 32][i],
            Removed => {
                removed.push(i);
                1
            }
        });
        assert_eq!(removed, vec![1, 4]);
        recycle(2, |op, _| {
            assert!(matches!(op, Begin | Queue));
            u32::from(op == Begin)
        });
        recycle(1, |op, _| {
            assert_eq!(op, Begin);
            0
        });
    }
}

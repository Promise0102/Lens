//! Ordering and artwork decisions. Windows keeps ownership of HWNDs, bitmaps,
//! shell lookups and cache notifications. No native path is opened here.
mod recycle;
#[cfg(windows)]
mod shell;
#[cfg(windows)]
mod windows;
use super::{HashMap, HashSet, Kind, Plan, Row, Text, View};
use std::sync::Mutex;

#[repr(C)]
pub struct Window {
    key: Text,
    handle: u64,
}

/// # Safety
/// The returned label aliases the input path, copied immediately by the host.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_dock_entry_name(path: Text) -> Text {
    let bytes = path.slice();
    let Ok(s) = std::str::from_utf8(bytes) else {
        return Text {
            data: std::ptr::null(),
            len: 0,
        };
    };
    let mut name = s
        .rsplit(['\\', '/'])
        .next()
        .filter(|v| !v.is_empty())
        .unwrap_or(s);
    if name.len() > 4 {
        let suffix = &name.as_bytes()[name.len() - 4..];
        if suffix.eq_ignore_ascii_case(b".lnk") || suffix.eq_ignore_ascii_case(b".url") {
            name = &name[..name.len() - 4];
        }
    }
    Text {
        data: name.as_ptr(),
        len: name.len(),
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_dock_members(
    count: usize,
    preview: bool,
    ctx: *mut std::ffi::c_void,
    accept: extern "C" fn(*mut std::ffi::c_void, usize) -> bool,
) -> Plan {
    // Stop normalizing paths as soon as the folder cover is full.
    (0..count)
        .filter(|&i| accept(ctx, i))
        .take(if preview { 4 } else { count })
        .map(|i| Row::at(Kind::Entry, i))
        .collect::<Vec<_>>()
        .into()
}

#[unsafe(no_mangle)]
extern "C" fn lens_dock_program_target(key: Text, location: bool) -> bool {
    location || key.slice().ends_with(b".exe")
}

#[unsafe(no_mangle)]
extern "C" fn lens_dock_recyclable(
    keys: View<Text>,
    manager: Text,
    bound: bool,
    ctx: *const std::ffi::c_void,
    can_recycle: extern "C" fn(*const std::ffi::c_void, usize) -> bool,
) -> Plan {
    let mut seen = HashSet::new();
    keys.slice()
        .iter()
        .enumerate()
        .filter_map(|(i, k)| {
            let key = k.slice();
            if bound && key == manager.slice() {
                return None;
            }
            (can_recycle(ctx, i) && seen.insert(key)).then(|| Row::at(Kind::Entry, i))
        })
        .collect::<Vec<_>>()
        .into()
}

#[derive(Default)]
struct History {
    apps: HashMap<Vec<u8>, u64>,
    windows: HashMap<u64, u64>,
    next_app: u64,
    next_window: u64,
}
impl History {
    // Keep the frontmost member first within each group, but preserve the order
    // in which executables were first seen, even if focus changes or they exit.
    fn running(&mut self, windows: &[Window]) -> Vec<Row> {
        let mut seen = HashMap::<&[u8], usize>::new();
        let mut groups: Vec<(u64, Vec<Row>)> = Vec::new();
        for (i, window) in windows.iter().enumerate() {
            let key = window.key.slice();
            let mut row = Row::at(Kind::Entry, i);
            if let Some(&group) = seen.get(key) {
                groups[group].1.push(row);
                continue;
            }
            let seq = if let Some(&seq) = self.apps.get(key) {
                seq
            } else {
                if self.apps.len() > 512 {
                    self.apps.clear();
                    self.next_app = 0;
                }
                self.next_app += 1;
                self.apps.insert(key.to_vec(), self.next_app);
                self.next_app
            };
            seen.insert(key, groups.len());
            row.active = true;
            groups.push((seq, vec![row]));
        }
        groups.sort_by_key(|group| group.0);
        groups.into_iter().flat_map(|group| group.1).collect()
    }
    // Thumbnails follow individual windows rather than executables. Record
    // *all* windows, even when a single application or the first 48 are shown.
    fn previews(&mut self, windows: &[Window], query: Option<&[u8]>) -> Vec<Row> {
        let mut still = HashMap::with_capacity(windows.len());
        let mut rows = Vec::new();
        for (i, window) in windows.iter().enumerate() {
            let seq = self
                .windows
                .get(&window.handle)
                .copied()
                .unwrap_or_else(|| {
                    self.next_window += 1;
                    self.next_window
                });
            still.insert(window.handle, seq);
            if rows.len() < 48 && query.is_none_or(|key| key == window.key.slice()) {
                rows.push((seq, Row::at(Kind::Entry, i)));
            }
        }
        self.windows = still;
        rows.sort_by_key(|row| row.0);
        rows.into_iter().map(|row| row.1).collect()
    }
}

/// # Safety
/// The windows and normalized keys must remain readable for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_dock_windows(
    windows: View<Window>,
    query: Text,
    group: bool,
    all: bool,
) -> Plan {
    static HISTORY: std::sync::LazyLock<Mutex<History>> = std::sync::LazyLock::new(Mutex::default);
    let mut history = HISTORY.lock().unwrap_or_else(|poison| poison.into_inner());
    if group {
        history.running(windows.slice())
    } else {
        history.previews(windows.slice(), (!all).then(|| query.slice()))
    }
    .into()
}

/// # Safety
/// The host supplies an immutable list of matching windows in Z order.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_dock_activate(windows: View<u64>, foreground: u64) -> u64 {
    cycle(windows.slice(), foreground)
}

fn cycle(list: &[u64], foreground: u64) -> u64 {
    match list.iter().position(|&window| window == foreground) {
        Some(index) => list[(index + 1) % list.len()],
        None => list.first().copied().unwrap_or_default(),
    }
}

/// # Safety
/// UTF-16 paths are borrowed only for this call. Preserve exact spelling and
/// cache priority (bar first, then collection covers, then launcher entries).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_dock_icons(paths: View<View<u16>>, limit: usize) -> Plan {
    let mut seen = HashSet::with_capacity(paths.len.min(limit));
    paths
        .slice()
        .iter()
        .enumerate()
        .filter(|(_, path)| seen.insert(path.slice()))
        .take(limit)
        .map(|(i, _)| Row::at(Kind::Entry, i))
        .collect::<Vec<_>>()
        .into()
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_icon_pixels(dpi: u32, bar: i32, launcher: i32) -> u32 {
    let scaled = |size: f32, scale: i32| {
        (size * dpi.max(96) as f32 / 96. * scale as f32 / 100.).ceil() as u32
    };
    scaled(58. * 1.5, bar).max(scaled(52., launcher)).min(256)
}

/// # Safety
/// The path is a borrowed, readable byte span. Return the native artwork slot
/// (1 requests a recycle-bin check), or -1 for the ordinary shell icon cache.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_dock_artwork(kind: i32, path: Text) -> i32 {
    match kind {
        0 => 0,
        7 => 2,
        9 => 3,
        2 if path.len > 0 => 1,
        3 | 6 if path.slice().starts_with(b"::") => 1,
        _ => -1,
    }
}

/// # Safety
/// Both spans are readable for the full call. Match complete names only, so
/// QQ cannot accidentally take QQMusic's cover. Store IDs use Family!App.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_dock_cover(stem: Text, app: Text) -> bool {
    let stem = stem.slice();
    if stem.is_empty() {
        return false;
    }
    let mut name = app
        .slice()
        .rsplit(|&c| c == b'\\' || c == b'/')
        .next()
        .unwrap_or_default();
    if name.len() > 4 && name[name.len() - 4..].eq_ignore_ascii_case(b".exe") {
        name = &name[..name.len() - 4];
    }
    if name.eq_ignore_ascii_case(stem) {
        return true;
    }
    let Some(bang) = name.iter().position(|&c| c == b'!') else {
        return false;
    };
    let family = name[..bang]
        .split(|&c| c == b'_')
        .next()
        .unwrap_or_default();
    family.eq_ignore_ascii_case(stem) || name[bang + 1..].eq_ignore_ascii_case(stem)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn span<T>(v: &[T]) -> View<T> {
        View {
            data: v.as_ptr(),
            len: v.len(),
        }
    }
    fn window(handle: u64, key: &'static [u8]) -> Window {
        Window {
            handle,
            key: span(key),
        }
    }
    fn indices(rows: Vec<Row>) -> Vec<usize> {
        rows.into_iter().map(|row| row.source).collect()
    }
    #[test]
    fn z_order_does_not_reorder_apps_or_gallery() {
        let mut history = History::default();
        let mut windows = [window(11, b"a"), window(22, b"b"), window(33, b"a")];
        let rows = history.running(&windows);
        assert!(rows[0].active && !rows[1].active && rows[2].active);
        assert_eq!(indices(rows), [0, 2, 1]);
        assert_eq!(indices(history.previews(&windows, Some(b"a"))), [0, 2]);
        windows.rotate_left(1);
        assert_eq!(indices(history.running(&windows)), [1, 2, 0]);
        assert_eq!(indices(history.previews(&windows, None)), [2, 0, 1]);
        history.previews(&windows[..2], None);
        assert_eq!(indices(history.previews(&windows, None)), [0, 1, 2]);
        let many = (1..=70).map(|n| window(n, b"a")).collect::<Vec<_>>();
        assert_eq!(history.previews(&many, None).len(), 48);
        assert_eq!(history.windows.len(), 70);
    }

    #[test]
    fn cover_skips_invalid_members_and_managed_process_cannot_be_recycled() {
        extern "C" fn accept(_: *mut std::ffi::c_void, i: usize) -> bool {
            i % 2 == 1
        }
        extern "C" fn safe(_: *const std::ffi::c_void, i: usize) -> bool {
            assert_ne!(i, 1);
            i != 3
        }
        let keys = [
            span(b"one"),
            span(b"manager"),
            span(b"one"),
            span(b"locked"),
            span(b"two"),
        ];
        let cover = lens_dock_members(99, true, std::ptr::null_mut(), accept);
        let recycle = lens_dock_recyclable(span(&keys), keys[1], true, std::ptr::null(), safe);
        // SAFETY: each plan is inspected before its allocation is released once.
        unsafe {
            for (plan, expected) in [(cover, vec![1, 3, 5, 7]), (recycle, vec![0, 4])] {
                let actual: Vec<_> = std::slice::from_raw_parts(plan.rows, plan.len)
                    .iter()
                    .map(|row| row.source)
                    .collect();
                super::super::lens_dock_release(plan);
                assert_eq!(actual, expected);
            }
            assert_eq!(
                lens_dock_entry_name(span("D:\\目录\\文件.Url".as_bytes())).slice(),
                "文件".as_bytes()
            );
            assert_eq!(lens_dock_entry_name(span(b"D:\\.lnk")).slice(), b".lnk");
        }
    }
    #[test]
    fn cycle_and_artwork_respect_exact_identity() {
        // SAFETY: all borrowed test inputs remain live until each call returns.
        unsafe {
            assert_eq!(lens_dock_activate(span(&[8, 3, 9]), 9), 8);
            assert_eq!(lens_dock_activate(span(&[8, 3, 9]), 8), 3);
            assert_eq!(lens_dock_activate(span(&[8, 3, 9]), 77), 8);
            assert!(lens_dock_cover(
                span(b"player"),
                span(br"C:\App\PLAYER.EXE")
            ));
            assert!(lens_dock_cover(
                span(b"Player"),
                span(b"StorePlayer_123!player")
            ));
            assert!(lens_dock_cover(
                span(b"StorePlayer"),
                span(b"StorePlayer_123!player")
            ));
            assert!(!lens_dock_cover(span(b"QQ"), span(b"QQMusic.exe")));
            assert_eq!(lens_dock_artwork(3, span(b"Explorer.exe")), -1);
            assert_eq!(lens_dock_artwork(6, span(b"::{bin}")), 1);
            assert_eq!(lens_dock_artwork(9, span(b"")), 3);
            let paths = [span(&[1u16]), span(&[1u16]), span(&[2u16]), span(&[3u16])];
            let plan = lens_dock_icons(span(&paths), 2);
            let rows = std::slice::from_raw_parts(plan.rows, plan.len);
            assert_eq!((rows[0].source, rows[1].source), (0, 2));
            super::super::lens_dock_release(plan);
        }
        assert_eq!(lens_dock_icon_pixels(96, 100, 100), 87);
        assert_eq!(lens_dock_icon_pixels(192, 95, 180), 188);
        assert_eq!(lens_dock_icon_pixels(384, 100, 100), 256);
    }
}

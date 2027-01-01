//! Dock composition and launchpad ordering. The host supplies normalized opaque
//! path/search keys, display labels, and owns all executable paths and HWNDs.
use std::collections::{HashMap, HashSet};

mod bar;
mod controls;
mod gestures;
mod interaction;
mod inventory;
mod launch;
mod layout;
mod lifecycle;
mod motion;
mod order;
mod paint;
mod pixels;
mod preferences;
mod runtime;
mod screen;
mod session;

pub(crate) use layout::{Rect, rect};
pub(crate) use motion::Spring;
pub(crate) use pixels::edit_matte;

const ABSENT: usize = usize::MAX;
const MAX_PINNED: usize = 32;
const MAX_ORDER: usize = 1000;
const PAGE: usize = 21;

// Keep the borrowed descriptors and output plan compatible with dock_ffi.h.
const _: () = {
    use std::mem::{offset_of, size_of};
    let word = size_of::<usize>();
    assert!(size_of::<Text>() == 2 * word && size_of::<App>() == 3 * word);
    assert!(size_of::<Candidate>() == 6 * word);
    assert!(size_of::<Options>() == 16 && offset_of!(Options, tray) == 12);
    assert!(size_of::<Row>() == 8 + 2 * word && offset_of!(Row, source) == 8);
    assert!(size_of::<Edit>() == 8 + word);
};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct View<T> {
    data: *const T,
    len: usize,
}

impl<T> View<T> {
    // Only FFI data is wrapped in this private representation. Its backing span
    // must outlive the call and cannot be mutated until the plan is returned.
    fn slice(&self) -> &[T] {
        if self.len == 0 {
            return &[];
        }
        // SAFETY: populated by the immutable, size-checked host views.
        unsafe { std::slice::from_raw_parts(self.data, self.len) }
    }
}

type Text = View<u8>;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct App {
    key: Text,
    thumbnails: bool,
}

#[repr(C)]
pub struct Options {
    position: i32,
    launcher: bool,
    start: bool,
    manager: bool,
    open: bool,
    running: bool,
    preview: bool,
    animation: bool,
    center: bool,
    tray: bool,
}

#[repr(i32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Kind {
    Launchpad = 0,
    Manager = 1,
    Pinned = 2,
    Running = 3,
    Separator = 4,
    Collection = 5,
    Center = 7,
    Start = 8,
    Tray = 9,
    // Additional instructions, not standalone Dock icons.
    Animate = 10,
    Entry = 11,
}

#[repr(C)]
#[derive(Debug)]
pub struct Row {
    kind: Kind,
    active: bool,
    source: usize,
    program: usize,
}

impl Row {
    fn at(kind: Kind, source: usize) -> Self {
        Self {
            kind,
            active: false,
            source,
            program: ABSENT,
        }
    }
}

#[repr(C)]
pub struct Plan {
    rows: *mut Row,
    len: usize,
}

impl From<Vec<Row>> for Plan {
    fn from(rows: Vec<Row>) -> Self {
        let len = rows.len();
        Self {
            rows: Box::into_raw(rows.into_boxed_slice()).cast(),
            len,
        }
    }
}

/// # Safety
/// Pass a plan returned by this module exactly once, without changing its fields.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_dock_release(plan: Plan) {
    let slice = std::ptr::slice_from_raw_parts_mut(plan.rows, plan.len);
    // SAFETY: the host owns the original boxed slice until this call.
    drop(unsafe { Box::from_raw(slice) });
}

fn separator(c: u8) -> bool {
    c == b'\\' || c == b'/'
}

// Match a launcher's UI only in a strictly deeper installation subdirectory.
// A shared drive, Windows directory or first-level folder is never enough.
fn child_program(target: &[u8], exe: &[u8]) -> bool {
    let Some(end) = target.iter().rposition(|&c| separator(c)) else {
        return false;
    };
    let folder = &target[..end];
    let Some(rest) = exe.strip_prefix(folder) else {
        return false;
    };
    if rest.len() < 2 || !separator(rest[0]) || !rest[1..].iter().copied().any(separator) {
        return false;
    }
    let mut parts = folder.split(|&c| separator(c));
    let top = parts.nth(1);
    top != Some(b"windows") && parts.next().is_some()
}

fn divider(rows: &mut Vec<Row>) {
    if !rows.is_empty() {
        rows.push(Row::at(Kind::Separator, ABSENT));
    }
}

fn animation(rows: &mut Vec<Row>, i: usize) {
    rows.push(Row::at(Kind::Animate, i));
}

fn compose(
    options: &Options,
    pinned: &[Text],
    apps: &[App],
    manager: &[u8],
    groups: &[View<Text>],
) -> Vec<Row> {
    let mut rows = Vec::with_capacity(pinned.len() + apps.len() + groups.len() + 8);
    let mut open: Vec<_> = apps.iter().map(|a| (a.key.slice(), a.thumbnails)).collect();
    let mut first = HashMap::new();
    for (i, (key, _)) in open.iter().enumerate() {
        first.entry(*key).or_insert(i);
    }
    // Resident widgets are excluded by window enumeration. The open manager
    // may still participate in running previews even when its pin is hidden.
    if options.open && !manager.is_empty() && !first.contains_key(manager) {
        first.insert(manager, open.len());
        open.push((manager, false));
    }
    if options.launcher {
        rows.push(Row::at(Kind::Launchpad, ABSENT));
    }
    if options.start {
        rows.push(Row::at(Kind::Start, ABSENT));
    }
    for (g, targets) in groups.iter().enumerate() {
        rows.push(Row::at(Kind::Collection, g));
        if options.animation {
            for (i, (key, _)) in open.iter().enumerate() {
                if targets
                    .slice()
                    .iter()
                    .any(|t| t.slice() == *key || child_program(t.slice(), key))
                {
                    animation(&mut rows, i);
                }
            }
        }
    }
    // Reserve every exact match before any fallback can claim its program.
    let mut claimed: HashSet<_> = pinned
        .iter()
        .map(View::slice)
        .filter(|k| !k.is_empty() && first.contains_key(k))
        .collect();
    let slot = (options.position.max(0) as usize).min(pinned.len());
    for i in 0..=pinned.len() {
        if i == slot && options.manager {
            rows.push(Row::at(Kind::Manager, i));
            if options.animation {
                if let Some(&index) = first.get(manager) {
                    animation(&mut rows, index);
                }
            }
        }
        let Some(pin) = pinned.get(i) else { break };
        let target = pin.slice();
        let mut row = Row::at(Kind::Pinned, i);
        row.active = !target.is_empty() && first.contains_key(target);
        if !row.active {
            if let Some((j, (key, _))) = open.iter().enumerate().find(|(_, (key, _))| {
                !key.is_empty() && !claimed.contains(key) && child_program(target, key)
            }) {
                claimed.insert(*key);
                row.active = true;
                row.program = j;
            }
        }
        let source = if row.program != ABSENT {
            Some(row.program)
        } else {
            first.get(target).copied()
        };
        rows.push(row);
        if options.animation {
            if let Some(index) = source {
                animation(&mut rows, index);
            }
        }
    }
    if options.running {
        let mut new_section = true;
        for (i, (key, thumbnails)) in open.iter().enumerate() {
            if key.is_empty() || *thumbnails || first.get(key) != Some(&i) {
                continue;
            }
            if new_section {
                divider(&mut rows);
                new_section = false;
            }
            let mut item = Row::at(Kind::Running, i);
            item.active = options.preview;
            rows.push(item);
            if options.animation {
                animation(&mut rows, i);
            }
        }
    }
    if options.tray || options.center {
        divider(&mut rows);
    }
    if options.tray {
        rows.push(Row::at(Kind::Tray, ABSENT));
    }
    if options.center {
        rows.push(Row::at(Kind::Center, ABSENT));
    }
    rows
}

/// # Safety
/// All nonempty views, including nested text and group slices, must point to
/// immutable, initialized arrays for this call. Release the result once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_dock_compose(
    options: &Options,
    pins: View<Text>,
    apps: View<App>,
    manager: Text,
    groups: View<View<Text>>,
) -> Plan {
    compose(
        options,
        pins.slice(),
        apps.slice(),
        manager.slice(),
        groups.slice(),
    )
    .into()
}

#[repr(C)]
pub struct Candidate {
    key: Text,
    search: Text,
    name: Text,
}

/// # Safety
/// Same borrowed-view and release contract as lens_dock_compose. Candidates
/// are contiguous desktop, user-added, then collection entries.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_dock_launchpad(
    candidates: View<Candidate>,
    desktop: usize,
    flat: usize,
    hidden: View<Text>,
    removed: View<Text>,
    order: View<Text>,
) -> Plan {
    let entries = candidates.slice();
    let hidden: HashSet<_> = hidden.slice().iter().map(View::slice).collect();
    let removed: HashSet<_> = removed.slice().iter().map(View::slice).collect();
    let mut rank = HashMap::new();
    for (i, key) in order.slice().iter().map(View::slice).enumerate() {
        if !key.is_empty() {
            rank.entry(key).or_insert(i);
        }
    }
    let mut seen = HashMap::<&[u8], usize>::new();
    let mut rows = Vec::<Row>::new();
    for (index, entry) in entries.iter().enumerate() {
        let key = entry.key.slice();
        if index < flat {
            if key.is_empty() || hidden.contains(key) || index < desktop && removed.contains(key) {
                continue;
            }
            if let Some(&existing) = seen.get(key) {
                // Preserve the desktop spelling, while allowing an added copy to be removed.
                rows[existing].active |= index >= desktop;
                continue;
            }
            seen.insert(key, rows.len());
        }
        let mut item = Row::at(Kind::Entry, index);
        item.active = index >= desktop;
        rows.push(item);
    }
    rows.sort_by_key(|row| {
        let e = &entries[row.source];
        (
            rank.get(e.key.slice()).copied().unwrap_or(ABSENT),
            e.search.slice(),
            e.name.slice(),
        )
    });
    rows.into()
}

/// # Safety
/// Query and names must be readable folded byte strings. Only ASCII space,
/// tab and line endings are separators in this search.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_dock_filter(query: Text, names: View<Text>) -> Plan {
    let terms: Vec<_> = query
        .slice()
        .split(|c| matches!(c, 9 | 10 | 13 | 32))
        .filter(|t| !t.is_empty())
        .collect();
    names
        .slice()
        .iter()
        .enumerate()
        .filter_map(|(i, name)| {
            terms
                .iter()
                .all(|term| name.slice().windows(term.len()).any(|w| w == *term))
                .then(|| Row::at(Kind::Entry, i))
        })
        .collect::<Vec<_>>()
        .into()
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_moved(count: usize, from: usize, to: usize) -> Plan {
    let mut rows: Vec<_> = (0..count.min(MAX_ORDER))
        .map(|i| Row::at(Kind::Entry, i))
        .collect();
    if from < count {
        if from < rows.len() {
            rows.remove(from);
        }
        let dest = to.min(count - 1);
        if dest < MAX_ORDER {
            rows.insert(dest, Row::at(Kind::Entry, from));
        }
        if rows.len() < MAX_ORDER && count > MAX_ORDER {
            rows.push(Row::at(Kind::Entry, MAX_ORDER));
        }
        rows.truncate(MAX_ORDER);
    }
    rows.into()
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_pages(count: usize) -> i32 {
    count.div_ceil(PAGE).clamp(1, i32::MAX as usize) as i32
}

#[repr(C)]
pub struct Page {
    start: usize,
    end: usize,
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_page(count: usize, page: i32) -> Page {
    let start = ((page.clamp(0, lens_dock_pages(count) - 1) as usize) * PAGE).min(count);
    Page {
        start,
        end: start.saturating_add(PAGE).min(count),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_shortcut(code: u32) -> bool {
    if code == 0 {
        return true;
    }
    let key = code & 255;
    let mods = code >> 8;
    if mods > 15
        || mods & 11 == 0
        || !matches!(key,
        8|9|13|19|20|32..=40|44..=46|48..=57|65..=90|96..=122|124..=135|144|145|186..=192|219..=222|226)
    {
        return false;
    }
    !((key == 9 && mods & 9 != 0)
        || (key == 46 && mods & 3 == 3)
        || (key == 115 && mods & 1 != 0)
        || (matches!(key, 68 | 69 | 76 | 82) && mods & 8 != 0))
}

#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Append,
    PinAt,
    Move,
    Unpin,
}

#[repr(i32)]
#[derive(Debug, PartialEq, Eq)]
enum Change {
    Invalid,
    Unchanged,
    Changed,
    Limit,
}

#[repr(C)]
pub struct Edit {
    change: Change,
    position: i32,
    slot: usize,
}

/// A missing pin has index count. Distinguish plain append from dragging
/// to a slot so the manager moves only when its boundary is crossed.
#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_edit(
    action: Action,
    count: usize,
    position: i32,
    from: usize,
    to: usize,
) -> Edit {
    let mut edit = Edit {
        change: Change::Invalid,
        position,
        slot: to,
    };
    let at = position.max(0) as usize;
    match action {
        Action::Append if from < count => edit.change = Change::Unchanged,
        Action::Append | Action::PinAt if from >= count => {
            if count >= MAX_PINNED {
                edit.change = Change::Limit;
                return edit;
            }
            edit.slot = if action == Action::Append {
                count
            } else {
                to.min(count)
            };
            if action == Action::PinAt && edit.slot <= at {
                edit.position = position.saturating_add(1);
            }
            edit.change = Change::Changed;
        }
        Action::PinAt | Action::Move if from < count && (action == Action::PinAt || to < count) => {
            let dest = to.min(count - 1);
            edit.slot = dest;
            if from == dest {
                edit.change = Change::Unchanged;
                return edit;
            }
            if from < at && dest >= at {
                edit.position -= 1;
            }
            if from >= at && dest < at {
                edit.position = position.saturating_add(1);
            }
            edit.position = edit.position.min(count as i32);
            edit.change = Change::Changed;
        }
        Action::Unpin if from < count => {
            if from < position as usize {
                edit.position = position.saturating_sub(1);
            }
            edit.position = edit.position.min((count - 1) as i32);
            edit.change = Change::Changed;
        }
        Action::Unpin => edit.change = Change::Unchanged,
        _ => {}
    }
    edit
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(s: &'static str) -> Text {
        Text {
            data: s.as_ptr(),
            len: s.len(),
        }
    }
    fn app(path: &'static str, thumbnails: bool) -> App {
        App {
            key: key(path),
            thumbnails,
        }
    }
    fn options() -> Options {
        Options {
            position: 0,
            launcher: false,
            start: false,
            manager: false,
            open: false,
            running: false,
            preview: false,
            animation: true,
            center: true,
            tray: true,
        }
    }

    #[test]
    fn pinned_only_keeps_windows_and_user_order() {
        let pins = [
            key("network"),
            key(r"c:\apps\player\start.exe"),
            key("recycle"),
        ];
        let open = [
            app(r"c:\apps\player\bin\play.exe", false),
            app("other", false),
        ];
        let plan = compose(&options(), &pins, &open, b"lens", &[]);
        assert_eq!(
            plan.iter().map(|r| r.kind).collect::<Vec<_>>(),
            [
                Kind::Pinned,
                Kind::Pinned,
                Kind::Animate,
                Kind::Pinned,
                Kind::Separator,
                Kind::Tray,
                Kind::Center
            ]
        );
        assert!(plan[1].active);
        assert_eq!(plan[1].program, 0);
        assert_eq!(plan[3].source, 2);
    }

    #[test]
    fn exact_pin_claim_precedes_subfolder_fallback() {
        let pins = [
            key(r"c:\apps\player\start.exe"),
            key(r"c:\apps\player\bin\play.exe"),
        ];
        let open = [app(r"c:\apps\player\bin\play.exe", false)];
        let plan = compose(&options(), &pins, &open, b"", &[]);
        assert!(!plan[0].active);
        assert!(plan[1].active);
        assert_eq!(plan[1].program, ABSENT);
        assert!(!child_program(
            br"c:\windows\system32\a.exe",
            br"c:\windows\system32\bin\b.exe"
        ));
        assert!(!child_program(br"c:\apps\a.exe", br"c:\apps\bin\b.exe"));
    }

    #[test]
    fn running_preview_suppresses_duplicate_and_thumbnail_apps() {
        let mut o = options();
        o.running = true;
        o.open = true;
        o.preview = true;
        let apps = [
            app("thumbnails", true),
            app("thumbnails", false),
            app("app", false),
            app("app", false),
        ];
        let plan = compose(&o, &[], &apps, b"manager", &[]);
        assert_eq!(plan[0].kind, Kind::Running);
        assert!(plan[0].active);
        assert_eq!(plan[0].source, 2);
        assert_eq!(plan[2].source, 4);
        assert_eq!(plan.iter().filter(|r| r.kind == Kind::Running).count(), 2);
    }

    #[test]
    fn drag_and_page_boundaries() {
        assert_eq!(lens_dock_edit(Action::PinAt, 3, 1, 3, 1).position, 2);
        assert_eq!(lens_dock_edit(Action::Move, 4, 2, 0, 2).position, 1);
        assert_eq!(
            lens_dock_edit(Action::Append, 32, 0, 32, 0).change,
            Change::Limit
        );
        assert_eq!(
            lens_dock_edit(Action::Unpin, 3, 1, 3, 0).change,
            Change::Unchanged
        );
        assert_eq!(lens_dock_pages(0), 1);
        assert_eq!(lens_dock_page(22, 99).start, 21);
        assert_eq!(lens_dock_page(21, -1).end, 21);
        for (from, to, first, last) in [(2, 1500, 0, 1000), (1200, 0, 1200, 998), (0, 0, 0, 999)] {
            let plan = lens_dock_moved(1501, from, to);
            // SAFETY: this single owner reads and immediately releases the original plan.
            unsafe {
                let rows = std::slice::from_raw_parts(plan.rows, plan.len);
                assert_eq!(rows.len(), MAX_ORDER);
                assert_eq!((rows[0].source, rows[999].source), (first, last));
                lens_dock_release(plan);
            }
        }
    }
}

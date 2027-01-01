//! The host supplies hit tests and shell responses. No HWND or filesystem
//! access is needed to plan selections, drag commits, or viewport prefetch.
use super::{
    ffi::{Text, View},
    view::Cell,
};
use crate::dock::Rect;
use std::{
    collections::{HashMap, HashSet},
    ffi::c_void,
};

type Indices = extern "C" fn(*mut c_void, View<usize>);
type Path = extern "C" fn(*const c_void, usize) -> Text;

// Each path descriptor borrows the source collection until the plan is emitted.
struct PathKey(Text);
impl PartialEq for PathKey {
    fn eq(&self, other: &Self) -> bool {
        self.0.slice() == other.0.slice()
    }
}
impl Eq for PathKey {}
impl std::hash::Hash for PathKey {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.0.slice().hash(state);
    }
}
fn visible_indices(
    cells: &[Cell],
    v: Rect,
    count: usize,
    path: impl Fn(usize) -> Text,
) -> Vec<usize> {
    const PREFETCH: usize = 256;
    const MAX: usize = 52 * 32;
    let mut indices = Vec::with_capacity(PREFETCH.min(count));
    let mut seen = HashSet::new();
    let mut append = |i: usize, out: &mut Vec<usize>| {
        let index = cells[i].index;
        if out.len() < MAX && index < count && seen.insert(PathKey(path(index))) {
            out.push(index);
        }
    };
    let mut first = None;
    let mut last = 0;
    let mut nearest = None;
    let mut closest = 0.;
    for (i, cell) in cells.iter().enumerate() {
        if cell.index >= count {
            continue;
        }
        let b = cell.bounds;
        let distance = if b.y + b.h < v.y {
            v.y - b.y - b.h
        } else {
            (b.y - v.y - v.h).max(0.)
        };
        if nearest.is_none() || distance < closest {
            nearest = Some(i);
            closest = distance;
        }
        if b.y + b.h <= v.y || b.y >= v.y + v.h {
            continue;
        }
        first.get_or_insert(i);
        last = i;
        append(i, &mut indices);
    }
    let mut before = match (first, nearest) {
        (Some(i), _) => i,
        (None, Some(i)) => {
            last = i;
            append(i, &mut indices);
            i
        }
        _ => return indices,
    };
    let mut after = last + 1;
    while indices.len() < PREFETCH && (before > 0 || after < cells.len()) {
        if after < cells.len() {
            append(after, &mut indices);
            after += 1;
        }
        if before > 0 {
            before -= 1;
            append(before, &mut indices);
        }
    }
    indices
}

#[unsafe(no_mangle)]
extern "C" fn lens_organizer_viewport(
    cells: View<Cell>,
    v: Rect,
    count: usize,
    source: *const c_void,
    path: Path,
    ctx: *mut c_void,
    emit: Indices,
) {
    let out = visible_indices(cells.slice(), v, count, |i| path(source, i));
    emit(ctx, View::new(&out));
}

#[unsafe(no_mangle)]
extern "C" fn lens_organizer_tab_scroll(
    current: f32,
    max: f32,
    tabs: View<Rect>,
    active: usize,
    strip: Rect,
) -> f32 {
    let mut scroll = current;
    if let Some(r) = tabs.slice().get(active) {
        if r.x < strip.x {
            scroll -= strip.x - r.x;
        } else if r.x + r.w > strip.x + strip.w {
            scroll += r.x + r.w - strip.x - strip.w;
        }
    }
    scroll.clamp(0., max.max(0.))
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_cycle(count: usize, active: usize, back: bool) -> usize {
    if count < 2 || active >= count {
        return usize::MAX;
    }
    if back {
        if active == 0 { count - 1 } else { active - 1 }
    } else {
        (active + 1) % count
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_drop_delay(
    collapsed: bool,
    target: Text,
    content: Text,
    pending: bool,
    previous: Text,
) -> u32 {
    if !collapsed && target.slice() == content.slice() {
        0
    } else if pending && previous.slice() == target.slice() {
        u32::MAX
    } else {
        450
    }
}

#[repr(i32)]
#[derive(Debug, PartialEq)]
enum TabDrop {
    None,
    Merge,
    Move,
    Detach,
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_tab_drop(target: bool, slot: bool, inside: bool) -> TabDrop {
    if target {
        TabDrop::Merge
    } else if slot {
        TabDrop::Move
    } else if !inside {
        TabDrop::Detach
    } else {
        TabDrop::None
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_exported(
    removed: bool,
    source: Text,
    destination: Text,
    stopped: bool,
) -> bool {
    removed && !stopped && source.slice() != destination.slice()
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_drag_items(
    ids: View<Text>,
    dragged: View<Text>,
    ctx: *mut c_void,
    emit: Indices,
) {
    let positions: HashMap<_, _> = ids
        .slice()
        .iter()
        .enumerate()
        .map(|(i, id)| (id.slice(), i))
        .collect();
    let out: Vec<_> = dragged
        .slice()
        .iter()
        .filter_map(|id| positions.get(id.slice()).copied())
        .collect();
    emit(ctx, View::new(&out));
}

#[unsafe(no_mangle)]
extern "C" fn lens_organizer_commit_order(
    inside: bool,
    order: View<usize>,
    ids: View<Text>,
    original: View<Text>,
) -> bool {
    let order = order.slice();
    let ids = ids.slice();
    let original = original.slice();
    if !inside || order.is_empty() || order.len() != ids.len() {
        return false;
    }
    let mut seen = vec![false; ids.len()];
    let mut changed = original.len() != order.len();
    for (i, &p) in order.iter().enumerate() {
        if p >= ids.len() || std::mem::replace(&mut seen[p], true) {
            return false;
        }
        changed |= original.get(i).is_none_or(|s| s.slice() != ids[p].slice());
    }
    changed
}

#[repr(C)]
#[derive(Default)]
struct Keyboard {
    selected: usize,
    count: usize,
    key: u32,
    ctrl: bool,
    shift: bool,
    alt: bool,
    drag: bool,
    pressed: bool,
    search: bool,
    temporary: bool,
    collapsed: bool,
    title: bool,
    selection: bool,
    filtered: bool,
}
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq)]
enum Key {
    Pass,
    Handled,
    Cancel,
    CloseSearch,
    Collapse,
    Expand,
    SelectAll,
    Find,
    Menu,
    Rename,
    Open,
    Remove,
    Cycle,
    Tab,
    Focus,
    Move,
    Reveal,
}
#[repr(C)]
struct Navigation {
    action: Key,
    title: bool,
    target: usize,
}

#[unsafe(no_mangle)]
extern "C" fn lens_organizer_key(input: &Keyboard, filtered: View<usize>) -> Navigation {
    let k = input;
    let mut target = k.selected;
    let mut title = k.title;
    let visible = filtered.slice();
    let count = if k.collapsed {
        0
    } else if k.filtered {
        visible.len()
    } else {
        k.count
    };
    let index = |i: usize| {
        if i >= count {
            None
        } else if k.filtered {
            visible.get(i).copied().filter(|v| *v < k.count)
        } else {
            Some(i)
        }
    };
    let current = || {
        if k.filtered {
            visible.iter().position(|&i| i == k.selected)
        } else {
            (k.selected < count).then_some(k.selected)
        }
    };
    let action = match k.key {
        27 if k.drag || k.pressed => Key::Cancel,
        _ if k.drag => Key::Handled,
        27 if k.search => Key::CloseSearch,
        27 if k.temporary => Key::Collapse,
        13 | 32 if k.collapsed => Key::Expand,
        65 if k.ctrl => Key::SelectAll,
        70 if k.ctrl => Key::Find,
        93 => Key::Menu,
        121 if k.shift => Key::Menu,
        13 | 113 if k.title => Key::Rename,
        13 | 32 if target < k.count => Key::Open,
        46 if k.selection => Key::Remove,
        9 if k.ctrl => Key::Cycle,
        9 => {
            if title {
                title = false;
                if let Some(i) = index(0) {
                    target = i;
                }
            } else {
                target = current().and_then(|i| index(i + 1)).unwrap_or(usize::MAX);
                title = target == usize::MAX;
            }
            Key::Tab
        }
        37..=40 if target < k.count => {
            let back = k.key <= 38;
            let swap = k.alt && !k.filtered && (matches!(k.key, 37 | 39) || k.collapsed);
            let adjacent = |i: usize| {
                if back {
                    i.checked_sub(1)
                } else {
                    i.checked_add(1)
                }
            };
            let next = if swap {
                adjacent(target).filter(|&i| i < k.count)
            } else {
                current().and_then(adjacent).and_then(index)
            };
            match next {
                Some(i) => {
                    target = i;
                    if swap { Key::Move } else { Key::Focus }
                }
                None => Key::Reveal,
            }
        }
        _ => Key::Pass,
    };
    Navigation {
        action,
        title,
        target,
    }
}

#[repr(i32)]
#[derive(Debug, PartialEq)]
enum Menu {
    Ignore,
    Close,
    Create,
    Collapse,
    Expand,
    List,
    Icons,
    Liquid,
    Frosted,
    Reset,
    Settings,
    Lock,
    Remove,
    RemoveMany,
    Recycle,
    Transparent,
    Acrylic,
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_menu(command: u32, many: bool, focused: bool) -> Menu {
    match command {
        1 => Menu::Close,
        3 => Menu::Create,
        4 => Menu::Collapse,
        5 => Menu::Expand,
        6 => Menu::List,
        7 => Menu::Icons,
        8 => Menu::Liquid,
        9 => Menu::Frosted,
        10 => Menu::Reset,
        11 => Menu::Settings,
        12 => Menu::Lock,
        13 if many => Menu::RemoveMany,
        13 if focused => Menu::Remove,
        14 => Menu::Recycle,
        93 => Menu::Transparent,
        1461 => Menu::Acrylic,
        _ => Menu::Ignore,
    }
}
const _: () = {
    assert!(size_of::<Keyboard>() == 32 && size_of::<Navigation>() == 16);
};

#[cfg(test)]
mod tests {
    use super::super::ffi::bytes;
    use super::*;
    use crate::dock::rect;
    #[test]
    fn keyboard_navigation_respects_filtered_indices_and_edit_precedence() {
        let mut k = Keyboard {
            selected: 3,
            count: 7,
            key: 39,
            alt: true,
            filtered: true,
            ..Keyboard::default()
        };
        let step = |k: &Keyboard| lens_organizer_key(k, View::new(&[1, 3, 6]));
        let v = step(&k);
        assert_eq!((v.action, v.target), (Key::Focus, 6));
        k.filtered = false;
        let v = step(&k);
        assert_eq!((v.action, v.target), (Key::Move, 4));
        k.key = 9;
        k.selected = 6;
        let v = step(&k);
        assert_eq!((v.title, v.target), (true, usize::MAX));
        k.title = true;
        k.selected = usize::MAX;
        let v = step(&k);
        assert_eq!((v.title, v.target), (false, 0));
        k.key = 27;
        k.search = true;
        k.drag = true;
        assert_eq!(step(&k).action, Key::Cancel);
        k.drag = false;
        assert_eq!(step(&k).action, Key::CloseSearch);
        assert_eq!(lens_organizer_menu(13, true, true), Menu::RemoveMany);
        assert_eq!(lens_organizer_menu(13, false, false), Menu::Ignore);
        assert_eq!(lens_organizer_menu(14, false, true), Menu::Recycle);
    }
    #[test]
    fn returned_drag_and_unchanged_or_stale_permutation_preserve_references() {
        assert!(!lens_organizer_exported(
            true,
            bytes("A"),
            bytes("A"),
            false
        ));
        assert!(!lens_organizer_exported(true, bytes("A"), bytes("B"), true));
        assert!(lens_organizer_exported(true, bytes("A"), bytes("B"), false));
        let ids = [bytes("first"), bytes("second")];
        let check = |values: &[usize], inside| {
            lens_organizer_commit_order(inside, View::new(values), View::new(&ids), View::new(&ids))
        };
        assert!(!check(&[0, 1], true));
        assert!(!check(&[1, 1], true));
        assert!(!check(&[1, 2], true));
        assert!(!check(&[1, 0], false));
        assert!(check(&[1, 0], true));
    }
    #[test]
    fn hover_only_restarts_for_a_different_tab_or_collapse() {
        assert_eq!(
            lens_organizer_drop_delay(false, bytes("A"), bytes("A"), false, bytes("")),
            0
        );
        assert_eq!(
            lens_organizer_drop_delay(true, bytes("A"), bytes("A"), false, bytes("")),
            450
        );
        assert_eq!(
            lens_organizer_drop_delay(false, bytes("B"), bytes("A"), true, bytes("B")),
            u32::MAX
        );
        assert_eq!(lens_organizer_tab_drop(true, true, true), TabDrop::Merge);
        assert_eq!(lens_organizer_tab_drop(false, true, false), TabDrop::Move);
        assert_eq!(
            lens_organizer_tab_drop(false, false, false),
            TabDrop::Detach
        );
        assert_eq!(lens_organizer_cycle(3, 0, true), 2);
        assert_eq!(lens_organizer_cycle(3, 2, false), 0);
    }
    #[test]
    fn viewport_prefers_visible_then_alternates_outward_from_nearest_cell() {
        let paths: Vec<_> = (0..2500).map(|i| i.to_string()).collect();
        let cells: Vec<_> = (0..paths.len())
            .map(|i| Cell {
                index: i,
                bounds: rect(0., i as f32 * 10., 10., 10.),
            })
            .collect();
        let list = |y, h| {
            visible_indices(&cells, rect(0., y, 10., h), paths.len(), |i| {
                bytes(&paths[i])
            })
        };
        let mid = list(13000., 20.);
        assert_eq!(&mid[..6], &[1300, 1301, 1302, 1299, 1303, 1298]);
        assert_eq!(mid.len(), 256);
        assert_eq!(list(0., 30000.).len(), 1664);
        assert_eq!(&list(35000., 10.)[..3], &[2499, 2498, 2497]);
        let same = visible_indices(&cells, rect(0., 0., 10., 100.), 5, |_| bytes("same"));
        assert_eq!(same, [0]);
    }
}

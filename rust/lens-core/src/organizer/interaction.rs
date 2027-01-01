//! Selection and drag plans contain borrowed IDs only. The native view owns
//! its selected IDs, stable anchor, drag origin and preview between events.
use super::ffi::{Text, View, bytes};
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;

#[repr(C)]
struct Input {
    visible: View<Text>,
    selected: View<Text>,
    anchor: Text,
    id: Text,
    control: bool,
    shift: bool,
    preserve: bool,
}
#[repr(i32)]
#[allow(dead_code)] // Constructed by the matching native adapter.
enum Event {
    Select,
    All,
    Reconcile,
    BeginDrag,
    MoveBefore,
}
type Emit = extern "C" fn(*mut c_void, View<Text>, Text) -> bool;

fn unique<'a>(ids: &[&'a str]) -> Vec<&'a str> {
    let mut seen = HashSet::with_capacity(ids.len());
    ids.iter().copied().filter(|id| seen.insert(*id)).collect()
}

fn plan(input: &Input, event: Event) -> Option<(Vec<&str>, &str, bool)> {
    let visible = input.visible.strings()?;
    let mut selected = input.selected.strings()?;
    let mut anchor = input.anchor.text()?;
    let id = input.id.text()?;
    let mut ok = true;
    match event {
        Event::Select => {
            let pos = visible.iter().position(|&v| v == id)?;
            let start = visible.iter().position(|&v| v == anchor);
            if input.shift {
                let start = start.unwrap_or(pos);
                let range = &visible[pos.min(start)..=pos.max(start)];
                if input.control {
                    let mut seen: HashSet<_> = selected.iter().copied().collect();
                    selected.extend(range.iter().copied().filter(|s| seen.insert(*s)));
                } else {
                    selected = range.to_vec();
                }
            } else if input.control {
                if selected.contains(&id) {
                    selected.retain(|&s| s != id);
                } else {
                    selected.push(id);
                }
            } else if !(input.preserve && selected.contains(&id)) {
                selected = vec![id];
            }
            if !input.shift || start.is_none() {
                anchor = id;
            }
            let mut positions = HashMap::with_capacity(visible.len());
            for (i, &v) in visible.iter().enumerate() {
                positions.entry(v).or_insert(i);
            }
            selected.sort_by_key(|s| positions.get(s).copied().unwrap_or(visible.len()));
        }
        Event::All => {
            selected = unique(&visible);
            anchor = selected.first().copied().unwrap_or("");
        }
        Event::Reconcile | Event::BeginDrag => {
            let mut remaining: HashSet<_> = selected.into_iter().collect();
            selected = visible
                .iter()
                .copied()
                .filter(|v| remaining.remove(v))
                .collect();
            if !visible.contains(&anchor) {
                anchor = "";
            }
            if matches!(event, Event::BeginDrag) {
                ok = visible.contains(&id);
                if ok {
                    if !selected.contains(&id) {
                        selected = vec![id];
                    }
                    let set: HashSet<_> = selected.into_iter().collect();
                    selected = visible.into_iter().filter(|v| set.contains(v)).collect();
                }
            }
        }
        Event::MoveBefore => {
            let dragged: HashSet<_> = selected.iter().copied().collect();
            let mut rest: Vec<_> = visible
                .into_iter()
                .filter(|v| !dragged.contains(v))
                .collect();
            let at = if input.preserve {
                rest.iter().position(|&s| s == id)?
            } else {
                rest.len()
            };
            rest.splice(at..at, selected);
            selected = rest;
        }
    }
    Some((selected, anchor, ok))
}

#[unsafe(no_mangle)]
extern "C" fn lens_organizer_selection(
    input: &Input,
    event: Event,
    ctx: *mut c_void,
    emit: Emit,
) -> bool {
    let Some((result, anchor, ok)) = plan(input, event) else {
        return false;
    };
    let rows: Vec<_> = result.into_iter().map(bytes).collect();
    emit(ctx, View::new(&rows), bytes(anchor)) && ok
}

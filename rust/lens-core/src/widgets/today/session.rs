//! Checklist gestures carry the row revision and account that were visible
//! before capture or menu tracking. Resolve the action against a fresh row.
use super::*;
use crate::widgets::{
    session::Page,
    settings::{Limits, Window},
};

#[repr(C)]
#[derive(Clone, Copy)]
struct Member {
    ctx: Ptr,
    prefs: Window,
}
type Group = [Member; 32];
type Apply = extern "C" fn(Ptr, &Window) -> bool;

fn active(group: &Group) -> impl Iterator<Item = usize> + '_ {
    group
        .iter()
        .enumerate()
        .filter(|(_, m)| !m.ctx.is_null() && m.prefs.enabled)
        .map(|(i, _)| i)
}
#[unsafe(no_mangle)]
extern "C" fn lens_today_selected(group: &Group, slot: u32) -> u32 {
    if active(group).any(|s| s == slot as usize) {
        slot
    } else {
        active(group).next().unwrap_or(0) as u32
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_today_available(group: &Group) -> u32 {
    (1..32)
        .find(|&s| group[s].ctx.is_null() || !group[s].prefs.enabled)
        .unwrap_or(0) as u32
}
#[unsafe(no_mangle)]
extern "C" fn lens_today_extra(group: &Group, slot: u32, out: Writer) {
    let selected = lens_today_selected(group, slot) as usize;
    let index = active(group).take_while(|&s| s < selected).count();
    let rgb = group[selected].prefs.color as u32;
    crate::widgets::session::extra(
        serde_json::json!({"color":crate::widgets::session::color(rgb),"instance":index+1,"instances":active(group).count().max(1)}),
        out,
    )
}
const FIRST_INSTANCE: i32 = 5906156;
const SELECT: i32 = 100;
#[unsafe(no_mangle)]
extern "C" fn lens_today_group(
    group: &Group,
    id: i32,
    slot: u32,
    explicit: bool,
    limits: Limits,
    apply: Apply,
) -> i32 {
    if id == 1 {
        return 6;
    }
    if (FIRST_INSTANCE..FIRST_INSTANCE + 32).contains(&id) {
        return active(group)
            .nth((id - FIRST_INSTANCE) as usize)
            .map_or(6, |s| SELECT + s as i32);
    }
    let page = Page::new("todayTodo").unwrap();
    // Prior settings pages dispatched material changes to every instance,
    // including disabled ones. An explicit selection narrows the command.
    let all = id == page.enable + 1
        || (!explicit && [4, 5, 8, 9].into_iter().any(|m| id == page.material(m)));
    let root = all || id == page.enable;
    let target = if root {
        0
    } else {
        lens_today_selected(group, slot) as usize
    };
    let mut changed: Vec<Member> = Vec::new();
    for i in (1..if all { 32 } else { 1 }).chain(std::iter::once(target)) {
        let m = &group[i];
        if m.ctx.is_null() {
            continue;
        }
        let mut next = m.prefs;
        if page.apply(&mut next, id, limits, false) == 0 {
            return 0;
        }
        if !apply(m.ctx, &next) {
            if !root {
                return 5;
            }
            let mut restored = true;
            for prior in changed.iter().rev() {
                restored &= apply(prior.ctx, &prior.prefs);
            }
            return if restored { 2 } else { 3 };
        }
        changed.push(*m);
    }
    if root { 1 } else { 4 }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Gesture {
    day: Date,
    key: Str,
    generation: u64,
    task: Str,
    revision: i64,
    updated: i64,
    done: bool,
    projected: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_today_resolve(
    old: &Gesture,
    new: &Gesture,
    command: u32,
    writable: bool,
) -> i32 {
    if old.day != new.day
        || old.generation != new.generation
        || old.key.get() != new.key.get()
        || old.task.get().is_none_or(str::is_empty)
        || old.task.get() != new.task.get()
        || old.revision != new.revision
        || old.updated != new.updated
    {
        return 0;
    }
    match command {
        50 if writable => 1, // menu edit
        51 if writable => 4, // menu delete
        0 if new.done != old.done => 0,
        0 if new.projected => 1, // open this repeating series
        0 if !writable => -1,
        0 if new.done => 3,
        0 => 2,
        _ => 0,
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_today_menu(command: u32) -> i32 {
    match command {
        1 => 0,
        11 => 1,
        10 => 2,
        12 => 3,
        8 => 4,
        9 => 5,
        20 => 8,
        7 => 9,
        1461 => 11,
        _ => -1,
    }
}
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
struct Area {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}
fn px(value: i32, dpi: u32) -> i32 {
    ((i64::from(value) * i64::from(dpi.max(1)) + 48) / 96).clamp(0, i32::MAX as i64) as i32
}
#[unsafe(no_mangle)]
extern "C" fn lens_today_editor(work: Area, owner: Area, dpi: u32) -> Area {
    let fit = |lo: i32, hi: i32, a: i32, b: i32, size: i32| {
        let span = px(size, dpi).min(hi.saturating_sub(lo).max(0));
        let middle = ((i64::from(a) + i64::from(b) - i64::from(span)) / 2)
            .clamp(i64::from(lo), i64::from(hi.saturating_sub(span).max(lo)))
            as i32;
        (middle, middle + span)
    };
    let (left, right) = fit(work.left, work.right, owner.left, owner.right, 480);
    let (top, bottom) = fit(work.top, work.bottom, owner.top, owner.bottom, 560);
    Area {
        left,
        top,
        right,
        bottom,
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_today_spawn(
    limits: Limits,
    p: &Window,
    b: &Window,
    slot: u32,
    dpi: u32,
    work: Option<&Area>,
) -> Window {
    let mut next = Window {
        enabled: true,
        placed: true,
        acrylic: p.acrylic,
        frosted: p.frosted,
        solid: p.solid,
        color: p.color,
        ..Window::defaults(limits)
    };
    let step = px(32 * slot.min(31) as i32, dpi);
    let offset = |from: i32, size: i32, axis: fn(&Area) -> (i32, i32)| {
        let candidate = from.saturating_add(step);
        let Some(work) = work else { return candidate };
        let (lo, end) = axis(work);
        let hi = end.saturating_sub(px(size, dpi)).max(lo);
        let to = candidate.clamp(lo, hi);
        if to == from {
            from.saturating_sub(step).clamp(lo, hi)
        } else {
            to
        }
    };
    next.x = offset(b.x, next.width, |a| (a.left, a.right));
    next.y = offset(b.y, next.height, |a| (a.top, a.bottom));
    next
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::settings::STANDARD;
    #[test]
    fn rollback_sparse_instances_and_reject_stale_press() {
        #[derive(Default)]
        struct Check {
            fail: bool,
            writes: Vec<bool>,
        }
        extern "C" fn save(p: Ptr, w: &Window) -> bool {
            // SAFETY: each member points at a distinct, live Check from this test.
            let c = unsafe { &mut *p.cast::<Check>() };
            c.writes.push(w.frosted);
            !c.fail
        }
        let mut group = [Member {
            ctx: std::ptr::null_mut(),
            prefs: Window::default(),
        }; 32];
        let mut checks = [Check::default(), Check::default(), Check::default()];
        for (slot, c) in [0, 2, 31].into_iter().zip(&mut checks) {
            group[slot] = Member {
                ctx: std::ptr::from_mut(c).cast(),
                prefs: Window {
                    enabled: slot != 0,
                    ..Window::default()
                },
            };
        }
        assert_eq!(lens_today_available(&group), 1);
        assert_eq!(lens_today_selected(&group, 0), 2);
        assert_eq!(
            lens_today_group(&group, FIRST_INSTANCE + 1, 0, false, STANDARD, save),
            131
        );
        checks[0].fail = true;
        assert_eq!(lens_today_group(&group, 16275, 0, false, STANDARD, save), 2);
        assert_eq!(checks[1].writes, [true, false]);
        assert_eq!(checks[2].writes, [true, false]);
        assert_eq!(lens_today_group(&group, 16275, 31, true, STANDARD, save), 4);
        assert_eq!(checks[2].writes, [true, false, true]);
        let old = Gesture {
            day: Date::from_epoch(10).unwrap(),
            key: Str::new("demo"),
            generation: 2,
            task: Str::new("test"),
            revision: 4,
            updated: 20,
            done: false,
            projected: false,
        };
        assert_eq!(lens_today_resolve(&old, &old, 0, true), 2);
        assert_eq!(
            lens_today_resolve(
                &old,
                &Gesture {
                    generation: 3,
                    ..old
                },
                0,
                true
            ),
            0
        );
        assert_eq!(
            lens_today_resolve(&old, &Gesture { revision: 5, ..old }, 51, true),
            0
        );
        assert_eq!(
            lens_today_resolve(
                &old,
                &Gesture {
                    projected: true,
                    ..old
                },
                0,
                false
            ),
            1
        );
        assert_eq!(lens_today_resolve(&old, &old, 0, false), -1);
    }
    #[test]
    fn keep_new_windows_inside_work_area() {
        let work = Area {
            left: -1000,
            top: 0,
            right: 0,
            bottom: 600,
        };
        let mut w = Window {
            x: -400,
            y: 410,
            ..Window::default()
        };
        w = lens_today_spawn(STANDARD, &w, &w, 1, 96, Some(&work));
        assert_eq!((w.x, w.y), (-432, 378));
        let editor = lens_today_editor(work, work, 144);
        assert_eq!(
            (editor.left, editor.right, editor.bottom),
            (-860, -140, 600)
        );
    }
}

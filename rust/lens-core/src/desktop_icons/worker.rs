//! The Windows worker owns the raw-input queue and Explorer targets. It lends
//! a copy of each policy to the synchronous visibility transaction.
use super::*;
use crate::widgets::wire::Ptr;

const OK: i32 = 0;
const VISIBILITY: i32 = 3;
const SAVE: i32 = 4;
const ROLLBACK: i32 = 5;

#[repr(C)]
pub struct Commit {
    policy: Policy,
    preferences: Preferences,
    error: i32,
    retry_after: u64,
    refresh: bool,
}
#[repr(C)]
pub struct Host {
    context: Ptr,
    observe: extern "C" fn(Ptr) -> Observation,
    set: extern "C" fn(Ptr, bool) -> bool,
    save: extern "C" fn(Ptr, &Preferences) -> bool,
    cancelled: extern "C" fn(Ptr) -> bool,
    now: extern "C" fn() -> u64,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_icons_commit(
    c: &mut Commit,
    h: &Host,
    change: Change,
    manual: bool,
) -> bool {
    if change == Change::None {
        return true;
    }
    let before = (h.observe)(h.context);
    if !(h.set)(h.context, lens_icons_visible(change)) {
        if !(h.cancelled)(h.context) {
            c.error = VISIBILITY
        }
        c.retry_after = (h.now)().saturating_add(1000);
        return false;
    }
    let old = c.policy;
    lens_icons_confirm(&mut c.policy, change, &(h.observe)(h.context));
    if manual {
        let next = Preferences {
            manual: c.policy.settings.manual,
            ..c.preferences
        };
        if !(h.save)(h.context, &next) {
            let restored = before.available && (h.set)(h.context, before.visible);
            if restored {
                c.policy = old
            }
            c.error = if restored { SAVE } else { ROLLBACK };
            return false;
        }
        c.refresh = true;
        c.preferences = next;
        c.error = OK;
    } else if c.error == VISIBILITY {
        c.error = OK
    }
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_icons_command(
    p: &mut Preferences,
    current: &Preferences,
    cancelled: bool,
) -> bool {
    // A page edit cannot overwrite a newer double click on the worker.
    p.manual = current.manual;
    !cancelled && p.enabled && lens_icons_valid(p)
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_icons_raw(
    p: &Preferences,
    hidden: bool,
    keyboard: bool,
    mouse: bool,
    left: bool,
) -> bool {
    mouse && left || (keyboard || mouse) && hidden && p.show_on_input
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_icons_wake(now: u64, retry: u64, available: bool, delay: u32) -> u64 {
    if !available {
        now.saturating_add(1000)
    } else if delay == 0 {
        u64::MAX
    } else {
        now.saturating_add(delay.into()).max(retry)
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_icons_wait(now: u64, due: u64, rescan: u64) -> u32 {
    match due.min(rescan) {
        u64::MAX => u32::MAX,
        time => time.saturating_sub(now).min(60000) as u32,
    }
}

#[repr(C)]
#[derive(PartialEq, Eq, Clone, Copy, Default)]
pub struct Target {
    shell: usize,
    list: usize,
    process: u32,
    thread: u32,
}
#[repr(C)]
pub struct Targets {
    count: usize,
    items: [Target; 8],
}
#[repr(C)]
pub struct Diff {
    // Each index maps a validated candidate to an old policy, a fresh target,
    // or a duplicate view. Retired policies must be restored before detaching.
    previous: [i32; 8],
    retired: [bool; 8],
    watch: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_icons_diff(old: &Targets, new: &Targets, watching: bool) -> Diff {
    let mut plan = Diff {
        previous: [-2; 8],
        retired: [false; 8],
        watch: false,
    };
    let old = &old.items[..old.count.min(8)];
    let new = &new.items[..new.count.min(8)];
    plan.retired[..old.len()].fill(true);
    for (i, target) in new.iter().enumerate() {
        if new[..i].iter().any(|t| t.list == target.list) {
            continue;
        }
        if let Some(previous) = old.iter().position(|v| v == target) {
            plan.retired[previous] = false;
            plan.previous[i] = previous as i32;
        } else {
            plan.previous[i] = -1;
            plan.watch = true
        }
    }
    plan.watch |= plan.retired.contains(&true) || (!watching && !new.is_empty());
    plan
}
#[repr(i32)]
#[derive(Debug, PartialEq)]
pub enum Hit {
    Outside,
    Blank,
    Item,
    Unavailable,
}
// Return false when the visible list still needs an MSAA hit test.
#[unsafe(no_mangle)]
pub extern "C" fn lens_icons_hit(list: bool, shell: bool, visible: bool, out: &mut Hit) -> bool {
    if visible && list {
        return false;
    }
    *out = if !visible && shell {
        Hit::Blank
    } else {
        Hit::Outside
    };
    true
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_icons_accessible(hr: i32, variant: u16, self_id: bool) -> Hit {
    match (hr, variant, self_id) {
        (1, _, _) => Hit::Outside,
        (n, _, _) if n < 0 => Hit::Unavailable,
        (_, 3, true) => Hit::Blank,
        (_, 3 | 9, _) => Hit::Item,
        _ => Hit::Unavailable,
    }
}
#[cfg(target_pointer_width = "64")]
const _: () = assert!(
    size_of::<Commit>() == 64
        && size_of::<Host>() == 48
        && size_of::<Targets>() == 200
        && size_of::<Diff>() == 44
);

#[cfg(test)]
mod tests {
    use super::*;
    fn prefs() -> Preferences {
        Preferences {
            enabled: true,
            auto_hide: true,
            delay: 3,
            manual: false,
            show_on_input: true,
        }
    }
    struct Fake {
        visible: bool,
        set_ok: bool,
        save_ok: bool,
        rollback: bool,
    }
    fn fake(ctx: &mut Ptr) -> &mut Fake {
        // SAFETY: test callbacks borrow the stack fixture for one operation.
        unsafe { &mut *ctx.cast::<Fake>() }
    }
    extern "C" fn see(mut ctx: Ptr) -> Observation {
        Observation {
            available: true,
            visible: fake(&mut ctx).visible,
            ..Observation::default()
        }
    }
    extern "C" fn change(mut ctx: Ptr, v: bool) -> bool {
        let f = fake(&mut ctx);
        if !f.set_ok || v && !f.rollback {
            return false;
        }
        f.visible = v;
        true
    }
    extern "C" fn save(mut ctx: Ptr, p: &Preferences) -> bool {
        p.manual && fake(&mut ctx).save_ok
    }
    extern "C" fn cancelled(_: Ptr) -> bool {
        false
    }
    extern "C" fn now() -> u64 {
        100
    }
    #[test]
    fn manual_commit_tracks_visibility_ack_and_failed_rollback() {
        for (set_ok, save_ok, rollback, error) in [
            (false, true, true, VISIBILITY),
            (true, false, true, SAVE),
            (true, false, false, ROLLBACK),
            (true, true, true, OK),
        ] {
            let mut f = Fake {
                visible: true,
                set_ok,
                save_ok,
                rollback,
            };
            let host = Host {
                context: (&raw mut f).cast(),
                observe: see,
                set: change,
                save,
                cancelled,
                now,
            };
            let policy = Policy {
                settings: prefs(),
                auto_hidden: false,
                hidden_at: 0,
                input_at_hide: 0,
                x_at_hide: 0,
                y_at_hide: 0,
            };
            let mut c = Commit {
                policy,
                preferences: prefs(),
                error: 0,
                retry_after: 0,
                refresh: false,
            };
            assert_eq!(
                lens_icons_commit(&mut c, &host, Change::HideManual, true),
                error == OK
            );
            assert_eq!(c.error, error);
            assert_eq!(c.refresh, error == OK);
            assert_eq!(c.preferences.manual, error == OK);
            assert_eq!(c.policy.settings.manual, !f.visible);
            assert_eq!(c.retry_after, if set_ok { 0 } else { 1100 });
        }
    }
    #[test]
    fn list_reuse_and_duplicates_never_transfer_ownership() {
        let a = Target {
            shell: 1,
            list: 2,
            process: 3,
            thread: 4,
        };
        let mut old = Targets {
            count: 1,
            items: [a; 8],
        };
        let new = Targets {
            count: 2,
            items: [a; 8],
        };
        let same = lens_icons_diff(&old, &new, true);
        assert_eq!(same.previous[..2], [0, -2]);
        assert!(!same.retired[0] && !same.watch);
        old.items[0].process += 1;
        let next = lens_icons_diff(&old, &new, true);
        assert_eq!(next.previous[..2], [-1, -2]);
        assert!(next.retired[0] && next.watch);
    }
    #[test]
    fn input_deadlines_and_blank_hit_classification() {
        assert!(lens_icons_raw(&prefs(), false, false, true, true));
        assert!(!lens_icons_raw(&prefs(), false, true, false, false));
        let mut hit = Hit::Unavailable;
        assert!(lens_icons_hit(false, true, false, &mut hit));
        assert_eq!(hit, Hit::Blank);
        assert!(lens_icons_hit(false, true, true, &mut hit));
        assert_eq!(hit, Hit::Outside);
        assert!(!lens_icons_hit(true, false, true, &mut hit));
        assert_eq!(lens_icons_accessible(0, 3, true), Hit::Blank);
        assert_eq!(lens_icons_accessible(-1, 3, true), Hit::Unavailable);
        assert_eq!(lens_icons_wake(100, 500, true, 30), 500);
        assert_eq!(lens_icons_wait(100, 500, 160), 60);
        assert_eq!(lens_icons_wait(100, u64::MAX, u64::MAX), u32::MAX);
    }
}

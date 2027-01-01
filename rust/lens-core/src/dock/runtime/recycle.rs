//! Recycle drops must outlive the OLE drag without entering a second
//! shell operation. Windows keeps the request's paths and HWND, Rust owns
//! the queue state, lookup cache, and what to update on completion.
use super::{HashMap, Text};
use std::ffi::c_void;

#[derive(Default, PartialEq)]
enum Phase {
    #[default]
    Idle,
    Posted,
    Running,
}
#[derive(Default)]
struct Bins {
    shortcuts: HashMap<Vec<u8>, bool>,
    phase: Phase,
}
#[unsafe(no_mangle)]
extern "C" fn lens_dock_bins_new() -> *mut Bins {
    Box::into_raw(Box::default())
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_dock_bins_drop(ptr: *mut Bins) {
    if !ptr.is_null() {
        drop(unsafe { Box::from_raw(ptr) });
    }
}
// Lookup and insertion bracket a potentially re-entrant Shell call.
// Do not retain a Rust borrow while the native shortcut is being resolved.
#[unsafe(no_mangle)]
extern "C" fn lens_dock_bin_read(bins: &Bins, path: Text) -> i32 {
    bins.shortcuts
        .get(path.slice())
        .copied()
        .map_or(-1, i32::from)
}
#[unsafe(no_mangle)]
extern "C" fn lens_dock_bin_store(bins: &mut Bins, path: Text, value: bool) {
    if bins.shortcuts.len() > 64 {
        bins.shortcuts.clear();
    }
    bins.shortcuts.insert(path.slice().to_vec(), value);
}
#[repr(u32)]
#[allow(dead_code)]
enum Event {
    Check,
    Post,
    Cancel,
    Begin,
    Finish,
}
#[unsafe(no_mangle)]
extern "C" fn lens_dock_bin_event(
    bins: &mut Bins,
    event: Event,
    active: bool,
    valid: bool,
) -> bool {
    match event {
        Event::Check => active && valid && bins.phase == Phase::Idle,
        Event::Post if active && valid && bins.phase == Phase::Idle => {
            bins.phase = Phase::Posted;
            true
        }
        Event::Cancel if bins.phase == Phase::Posted => {
            bins.phase = Phase::Idle;
            true
        }
        Event::Begin if active && bins.phase == Phase::Posted => {
            bins.phase = Phase::Running;
            true
        }
        Event::Finish if bins.phase == Phase::Running => {
            bins.phase = Phase::Idle;
            active
        }
        _ => false,
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(u32)]
enum Effect {
    Notify,
    Edit,
    Update,
    Refresh,
}
fn complete(recycled: bool, mut run: impl FnMut(Effect) -> bool) {
    if !run(Effect::Notify) || !recycled {
        return;
    }
    let changed = run(Effect::Edit);
    run(if changed {
        Effect::Update
    } else {
        Effect::Refresh
    });
}
// No borrow of the session survives the callbacks. A nested shutdown or
// owner disappearance must not send feedback to an unrelated Dock window.
#[unsafe(no_mangle)]
extern "C" fn lens_dock_bin_complete(
    recycled: bool,
    ctx: *mut c_void,
    run: extern "C" fn(*mut c_void, Effect) -> bool,
) {
    complete(recycled, |effect| run(ctx, effect));
}

#[repr(C)]
struct Artwork {
    full: bool,
    reload: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_dock_bin_art(items: i64, was_full: bool, loaded: bool) -> Artwork {
    let full = items > 0;
    Artwork {
        full,
        reload: !loaded || full != was_full,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn key(data: &[u8]) -> Text {
        Text {
            data: data.as_ptr(),
            len: data.len(),
        }
    }
    #[test]
    fn misses_are_distinct_from_cached_false_and_eviction_is_bounded() {
        let mut b = Bins::default();
        for i in 0..=64u8 {
            let raw = [i];
            assert_eq!(lens_dock_bin_read(&b, key(&raw)), -1);
            lens_dock_bin_store(&mut b, key(&raw), i % 2 == 0);
            assert_eq!(lens_dock_bin_read(&b, key(&raw)), i32::from(i % 2 == 0));
        }
        assert_eq!(b.shortcuts.len(), 65);
        lens_dock_bin_store(&mut b, key(&[70]), true);
        assert_eq!(lens_dock_bin_read(&b, key(&[0])), -1);
        assert_eq!(lens_dock_bin_read(&b, key(&[70])), 1);
    }
    #[test]
    fn failed_posts_shutdown_and_nested_shell_messages_cannot_double_dispatch() {
        use Event::*;
        let mut b = Bins::default();
        let mut step = |event, active, valid| lens_dock_bin_event(&mut b, event, active, valid);
        assert!(!step(Check, true, false));
        assert!(!step(Post, false, true));
        assert!(step(Check, true, true));
        assert!(step(Post, true, true));
        assert!(!step(Post, true, true));
        assert!(step(Cancel, false, false));
        assert!(!step(Begin, true, true));
        assert!(step(Post, true, true));
        assert!(step(Begin, true, true));
        assert!(!step(Cancel, false, false));
        assert!(!step(Begin, true, true));
        assert!(!step(Post, true, true));
        assert!(!step(Finish, false, false));
        assert!(!step(Finish, true, true));
        assert!(step(Check, true, true));
    }
    #[test]
    fn refresh_only_after_shell_confirmed_a_move() {
        use Effect::*;
        for (active, success, changed, expected) in [
            (true, false, false, vec![Notify]),
            (false, true, false, vec![Notify]),
            (true, true, true, vec![Notify, Edit, Update]),
            (true, true, false, vec![Notify, Edit, Refresh]),
        ] {
            let mut seen = Vec::new();
            complete(success, |effect| {
                seen.push(effect);
                if effect == Notify { active } else { changed }
            });
            assert_eq!(seen, expected);
        }
        assert!(!lens_dock_bin_art(2, true, true).reload);
        assert!(lens_dock_bin_art(0, true, true).reload);
        assert!(lens_dock_bin_art(0, false, false).reload);
    }
}

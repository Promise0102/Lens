//! A closed synthetic desktop. No user HWNDs, hooks, messages or timers.
use super::*;
const ICONS: Hwnd = 11;
const BAR: Hwnd = 12;
const GLASS: Hwnd = 13;
const SECOND: Hwnd = 14;
const HOST: Hwnd = 21;
const APP: Hwnd = 31;
const LOWER: Hwnd = 32;
const TASKBAR: Hwnd = 41;
const SINK: Hwnd = 51;
const CHILD: Hwnd = 61;
#[derive(Default)]
struct Desktop {
    idle: bool,
    protected: bool,
    desk: bool,
    missing: bool,
    minimized: bool,
    gone: bool,
    hook_fail: bool,
    bypass_fail: bool,
    fail_raise: bool,
    stop_on_restore: usize,
    reenter: usize,
    hooks: Vec<usize>,
    removed: Vec<usize>,
    timer: u32,
    messages: Vec<usize>,
    scans: usize,
    glass: usize,
    order: Vec<Hwnd>,
    owners: Vec<(Hwnd, Hwnd)>,
    invisible: Vec<Hwnd>,
    top: Vec<Hwnd>,
    moved: Vec<(Hwnd, Hwnd, u32, bool)>,
    bypass: Vec<Hwnd>,
    applied: Vec<Hwnd>,
}
thread_local! { static DESKTOP:RefCell<Desktop>=RefCell::new(Desktop::default()); }
fn mock<T>(f: impl FnOnce(&mut Desktop) -> T) -> T {
    DESKTOP.with(|s| f(&mut s.borrow_mut()))
}
pub(super) fn desktop() -> Hwnd {
    2
}
pub(super) fn valid(w: Hwnd) -> bool {
    w > 1
}
pub(super) fn local(w: Hwnd) -> bool {
    matches!(w, ICONS | BAR | SECOND | 15) && !mock(|s| s.gone)
}
pub(super) fn visible(w: Hwnd) -> bool {
    !mock(|s| s.invisible.contains(&w))
}
pub(super) fn minimized(w: Hwnd) -> bool {
    w == BAR && mock(|s| s.minimized)
}
pub(super) fn restore_bar(w: Hwnd) {
    assert_eq!(w, BAR);
    mock(|s| s.minimized = false);
}
pub(super) fn topmost(w: Hwnd) -> bool {
    w == TASKBAR || mock(|s| s.top.contains(&w))
}
pub(super) fn root(w: Hwnd) -> Hwnd {
    if w == CHILD { APP } else { w }
}
pub(super) fn owner(_w: Hwnd) -> Hwnd {
    0
}
fn relative(w: Hwnd, delta: isize) -> Hwnd {
    mock(|s| {
        s.order
            .iter()
            .position(|x| *x == w)
            .and_then(|i| i.checked_add_signed(delta))
            .and_then(|i| s.order.get(i))
            .copied()
            .unwrap_or(0)
    })
}
pub(super) fn next(w: Hwnd) -> Hwnd {
    relative(w, 1)
}
pub(super) fn previous(w: Hwnd) -> Hwnd {
    relative(w, -1)
}
pub(super) fn same_process(w: Hwnd) -> bool {
    (11..20).contains(&w)
}
pub(super) fn shell_pid() -> u32 {
    101
}
pub(super) fn shell_desktop(w: Hwnd, _pid: u32) -> bool {
    w == HOST
}
pub(super) fn drawn(w: Hwnd) -> bool {
    w != 99
}
pub(super) fn enumerate(mut scan: impl FnMut(Hwnd) -> bool) {
    let order = mock(|s| {
        s.scans += 1;
        s.order.clone()
    });
    for w in order {
        if !scan(w) {
            break;
        }
    }
}
pub(super) fn install(first: u32, _last: u32) -> usize {
    mock(|s| {
        if first == 22 && s.hook_fail {
            return 0;
        }
        let h = s.hooks.len() + 101;
        s.hooks.push(h);
        h
    })
}
pub(super) fn remove(hook: usize) {
    mock(|s| s.removed.push(hook))
}
pub(super) fn timer(_w: Hwnd, id: usize, ms: u32) -> bool {
    assert_eq!(id, 8);
    mock(|s| s.timer = ms);
    true
}
pub(super) fn post(_w: Hwnd, id: u32, token: usize) -> bool {
    assert_eq!(id, 7);
    mock(|s| s.messages.push(token));
    true
}

extern "C" fn idle() -> bool {
    mock(|s| s.idle)
}
extern "C" fn protected(_: Hwnd) -> bool {
    mock(|s| s.protected)
}
extern "C" fn wants(_: Hwnd) -> bool {
    true
}
extern "C" fn apply(w: Hwnd) {
    mock(|s| s.applied.push(w))
}
extern "C" fn restore(_: Hwnd) {
    let (stop, nested) = mock(|s| {
        (
            std::mem::take(&mut s.stop_on_restore),
            std::mem::take(&mut s.reenter),
        )
    });
    if stop != 0 {
        lens_dock_layer_stop(stop)
    }
    if nested != 0 {
        lens_dock_layer_place(nested)
    }
}
extern "C" fn suppressed(_: Hwnd) -> bool {
    false
}
extern "C" fn bypass(w: Hwnd, on: bool) -> bool {
    mock(|s| {
        s.bypass.retain(|v| *v != w);
        if on && w == BAR && s.bypass_fail {
            return false;
        }
        if on {
            s.bypass.push(w)
        }
        true
    })
}
extern "C" fn host() -> Hwnd {
    if mock(|s| s.missing) { 0 } else { HOST }
}
extern "C" fn foreground(_: Hwnd) -> bool {
    mock(|s| s.desk)
}
extern "C" fn overlay(w: Hwnd) -> bool {
    matches!(w, ICONS | BAR | SECOND | 15)
}
extern "C" fn surface_owner(w: Hwnd) -> Hwnd {
    mock(|s| s.owners.iter().find(|p| p.0 == w).map_or(0, |p| p.1))
}
extern "C" fn sink(w: Hwnd) -> bool {
    w == SINK
}
extern "C" fn in_layer(w: Hwnd) -> bool {
    overlay(w) || w == GLASS
}
extern "C" fn above(w: Hwnd, other: Hwnd) -> bool {
    mock(
        |s| matches!((s.order.iter().position(|&x|x==w),s.order.iter().position(|&x|x==other)),(Some(i),Some(j)) if i<j),
    )
}
extern "C" fn sibling(_: Hwnd) -> Hwnd {
    88
}
extern "C" fn glass(_: Hwnd) {
    mock(|s| s.glass += 1)
}
extern "C" fn position(w: Hwnd, after: Hwnd, flags: u32, _host: Hwnd, request: bool) -> bool {
    mock(|s| {
        s.moved.push((w, after, flags, request));
        if after == TOPMOST && s.fail_raise {
            return false;
        }
        if flags & SHOW != 0 {
            s.invisible.retain(|v| *v != w)
        }
        if flags & HIDE != 0 {
            s.invisible.push(w)
        }
        if flags & NO_ORDER == 0 {
            s.top.retain(|v| *v != w);
            if after == TOPMOST {
                s.top.push(w)
            }
        }
        true
    })
}
const API: Api = Api {
    idle,
    protected,
    wants,
    apply,
    restore,
    suppressed,
    bypass,
    host,
    foreground,
    overlay,
    owner: surface_owner,
    sink,
    desktop: in_layer,
    above,
    sibling,
    glass,
    position,
};
fn start() -> usize {
    mock(|s| {
        *s = Desktop {
            order: vec![TASKBAR, APP, LOWER, ICONS, BAR, GLASS, HOST],
            owners: vec![(GLASS, BAR)],
            ..Desktop::default()
        }
    });
    lens_dock_layer_start(&API, ICONS, BAR, 7, 8)
}
#[test]
fn ceiling_ignores_self_sinks_and_cloaked_windows_and_avoids_restack_churn() {
    let id = start();
    mock(|s| s.order = vec![TASKBAR, APP, LOWER, 99, SINK, ICONS, BAR, GLASS, HOST]);
    assert_eq!(API.ceiling(HOST), LOWER);
    lens_dock_layer_place(id);
    mock(|s| {
        assert!(s.moved.is_empty() && s.glass == 0 && s.timer == 0);
        s.order = vec![TASKBAR, ICONS, BAR, GLASS, APP, LOWER, HOST];
    });
    lens_dock_layer_place(id);
    mock(|s| {
        assert_eq!(
            s.moved,
            [
                (BAR, LOWER, FLAGS | SHOW, false),
                (ICONS, LOWER, FLAGS | SHOW, true),
                (BAR, ICONS, FLAGS | SHOW, false)
            ]
        );
        assert_eq!(s.glass, 2);
    });
    lens_dock_layer_stop(id);
}
#[test]
fn explorer_restart_and_desktop_foreground_never_promote_above_taskbar() {
    let id = start();
    mock(|s| {
        s.missing = true;
        s.order = vec![TASKBAR, ICONS, BAR, GLASS]
    });
    lens_dock_layer_place(id);
    mock(|s| {
        assert_eq!(s.moved[0].1, BOTTOM);
        s.missing = false;
        s.desk = true;
        s.minimized = true;
        s.order = vec![TASKBAR, HOST, ICONS, BAR, GLASS, APP];
        s.moved.clear();
    });
    lens_dock_layer_place(id);
    mock(|s| {
        assert!(!s.minimized);
        assert_eq!(s.moved[0].1, 88);
        assert!(!s.moved.iter().any(|m| m.1 == TOPMOST || m.1 == TASKBAR));
    });
    lens_dock_layer_stop(id);
}
#[test]
fn fullscreen_idle_and_resume_suspend_hooks_then_rearm_fallback() {
    let id = start();
    mock(|s| s.protected = true);
    lens_dock_layer_place(id);
    assert!(lens_dock_layer_status(id).covered);
    mock(|s| {
        assert_eq!((s.timer, s.scans), (700, 0));
        assert_eq!(s.invisible, [ICONS, BAR]);
        s.idle = true;
    });
    lens_dock_layer_place(id);
    mock(|s| {
        assert_eq!(s.timer, 0);
        assert_eq!(s.applied, [ICONS, BAR]);
        assert_eq!(s.removed, s.hooks);
        s.idle = false;
        s.protected = false;
        s.hook_fail = true;
    });
    lens_dock_layer_place(id);
    assert!(!lens_dock_layer_status(id).covered);
    mock(|s| {
        assert!(s.invisible.is_empty());
        assert_eq!(s.timer, 1500);
        assert_eq!(s.transient(), 3);
    });
    lens_dock_layer_stop(id);
    mock(|s| {
        assert_eq!(s.timer, 0);
        assert_eq!(s.removed, s.hooks)
    });
}
impl Desktop {
    fn transient(&self) -> usize {
        self.hooks.len() - self.removed.len()
    }
}
#[test]
fn rollback_on_failed_summon_and_restore_on_game_exit() {
    let id = start();
    mock(|s| s.protected = true);
    assert!(!lens_dock_layer_summon(id, false));
    mock(|s| s.bypass_fail = true);
    assert!(!lens_dock_layer_summon(id, true));
    mock(|s| {
        assert!(s.bypass.is_empty());
        s.bypass_fail = false;
        s.fail_raise = true
    });
    assert!(!lens_dock_layer_summon(id, true));
    mock(|s| {
        assert!(s.bypass.is_empty());
        s.fail_raise = false
    });
    assert!(lens_dock_layer_summon(id, true));
    assert!(lens_dock_layer_status(id).bypass);
    mock(|s| {
        assert_eq!(s.top, [BAR, ICONS]);
        assert_eq!(s.timer, 0);
        s.protected = false
    });
    lens_dock_layer_restore(id);
    assert!(!lens_dock_layer_status(id).summoned);
    mock(|s| assert!(s.bypass.is_empty() && s.top.is_empty()));
    assert!(lens_dock_layer_summon(id, false));
    mock(|s| s.protected = true);
    lens_dock_layer_place(id);
    assert!(lens_dock_layer_status(id).covered && !lens_dock_layer_status(id).summoned);
    lens_dock_layer_stop(id);
}
#[test]
fn monitor_removal_reentry_and_late_callbacks_do_not_reach_reused_handles() {
    let id = start();
    let second = lens_dock_layer_start(&API, SECOND, 15, 7, 8);
    event(101, 3, GLASS, 0, 0, 0, 0);
    event(101, 0x8003, CHILD, 0, 0, 0, 0);
    event(101, 0x8003, APP, -4, 0, 0, 0);
    mock(|s| assert!(s.messages.is_empty()));
    event(101, 3, APP, 0, 0, 0, 0);
    event(101, 3, APP, 0, 0, 0, 0);
    event(105, 3, APP, 0, 0, 0, 0);
    mock(|s| {
        assert_eq!(s.messages, [id, second]);
        s.reenter = id
    });
    assert!(lens_dock_layer_consume(id, id, false));
    lens_dock_layer_place(id);
    mock(|s| {
        assert_eq!(s.messages, [id, second, id]);
        s.stop_on_restore = id
    });
    lens_dock_layer_place(id);
    assert!(lookup(id).is_none());
    let replacement = lens_dock_layer_start(&API, ICONS, BAR, 7, 8);
    assert!(!lens_dock_layer_consume(replacement, id, false));
    event(101, 3, APP, 0, 0, 0, 0);
    mock(|s| {
        assert_eq!(s.messages, [id, second, id]);
        s.gone = true;
    });
    event(109, 3, APP, 0, 0, 0, 0);
    lens_dock_layer_place(replacement);
    assert!(!lens_dock_layer_summon(replacement, true));
    lens_dock_layer_stop(replacement);
    lens_dock_layer_stop(second);
    mock(|s| {
        assert_eq!(s.messages, [id, second, id]);
        assert_eq!(s.transient(), 0)
    });
}

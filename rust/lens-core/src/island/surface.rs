//! Window-local notice leases and clipboard gating. The clipboard and popup
//! payloads stay in the UI host. The mailbox owns presentation order and time.
mod mailbox;
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Match {
    transient: bool,
    same_id: bool,
    same_group: bool,
}
#[repr(C)]
#[derive(Default)]
pub struct Incoming {
    id: usize,
    title: usize,
    key: usize,
    duration: u32,
    count: u32,
    current: Match,
    queue: [Match; 10],
    visible: bool,
    detail: bool,
    voiced: bool,
    message: bool,
    immediate: bool,
    require_immediate: bool,
}
#[repr(u32)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Route {
    #[default]
    Reject,
    Interrupt,
    ReplaceGroup,
    ReplaceQueuedGroup,
    Update,
    UpdateQueued,
    Append,
    Present,
}
#[repr(C)]
#[derive(Default)]
pub struct Notice {
    expires: u64,
    route: Route,
    index: u32,
    remove: u32,
    duration: u32,
    body: u32,
    title: u32,
    resume: bool,
}
fn lens_island_route(p: &Incoming, now: u64) -> Notice {
    use Route::*;
    let Some(rows) = p.queue.get(..p.count as usize) else {
        return Notice::default();
    };
    if !(1..=256).contains(&p.id)
        || p.title == 0
        || p.key > 32
        || (p.require_immediate && p.visible)
    {
        return Notice::default();
    }
    let mut plan = Notice {
        expires: now.saturating_add(60_000),
        duration: if p.message {
            3000
        } else {
            p.duration.clamp(1000, 60_000)
        },
        body: if p.message { 8192 } else { 512 },
        title: if p.message { 256 } else { 128 },
        ..Default::default()
    };
    let space = rows.len() < p.queue.len();
    let group = |m: &Match| !p.message && p.key != 0 && m.transient && m.same_group;
    plan.route = if p.immediate && (!p.visible || !p.current.same_id) {
        // Resume ordinary content after an alarm, without replaying voice.
        plan.resume = p.visible && !p.voiced && space;
        Interrupt
    } else if p.visible && group(&p.current) && !p.detail {
        for (i, row) in rows.iter().enumerate() {
            if group(row) {
                plan.remove |= 1 << i;
            }
        }
        ReplaceGroup
    } else if let Some(i) = rows.iter().position(group) {
        plan.index = i as u32;
        ReplaceQueuedGroup
    } else if p.visible && p.current.transient && p.current.same_id {
        Update
    } else if let Some(i) = rows.iter().position(|m| m.transient && m.same_id) {
        plan.index = i as u32;
        UpdateQueued
    } else if !p.visible {
        Present
    } else if space {
        Append
    } else {
        Reject
    };
    plan
}

#[repr(C)]
#[derive(Default)]
pub struct Capture {
    sequence: u32,
    last: u32,
    local: u32,
    shared: u32,
    quiet: u32,
    retries: u32,
    popup: bool,
    expanded: bool,
    notice: bool,
}
#[repr(u32)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Read {
    #[default]
    Ignore,
    Own,
    Request,
    Wait,
    Excluded,
    Unsupported,
    Ready,
}
#[repr(C)]
#[derive(Default)]
pub struct Decision {
    op: Read,
    retries: u32,
    retry_ms: u32,
    notify: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_clipboard(p: &Capture, status: u32) -> Decision {
    use Read::*;
    let mut d = Decision::default();
    d.op = match status {
        // Native clipboard adapter issues this query before opening a handle.
        4 if p.sequence != 0 && p.sequence == p.last => Ignore,
        4 if p.sequence != 0 && (p.sequence == p.local || p.sequence == p.shared) => Own,
        4 => Request,
        1 => {
            d.retries = p.retries.saturating_add(1);
            if d.retries <= 25 {
                d.retry_ms = 80;
            }
            Wait
        }
        2 => Excluded,
        3 => Unsupported,
        0 => {
            d.notify =
                p.popup && (p.quiet == 0 || p.sequence != p.quiet) && !p.expanded && !p.notice;
            Ready
        }
        _ => Ignore,
    };
    d
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn immediate_resumes_only_non_voice_notices_and_obeys_capacity() {
        let mut s = Incoming {
            id: 1,
            title: 1,
            visible: true,
            immediate: true,
            ..Default::default()
        };
        assert!(lens_island_route(&s, 1).resume);
        s.voiced = true;
        assert!(!lens_island_route(&s, 1).resume);
        s.voiced = false;
        s.count = 10;
        assert!(!lens_island_route(&s, 1).resume);
        s.require_immediate = true;
        assert_eq!(lens_island_route(&s, 1).route, Route::Reject);
        s.visible = false;
        let x = lens_island_route(&s, 1);
        assert_eq!(
            (x.route, x.duration, x.expires),
            (Route::Interrupt, 1000, 60001)
        );
        s.id = 257;
        assert_eq!(lens_island_route(&s, 1).route, Route::Reject);
    }
    #[test]
    fn coalescing_skips_reminders_and_keeps_distinct_private_messages() {
        let same = Match {
            transient: true,
            same_id: false,
            same_group: true,
        };
        let mut s = Incoming {
            id: 1,
            title: 1,
            key: 2,
            count: 10,
            current: same,
            visible: true,
            ..Default::default()
        };
        s.queue[1] = same;
        s.queue[3] = same;
        let p = lens_island_route(&s, 0);
        assert_eq!((p.route, p.remove), (Route::ReplaceGroup, 10));
        s.detail = true;
        let p = lens_island_route(&s, 0);
        assert_eq!((p.route, p.index), (Route::ReplaceQueuedGroup, 1));
        s.message = true;
        assert_eq!(lens_island_route(&s, 0).route, Route::Reject);
        s.queue[3].same_id = true;
        let p = lens_island_route(&s, 0);
        assert_eq!(
            (p.route, p.index, p.duration, p.body),
            (Route::UpdateQueued, 3, 3000, 8192)
        );
        s.current.same_id = true;
        assert_eq!(lens_island_route(&s, 0).route, Route::Update);
    }
    #[test]
    fn copies_from_other_monitors_never_reenter_capture_and_busy_is_bounded() {
        let mut s = Capture {
            sequence: 20,
            shared: 20,
            popup: true,
            ..Default::default()
        };
        assert_eq!(lens_island_clipboard(&s, 4).op, Read::Own);
        s.last = 20;
        assert_eq!(lens_island_clipboard(&s, 4).op, Read::Ignore);
        s.sequence = 0;
        assert_eq!(lens_island_clipboard(&s, 4).op, Read::Request);
        assert!(lens_island_clipboard(&s, 0).notify);
        s.quiet = 22;
        s.sequence = 22;
        assert!(!lens_island_clipboard(&s, 0).notify);
        s.sequence = 23;
        s.expanded = true;
        assert!(!lens_island_clipboard(&s, 0).notify);
        assert!(!lens_island_clipboard(&s, 2).notify);
        s.retries = 24;
        assert_eq!(lens_island_clipboard(&s, 1).retry_ms, 80);
        s.retries = 25;
        assert_eq!(lens_island_clipboard(&s, 1).retry_ms, 0);
    }
}

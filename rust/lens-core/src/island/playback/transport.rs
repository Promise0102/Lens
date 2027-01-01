//! Keep an optimistic toggle only for the exact session and item it targeted.
use super::{Bytes, Track};

#[repr(u32)]
#[derive(Clone, Copy)]
#[allow(dead_code)] // Constructed by the Windows command workers.
enum Delivery {
    Queued,
    Sent,
    Failed,
}

#[repr(C)]
#[derive(Default, Debug, PartialEq)]
struct Response {
    local: bool,
    system: bool,
    keep_cover: bool,
    pending: bool,
    follow: bool,
}

// A command is synchronous only as far as queue acceptance. During the
// hand-off, keep the selected port even when the other clock lags behind it.
#[unsafe(no_mangle)]
extern "C" fn lens_island_response(
    target: &Track,
    system: &Track,
    local: &Track,
    netease: bool,
    same_catalog: bool,
    delivery: Delivery,
    elapsed: u64,
    confirmed: bool,
) -> Response {
    let caption = target.caption();
    let actual = if caption { local } else { system };
    if !actual.available
        || target.session != actual.session
        || target.id.bytes() != actual.id.bytes()
        || target.app.bytes() != actual.app.bytes()
        || caption && (!same_catalog || matches!(delivery, Delivery::Failed))
    {
        return Response::default();
    }
    let same = netease && system.available && local.available && system.same_song(local);
    if !caption && !same && !system.playing && local.active() && local.exact {
        // Re-enter normal source selection on a new, advancing recording.
        return Response::default();
    }
    if caption && system.active() && !same {
        return Response {
            system: true,
            ..Default::default()
        };
    }
    // A rapid reversal can match the last pre-click sample. Allow the previous
    // command's delayed report to pass before retiring the latest request.
    let pending = !confirmed
        && (elapsed < 360
            || caption && matches!(delivery, Delivery::Queued)
            || actual.playing != target.playing);
    if pending && elapsed >= 1500 {
        return Response::default();
    }
    Response {
        local: caption,
        system: !caption,
        keep_cover: caption && same,
        pending,
        // A confirmed pause no longer needs fast polling or projection.
        // Keep reading that same port while paused so the merge cannot flip
        // the session key when both sources settle or a stale clock advances.
        follow: !pending && !actual.playing,
    }
}

#[repr(C)]
#[derive(Default)]
struct Session {
    until: u64,
    session: u64,
    expected: bool,
    waiting: bool,
    external: bool,
}
#[repr(C)]
#[derive(Default)]
struct Update {
    emit: bool,
    clear: bool,
    paint: bool,
    playing: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_expect(state: &mut Session, now: u64, session: u64, playing: bool) {
    state.until = now.saturating_add(2500);
    state.session = session;
    state.expected = playing;
    state.waiting = true;
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_update_media(
    state: &mut Session,
    now: u64,
    expected_id: Bytes,
    media: &Track,
    external: bool,
) -> Update {
    if !media.available && state.external {
        if external {
            // The player vanished. Clear the view, retaining the short toggle
            // lease in case the same Windows session immediately returns.
            state.external = false;
            return Update {
                emit: true,
                clear: true,
                paint: true,
                playing: false,
            };
        }
        // An empty built-in snapshot never displaces an active external session.
        return Update::default();
    }
    if external && !media.available {
        return Update::default();
    }
    state.external = external;
    state.waiting = state.waiting
        && media.available
        && media.session == state.session
        && media.id.bytes() == expected_id.bytes()
        && media.playing != state.expected
        && now < state.until;
    let playing = if state.waiting {
        state.expected
    } else {
        media.playing
    };
    Update {
        emit: true,
        playing,
        ..Default::default()
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_confirm_media(
    state: &mut Session,
    current: &Track,
    reply: &Track,
) -> bool {
    if !reply.available
        || reply.session != current.session
        || reply.id.bytes() != current.id.bytes()
    {
        return false;
    }
    state.waiting = false;
    true
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_poll_external(
    state: &Session,
    visible: bool,
    available: bool,
    provider: bool,
) -> bool {
    visible && provider && (!available || state.external)
}

#[repr(u32)]
#[derive(Debug, PartialEq)]
enum Target {
    Ignore,
    Local,
    Repeat,
    Skip,
    Seek,
}
#[repr(C)]
struct Control {
    target: Target,
    repeat: i32,
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_control(t: &Track, action: u32, seek: bool, exiting: bool) -> Control {
    use Target::*;
    let target = if exiting || !t.available || (seek && !t.seek) {
        Ignore
    } else if t.caption() {
        Local
    } else if seek {
        if t.estimated { Ignore } else { Seek }
    } else if action == 4 && t.can_repeat {
        Repeat
    } else if matches!(action, 1 | 2) {
        Skip
    } else {
        Ignore
    };
    Control {
        target,
        repeat: t.repeat.wrapping_add(1) % 3,
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_player_action(
    action: u32,
    exiting: bool,
    current: bool,
    same: bool,
) -> u32 {
    if exiting || !current || !same {
        return 0;
    }
    match action {
        1 => 12,
        2 => 13,
        _ => 11,
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_widget_action(action: u32, available: bool, same: bool) -> u32 {
    if !available || !same {
        return 0;
    }
    match action {
        11..=13 => action,
        _ => 0,
    }
}
const _: () =
    assert!(size_of::<Session>() == 24 && size_of::<Update>() == 4 && size_of::<Control>() == 8);
const _: () = assert!(size_of::<Delivery>() == 4 && size_of::<Response>() == 5);

#[cfg(test)]
mod tests {
    use super::super::tests::sample;
    use super::*;

    #[test]
    fn local_click_survives_stale_frames_and_rapid_resume_but_expires() {
        let system = Track {
            available: false,
            ..sample()
        };
        let playing = Track {
            app: Bytes::new("LumaDesk:caption"),
            exact: true,
            ..sample()
        };
        let paused = Track {
            playing: false,
            ..playing
        };
        let follow = |target: &Track, local: &Track, result, elapsed| {
            lens_island_response(target, &system, local, false, true, result, elapsed, false)
        };
        let pause = follow(&paused, &playing, Delivery::Queued, 0);
        assert!(pause.local && pause.pending && !pause.system);
        assert!(follow(&paused, &playing, Delivery::Sent, 650).pending);
        assert!(!follow(&paused, &paused, Delivery::Sent, 650).pending);
        assert!(follow(&playing, &playing, Delivery::Queued, 600).pending);
        assert!(follow(&playing, &playing, Delivery::Sent, 80).pending);
        assert!(follow(&playing, &paused, Delivery::Sent, 280).pending);
        assert!(!follow(&playing, &playing, Delivery::Sent, 400).pending);
        assert_eq!(
            follow(&paused, &playing, Delivery::Sent, 1500),
            Response::default()
        );
        assert_eq!(
            follow(&paused, &playing, Delivery::Failed, 30),
            Response::default()
        );
        for changed in [
            Track {
                id: Bytes::new("K"),
                ..playing
            },
            Track {
                session: 9,
                ..playing
            },
            Track {
                app: Bytes::new("Y"),
                ..playing
            },
            system,
        ] {
            assert_eq!(
                follow(&paused, &changed, Delivery::Sent, 10),
                Response::default()
            );
        }
        assert_eq!(
            lens_island_response(
                &paused,
                &system,
                &playing,
                false,
                false,
                Delivery::Sent,
                10,
                false
            ),
            Response::default()
        );
    }

    #[test]
    fn stale_alternate_clock_cannot_reopen_a_paused_track() {
        let title = [65u16];
        let system = Track {
            title: super::super::Text {
                ptr: title.as_ptr(),
                size: 1,
            },
            playing: false,
            ..sample()
        };
        let local = Track {
            app: Bytes::new("LumaDesk:caption"),
            playing: true,
            ..system
        };
        let result = lens_island_response(
            &system,
            &system,
            &local,
            true,
            true,
            Delivery::Sent,
            500,
            false,
        );
        assert!(result.system && !result.local && result.follow && !result.pending);
        let next = Track {
            exact: true,
            title: Default::default(),
            ..local
        };
        let changed = lens_island_response(
            &system,
            &system,
            &next,
            true,
            false,
            Delivery::Sent,
            650,
            true,
        );
        assert_eq!(changed, Response::default());
        assert!(super::super::lens_island_merge(&system, &next, true).replace);
        let paused = Track {
            playing: false,
            ..local
        };
        let running = Track {
            playing: true,
            ..system
        };
        let result = lens_island_response(
            &paused,
            &running,
            &paused,
            true,
            true,
            Delivery::Sent,
            500,
            false,
        );
        assert!(result.local && result.follow && !result.pending && result.keep_cover);
        let resumed = lens_island_response(
            &paused,
            &system,
            &local,
            true,
            true,
            Delivery::Sent,
            700,
            true,
        );
        assert!(resumed.local && !resumed.follow && !resumed.pending);
        for other in [system, running] {
            let settled = lens_island_response(
                &paused,
                &other,
                &paused,
                true,
                true,
                Delivery::Sent,
                2300,
                true,
            );
            assert!(settled.local && settled.follow && !settled.pending);
        }
        let switched = lens_island_response(
            &paused,
            &running,
            &paused,
            false,
            true,
            Delivery::Queued,
            5,
            false,
        );
        assert!(switched.system && !switched.local && !switched.pending);
    }

    #[test]
    fn optimistic_state_expires_on_confirmation_track_change_or_deadline() {
        let mut state = Session::default();
        let t = sample();
        let other = Track {
            id: Bytes::new("J"),
            ..t
        };
        let unknown = Track {
            available: false,
            ..t
        };
        let update = |s: &mut Session, now, track: &Track, ext| {
            lens_island_update_media(s, now, t.id, track, ext)
        };
        assert!(update(&mut state, 10, &t, true).emit);
        assert!(!update(&mut state, 11, &unknown, false).emit);
        lens_island_expect(&mut state, 100, t.session, false);
        assert!(!update(&mut state, 2599, &t, true).playing);
        assert!(update(&mut state, 2600, &t, true).playing);
        assert!(!state.waiting);
        lens_island_expect(&mut state, 3000, t.session, false);
        assert!(!lens_island_confirm_media(&mut state, &t, &other));
        assert!(state.waiting);
        assert!(update(&mut state, 3001, &other, true).playing);
        assert!(!state.waiting);
        lens_island_expect(&mut state, 4000, t.session, false);
        assert!(lens_island_confirm_media(&mut state, &t, &t));
        assert!(!state.waiting);
        assert!(update(&mut state, 4001, &unknown, true).clear);
        assert!(!state.external);
    }

    #[test]
    fn estimated_seek_requires_the_local_control_port() {
        let mut t = Track {
            estimated: true,
            ..sample()
        };
        assert_eq!(
            lens_island_control(&t, 0, true, false).target,
            Target::Ignore
        );
        t.app = Bytes::new("LumaDesk:caption");
        assert_eq!(
            lens_island_control(&t, 0, true, false).target,
            Target::Local
        );
        t.seek = false;
        assert_eq!(
            lens_island_control(&t, 0, true, false).target,
            Target::Ignore
        );
    }
}

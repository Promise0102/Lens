//! Shared presentation policy for the island and the desktop media widgets.
//! Windows lends strings for one call and executes only the requested effects.
mod cache;
mod catalog;
mod local;
mod timeline;
mod transport;

use super::{Text, display::Bytes, preferences::Writer};

#[repr(C)]
struct Projection {
    peaks: [f32; 16],
    energy: f32,
    project: bool,
    available: bool,
    read: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_project_media(
    current: bool,
    status: u32,
    enabled: bool,
    energy: f64,
    bins: &[f64; 32],
) -> Projection {
    let mut peaks = [0.0_f32; 16];
    if current {
        for (peak, pair) in peaks.iter_mut().zip(bins.chunks_exact(2)) {
            for &n in pair {
                // Preserve the zero baseline, unbounded positive peaks and NaN handling.
                if n as f32 > *peak {
                    *peak = n as f32;
                }
            }
        }
    }
    Projection {
        peaks,
        energy: energy as f32,
        project: current,
        available: current && status != 4,
        read: current && enabled,
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_cue_key(
    id: Bytes,
    count: usize,
    first: Bytes,
    previous: Bytes,
    out: Writer,
) -> bool {
    // Preserve the complete byte key, including empty lyrics and embedded NULs.
    let key = [
        id.bytes(),
        b"#",
        count.to_string().as_bytes(),
        b"#",
        first.bytes(),
    ]
    .concat();
    if previous.bytes() == key {
        return false;
    }
    out.write(&key);
    true
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Track {
    app: Bytes,
    id: Bytes,
    title: Text,
    artist: Text,
    session: u64,
    position: f64,
    duration: f64,
    repeat: i32,
    available: bool,
    playing: bool,
    known: bool,
    estimated: bool,
    exact: bool,
    seek: bool,
    previous: bool,
    toggle: bool,
    next: bool,
    can_repeat: bool,
    cover: bool,
    timed: bool,
    live: bool,
    untimed: bool,
}
impl Track {
    fn caption(&self) -> bool {
        self.app.bytes() == b"LumaDesk:caption"
    }
    fn active(&self) -> bool {
        self.available && self.playing
    }
    fn same_song(&self, other: &Self) -> bool {
        self.title.size != 0
            && self.title.view() == other.title.view()
            && (self.artist.size == 0
                || other.artist.size == 0
                || self.artist.view() == other.artist.view())
    }
}
#[repr(C)]
#[derive(Default)]
struct Merge {
    replace: bool,
    keep_cover: bool,
    copy_identity: bool,
    copy_artist: bool,
    resume: bool,
    copy_time: bool,
    copy_duration: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_merge(s: &Track, local: &Track, netease: bool) -> Merge {
    if !local.available {
        return Merge::default();
    }
    if !s.available || !netease || s.title.size == 0 {
        return Merge {
            replace: netease || !s.active() || local.playing,
            ..Default::default()
        };
    }
    let same = s.same_song(local);
    let advancing = local.playing && local.exact && !s.playing;
    let prefer = same
        && local.toggle
        && local.seek
        && (!s.seek || !s.previous || !s.toggle || !s.next || advancing);
    if prefer || (advancing && !same) {
        return Merge {
            replace: true,
            keep_cover: prefer,
            ..Default::default()
        };
    }
    let copy_time = same && local.known && (!s.known || advancing);
    Merge {
        copy_identity: same,
        copy_artist: same && s.artist.size == 0,
        resume: same && advancing,
        copy_time,
        copy_duration: copy_time && local.duration > 0.,
        ..Default::default()
    }
}

#[repr(C)]
struct Feed {
    attach: bool,
    netease: bool,
    clear: bool,
    visible: bool,
    fast: bool,
    cover: bool,
    enabled: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_feed(
    track: &Track,
    netease: bool,
    player: bool,
    enabled: bool,
    local: bool,
    online: bool,
    key: Bytes,
    title: Text,
    artist: Text,
) -> Feed {
    // Only player identities approved by the Windows filter are eligible.
    let netease = netease || track.caption();
    let attach = enabled && track.available && (netease || player);
    let changed = track.id.bytes() != key.bytes()
        || track.title.view() != title.view()
        || track.artist.view() != artist.view();
    Feed {
        attach,
        netease,
        enabled,
        clear: enabled
            && if attach {
                changed
            } else {
                !key.bytes().is_empty()
            },
        visible: enabled && !attach && local && !track.active(),
        fast: attach && track.playing,
        cover: enabled && online && track.available,
    }
}
#[repr(C)]
struct Lookup {
    source: Bytes,
    missing: bool,
    lookup: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_lookup(cues: bool, pending: bool, online: bool, known: bool) -> Lookup {
    let missing = !cues && !pending && !online;
    let source = if cues {
        "local"
    } else if missing {
        "nomatch"
    } else if known {
        "waiting"
    } else {
        "timing"
    };
    Lookup {
        source: Bytes::new(source),
        missing,
        lookup: !cues && !pending && online,
    }
}
#[repr(C)]
struct Timing {
    visible: bool,
    from_log: bool,
    use_duration: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_timing(
    track: &Track,
    netease: bool,
    local: bool,
    cues: bool,
    matched: bool,
) -> Timing {
    Timing {
        visible: netease && local && (!track.known || !cues),
        from_log: track.estimated && track.exact,
        use_duration: matched && cues && track.duration <= 0.,
    }
}
#[repr(C)]
struct Source {
    label: Bytes,
    estimated: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_caption_source(track: &Track, from_log: bool, status: Bytes) -> Source {
    let estimated = track.estimated || (from_log && track.known);
    let label = if track.live {
        Bytes::new("live")
    } else if estimated && track.timed {
        Bytes::new(if status.bytes() == b"local" {
            "local"
        } else {
            "online"
        })
    } else if track.untimed {
        Bytes::new("timing")
    } else {
        status
    };
    Source { label, estimated }
}

#[unsafe(no_mangle)]
extern "C" fn lens_island_media_summary(track: &Track, previous: &mut u32, out: Writer) {
    // Diagnostics see transition flags only. Never log identifiers, titles or URLs.
    let flags = [
        track.playing,
        track.known,
        track.exact,
        track.cover,
        track.timed,
    ];
    let state = if !track.available {
        u32::MAX
    } else {
        flags
            .iter()
            .enumerate()
            .fold(0, |bits, (i, &flag)| bits | (u32::from(flag) << i))
    };
    if *previous == state {
        return;
    }
    *previous = state;
    if !track.available {
        out.write(b"available=no");
    } else {
        let [playing, timeline, record, cover, timed] = flags.map(|b| if b { "yes" } else { "no" });
        out.write(format!("record={record} playing={playing} timeline={timeline} cover={cover} timedLyrics={timed}").as_bytes());
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Refresh {
    exiting: bool,
    running: bool,
    idle: bool,
    hide_fullscreen: bool,
    captions: bool,
    widget: bool,
    fast: bool,
    responding: bool,
}
#[repr(C)]
struct Poll {
    period: u32,
    island: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_media_poll(r: Refresh) -> Poll {
    let island = !r.exiting && r.running;
    let period = if r.idle {
        if !island || (r.hide_fullscreen && !r.captions) {
            0
        } else if r.fast {
            800
        } else {
            2000
        }
    } else if !r.exiting && (island || r.widget) {
        if island && r.fast { 400 } else { 1000 }
    } else {
        0
    };
    Poll {
        period: if island && r.responding {
            period.min(80)
        } else {
            period
        },
        island,
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_widget_refresh(
    idle: bool,
    visible: bool,
    now: u64,
    next: &mut u64,
) -> bool {
    if idle || !visible || now < *next {
        return false;
    }
    *next = now.saturating_add(900);
    true
}

#[repr(C)]
struct Widget {
    duration: f64,
    position: f64,
    status: u32,
    available: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_media_widget(t: &Track) -> Widget {
    Widget {
        duration: if t.duration.is_finite() && t.duration > 0. {
            t.duration
        } else {
            0.
        },
        position: if t.known && t.position.is_finite() {
            t.position.max(0.)
        } else {
            0.
        },
        status: if t.playing { 2 } else { 3 },
        available: t.available
            && !t.app.bytes().is_empty()
            && (1..=128).contains(&t.id.bytes().len()),
    }
}
const _: () = assert!(
    size_of::<Projection>() == 72
        && size_of::<Track>() == 112
        && size_of::<Merge>() == 7
        && size_of::<Feed>() == 7
        && size_of::<Lookup>() == 24
        && size_of::<Timing>() == 3
        && size_of::<Source>() == 24
        && size_of::<Refresh>() == 8
        && size_of::<Poll>() == 8
        && size_of::<Widget>() == 24
);

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn sample() -> Track {
        Track {
            app: Bytes::new("X"),
            id: Bytes::new("I"),
            title: Text::default(),
            artist: Text::default(),
            session: 2,
            position: 1.,
            duration: 5.,
            repeat: -1,
            available: true,
            playing: true,
            known: true,
            estimated: false,
            exact: false,
            seek: true,
            previous: true,
            toggle: true,
            next: true,
            can_repeat: false,
            cover: false,
            timed: false,
            live: false,
            untimed: false,
        }
    }
    #[test]
    fn merges_only_a_matching_player_or_an_advancing_exact_item() {
        let text = [33u16];
        let title = Text {
            ptr: text.as_ptr(),
            size: 1,
        };
        let mut system = Track {
            title,
            known: false,
            ..sample()
        };
        let local = Track {
            title,
            exact: true,
            ..sample()
        };
        let matched = lens_island_merge(&system, &local, true);
        assert!(
            !matched.replace && matched.copy_identity && matched.copy_time && matched.copy_duration
        );
        system.seek = false;
        assert!(lens_island_merge(&system, &local, true).keep_cover);
        let other = Track {
            title: Text::default(),
            ..local
        };
        assert!(!lens_island_merge(&system, &other, true).replace);
        system.playing = false;
        let switched = lens_island_merge(&system, &other, true);
        assert!(switched.replace && !switched.keep_cover);
    }
    #[test]
    fn missing_or_unapproved_sources_never_start_an_online_lookup() {
        let t = sample();
        let empty = Text::default();
        let browser = lens_island_feed(
            &t,
            false,
            false,
            true,
            true,
            true,
            Bytes::new("x"),
            empty,
            empty,
        );
        assert!(!browser.attach && !browser.visible && browser.clear);
        let disabled = lens_island_feed(
            &t,
            true,
            true,
            false,
            true,
            false,
            Bytes::new("x"),
            empty,
            empty,
        );
        assert!(!disabled.attach && !disabled.visible && !disabled.cover);
        assert!(lens_island_lookup(false, false, false, true).missing);
        assert!(!lens_island_lookup(false, true, true, true).lookup);
        assert!(!lens_island_lookup(true, false, true, true).lookup);
        assert!(lens_island_lookup(false, false, true, false).lookup);
        let log = Track {
            estimated: true,
            exact: true,
            ..t
        };
        let p = lens_island_timing(&log, true, true, false, false);
        assert!(p.visible && p.from_log && !p.use_duration);
        let live = Track {
            live: true,
            timed: true,
            ..t
        };
        let result = lens_island_caption_source(&live, true, Bytes::new("local"));
        assert!(result.estimated);
        assert_eq!(result.label.string(), "live");
    }
    #[test]
    fn hidden_game_island_parks_even_when_widgets_are_visible() {
        let mut r = Refresh {
            exiting: false,
            running: true,
            idle: true,
            hide_fullscreen: true,
            captions: false,
            widget: true,
            fast: true,
            responding: true,
        };
        assert_eq!(lens_island_media_poll(r).period, 0);
        r.captions = true;
        assert_eq!(lens_island_media_poll(r).period, 80);
        r.responding = false;
        assert_eq!(lens_island_media_poll(r).period, 800);
        r.idle = false;
        r.running = false;
        assert_eq!(lens_island_media_poll(r).period, 1000);
        r.exiting = true;
        assert_eq!(lens_island_media_poll(r).period, 0);
    }
}

//! Pure transitions for the desktop island. The host keeps ownership of text,
//! raster caches, callback leases and file handles between synchronous calls.
pub(super) mod controls;
use super::{Text, display::Bytes, lens_line_progress, offset_time};

#[repr(C)]
#[derive(Default, Copy, Clone)]
struct Caption {
    start: f64,
    end: f64,
    now: f64,
    changed: u64,
    since: u64,
    paused: u64,
    checked: u64,
    progress: f32,
    previous: f32,
    live: bool,
    motion: bool,
    ink: bool,
}
impl Caption {
    fn rolling(&self, now: u64, playing: bool, duration: f32) -> bool {
        self.changed != 0
            && self.motion
            && playing
            && now.wrapping_sub(self.changed) < duration as u64
    }
}
#[repr(C)]
struct Line {
    current: Text,
    expected: Text,
    text: Text,
    next: Text,
    start: f64,
    end: f64,
    position: f64,
    time: u64,
    offset: i32,
    duration: f32,
    live: bool,
    playing: bool,
    dragging: bool,
    style_changed: bool,
    cues_changed: bool,
}
#[repr(C)]
struct Refresh {
    change: bool,
    roll: bool,
    drop_previous: bool,
    reflow: bool,
    measure: bool,
    next: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_track_line(s: &mut Caption, line: &Line) -> Refresh {
    s.now = offset_time(line.position, line.offset);
    let change =
        line.current.view() != line.text.view() || line.live != s.live || line.start != s.start;
    let adjacent = line.live
        || line.start >= s.start
            && s.now - line.start < 0.48
            && (line.expected.size == 0 || line.expected.view() == line.text.view());
    let roll = change
        && !line.dragging
        && line.current.size != 0
        && line.text.size != 0
        && line.playing
        && s.motion
        && adjacent;
    if change {
        s.previous = s.progress;
        s.progress = 0.;
        s.start = line.start;
        s.live = line.live;
        s.changed = if roll { line.time } else { 0 };
        s.since = line.time;
        s.paused = if line.playing { 0 } else { line.time };
        s.ink = false;
    }
    s.end = line.end;
    let expired = s.changed != 0 && !s.rolling(line.time, line.playing, line.duration);
    if expired {
        s.changed = 0
    }
    if !s.live {
        s.progress = lens_line_progress(s.now, s.start, s.end);
    }
    let reflow = change || line.style_changed;
    Refresh {
        change,
        roll,
        drop_previous: change && !roll || expired,
        reflow,
        measure: reflow || line.cues_changed,
        next: line.expected.view() != line.next.view(),
    }
}
#[repr(C)]
struct Phase {
    elapsed: u64,
    phase: f32,
    rolling: bool,
    lookahead: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_line_phase(
    s: &Caption,
    now: u64,
    playing: bool,
    duration: f32,
    compact: bool,
    next: bool,
) -> Phase {
    let rolling = s.rolling(now, playing, duration);
    let end = if s.paused == 0 { now } else { s.paused };
    let elapsed = if s.live { end.wrapping_sub(s.since) } else { 0 };
    let phase = if rolling {
        (now.wrapping_sub(s.changed) as f32 / duration).clamp(0., 1.)
    } else {
        1.
    };
    let lookahead =
        compact && s.motion && playing && !s.live && next && s.end > s.now && s.end - s.now < 0.12;
    Phase {
        elapsed,
        phase,
        rolling,
        lookahead,
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_caption_size(size: i32, compact: bool, full: bool) -> f32 {
    let size = size.clamp(11, 17) as f32;
    if compact {
        size + 1.5
    } else if full {
        (size + 3.5).min(19.)
    } else {
        size
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_motion_due(s: &mut Caption, now: u64) -> bool {
    if s.checked != 0 && now.wrapping_sub(s.checked) < 500 {
        return false;
    }
    s.checked = now;
    true
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_follow_line(
    s: &Caption,
    dragging: bool,
    has_text: bool,
    measured: bool,
) -> f64 {
    if !dragging && !s.live && has_text && measured {
        s.start
    } else {
        -1.
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_caption_ink(
    s: &mut Caption,
    drawn: bool,
    progress: f32,
    moving: bool,
) -> bool {
    if !drawn {
        return false;
    }
    s.progress = progress;
    std::mem::replace(&mut s.ink, moving) != moving
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Frame {
    app: Bytes,
    id: Bytes,
    catalog: Bytes,
    title: Text,
    artist: Text,
    session: u64,
    position: f64,
    duration: f64,
    offset: i32,
    playing: bool,
    known: bool,
    available: bool,
    seek: bool,
    captions: bool,
    fullscreen: bool,
}
#[repr(C)]
#[derive(Default)]
struct Context {
    now: u64,
    estimated: f64,
    scrub: f64,
    expanded: bool,
    single: bool,
    compact: bool,
    widgets: bool,
    media: bool,
    overlay: bool,
    art_change: bool,
    pressed: bool,
    auto_hide: bool,
    pause_until: u64,
}
#[repr(C)]
struct Update {
    scrub: bool,
    release: bool,
    fade: bool,
    track: bool,
    play: bool,
    art: bool,
    layer: bool,
    clear: bool,
    pause: bool,
    activity: bool,
    animate: bool,
    pause_until: u64,
}
const PAUSE_HOLD_MS: u64 = 2000;

// An exact local recording can also be identified through the NetEase SMTC
// session. Only the visual pause can cross this boundary, never a gesture.
fn same_recording_handoff(old: &Frame, next: &Frame) -> bool {
    let (local, system) = match (old.app.bytes(), next.app.bytes()) {
        (b"LumaDesk:caption", _) => (old, next),
        (_, b"LumaDesk:caption") => (next, old),
        _ => return false,
    };
    let catalog = local.catalog.bytes();
    old.available
        && next.available
        && catalog.starts_with(b"netease:")
        && catalog.len() > b"netease:".len()
        && catalog == system.catalog.bytes()
        && local.title.size != 0
        && local.title.view() == system.title.view()
        && (local.artist.size == 0
            || system.artist.size == 0
            || local.artist.view() == system.artist.view())
        && system
            .app
            .bytes()
            .rsplit(|&b| matches!(b, b'/' | b'\\'))
            .next()
            .is_some_and(|name| {
                name.split(|b| b.is_ascii() && !b.is_ascii_alphanumeric())
                    .any(|token| {
                        token.eq_ignore_ascii_case(b"cloudmusic")
                            || token.eq_ignore_ascii_case(b"neteasecloudmusic")
                            || token == "网易云音乐".as_bytes()
                    })
            })
}

#[unsafe(no_mangle)]
extern "C" fn lens_island_pause_delay(until: u64, now: u64) -> u32 {
    until.saturating_sub(now).min(PAUSE_HOLD_MS) as u32
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_window_update(
    s: &mut Caption,
    old: &Frame,
    next: &Frame,
    c: &Context,
) -> Update {
    let changed = old.session != next.session
        || old.id.bytes() != next.id.bytes()
        || old.app.bytes() != next.app.bytes()
        || old.title.view() != next.title.view()
        || old.artist.view() != next.artist.view()
        || !old.catalog.bytes().is_empty()
            && !next.catalog.bytes().is_empty()
            && old.catalog.bytes() != next.catalog.bytes();
    let toggled = old.playing != next.playing;
    let handoff = changed
        && !next.playing
        && (old.playing || c.pause_until > c.now)
        && same_recording_handoff(old, next);
    let new_recording = changed && !handoff;
    // The grace period belongs to a playing -> paused edge of this recording.
    // Neither polling, a lyric cache miss, nor a late timer can restart it.
    let pause_until = if new_recording || !next.available || next.playing {
        0
    } else if old.available && old.playing {
        c.now.saturating_add(PAUSE_HOLD_MS)
    } else if c.pause_until > c.now {
        c.pause_until
    } else {
        0
    };
    let compact = next.available && (next.playing || pause_until != 0);
    let seek = old.known
        && next.known
        && ((c.estimated - next.position).abs() >= 1.5
            || !next.playing && next.position + 0.12 < old.position);
    // The collapsed presentation borrows the last measured line throughout
    // the hold and exit. Keep the expanded scrubber live even while paused.
    let clear = new_recording
        || !next.available
        || (next.playing || c.expanded) && (seek || old.offset != next.offset || !next.captions);
    let pause = !clear && toggled && !next.playing;
    if pause {
        s.paused = c.now;
        s.changed = 0;
        s.ink = false;
    } else if !clear && toggled && s.paused != 0 {
        s.since = s.since.wrapping_add(c.now.wrapping_sub(s.paused));
        s.paused = 0;
    }
    let resized = old.captions != next.captions
        || c.widgets && (old.title.size == 0) != (next.title.size == 0);
    let layer = (old.playing && old.captions) != (next.playing && next.captions)
        || old.fullscreen != next.fullscreen;
    let animate_media = !c.overlay && next.available;
    Update {
        scrub: changed || !next.seek || (next.position - next.duration * c.scrub).abs() < 1.5,
        release: (changed || !next.available) && c.pressed,
        fade: !c.expanded && c.compact != compact && (!changed || compact),
        track: animate_media && new_recording && c.media,
        play: animate_media && toggled && c.expanded,
        art: animate_media && c.art_change && (next.playing || c.expanded),
        layer,
        clear,
        pause,
        activity: changed || toggled,
        animate: resized || layer || toggled || c.compact != compact || changed && c.auto_hide,
        pause_until,
    }
}
#[repr(C)]
struct Seek {
    until: u64,
    position: f64,
    send: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_seek_release(
    now: u64,
    duration: f64,
    fraction: f32,
    expanded: bool,
    detail: bool,
    music: bool,
    workspace: bool,
    enabled: bool,
) -> Seek {
    let send = expanded && !detail && music && !workspace && enabled;
    Seek {
        until: now.wrapping_add(1800),
        position: duration * fraction as f64,
        send,
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_scrubbing(pressed: bool, until: u64, now: u64, enabled: bool) -> bool {
    enabled && (pressed || now < until)
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_app_label(
    app: Bytes,
    name: Text,
    english: bool,
    ctx: *mut super::c_void,
    emit: extern "C" fn(*mut super::c_void, Text),
) {
    let local = |en: &'static str, zh: &'static str| if english { en } else { zh };
    let value = match app.bytes() {
        b"LumaDesk:preview" => local("Preview", "预览"),
        b"" => "Lens",
        _ => match String::from_utf16_lossy(name.view()).as_str() {
            "cloudmusic.exe" => local("NetEase Music", "网易云音乐"),
            "qqmusic.exe" => local("QQ Music", "QQ 音乐"),
            "spotify.exe" => "Spotify",
            "kugou.exe" => "酷狗音乐",
            "kwmusic.exe" => "酷我音乐",
            "msedge.exe" => "Edge",
            _ if name.size > 4 => {
                return emit(
                    ctx,
                    Text {
                        ptr: name.ptr,
                        size: name.size - 4,
                    },
                );
            }
            _ => local("Media", "媒体播放"),
        },
    };
    let units = super::paint::wide(value);
    emit(
        ctx,
        Text {
            ptr: units.as_ptr(),
            size: units.len(),
        },
    )
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_valid_edges(edge: f32, begin: f32, end: f32) -> bool {
    !(begin < edge - 0.25 || end < begin)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn frame(playing: bool) -> Frame {
        Frame {
            app: Bytes::new("player"),
            id: Bytes::new("song"),
            catalog: Bytes::new(""),
            title: view(&[65]),
            artist: Text::default(),
            session: 7,
            position: 12.,
            duration: 90.,
            offset: 0,
            playing,
            known: true,
            available: true,
            seek: true,
            captions: true,
            fullscreen: false,
        }
    }
    #[test]
    fn pause_holds_once_freezes_the_last_cue_and_rejects_stale_timers() {
        assert_eq!(std::mem::size_of::<Context>(), 48);
        assert_eq!(std::mem::size_of::<Update>(), 24);
        let mut s = Caption {
            live: true,
            now: 12.,
            since: 500,
            changed: 970,
            progress: 0.45,
            motion: true,
            ink: true,
            ..Default::default()
        };
        let mut c = Context {
            now: 1000,
            estimated: 12.,
            compact: true,
            ..Default::default()
        };
        let mut paused = frame(false);
        let hold = lens_island_window_update(&mut s, &frame(true), &paused, &c);
        assert!(hold.pause && !hold.fade && !hold.clear);
        assert!(!s.ink && s.changed == 0);
        assert_eq!(hold.pause_until, 3000);
        c.pause_until = hold.pause_until;
        c.now = 2999;
        let mut stale = paused;
        stale.captions = false;
        stale.position = 0.;
        let poll = lens_island_window_update(&mut s, &paused, &stale, &c);
        assert!(!poll.pause && !poll.fade && !poll.clear);
        assert_eq!(poll.pause_until, hold.pause_until);
        assert_eq!(lens_island_pause_delay(hold.pause_until, c.now), 1);
        let line = lens_island_line_phase(&s, c.now, false, 380., true, true);
        assert!(!line.rolling && !line.lookahead);
        assert_eq!((line.elapsed, s.now, s.progress), (500, 12., 0.45));
        c.now = 3000;
        assert_eq!(lens_island_pause_delay(hold.pause_until, c.now), 0);
        let expired = lens_island_window_update(&mut s, &paused, &paused, &c);
        assert!(expired.fade && expired.animate && expired.pause_until == 0);
        c.pause_until = 0;
        c.compact = false;
        c.now = 6000;
        let resume = lens_island_window_update(&mut s, &paused, &frame(true), &c);
        assert!(resume.fade && resume.animate);
        assert_eq!(
            lens_island_line_phase(&s, 6030, true, 380., true, true).elapsed,
            530
        );
        paused.captions = false;
        c.compact = true;
        let second = lens_island_window_update(&mut s, &frame(true), &paused, &c);
        assert_eq!(lens_island_pause_delay(second.pause_until, 6050), 1950);
    }
    #[test]
    fn external_pause_handoff_retains_the_cue_but_cancels_press() {
        let local = Frame {
            app: Bytes::new("LumaDesk:caption"),
            id: Bytes::new("caption:abc"),
            catalog: Bytes::new("netease:100"),
            artist: view(&[66]),
            session: 51,
            ..frame(true)
        };
        let system = Frame {
            app: Bytes::new("cloudmusic.exe"),
            id: Bytes::new("smtc:abc"),
            session: 92,
            playing: false,
            ..local
        };
        let mut s = Caption::default();
        let mut c = Context {
            now: 30100,
            compact: true,
            media: true,
            pressed: true,
            ..Default::default()
        };
        let hold = lens_island_window_update(&mut s, &local, &system, &c);
        assert!(hold.pause && !hold.clear && !hold.track && hold.scrub && hold.release);
        assert_eq!(hold.pause_until, 32100);
        c.now += 350;
        c.pause_until = hold.pause_until;
        let back = Frame {
            playing: false,
            artist: Text::default(),
            ..local
        };
        let again = lens_island_window_update(&mut s, &system, &back, &c);
        assert!(again.release && !again.clear && !again.pause);
        assert_eq!(again.pause_until, hold.pause_until);
        for changed in [
            Frame {
                app: Bytes::new("othercloudmusic.exe"),
                ..system
            },
            Frame {
                catalog: Bytes::new(""),
                ..system
            },
            Frame {
                catalog: Bytes::new("netease:101"),
                ..system
            },
            Frame {
                title: view(&[67]),
                ..system
            },
            Frame {
                artist: view(&[67]),
                ..system
            },
            Frame {
                app: local.app,
                ..system
            },
        ] {
            let stop = lens_island_window_update(&mut s, &local, &changed, &c);
            assert!(stop.clear && stop.release && !stop.pause && stop.pause_until == 0);
        }
    }
    #[test]
    fn no_hold_on_startup_resume_or_replacement() {
        let mut s = Caption::default();
        let mut c = Context {
            now: 10,
            estimated: 12.,
            ..Default::default()
        };
        let paused = frame(false);
        assert_eq!(
            lens_island_window_update(&mut s, &paused, &paused, &c).pause_until,
            0
        );
        c.compact = true;
        c.overlay = true;
        c.pause_until = 2010;
        let resume = lens_island_window_update(&mut s, &paused, &frame(true), &c);
        assert!(!resume.fade && resume.pause_until == 0);
        for next in [
            Frame {
                session: 8,
                ..paused
            },
            Frame {
                id: Bytes::new("other"),
                ..paused
            },
            Frame {
                title: view(&[66]),
                ..paused
            },
            Frame {
                available: false,
                ..paused
            },
        ] {
            let change = lens_island_window_update(&mut s, &paused, &next, &c);
            assert!(change.clear && !change.pause && change.pause_until == 0);
            assert_eq!(
                lens_island_window_update(&mut s, &frame(true), &next, &c).pause_until,
                0
            );
        }
    }
    fn view(chars: &[u16]) -> Text {
        Text {
            ptr: chars.as_ptr(),
            size: chars.len(),
        }
    }
    #[test]
    fn adjacent_roll_expires_and_scrub_snaps() {
        let mut s = Caption {
            motion: true,
            progress: 0.4,
            ..Caption::default()
        };
        let mut line = Line {
            current: view(&[65]),
            expected: view(&[66]),
            text: view(&[66]),
            next: view(&[67]),
            start: 1.,
            end: 3.,
            position: 1.1,
            time: 1000,
            offset: 0,
            duration: 380.,
            live: false,
            playing: true,
            dragging: false,
            style_changed: false,
            cues_changed: false,
        };
        assert!(lens_island_track_line(&mut s, &line).roll);
        assert_eq!(s.previous, 0.4);
        assert!(lens_island_line_phase(&s, 1379, true, 380., true, true).rolling);
        assert!(!lens_island_line_phase(&s, 1380, true, 380., true, true).rolling);
        line.dragging = true;
        assert!(lens_island_track_line(&mut s, &line).drop_previous);
        line.dragging = false;
        line.position = 1.5;
        assert!(!lens_island_track_line(&mut s, &line).roll);
        line.position = 1.0;
        line.expected = view(&[67]);
        assert!(!lens_island_track_line(&mut s, &line).roll);
        line.live = true;
        line.playing = false;
        lens_island_track_line(&mut s, &line);
        assert_eq!(
            lens_island_line_phase(&s, 2000, false, 400., true, true).elapsed,
            0
        );
    }
}

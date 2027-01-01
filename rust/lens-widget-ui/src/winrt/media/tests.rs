//! Synthetic SMTC policy and playback worker tests. Never activate a manager,
//! send a command to a player or depend on a real desktop.
use super::{
    source::{Kind::*, *},
    state::{Request, Timeline},
    *,
};

#[test]
fn stable_msvc_session_and_track_keys() {
    // Captured with x64 std::hash<std::wstring> before replacing the provider.
    assert_eq!(
        track_hash("歌名💜\n原唱".encode_utf16()),
        17020413966795068082
    );
    assert_eq!(
        track_hash("cloudmusic.exe".encode_utf16()),
        16122175380508753123
    );
}

#[test]
fn complete_application_ids_and_authority_not_song_names() {
    for app in [
        "Douyin.EXE",
        "DouYin",
        r"C:\Tools\Douyin.exe",
        "ByteDance.Douyin_123abc!App",
        "com.ss.android.ugc.aweme",
        "com.ss.iphone.ugc.aweme",
        "com.bytedance.douyin.pc",
        "抖音",
        "抖音电脑版.exe",
        "字节跳动.抖音_abc!App",
        "https://live.douyin.com/room",
    ] {
        assert!(filtered(app, "session", [""; 4], Unknown), "{app}");
    }
    for app in [
        "DouyinMusic.exe",
        "NotDouyin.exe",
        "抖音音乐.exe",
        r"C:\Douyin\Music.exe",
        "QQMusic.exe",
        "CloudMusic",
        "Chrome",
        "Microsoft.MicrosoftEdge_12345!App",
        "Firefox.exe",
    ] {
        assert!(
            !filtered(app, "我在抖音听到的歌", ["歌手", "", "", ""], Unknown),
            "{app}"
        );
    }
    assert!(!filtered(
        "cloudmusic.exe",
        "抖音",
        ["抖音", "", "", ""],
        Unknown
    ));
    assert!(!filtered("chrome.exe", "抖音", [""; 4], Unknown));
    assert!(!filtered("chrome.exe", "曲名 - 抖音", [""; 4], Music));
    assert!(filtered("Chrome", "演示视频 - 抖音", [""; 4], Video));
    assert!(filtered(
        "MSEdge",
        "演示页面",
        ["www.DOUYIN.COM", "", "", ""],
        Unknown
    ));
    assert!(filtered(
        "firefox.exe",
        "演示页面",
        ["", "https://v.douyin.com/x", "", ""],
        Unknown
    ));
    assert!(filtered(
        "chrome.exe",
        "演示页面",
        ["", "", "抖音 - 记录美好生活", ""],
        Unknown
    ));
    assert!(filtered(
        "msedge.exe",
        "演示页面",
        ["", "", "", "抖音"],
        Unknown
    ));
    assert!(!filtered(
        "Firefox",
        "演示",
        [
            "https://notdouyin.com",
            "https://douyin.com.fake",
            "https://unrelated.example/?redirect=https://douyin.com",
            "https://douyin.com@unrelated.example"
        ],
        Unknown
    ));
    for id in [
        "QQMusic.exe",
        "SpotifyAB.SpotifyMusic_abcd!Spotify",
        "AppleMusic.exe",
        "KuGou.exe",
        "SodaMusic.exe",
    ] {
        assert!(lyric_player(id));
    }
    for id in [
        "QQ.exe",
        "NotQQMusic.exe",
        "Chrome",
        "Douyin.QQMusic",
        "Browser.Spotify",
        "Video.exe",
    ] {
        assert!(!lyric_player(id));
    }
    assert!(
        rank("cloudmusic.exe", Unknown, true, false, false)
            > rank("Chrome", Video, true, true, true)
    );
    assert!(
        rank("example", Music, true, false, false)
            > rank("cloudmusic.exe", Music, false, true, true)
    );
    assert!(rank("example", Image, true, true, true) < 0);
    for app in [
        "网易云音乐",
        "Netease.CloudMusic_app!ID",
        r"D:\Music\NetEaseCloudMusic.EXE",
    ] {
        assert!(netease(app));
    }
    for app in ["", "NotCloudMusic", "CloudMusic2", r"D:\CloudMusic\QQ.exe"] {
        assert!(!netease(app));
    }
    assert!(!netease(&format!("{}!CloudMusic", "💜".repeat(252))));
}

fn sample(session: u64, id: &str) -> Record {
    Record {
        target: Target {
            session,
            id: id.into(),
        },
        playing: true,
        at: 100,
        rate: 1.,
        timeline: Timeline::read(180., 35., 0., true, true),
        caps: Caps {
            seek: true,
            repeat: true,
            repeat_mode: 0,
            previous: true,
            next: true,
            play: true,
            pause: true,
            toggle: false,
        },
        ..Record::default()
    }
}
fn mailbox() -> State {
    let mut s = State::default();
    s.publish(Some(sample(8, "track")), 100, 0);
    s
}
fn target8() -> Target {
    sample(8, "track").target
}
#[test]
fn only_issue_supported_commands_to_same_track_on_same_held_session() {
    for action in [
        Action::Playing(true),
        Action::Playing(false),
        Action::Previous,
        Action::Next,
        Action::Seek(2.5),
        Action::Repeat(2),
    ] {
        let r = Request {
            action,
            target: target8(),
            at: 1,
            revision: 1,
        };
        let row = sample(8, "track");
        assert!(r.matches(&row, 401));
        assert!(!r.matches(&sample(3, "track"), 401));
        assert!(!r.matches(&sample(8, "next"), 401));
        assert!(!r.matches(&row, 3002));
        assert!(!r.matches(
            &Record {
                caps: Caps::default(),
                ..row
            },
            401
        ));
        // A removed or now filtered session never reaches dispatch.
        assert!(!provider::allowed(r.target.session, 8, false));
        assert!(filtered("Chrome", "演示视频 - 抖音", [""; 4], Video));
        assert!(provider::allowed(r.target.session, 8, true));
    }
    assert_eq!(
        Timeline::seek(2.5, 5000000, 125000000, 0, 0),
        Some(30000000)
    );
    assert_eq!(Timeline::seek(-2.5, 0, 125000000, 0, 0), None);
    assert_eq!(Timeline::seek(3., 0, 125000000, 0, 25000000), None);
    assert_eq!(Timeline::seek(f64::INFINITY, 0, 125000000, 0, 0), None);
    assert_eq!(Timeline::seek(3., i64::MAX - 1, i64::MAX, 0, 0), None);
    for n in -1..=3 {
        assert_eq!(
            mailbox()
                .accept(Action::Repeat(n), target8(), 101)
                .is_some(),
            (0..=2).contains(&n)
        );
    }
}

#[test]
fn timeline_preserves_unknown_length_and_rejects_bad_stamps() {
    let absent = Timeline::read(0., 0., 13438700000., false, true);
    assert!(!absent.known && absent.position == 0.);
    let incomplete = Timeline::read(0., 35., 0.25, true, true);
    assert!(incomplete.known && incomplete.position == 35.25 && incomplete.duration == 0.);
    assert_eq!(Timeline::read(180., 35., 100., true, false).position, 35.);
    assert_eq!(Timeline::read(180., 179.5, 1., true, true).position, 180.);
    assert!(!Timeline::read(180., 0., 0., false, true).known);
    assert!(!Timeline::read(0., f64::INFINITY, 0., true, true).known);
    assert!(!Timeline::read(0., 35., -10., true, true).known);
    assert_eq!(Timeline::read(0., 35., -0.1, true, true).position, 35.);
}

#[test]
fn rapid_reverse_ignores_stale_read_and_expires_without_a_reply() {
    let mut s = mailbox();
    let pause = s.accept(Action::Playing(false), target8(), 101).unwrap();
    let paused = s.snapshot(102, true).unwrap();
    assert!(!paused.playing);
    assert_eq!(paused.timeline.position, 35.);
    let play = s.accept(Action::Playing(true), target8(), 102).unwrap();
    assert_eq!(s.queue.len(), 1);
    assert!(!s.current(&pause, 103));
    s.publish(Some(sample(8, "track")), 104, pause.revision);
    assert!(s.current(&play, 105));
    let mut stale = sample(8, "track");
    stale.playing = false;
    s.publish(Some(stale.clone()), 106, pause.revision);
    assert!(s.snapshot(106, true).unwrap().playing);
    s.publish(Some(sample(8, "track")), 107, play.revision);
    assert!(!s.current(&play, 108));
    s.publish(Some(stale.clone()), 109, play.revision);
    assert!(!s.snapshot(110, true).unwrap().playing);
    let retry = s.accept(Action::Playing(true), target8(), 111).unwrap();
    assert!(s.snapshot(2610, true).unwrap().playing);
    assert!(!s.snapshot(2611, true).unwrap().playing);
    assert!(!s.current(&retry, 2611));
    assert!(s.snapshot(3110, true).is_none());
}
#[test]
fn queue_preserves_skips_coalesces_adjustments_and_stops_on_shutdown() {
    let mut s = mailbox();
    for v in [1., 2., 3.] {
        s.accept(Action::Seek(v), target8(), 101).unwrap();
    }
    assert_eq!(s.queue.len(), 1);
    assert_eq!(s.queue[0].action, Action::Seek(3.));
    for v in [f64::NAN, -1., 181.] {
        assert!(s.accept(Action::Seek(v), target8(), 101).is_none());
    }
    for _ in 1..32 {
        s.accept(Action::Next, target8(), 102).unwrap();
    }
    assert!(s.accept(Action::Playing(false), target8(), 103).is_none());
    assert!(s.snapshot(103, true).unwrap().playing);
    s.queue.clear();
    let play = s.accept(Action::Playing(false), target8(), 104).unwrap();
    s.publish(Some(sample(8, "new")), 105, play.revision);
    assert!(!s.current(&play, 106));
    assert!(s.accept(Action::Previous, target8(), 107).is_none());
    s.stop = true;
    assert!(s.snapshot(108, true).is_none());
    assert!(
        s.accept(Action::Next, sample(8, "new").target, 109)
            .is_none()
    );
}
#[test]
fn lyric_probe_never_retargets_controls_or_leases_stale_positions() {
    let mut s = mailbox();
    s.netease = Some(sample(44, "passive"));
    assert_eq!(s.passive(2100).unwrap().timeline.position, 37.);
    assert!(s.passive(2101).is_none());
    assert_eq!(s.snapshot(1200, true).unwrap().target, target8());
    s.netease.as_mut().unwrap().timeline.position = 180.;
    assert_eq!(s.passive(350).unwrap().timeline.position, 180.);
    assert!(s.passive(351).is_none());
}

#[test]
fn retained_port_release_late_event_and_borrowed_snapshot() {
    use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
    static OPS: AtomicU32 = AtomicU32::new(0);
    extern "C" fn callback(_: usize, op: u32) -> bool {
        OPS.fetch_or(1 << op, SeqCst);
        true
    }
    let client = Client::default();
    let held = client.shared.clone();
    lens_smtc_wake(&client, 1, callback);
    held.playback_changed();
    assert!(held.lock().changed);
    held.notify(1);
    assert_eq!(OPS.load(SeqCst), 3);
    held.lock().changed = false;
    drop(client);
    assert_eq!(OPS.swap(0, SeqCst), 7);
    held.playback_changed();
    assert_eq!(OPS.load(SeqCst), 0);
    assert!(!held.lock().changed);
    assert!(held.lock().stop);
    assert_eq!(size_of::<Caps>(), 16);
    assert_eq!(size_of::<View>(), 128);
    assert_eq!(std::mem::offset_of!(View, caps), 104);
}

#[test]
fn disabled_worker_cannot_route_an_action_by_malformed_or_missing_id() {
    extern "C" fn write(output: *mut c_void, view: &View) {
        unsafe { *output.cast::<bool>() = view.playing };
    }
    let client = Client::default();
    client
        .shared
        .lock()
        .publish(Some(sample(8, "track")), now(), 0);
    let mut playing = true;
    let out = (&raw mut playing).cast();
    unsafe {
        assert!(!lens_smtc_control(
            &client,
            1,
            8,
            std::ptr::null(),
            0,
            0.,
            out,
            write
        ));
        assert!(!lens_smtc_control(
            &client,
            1,
            8,
            b"track".as_ptr(),
            1025,
            0.,
            out,
            write
        ));
        assert!(!lens_smtc_control(
            &client,
            1,
            3,
            b"track".as_ptr(),
            5,
            0.,
            out,
            write
        ));
        assert!(playing);
        assert!(lens_smtc_control(
            &client,
            1,
            8,
            b"track".as_ptr(),
            5,
            0.,
            out,
            write
        ));
        assert!(!playing);
    }
}

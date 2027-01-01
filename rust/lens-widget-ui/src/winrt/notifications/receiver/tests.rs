//! Synthetic receiver cases migrated from simulation/message-popup/receiver.cpp
//! and tests/unit/island_notification_receiver_test.cpp. No window, COM server,
//! notification session, DLL, application or access prompt is opened here.
use super::content::{self, Content, wide};
use super::visible::{self, geometry};
use super::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
fn message(source: &'static str, title: &str, body: &str) -> Notice {
    Notice {
        source,
        title: wide(title),
        body: wide(body),
        ..Default::default()
    }
}
fn all() -> Options {
    Options {
        enabled: true,
        qq: true,
        wechat: true,
        preview: true,
        ..Default::default()
    }
}

#[test]
fn separate_opt_ins_and_exact_ai_ids() {
    let ai = Options {
        enabled: true,
        ai: true,
        preview: true,
        ..Default::default()
    };
    let no_text = Options {
        preview: false,
        ..ai
    };
    let empty = Options { ai: false, ..ai };
    assert!(ai.listening() && ai.selected("ai") && !ai.selected("qq"));
    assert_ne!(ai, empty);
    assert!(!empty.listening());
    let access = |o, denied, unlocked, system| policy::access(&o, denied, unlocked, system);
    assert!(access(ai, false, true, false).preview);
    assert!(!access(ai, true, true, false).preview);
    assert!(!access(ai, false, false, false).preview);
    assert!(!access(ai, false, true, false).summary);
    assert!(!access(ai, false, false, false).header);
    assert!(!access(no_text, false, true, false).preview);
    assert!(access(no_text, false, false, false).header);
    assert!(
        !access(no_text, true, false, false).header && !access(no_text, false, false, true).header
    );
    assert!(
        !access(
            Options {
                enabled: false,
                ..no_text
            },
            false,
            false,
            false
        )
        .header
    );
    let header = Options {
        preview: false,
        ..all()
    };
    assert!(access(header, false, false, false).header);
    assert!(!access(header, true, false, false).header);
    assert!(
        !access(
            Options {
                ai: false,
                ..no_text
            },
            false,
            false,
            false
        )
        .header
    );
    let codex = "OpenAI.Codex_2p2nqsd0c76g0!App";
    let id = |o, s: &str| content::source(o, &wide(s));
    assert!(!all().selected("ai") && id(all(), codex).is_none());
    for name in [
        codex,
        "OpenAI.ChatGPT-Desktop_2p2nqsd0c76g0!ChatGPT",
        "Claude_pzs8sxrjxfjjc!Claude",
        "com.squirrel.claude.Claude",
        "Anysphere.Cursor",
        "com.google.gemini.windows",
        "OpenAI.ChatGPT",
    ] {
        assert_eq!(id(ai, name), Some("ai"), "{name}")
    }
    for name in [
        "QQ",
        "WeChat",
        "Chrome",
        "Codex.exe",
        "NotClaude",
        "ChatGPT Music",
        "ChatGPT.",
        "OpenAI.Codex_bad!App",
        "Claude_pzs8sxrjxfjjc!https://example.com",
        "Anysphere.Cursor.Agent",
        "OpenAI.Codex_2p2nqsd0c76g0!",
        "OpenAI.Codex_2p2nqsd0c76g0!App!App",
    ] {
        assert_eq!(id(ai, name), None, "{name}")
    }
    let mut item = message("ai", "任务完成", "状态：完成\n第二行\n第三行");
    item.label_ai(policy::content::ai_name(&wide(codex)));
    item.normalize();
    assert_eq!(item.title, wide("Codex · 任务完成"));
    assert_eq!(item.body, wide("状态：完成\n第二行\n第三行"));
    item.title.clear();
    item.label_ai("Claude");
    assert_eq!(item.title, wide("Claude"));
    item.title = wide(&"A".repeat(256));
    item.body = wide("详情");
    item.label_ai("ChatGPT");
    assert_eq!(item.title, wide("ChatGPT"));
    assert_eq!(item.body, wide(&format!("{}\n详情", "A".repeat(256))));
    item.title.clear();
    item.body.clear();
    item.label_ai("Cursor");
    assert!(item.title.is_empty() && item.body.is_empty())
}
#[test]
fn installed_identities_and_shell_channel_selection() {
    let id = |o, s: &str| content::source(o, &wide(s));
    for name in ["QQ", r"D:\Fake\QQNT\QQ.exe", r"D:\Fake\qq.EXE"] {
        assert_eq!(id(all(), name), Some("qq"))
    }
    for name in [
        "WeChat",
        "Tencent.Weixin",
        r"D:\Fake\WeChat.exe",
        r"D:\Fake\Weixin.exe",
        "TencentWeChatLimited.WeChatUWP_sdtnhv12zgd7a!App",
    ] {
        assert_eq!(id(all(), name), Some("wechat"))
    }
    for name in [
        "",
        "qq",
        "QQMusic",
        "Tencent.QQMusic",
        "NotQQ",
        "wechat.exe",
        "WeChatWork",
        "QQ.exe",
        "X.Weixin",
        r"D:\Fake\WeChat.exe -x",
        r"\\drive\WeChat.exe",
        "WeixinPay",
        "QQ ",
        r"\\drive\QQ.exe",
        r"D:\Fake\..\QQ.exe",
        r"D:\Fake\QQ.exe -x",
        r"D:\Fake\QQMusic.exe",
        r"D:\Fake\foo.exe:QQ.exe",
    ] {
        assert_eq!(id(all(), name), None, "{name}")
    }
    let qq = Options {
        wechat: false,
        ..all()
    };
    let wechat = Options { qq: false, ..all() };
    assert_eq!(id(qq, "WeChat"), None);
    assert_eq!(id(wechat, "QQ"), None);
    assert_eq!(id(Options::default(), "QQ"), None);
    let preview = |o, d, u| policy::access(&o, d, u, false).preview;
    assert!(!preview(all(), true, true) && !preview(all(), false, false));
    assert!(!preview(
        Options {
            preview: false,
            ..all()
        },
        false,
        true
    ));
    assert!(!preview(
        Options {
            enabled: false,
            ..all()
        },
        false,
        true
    ));
    assert!(preview(qq, false, true) && preview(wechat, false, true));
    let valid = |app: &str, id: &str, path: &str| content::app_path(app, &wide(id), &wide(path));
    assert!(!valid("qq", r"D:\Fake\QQ.exe", r"D:\Other\QQ.exe"));
    let path = r"C:\Apps\Tencent\QQ.exe";
    assert!(content::executable("qq", &wide(path)));
    assert!(valid("qq", "QQ", path));
    assert!(!valid("qq", "QQMusic", path));
    for p in [
        r"C:\Apps\Tencent\QQMusic.exe",
        r"\\remote\share\QQ.exe",
        "qq://open/QQ.exe",
        r"C:\Apps\QQ.exe --payload",
    ] {
        assert!(!valid("qq", "QQ", p))
    }
    assert!(valid(
        "wechat",
        r"D:\Apps\Weixin\WEIXIN.EXE",
        r"d:\apps\weixin\Weixin.exe"
    ));
    assert!(!valid(
        "wechat",
        r"D:\Other\Weixin.exe",
        r"D:\Apps\Weixin\Weixin.exe"
    ));
    for p in [
        "",
        r"C:\QQMusic.exe",
        r"C:\NotQQ.exe",
        r"C:\QQ.exe.bak",
        r"C:\QQ.exe\Other.exe",
    ] {
        assert!(!content::executable("qq", &wide(p)))
    }
    for p in [
        r"C:\Program Files\Tencent\WeChat\WeChat.exe",
        r"D:\Apps\Weixin\WEIXIN.EXE",
    ] {
        assert!(content::executable("wechat", &wide(p)))
    }
    for p in [
        "",
        r"C:\WeChat.exe\Other.exe",
        r"C:\NotWeChat.exe",
        r"C:\WeChat.exe.bak",
    ] {
        assert!(!content::executable("wechat", &wide(p)))
    }
    // The channel does not depend on package identity. Check all combinations
    // of the four access states and system usability for both package states.
    for packaged in [false, true] {
        for enabled in [false, true] {
            for access in [0, 1, 2, 3] {
                for usable in [false, true] {
                    let expected = if !enabled {
                        0
                    } else if access == 1 && usable {
                        1
                    } else {
                        2
                    };
                    assert_eq!(
                        policy::channel(enabled, access == 1, usable),
                        expected,
                        "packaged {packaged}"
                    )
                }
            }
        }
    }
}
#[test]
fn shell_toast_boundaries() {
    let toast = |s| visible::TOASTS.contains(&s);
    for n in [
        "ActionCenter",
        "NotificationCenter",
        "NotificationList",
        "ToastHistory",
    ] {
        assert!(!toast(n))
    }
    for n in ["ToastView", "ToastNotificationView", "ToastContent"] {
        assert!(toast(n))
    }
    assert!(visible::header("AppName") && visible::header("AppNameText"));
    assert!(visible::shell_class("Windows.UI.Core.CoreWindow"));
    assert!(visible::center("ActionCenter") && visible::center("NotificationCenterView"));
    for (name, id) in [
        ("QQ", "qq"),
        ("微信", "wechat"),
        ("QQ音乐", ""),
        ("企业微信", ""),
        ("ChatGPT", "ai"),
        ("Claude", "ai"),
        ("Not Codex", ""),
        ("", ""),
    ] {
        assert_eq!(policy::content::visible(&wide(name)), id)
    }
    assert!(
        !visible::popup_class("WeChatMainWndForPC") && !visible::popup_class("Chrome_WidgetWin_1")
    );
    assert!(visible::popup_class("WeChatNotifyWnd"));
    assert!(!geometry(420, 140, 96, 0, WS_EX_TOPMOST, false));
    assert!(geometry(420, 140, 96, 0, WS_EX_TOPMOST, true));
    assert!(!geometry(420, 140, 96, WS_CHILD, WS_EX_TOPMOST, true));
    assert!(!geometry(
        420,
        140,
        96,
        0,
        WS_EX_APPWINDOW | WS_EX_TOPMOST,
        true
    ));
    assert!(!geometry(1500, 760, 96, WS_POPUP, WS_EX_TOPMOST, true));
    assert!(!geometry(
        1024,
        800,
        96,
        WS_POPUP,
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
        false
    ));
    assert!(!geometry(
        400,
        180,
        96,
        WS_POPUP,
        WS_EX_TOPMOST | WS_EX_APPWINDOW,
        false
    ));
    assert!(geometry(
        420,
        140,
        96,
        WS_POPUP,
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
        false
    ))
}
#[test]
fn source_limits_duplicates_and_utf16() {
    let mut item = Notice::default();
    let mut combined = Content::default();
    for (text, title, same) in [
        ("  模拟群组 ", true, false),
        ("模拟发送人", false, false),
        ("示例正文\r\n第二行", false, false),
        ("示例正文\r\n第二行", false, true),
        ("附加内容", false, false),
    ] {
        combined.add(&wide(text), title, same);
    }
    combined.publish(&mut item);
    assert_eq!(item.title, wide("模拟群组"));
    assert_eq!(item.body, wide("模拟发送人\n示例正文\n第二行\n附加内容"));
    let mut repeat = Content::default();
    for (i, text) in ["测试人", "测试人", "确认", "确认", "甲\r乙"]
        .into_iter()
        .enumerate()
    {
        repeat.add(&wide(text), i == 0, false)
    }
    repeat.publish(&mut item);
    item.source = "wechat";
    item.normalize();
    assert_eq!(item.title, wide("测试人"));
    assert_eq!(item.body, wide("测试人\n确认\n确认\n甲\n乙"));
    let mut single = Content::default();
    single.add(&wide("单行正文"), true, false);
    single.publish(&mut item);
    assert!(item.title.is_empty());
    assert_eq!(item.body, wide("单行正文"));
    let mut large = Content::default();
    large.add(&wide(&"标".repeat(256)), true, false);
    large.add(&wide(&"字".repeat(9000)), false, false);
    large.publish(&mut item);
    assert_eq!((item.title.len(), item.body.len()), (256, 8192));
    assert_eq!(
        content::clean(&wide(&format!("{}👋", "A".repeat(8191))), 8192).len(),
        8191
    );
    let mut rows = Content::default();
    for (i, text) in ["示例群", "第一行", "第二行"].into_iter().enumerate() {
        rows.add(&wide(text), i == 0, false)
    }
    item.source = "qq";
    rows.publish_result(&mut item, &serde_json::Value::Null);
    assert_eq!(item.title, wide("示例群"));
    assert_eq!(item.body, wide("第一行\n第二行"));
    let mut rows = Content::default();
    for (i, text) in ["测试群", "小林：[Photo]", "第二行"]
        .into_iter()
        .enumerate()
    {
        rows.add(&wide(text), i == 0, false)
    }
    item.source = "wechat";
    rows.publish_result(
        &mut item,
        &json!({"source":"wechat","title":"测试群","body":"小林：[图片]\n第二行"}),
    );
    assert_eq!(item.title, wide("测试群"));
    assert_eq!(item.body, wide("小林：[图片]\n第二行"));
}

#[test]
fn summaries_require_a_verified_process_and_separate_consent() {
    let o = Options {
        summaries: true,
        ..all()
    };
    assert_ne!(o, all());
    assert!(policy::revoked(true, false, false, false));
    assert!(policy::revoked(true, false, false, true));
    assert!(policy::revoked(false, false, false, true));
    assert!(!policy::revoked(false, true, false, true));
    assert!(!policy::revoked(false, false, false, false));
    assert!(!policy::revoked(false, false, true, false));
    let summary = |opts, unlocked| policy::access(&opts, false, unlocked, false).summary;
    assert!(!summary(all(), true));
    assert!(summary(o, true));
    assert!(!summary(o, false));
    assert!(!summary(
        Options {
            preview: false,
            ..o
        },
        true
    ));
    assert!(!summary(Options { wechat: false, ..o }, true));
    assert!(!summary(
        Options {
            enabled: false,
            ..o
        },
        true
    ));
    for name in [
        "wechat.exe",
        r"D:\Folder\..\WeChat.exe",
        r"\\share\Weixin.exe",
        r"C:\Fake\QQ.exe",
        r"C:\Fake\WeChat.exe:stream",
    ] {
        assert!(!desktop::local_wechat(&wide(name)))
    }
    assert!(desktop::local_wechat(&wide(r"D:\Synthetic\Weixin.exe")));
    let result = json!({"reading":true,"items":[
        {"pid":17,"title":"示例群","body":"未授权账户"},
        {"pid":18,"title":"演示甲","body":"第一行\n第二行"},
        {"pid":19,"title":"演示乙","body":"下一条"},
        {"pid":19,"title":"演示乙","body":"下一条"},
        {"pid":18,"title":"缺失文字"},{"pid":19,"body":"缺少会话"},
        {"pid":4294967314u64,"title":"溢出","body":"溢出"}]});
    let mut serial = 0;
    assert!(content::summaries(&result, &[], &mut serial).is_empty());
    let found = content::summaries(&result, &[18, 19], &mut serial);
    assert_eq!(found.len(), 3);
    assert_eq!(found[0].title, wide("演示甲"));
    assert_eq!(found[0].body, wide("第一行\n第二行"));
    assert_eq!(found[1].source, "wechat");
    assert_eq!(found[1].body, found[2].body);
    assert_ne!(found[1].id, found[2].id);
    assert!(content::summaries(&json!({}), &[18, 19], &mut serial).is_empty());
    let mut preview = message("wechat", "模拟群", "小林\n[图片]\n第二段");
    preview.normalize();
    assert_eq!(preview.body, wide("小林\n[图片]\n第二段"));
    assert!(!preview.placeholder());
    assert!(message("wechat", "", "收到一条新消息").placeholder());
    assert!(!message("wechat", "示例联系人", "收到一条新消息").placeholder());
}
#[test]
fn wechat_uses_one_key_from_flash_through_late_multiline_summary() {
    let mut inbox = Inbox::default();
    let mut flash = Notice::new("wechat", "wechat:attention:1".into());
    flash.pid = 18;
    assert!(inbox.enqueue(flash, Origin::Attention, 10));
    let original = inbox.pending.pop_front().unwrap().id;
    let mut toast = message("wechat", "微信提醒", "收到一条消息");
    toast.id = "wechat:23:100".into();
    inbox.enqueue(toast, Origin::System, 70);
    assert!(inbox.pending.is_empty());
    let row = |serial: &mut u64, pid, text: &str, revision| {
        content::summaries(
            &json!({"items":[
                {"pid":pid,"title":"示例发送人","body":text,"revision":revision}
            ]}),
            &[18, 19],
            serial,
        )
        .pop()
        .unwrap()
    };
    let empty = row(&mut inbox.serial, 18, "", false);
    inbox.enqueue(empty, Origin::Summary, 150);
    assert_eq!(inbox.pending[0].id, original);
    let other = row(&mut inbox.serial, 19, "其他进程", true);
    inbox.enqueue(other, Origin::Summary, 200);
    assert!(inbox.pending[0].body.is_empty());
    let full = row(&mut inbox.serial, 18, "第一行\n第2行🙂", true);
    inbox.enqueue(full, Origin::Summary, 2000);
    assert_eq!(inbox.pending.len(), 1);
    assert_eq!(inbox.pending[0].id, original);
    assert_eq!(inbox.pending[0].body, wide("第一行\n第2行🙂"));
    assert_eq!(inbox.pending[0].conversation, wide("18:示例发送人"));
    inbox.dismiss(23);
    assert_eq!(inbox.pending.len(), 1);
    inbox.clear();
    let revoked = row(&mut inbox.serial, 18, "过期", true);
    inbox.enqueue(revoked, Origin::Summary, 2100);
    assert!(inbox.pending.is_empty());
}
#[test]
fn wechat_delayed_toast_replaces_placeholder_not_other_messages() {
    for (title, text) in [("", ""), ("微信提醒", "收到一条消息")] {
        let mut inbox = Inbox::default();
        let mut initial = message("wechat", title, text);
        initial.id = "wechat:82:10".into();
        inbox.enqueue(initial, Origin::System, 10);
        let original = inbox.pending[0].id.clone();
        let mut another = message("wechat", "示例乙", "第二条");
        another.id = "wechat:85:25".into();
        inbox.enqueue(another, Origin::System, 25);
        let mut complete = message("wechat", "示例甲", "第一条补全");
        complete.id = "wechat:82:10".into();
        inbox.enqueue(complete, Origin::System, 50);
        assert_eq!(inbox.pending.len(), 2);
        assert_eq!(inbox.pending[0].id, original);
        assert_eq!(inbox.pending[0].body, wide("第一条补全"));
        assert_eq!(inbox.pending[1].body, wide("第二条"));
        inbox.dismiss(82);
        assert_eq!(inbox.pending.len(), 1);
        assert_eq!(inbox.pending[0].body, wide("第二条"));
    }
}
#[test]
fn late_banner_cannot_overwrite_a_different_summary_with_the_same_sender() {
    let mut inbox = Inbox::default();
    let mut generic = message("wechat", "", "收到一条消息");
    generic.id = "wechat:visible:4".into();
    inbox.enqueue(generic, Origin::Popup, 5);
    let mut summary = message("wechat", "示例", "第一条");
    summary.pid = 11;
    summary.id = "wechat:summary:5".into();
    inbox.enqueue(summary, Origin::Summary, 6);
    let mut banner = message("wechat", "示例", "另一条");
    banner.id = "wechat:visible:4".into();
    inbox.enqueue(banner, Origin::Popup, 7);
    assert_eq!(inbox.pending.len(), 2);
    assert_eq!(inbox.pending[0].body, wide("第一条"));
    assert_eq!(inbox.pending[1].body, wide("另一条"));
    assert_ne!(inbox.pending[0].id, inbox.pending[1].id);
}
#[test]
fn wechat_clipped_banners_upgrade_once_and_never_replace_named_short_text() {
    let mut inbox = Inbox::default();
    let msg = |pid, key: &str, body: &str| {
        let mut item = message("wechat", "示例群", body);
        item.id = key.into();
        item.pid = pid;
        item
    };
    inbox.enqueue(msg(18, "p1", "消息预览…"), Origin::Popup, 100);
    inbox.enqueue(msg(19, "s1", "消息预览补全"), Origin::Summary, 110);
    inbox.enqueue(msg(18, "s2", "消息预览补全"), Origin::Summary, 120);
    inbox.enqueue(msg(18, "s3", "消息预览补全"), Origin::Summary, 125);
    assert_eq!(inbox.pending.len(), 3);
    assert_eq!(inbox.pending[0].id, "p1");
    assert_eq!(inbox.pending[0].body, wide("消息预览补全"));
    assert_eq!(inbox.pending[1].pid, 19);
    assert_eq!(inbox.pending[2].id, "s3");
    inbox.enqueue(msg(18, "p2", "微信"), Origin::Popup, 200);
    inbox.enqueue(msg(18, "s4", "另一条"), Origin::Summary, 250);
    assert_eq!(inbox.pending[3].body, wide("微信"));
    assert_eq!(inbox.pending.len(), 5);
}
#[test]
fn seen_baselines_reuse_and_overflow() {
    let mut seen = Seen::with_capacity(2048);
    let accept = |s: &mut Seen, id, t| events::seen_add(s, id, t, false, 0);
    events::seen_reset(&mut seen, 50);
    assert!(!accept(&mut seen, 1, 49));
    assert!(accept(&mut seen, 1, 50));
    assert!(!accept(&mut seen, 1, 50));
    assert!(accept(&mut seen, 1, 51));
    events::seen_reset(&mut seen, 55);
    assert!(!events::seen_can(&seen, 1, 51, false));
    events::seen_reset(&mut seen, 1000);
    assert!(!accept(&mut seen, 10, 999));
    for _ in 0..2 {
        assert!(events::seen_can(&seen, 10, 1000, false))
    }
    assert!(accept(&mut seen, 10, 1000));
    assert!(!accept(&mut seen, 10, 1000));
    assert!(accept(&mut seen, 11, 1001));
    assert!(!accept(&mut seen, 11, 1001));
    assert!(accept(&mut seen, 10, 1002));
    assert!(!accept(&mut seen, 10, 1000));
    events::seen_reset(&mut seen, 2000);
    assert!(!accept(&mut seen, 10, 1002));
    assert!(accept(&mut seen, 10, 2000));
    events::seen_reset(&mut seen, 1000);
    for id in 0..2052 {
        assert!(accept(&mut seen, id, 1000 + i64::from(id)))
    }
    assert!(!accept(&mut seen, 0, 1000));
    assert!(accept(&mut seen, 9000, 9999));
}
#[test]
fn system_popup_and_summary_merge_per_occurrence() {
    let mut group = message("qq", "测试群", "模拟发送人\n一段假消息");
    group.normalize();
    assert_eq!(group.title, wide("测试群"));
    assert_eq!(group.body, wide("模拟发送人：一段假消息"));
    let mut one = message("wechat", "微信", "示例人：展示用内容");
    one.normalize();
    assert_eq!(one.title, wide("示例人"));
    assert_eq!(one.body, wide("展示用内容"));
    let mut time = message("wechat", "", "12:15 集合");
    time.normalize();
    assert!(time.title.is_empty());
    assert_eq!(time.body, wide("12:15 集合"));
    let mut stable = message("qq", "测试群", "测试群：新的消息");
    stable.normalize();
    assert_eq!(stable.title, wide("测试群"));
    assert_eq!(stable.body, wide("新的消息"));
    let (a, b) = (group.hash(), stable.hash());
    assert!(a != 0 && b != 0 && a != b);
    let mut seen = Seen::with_capacity(2048);
    events::seen_reset(&mut seen, 100);
    assert!(events::seen_add(&mut seen, 1, 101, true, a));
    assert!(!events::seen_add(&mut seen, 1, 101, true, a));
    assert!(events::seen_can(&seen, 1, 101, true));
    assert!(events::seen_add(&mut seen, 1, 101, true, b));
    assert!(!events::seen_add(&mut seen, 1, 101, true, b));
    assert!(!events::seen_add(&mut seen, 1, 101, true, 0));
    assert!(!events::seen_add(&mut seen, 1, 98, true, a));
    events::seen_reset(&mut seen, 103);
    assert!(!events::seen_can(&seen, 1, 101, true));
    use Origin::*;
    let mut recent = events::Recent::default();
    for (hash, origin, t, result) in [
        (a, Popup, 30, true),
        (a, System, 800, false),
        (a, Summary, 2000, false),
        (a, Popup, 2020, true),
        (b, System, 2030, true),
        (a, Summary, 6000, true),
    ] {
        assert_eq!(events::recent(&mut recent, hash, origin as u32, t), result)
    }
    let mut burst = events::Recent::default();
    for (origin, t, result) in [
        (System, 100, true),
        (Popup, 120, false),
        (Popup, 160, true),
        (System, 180, false),
        (Summary, 200, false),
        (Summary, 240, false),
        (Summary, 280, true),
    ] {
        assert_eq!(events::recent(&mut burst, a, origin as u32, t), result)
    }
    let mut version = Version::default();
    let mut serial = 0;
    for (source, title, body, expected) in [
        ("qq", "", "甲", Some(1)),
        ("qq", "甲", "第一行", Some(1)),
        ("qq", "甲", "第一行\n第二行", Some(1)),
        ("qq", "甲", "第一行\n第二行", None),
        ("qq", "乙", "第一行\n第二行", Some(2)),
        ("qq", "乙", "下一条", Some(3)),
        ("wechat", "乙", "下一条", Some(4)),
    ] {
        assert_eq!(
            version.update(&message(source, title, body), &mut serial),
            expected
        )
    }
}

extern "C" fn silent(_: Bytes) {}
fn host() -> Arc<Shared> {
    let mut s = State::disabled();
    s.configure(all(), 1);
    s.access(1);
    Arc::new(Shared {
        state: Mutex::new(s),
        changed: Condvar::new(),
        packaged: false,
        log: silent,
    })
}
#[test]
fn revocation_invalidates_detached_messages_and_stops_late_wakes() {
    let h = host();
    h.signal(1, 9, false);
    let detached = h.take(1).unwrap();
    assert_eq!(detached.entries().count(), 1);
    let mut n = message("qq", "示例", "text");
    n.id = "qq:9:33".into();
    assert!(h.lock().inbox.enqueue(n, Origin::System, 10));
    h.signal(1, 9, true);
    assert!(h.lock().inbox.pending.is_empty());
    assert_eq!(h.gate(1, 9, Some(&wide("QQ"))), 1);
    h.signal(1, 9, false);
    assert_eq!(h.gate(1, 9, Some(&wide("QQ"))), 3);
    h.lock()
        .inbox
        .enqueue(message("wechat", "示例", "撤销"), Origin::Summary, 11);
    h.status(1, 2);
    h.status(1, 1);
    assert_eq!(h.lock().epoch, 1);
    assert!(h.lock().inbox.pending.is_empty());
    h.lock().configure(Options::default(), 2);
    h.signal(1, 9, false);
    assert!(h.take(1).is_none());
    h.status(1, 1);
    assert!(!h.lock().allowed);
    h.lock().stop();
    h.signal(2, 8, false);
    assert!(h.take(2).is_none());
    assert_eq!(h.gate(2, 9, None), 0);
    assert!(!h.lock().can_request());
    assert_eq!(h.lock().labels, ["disabled"; 3]);
}
#[test]
fn stale_dialog_and_blocked_access_never_authorize_a_reader() {
    let mut s = State::disabled();
    assert!(!s.can_request());
    s.configure(
        Options {
            enabled: true,
            ..Default::default()
        },
        0,
    );
    assert!(!s.can_request());
    s.configure(Options { qq: false, ..all() }, 0);
    assert!(s.can_request());
    s.configure(all(), 1);
    assert!(s.can_request());
    s.requesting = true;
    assert!(!s.can_request());
    s.requesting = false;
    s.access(1);
    assert!(!s.can_request());
    s.access(3);
    assert!(s.denied && !s.allowed && !s.can_request());
    s.access(4);
    assert!(s.denied && !s.allowed && !s.can_request());
    s.stop();
    assert!(!s.can_request());
}

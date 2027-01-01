//! Pure Windows toast identification and media labels, adapted from
//! MoFeng2223/BrimDeck 3c2494d (Apache-2.0). No window or account access.
use serde_json::{Value, json};

fn local_executable(id: &str) -> Option<&str> {
    let bytes = id.as_bytes();
    if bytes.len() < 4
        || !bytes[0].is_ascii_alphabetic()
        || &bytes[1..3] != b":\\"
        || id[2..].contains([':', '/', '\r', '\n', '\0', '*', '?', '"', '<', '>', '|'])
        || id.contains("..")
        || id.contains("\\\\")
        || id.contains("\\.\\")
    {
        return None;
    }
    id.rsplit('\\').next()
}

/// Only the OS application identity can select a source. Notification text
/// and display names never participate in the allowlist.
fn source(id: &str) -> Option<&'static str> {
    match id {
        "QQ" => return Some("qq"),
        "WeChat"
        | "Weixin"
        | "Tencent.WeChat"
        | "Tencent.Weixin"
        | "TencentWeChatLimited.WeChatUWP_sdtnhv12zgd7a!App" => return Some("wechat"),
        "Codex"
        | "OpenAI.Codex"
        | "ChatGPT"
        | "OpenAI.ChatGPT"
        | "OpenAI.ChatGPT-Desktop"
        | "Claude"
        | "Anthropic.Claude"
        | "com.squirrel.claude.Claude"
        | "Gemini"
        | "Cursor"
        | "Anysphere.Cursor"
        | "com.google.gemini.windows" => return Some("ai"),
        _ => {}
    }
    if let Some(name) = local_executable(id) {
        return match name.to_ascii_lowercase().as_str() {
            "qq.exe" => Some("qq"),
            "weixin.exe" | "wechat.exe" => Some("wechat"),
            _ => None,
        };
    }
    let (family, app) = id.split_once('!')?;
    (matches!(
        family,
        "OpenAI.Codex_2p2nqsd0c76g0"
            | "OpenAI.ChatGPT-Desktop_2p2nqsd0c76g0"
            | "Claude_pzs8sxrjxfjjc"
    ) && (1..=64).contains(&app.len())
        && app
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-')))
    .then_some("ai")
}

/// Normalize an explicit media tag, alone or after the sender. Keep message
/// whitespace, caption, duration, file name and repeated lines intact.
pub fn message_text(text: &str) -> String {
    let mut rest = text;
    if !text.starts_with(['[', '【', '［'])
        && let Some((i, colon)) = text.match_indices([':', '：', '\n']).next()
        && i != 0
        && colon != "\n"
        && text[..i].encode_utf16().count() <= 128
    {
        rest = text[i + colon.len()..].trim_start();
    }
    let (open, close) = match rest.chars().next() {
        Some('[') => ('[', ']'),
        Some('【') => ('【', '】'),
        Some('［') => ('［', '］'),
        _ => return text.into(),
    };
    let Some((label, tail)) = rest[open.len_utf8()..].split_once(close) else {
        return text.into();
    };
    if label.encode_utf16().count() > 23 {
        return text.into();
    }
    let kind = match label.trim().to_ascii_lowercase().as_str() {
        "图片" | "图片消息" | "照片" | "image" | "photo" | "picture" => "图片",
        "语音" | "语音消息" | "语音信息" | "voice" | "voice message" => "语音",
        "视频" | "视频消息" | "小视频" | "短视频" | "video" => "视频",
        "文件" | "文件消息" | "file" => "文件",
        "表情" | "表情包" | "动画表情" | "自定义表情" | "sticker" | "emoji" => "表情",
        "位置" | "location" => "位置",
        "名片" | "个人名片" | "contact card" => "名片",
        "链接" | "link" => "链接",
        "小程序" | "mini program" => "小程序",
        _ => return text.into(),
    };
    format!("{}[{kind}]{tail}", &text[..text.len() - rest.len()])
}

pub fn identify(app_id: &str, lines: &[String]) -> Value {
    let Some(source) = source(app_id) else {
        return json!({});
    };
    let lines: Vec<_> = lines
        .iter()
        .map(|line| line.trim())
        .filter(|s| !s.is_empty())
        .collect();
    let (title, body) = match lines.as_slice() {
        [title, rest @ ..] if !rest.is_empty() && title.encode_utf16().count() <= 256 => {
            (*title, rest.join("\n"))
        }
        _ => ("", lines.join("\n")),
    };
    let body = if source == "wechat" {
        message_text(&body)
    } else {
        body
    };
    json!({ "source": source, "title": title, "body": body })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn require_exact_application_identity() {
        for id in [
            "Chrome",
            "NotClaude",
            "ChatGPT.",
            "OpenAI.Codex_bad!App",
            "OpenAI.Codex_2p2nqsd0c76g0!https://example.invalid",
            r"D:\QQMusic.exe",
            r"D:\app\..\qq.exe",
            r"D:\.\qq.exe",
            r"\\host\bin\qq.exe",
            "D:/bin/qq.exe",
            "D:\\bin\\qq.exe\0",
            "D:\\bin\\a:qq.exe",
            "QQ.exe",
        ] {
            assert_eq!(identify(id, &["QQ".into(), "Codex".into()]), json!({}));
        }
        assert_eq!(source(r"D:\bin\QQ.EXE"), Some("qq"));
        assert_eq!(source("Tencent.Weixin"), Some("wechat"));
        assert_eq!(source("OpenAI.Codex_2p2nqsd0c76g0!App"), Some("ai"));
        assert!(source(&format!("Claude_pzs8sxrjxfjjc!{}", "X".repeat(65))).is_none());
    }

    #[test]
    fn ordered_lines_keep_repeats_and_fold_long_titles() {
        assert_eq!(
            identify("QQ", &["群".into(), "空".into(), "  ".into(), "空".into()]),
            json!({"source":"qq","title":"群","body":"空\n空"})
        );
        assert_eq!(
            identify("Codex", &["完成".into()]),
            json!({"source":"ai","title":"","body":"完成"})
        );
        assert_eq!(identify("QQ", &["🐱".repeat(129), "A".into()])["title"], "");
        assert_eq!(
            identify("WeChat", &["群".into(), "同学：[小视频]".into()])["body"],
            "同学：[视频]"
        );
    }

    #[test]
    fn media_labels_leave_plain_text_untouched() {
        assert_eq!(message_text("甲: 【照片】"), "甲: [图片]");
        assert_eq!(message_text("[Voice message] 3秒"), "[语音] 3秒");
        assert_eq!(message_text("[文件] 计划.txt"), "[文件] 计划.txt");
        assert_eq!(message_text("图片发给我看看"), "图片发给我看看");
        assert_eq!(message_text("甲\n乙: [Photo]"), "甲\n乙: [Photo]");
        assert_eq!(
            message_text("甲： ［Mini program］ 尾巴"),
            "甲： [小程序] 尾巴"
        );
    }
}

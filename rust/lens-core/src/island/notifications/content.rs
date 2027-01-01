//! Text and application identity policy. Lengths are UTF-16 code units.
use super::{Bytes, Text, borrow, c_void, clipped, eq};
pub const TITLE: usize = 256;
pub const BODY: usize = 8192;
type Space = fn(u16) -> bool;
type Write = extern "C" fn(*mut c_void, Text, Text);
#[repr(C)]
pub struct Output {
    ctx: *mut c_void,
    write: Write,
}
impl Output {
    pub(super) fn put(&self, title: &[u16], body: &[u16]) {
        (self.write)(self.ctx, borrow(title), borrow(body));
    }
}
fn any(s: &[u16], names: &[&str]) -> bool {
    names.iter().any(|name| eq(s, name))
}

pub fn path(source: &str, path: &[u16], id: &[u16], same_folded: bool) -> bool {
    if !(4..=32767).contains(&path.len())
        || !matches!(path[0],65..=90|97..=122)
        || path[1..3] != [58, 92]
        || path[2..]
            .iter()
            .any(|c| matches!(*c, 0 | 10 | 13 | 34 | 42 | 47 | 58 | 60 | 62 | 63 | 124))
        || path.windows(4).any(|w| w == [92, 46, 46, 92])
        || path.windows(3).any(|w| w == [92, 46, 92])
        || id.contains(&0)
    {
        return false;
    }
    let name = path.rsplit(|c| *c == 92).next().unwrap_or_default();
    match source {
        "qq" => eq(name, "qq.exe") && (eq(id, "QQ") || same_folded),
        "wechat" => any(name, &["wechat.exe", "weixin.exe"]) && same_folded,
        _ => false,
    }
}
pub fn exe(source: &str, path: &[u16]) -> bool {
    if path.is_empty() || path.len() > 32767 {
        return false;
    }
    let name = path
        .rsplit(|c| matches!(*c, 92 | 47))
        .next()
        .unwrap_or_default();
    match source {
        "qq" => eq(name, "qq.exe"),
        "wechat" => any(name, &["wechat.exe", "weixin.exe"]),
        _ => false,
    }
}
pub fn aumid(source: &str, id: &[u16]) -> bool {
    match source {
        "qq" => eq(id, "QQ"),
        "wechat" => any(
            id,
            &[
                "WeChat",
                "Weixin",
                "Tencent.WeChat",
                "Tencent.Weixin",
                "TencentWeChatLimited.WeChatUWP_sdtnhv12zgd7a!App",
            ],
        ),
        _ => false,
    }
}
// Based on BrimDeck's WindowsNoticeApps categories. No title or partial ID
// can identify an app. Only a complete matching desktop ID or package family.
pub fn ai_name(id: &[u16]) -> &'static str {
    if let Some(bang) = id.iter().position(|c| *c == 33) {
        let app = &id[bang + 1..];
        if !(1..=64).contains(&app.len())
            || !app
                .iter()
                .all(|c| matches!(c,65..=90|97..=122|48..=57|46|45))
        {
            return "";
        }
        return match String::from_utf16_lossy(&id[..bang]).as_str() {
            "OpenAI.Codex_2p2nqsd0c76g0" => "Codex",
            "OpenAI.ChatGPT-Desktop_2p2nqsd0c76g0" => "ChatGPT",
            "Claude_pzs8sxrjxfjjc" => "Claude",
            _ => "",
        };
    }
    match String::from_utf16_lossy(id).as_str() {
        "Codex" | "OpenAI.Codex" => "Codex",
        "ChatGPT" | "OpenAI.ChatGPT" | "OpenAI.ChatGPT-Desktop" => "ChatGPT",
        "Claude" | "Anthropic.Claude" | "com.squirrel.claude.Claude" => "Claude",
        "Cursor" | "Anysphere.Cursor" => "Cursor",
        "Gemini" | "com.google.gemini.windows" => "Gemini",
        _ => "",
    }
}
pub fn visible(id: &[u16]) -> &'static str {
    if any(id, &["微信", "WeChat", "Weixin"]) {
        "wechat"
    } else if any(id, &["QQ", "腾讯QQ", "腾讯 QQ"]) {
        "qq"
    } else if !id.is_empty() && eq(id, ai_name(id)) {
        "ai"
    } else {
        ""
    }
}
pub fn clean(raw: &[u16], limit: usize, space: Space) -> Vec<u16> {
    let mut out = Vec::with_capacity(limit.min(raw.len()));
    for (i, &unit) in raw.iter().enumerate() {
        if out.len() == limit {
            break;
        }
        let c = match unit {
            13 if raw.get(i + 1) == Some(&10) => continue,
            13 | 10 => 10,
            0..=31 | 127 | 0x202a..=0x202e | 0x2066..=0x2069 => 32,
            _ => unit,
        };
        if out.is_empty() && space(c) {
            continue;
        }
        out.push(c);
    }
    while out.last().is_some_and(|c| space(*c)) {
        out.pop();
    }
    if matches!(out.last(), Some(0xd800..=0xdbff)) {
        out.pop();
    }
    out
}
#[derive(Clone, Copy, PartialEq)]
pub enum Line {
    Skip,
    Heading,
    Body,
    RowOnly,
}
pub fn line(line: &[u16], heading: bool, duplicate: bool, has_title: bool, body: usize) -> Line {
    let len = line.len();
    if len == 0 || duplicate {
        Line::Skip
    } else if heading && !has_title && body == 0 && len <= TITLE {
        Line::Heading
    } else if body >= BODY - 1 {
        Line::RowOnly
    } else {
        Line::Body
    }
}
pub fn label(app: &[u16], title: &mut Vec<u16>, body: &mut Vec<u16>, space: Space) {
    if app.is_empty() || app == title.as_slice() || title.is_empty() && body.is_empty() {
        return;
    }
    if title.is_empty() {
        *title = app.to_vec();
    } else if app.len() + 3 + title.len() <= TITLE {
        *title = [app, &[32, 183, 32], title.as_slice()].concat();
    } else {
        *body = clean(
            &[title.as_slice(), &[10], body.as_slice()].concat(),
            BODY,
            space,
        );
        *title = app.to_vec();
    }
}
// Match whole UI labels only. Never strip a prefix from user-authored text.
pub fn wechat_hint(text: &[u16]) -> bool {
    text.is_empty()
        || (text.len() <= 32
            && any(
                text,
                &[
                    "微信",
                    "微信通知",
                    "微信提醒",
                    "微信消息",
                    "WeChat",
                    "Weixin",
                    "WeChat alert",
                    "收到一条消息",
                    "收到一条新消息",
                    "收到了一条消息",
                    "收到了一条新消息",
                    "你收到一条消息",
                    "你收到了一条消息",
                    "你收到一条新消息",
                    "你收到了一条新消息",
                    "你有一条消息",
                    "你有一条新消息",
                    "有新消息",
                    "收到新消息",
                    "New message",
                    "You have a new message",
                ],
            ))
}
pub fn normalize(
    source: &str,
    mut title: Vec<u16>,
    mut body: Vec<u16>,
    space: Space,
) -> (Vec<u16>, Vec<u16>) {
    if source == "ai" {
        return (title, body);
    }
    if visible(&title) == source
        || any(&title, &["QQ 通知", "微信通知"])
        || (source == "wechat" && wechat_hint(&title))
    {
        title.clear()
    }
    if source == "wechat" && title.is_empty() {
        // Some toasts put the app name, a generic alert and the actual
        // sender/body in separate text elements.
        let mut start = 0;
        while let Some(end) = body[start..].iter().position(|&u| u == 10) {
            if !wechat_hint(&body[start..start + end]) {
                break;
            }
            start += end + 1;
        }
        if start != 0 {
            body = clean(&body[start..], BODY, space);
        }
    }
    let colon = |u: &u16| matches!(*u, 58 | 0xff1a);
    if title.is_empty() && !body.is_empty() {
        let newline = body.iter().position(|u| *u == 10).unwrap_or(usize::MAX);
        let at = body.iter().position(colon).unwrap_or(usize::MAX);
        if (1..=64).contains(&newline) && newline < at {
            title = clean(&body[..newline], TITLE, space);
            body = clean(&body[newline + 1..], BODY, space);
        } else if (1..=64).contains(&at)
            && at + 1 < body.len()
            && (body[at] == 0xff1a || body[at + 1] == 32)
            && !body[..at].iter().all(|u| (48..=57).contains(u))
        {
            let sender = clean(&body[..at], TITLE, space);
            if !sender.is_empty() && visible(&sender).is_empty() {
                title = sender;
                body = clean(&body[at + 1..], BODY, space);
            }
        }
    }
    if !title.is_empty()
        && body.len() > title.len() + 1
        && body.starts_with(&title)
        && colon(&body[title.len()])
    {
        body = clean(&body[title.len() + 1..], BODY, space)
    }
    if source == "qq"
        && title.contains(&('群' as u16))
        && let Some(n @ 1..=18) = body.iter().position(|u| *u == 10)
        && !body[..n]
            .iter()
            .any(|u| ":：。！？!? ".encode_utf16().any(|c| *u == c))
    {
        body[n] = 0xff1a;
    }
    (title, body)
}
pub fn placeholder(title: &[u16], body: &[u16]) -> bool {
    if wechat_hint(title) && wechat_hint(body) {
        return true;
    }
    (title.is_empty() || !visible(title).is_empty())
        && any(
            body,
            &[
                "",
                "收到一条新消息",
                "你有一条新消息",
                "有新消息",
                "New message",
                "You have a new message",
            ],
        )
}
pub(crate) fn missing_body(title: &[u16], body: &[u16]) -> bool {
    body.is_empty()
        || placeholder(title, body)
        || [
            "应用未提供消息正文",
            "The app did not provide message text.",
        ]
        .iter()
        .any(|s| body.iter().copied().eq(s.encode_utf16()))
}

pub(super) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}
pub(super) fn hidden(english: bool) -> (Vec<u16>, Vec<u16>) {
    if english {
        (wide("New message"), wide("Message preview is off"))
    } else {
        (wide("收到一条新消息"), wide("已关闭消息预览"))
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_notice_format(
    source: Bytes,
    id: Bytes,
    title: Text,
    body: Text,
    preview: bool,
    english: bool,
    out: Output,
) -> bool {
    let (default_title, redacted) = hidden(english);
    if !preview {
        out.put(&default_title, &redacted);
        return false;
    }
    let mut t = clipped(title.view(), TITLE).to_vec();
    let mut b = clipped(body.view(), BODY).to_vec();
    if english && source.string() == "ai" && id.bytes().starts_with(b"codex-local:") {
        if eq(title.view(), "Codex") {
            b = wide(if eq(body.view(), "任务已完成") {
                "Task completed"
            } else {
                "Choose an option in Codex"
            })
        } else if eq(title.view(), "Codex · 任务已完成") {
            t = wide("Codex · Task completed")
        } else if eq(title.view(), "Codex · 需要你选择") {
            t = wide("Codex · Input needed")
        }
    }
    if t == b
        || any(
            &t,
            &[
                "",
                "QQ",
                "腾讯QQ",
                "QQ 通知",
                "QQ 通知提醒",
                "QQ notification",
                "微信",
                "微信提醒",
                "微信通知",
                "WeChat",
                "Weixin",
                "WeChat alert",
            ],
        )
    {
        t = default_title;
    }
    if b.is_empty() || t == b {
        b = wide(if english {
            "The app did not provide message text."
        } else {
            "应用未提供消息正文"
        })
    }
    out.put(&t, &b);
    !missing_body(&t, &b)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn space(c: u16) -> bool {
        matches!(c, 10 | 32)
    }
    #[test]
    fn controls_surrogates_and_sender_rows() {
        assert_eq!(
            clean(&wide("  x\r\n\t\u{202e}y🟦"), 6, space),
            wide("x\n  y")
        );
        assert_eq!(
            normalize("qq", wide("QQ"), wide("x群\ny\nz"), space),
            (wide("x群"), wide("y：z"))
        );
        assert_eq!(
            normalize("qq", vec![], wide("12: 34"), space),
            (vec![], wide("12: 34"))
        );
    }
    #[test]
    fn wechat_alert_rows_do_not_hide_the_sender_or_the_payload() {
        assert!(placeholder(&wide("微信提醒"), &wide("收到一条消息")));
        assert!(!placeholder(&wide("微信提醒"), &wide("收到一条消息后回复")));
        assert_eq!(
            normalize(
                "wechat",
                wide("微信提醒"),
                wide("收到一条消息\n示例群\n第一行\n第二行"),
                space
            ),
            (wide("示例群"), wide("第一行\n第二行"))
        );
    }
    #[test]
    fn app_whitelist_rejects_partial_and_malformed_ids() {
        assert_eq!(ai_name(&wide("OpenAI.Codex_2p2nqsd0c76g0!App")), "Codex");
        for raw in [
            "xCodex",
            "OpenAI.Codex_2p2nqsd0c76g0!",
            "OpenAI.Codex_2p2nqsd0c76g0!x!y",
            "Codex\0",
        ] {
            assert!(ai_name(&wide(raw)).is_empty());
        }
    }
}

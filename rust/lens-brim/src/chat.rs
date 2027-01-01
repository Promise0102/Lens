//! Pure snapshot comparison, adapted from BrimDeck.Core/Notices/WeChatRows.cs
//! (MoFeng2223/BrimDeck 3c2494d, Apache-2.0). The caller owns consent, window
//! validation, and the lifetime of a single account's in-memory state.
use crate::notices::message_text;
use regex::Regex;
use std::{collections::HashMap, sync::LazyLock};

const CAP: u16 = 99;
const REMEMBER: usize = 400;
const SECOND: i64 = 10_000_000; // DateTime ticks
const CONFIRM: i64 = 3 * SECOND;
static COUNT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\[([0-9]{1,4})\+?条\]\s*").unwrap());
static DATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"^(?:(?:昨天|前天|星期[一二三四五六日天]|Yesterday|(?:Mon|Tues|Wednes|Thurs|Fri|Satur|Sun)day|\d{1,4}/\d{1,2}(?:/\d{1,4})?)(?:\s+\d{1,2}:\d{2})?|\d{1,2}:\d{2}(?:\s?[AaPp][Mm])?)$"
).unwrap()
});
static CLOCK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([01]?[0-9]|2[0-3]):([0-5][0-9])$").unwrap());

fn is(value: &str, choices: &[&str]) -> bool {
    choices
        .iter()
        .any(|choice| value.eq_ignore_ascii_case(choice))
}

fn mention(text: &str) -> &str {
    ["[有人@我]", "[Mentioned you]", "[You were mentioned]"]
        .iter()
        .find_map(|tag| {
            text.get(..tag.len())
                .filter(|prefix| prefix.eq_ignore_ascii_case(tag))
        })
        .unwrap_or("")
}

fn just_now(time: &str, ticks: i64) -> bool {
    let Some(parts) = CLOCK.captures(time) else {
        return false;
    };
    let minute = parts[1].parse::<i64>().unwrap() * 60 + parts[2].parse::<i64>().unwrap();
    let gap = (minute - ticks / (60 * SECOND) % 1440).abs();
    gap.min(1440 - gap) <= 2
}

#[derive(Debug)]
pub(super) struct Row {
    name: String,
    unread: u16,
    summary: String,
    time: String,
    muted: bool,
    mentioned: bool,
    selected: bool,
    // Only an alert actually emitted in this unlocked, opted-in session
    // may receive a follow-up when the UIA preview catches up with its badge.
    emitted: Option<i64>,
}

pub(super) fn parse(id: &str, text: &str, selected: bool) -> Option<Row> {
    let mut name = id.strip_prefix("session_item_")?.trim();
    if text.is_empty() {
        return None;
    }
    let normalized = text
        .replace("\r\n", "\n")
        .replace(['\r', '\u{000c}', '\u{0085}', '\u{2028}', '\u{2029}'], "\n");
    let mut lines = normalized.split('\n').collect::<Vec<_>>();
    if name.is_empty() {
        name = lines[0].trim();
    }
    if name.is_empty() {
        return None;
    }
    let mut muted = false;
    while lines.len() > 1 {
        let tag = lines.last()?.trim();
        if is(tag, &["消息免打扰", "Mute Notifications", "Muted"]) {
            muted = true;
        } else if !tag.is_empty() && !is(tag, &["已置顶", "置顶", "Sticky on Top", "Pinned"]) {
            break;
        }
        lines.pop();
    }
    let time = if lines.len() > 1 && DATE.is_match(lines.last()?.trim()) {
        lines.pop()?.trim()
    } else {
        ""
    };
    // A compact row can start with the unread badge instead of repeating
    // the conversation name carried in AutomationId.
    let first = lines[0].trim();
    let compact = first != name && (COUNT.is_match(first) || !mention(first).is_empty());
    let text = if compact {
        lines.join("\n")
    } else if let Some(rest) = first.strip_prefix(name)
        && let Some(body) = rest.trim_start().strip_prefix([':', '：'])
    {
        lines[0] = body.trim_start();
        lines.join("\n")
    } else {
        lines[1..].join("\n")
    };
    let mut rest = text.trim();
    let mut mark = mention(rest);
    rest = rest[mark.len()..].trim_start();
    let mut unread = 0;
    if let Some(found) = COUNT.captures(rest) {
        unread = found[1].parse::<u16>().ok()?.min(CAP);
        rest = &rest[found[0].len()..];
    }
    if mark.is_empty() {
        mark = mention(rest);
        rest = rest[mark.len()..].trim_start();
    }
    Some(Row {
        name: name.to_owned(),
        unread,
        summary: format!("{mark} {}", message_text(rest)).trim().to_owned(),
        time: time.to_owned(),
        muted,
        mentioned: !mark.is_empty(),
        selected,
        emitted: None,
    })
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Incoming {
    pub name: String,
    pub summary: String,
    pub revision: bool,
}

#[derive(Default)]
pub(super) struct Watch {
    seen: HashMap<String, (Row, u64)>,
    waiting: Option<(String, i64)>,
    primed: bool,
    order: u64,
}

impl Watch {
    pub(super) fn observe(
        &mut self,
        rows: impl IntoIterator<Item = Row>,
        flashed: bool,
        foreground: bool,
        ticks: i64,
    ) -> Vec<Incoming> {
        let mut output = vec![];
        if self
            .waiting
            .as_ref()
            .is_some_and(|(_, at)| ticks < *at || ticks.saturating_sub(*at) > CONFIRM)
        {
            self.waiting = None;
        }
        for mut row in rows {
            if is(
                &row.name,
                &[
                    "公众号",
                    "服务号",
                    "订阅号",
                    "订阅号消息",
                    "折叠的聊天",
                    "折叠置顶聊天",
                    "Official Accounts",
                    "Service Accounts",
                    "Subscriptions",
                    "Folded Chats",
                ],
            ) {
                continue;
            }
            self.order += 1;
            if self.primed && !foreground {
                let last = self.seen.get(&row.name).map(|(last, _)| last);
                let changed =
                    last.is_some_and(|old| row.summary != old.summary || row.time != old.time);
                let follow_up = last.and_then(|old| {
                    old.emitted.filter(|at| {
                        old.unread == row.unread
                            && (old.time == row.time || old.time.is_empty())
                            && (old.summary.is_empty()
                                || old
                                    .summary
                                    .strip_suffix('…')
                                    .or_else(|| old.summary.strip_suffix("..."))
                                    .is_some_and(|prefix| {
                                        !prefix.is_empty() && row.summary.starts_with(prefix)
                                    }))
                            && (0..=CONFIRM).contains(&ticks.saturating_sub(*at))
                    })
                });
                let grew = match last {
                    Some(old) => row.unread > old.unread || (row.unread >= CAP && changed),
                    None => row.unread > 0 && just_now(&row.time, ticks),
                };
                let fresh = last
                    .is_some_and(|old| !row.summary.is_empty() && row.summary != old.summary)
                    && just_now(&row.time, ticks);
                let waiting = self
                    .waiting
                    .as_ref()
                    .is_some_and(|(name, _)| *name == row.name);
                let mut opened = false;
                if !grew && row.unread == 0 && ((row.selected && changed) || fresh || waiting) {
                    opened = flashed;
                    if flashed {
                        self.waiting = None;
                    } else if changed {
                        self.waiting = Some((row.name.clone(), ticks));
                    }
                }
                if (grew || opened) && follow_up.is_none() && (!row.muted || row.mentioned) {
                    row.emitted = Some(ticks);
                    output.push(Incoming {
                        name: row.name.clone(),
                        summary: row.summary.clone(),
                        revision: false,
                    });
                } else if let Some(at) = follow_up
                    && (!row.muted || row.mentioned)
                {
                    row.emitted = Some(at);
                    if changed && !row.summary.is_empty() {
                        output.push(Incoming {
                            name: row.name.clone(),
                            summary: row.summary.clone(),
                            revision: true,
                        });
                    }
                }
            }
            self.seen.insert(row.name.clone(), (row, self.order));
        }
        self.primed = true;
        if self.seen.len() > REMEMBER {
            let mut order: Vec<_> = self.seen.values().map(|(_, index)| *index).collect();
            let cutoff = order.len() - REMEMBER;
            let threshold = *order.select_nth_unstable(cutoff).1;
            self.seen.retain(|_, (_, index)| *index >= threshold);
        }
        output
    }
}

// This diagnostic uses local snapshots only and never touches an active UIA source.
pub fn fixture() -> bool {
    fn row(name: &str, summary: &str, selected: bool, tags: &str) -> Row {
        parse(
            &format!("session_item_{name}"),
            &format!("{name}\n{summary}\n12:41\n{tags}"),
            selected,
        )
        .unwrap()
    }
    let now = (12 * 60 + 41) * 60 * SECOND;
    let mut watch = Watch::default();
    let initial = [
        row("项目组", "[3条] 原摘要", false, ""),
        row("同学", "之前", false, ""),
        row("交流", "之前", true, ""),
    ];
    let next = || {
        [
            row("项目组", "[4条]\n小林: 明天\n出发", false, "已置顶"),
            row("同学", "[1条] 到了", false, ""),
            row("静音", "[2条] 无提醒", false, "消息免打扰"),
            row("订阅号", "[2条] 文章", false, ""),
            row("交流", "刚刚更新", true, ""),
            row("提及", "[有人@我] [1条] 紧急", false, "消息免打扰"),
        ]
    };
    if !watch.observe(initial, false, false, now).is_empty() {
        return false;
    }
    let messages = watch.observe(next(), false, false, now);
    if messages.len() != 3
        || messages[0].summary != "小林: 明天\n出发"
        || messages[1].name != "同学"
        || messages[2].name != "提及"
        || messages[2].summary != "[有人@我] 紧急"
    {
        return false;
    }
    let open = watch.observe(next(), true, false, now + SECOND);
    if open.len() != 1
        || open[0].name != "交流"
        || !watch
            .observe(next(), true, false, now + 2 * SECOND)
            .is_empty()
        || !watch
            .observe([row("同学", "[3条] 前台", false, "")], true, true, now)
            .is_empty()
    {
        return false;
    }
    let mut no_badge = Watch::default();
    no_badge.observe([row("会话", "旧行", false, "")], false, false, now);
    let new_row = || [row("会话", "新行", false, "")];
    no_badge.observe(new_row(), false, false, now).is_empty()
        && no_badge.observe(new_row(), true, false, now + SECOND)
            == [Incoming {
                name: "会话".into(),
                summary: "新行".into(),
                revision: false,
            }]
        && no_badge
            .observe(new_row(), true, false, now + 2 * SECOND)
            .is_empty()
}

#[cfg(test)]
mod tests {
    #[test]
    fn synthetic_changes_and_flash_order() {
        assert!(super::fixture());
    }
    use super::*;

    fn row(name: &str, body: &str) -> Row {
        parse(
            &format!("session_item_{name}"),
            &format!("{name}\n{body}\n00:01"),
            false,
        )
        .unwrap()
    }

    #[test]
    fn compact_badges_and_delayed_preview_require_a_new_alert() {
        let compact = |text| parse("session_item_示例", text, false).unwrap();
        let mut watch = Watch::default();
        let poll = |w: &mut Watch, text, at| w.observe([compact(text)], false, false, at);
        assert!(poll(&mut watch, "[2条] 基线", 0).is_empty());
        assert!(poll(&mut watch, "[2条] 基线补全", 1).is_empty());
        let fresh = poll(&mut watch, "[3条]", 2);
        assert_eq!(fresh[0].summary, "");
        assert!(!fresh[0].revision);
        assert!(poll(&mut watch, "[3条]", SECOND).is_empty());
        let richer = poll(&mut watch, "示例：[3条] 完整\n正文", 2 * SECOND);
        assert_eq!(richer[0].summary, "完整\n正文");
        assert!(richer[0].revision);
        assert!(poll(&mut watch, "[3条] 新的旧行", 4 * SECOND).is_empty());
    }
    #[test]
    fn metadata_only_consumes_suffix_badges() {
        let item = parse(
            "session_item_",
            "甲\r\n[3条] 正文\n\n置顶\n12:00\n昨天\nMuted\nPinned",
            true,
        )
        .unwrap();
        assert_eq!(item.summary, "正文\n\n置顶\n12:00");
        assert_eq!(item.time, "昨天");
        assert!(item.muted && item.selected);
        assert_eq!(item.unread, 3);
        assert!(parse("other", "甲", false).is_none());
        let item = row("乙", "[999+条] [有人@我] [Voice message] 3秒");
        assert_eq!(item.unread, CAP);
        assert_eq!(item.summary, "[有人@我] [语音] 3秒");
        assert!(item.mentioned);
    }

    #[test]
    fn midnight_wrap_stale_flash_and_saturation() {
        assert!(just_now("23:59", 60 * SECOND));
        assert!(!just_now("23:58", 60 * SECOND));
        let mut watch = Watch::default();
        assert!(
            watch
                .observe([row("甲", "初始"), row("乙", "[99条] A")], false, false, 0)
                .is_empty()
        );
        assert!(
            watch
                .observe([row("甲", "更改")], false, false, 0)
                .is_empty()
        );
        assert!(
            watch
                .observe([row("甲", "更改")], true, false, CONFIRM + 1)
                .is_empty()
        );
        assert_eq!(
            watch
                .observe([row("乙", "[99+条] B")], false, false, CONFIRM + 1)
                .len(),
            1
        );
        assert!(
            watch
                .observe([row("乙", "[99+条] B")], true, false, CONFIRM + 1)
                .is_empty()
        );
    }

    #[test]
    fn bound_distinct_accounts_and_suppress_foreground() {
        let mut watch = Watch::default();
        assert!(
            watch
                .observe((0..500).map(|i| row(&i.to_string(), "X")), true, false, 0)
                .is_empty()
        );
        assert_eq!(watch.seen.len(), REMEMBER);
        assert!(!watch.seen.contains_key("99") && watch.seen.contains_key("100"));
        assert!(
            watch
                .observe([row("100", "[3条] Y")], true, true, 0)
                .is_empty()
        );
        assert!(
            watch
                .observe(
                    [row("100", "[3条] Y"), row("订阅号", "[5条] Z")],
                    true,
                    false,
                    0
                )
                .is_empty()
        );
    }
}

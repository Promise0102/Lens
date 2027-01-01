//! Content for the local Android notification. The platform keeps its
//! permission check, channel, private visibility and lock-screen redaction.

use regex::Regex;
use serde_json::{Value, json};
use std::{fmt::Write, sync::LazyLock};

static BREAKS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\p{Cc}\p{Cf}\s]+").expect("constant Unicode separator pattern"));

/// Retain Android's UTF-16 budget without splitting an emoji at the limit.
fn line(input: &str, mut budget: usize, fallback: &str) -> String {
    let clean = BREAKS.replace_all(input, " ");
    let result: String = clean
        .trim()
        .chars()
        .take_while(|c| {
            let Some(rest) = budget.checked_sub(c.len_utf16()) else {
                return false;
            };
            budget = rest;
            true
        })
        .collect();
    if result.is_empty() {
        fallback.to_owned()
    } else {
        result
    }
}

fn text(value: &Value, limit: usize, fallback: &str) -> String {
    line(
        &value
            .as_str()
            .unwrap_or_default()
            .replace(super::forbidden, ""),
        limit,
        fallback,
    )
}

pub(super) fn work(body: &str) -> Option<Vec<u8>> {
    let notice: Value = serde_json::from_str(body).ok()?;
    let action = notice.get("kind")?.as_str()?;
    let app = notice.get("app")?.as_str()?;
    if app.trim().is_empty() || app.len() > 64 || app.chars().any(super::forbidden) {
        return None;
    }
    let options = notice["options"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    if options.len() > 64 || options.iter().any(|opt| !opt.is_string()) {
        return None;
    }
    let topic = text(&notice["title"], 96, "Codex 任务");
    let (title, content) = match action {
        "progress" => ("进度已完成".to_owned(), line(app, 72, "已选择的程序")),
        "done" => (
            format!("已完成 · {topic}"),
            "Codex 已完成本轮工作".to_owned(),
        ),
        "choice" => {
            let mut content = text(&notice["question"], 500, "请回电脑查看并选择");
            for (i, item) in options.iter().take(8).enumerate() {
                write!(content, "\n{}. {}", i + 1, text(item, 160, "")).ok()?;
            }
            (format!("待选择 · {topic}"), content)
        }
        _ => return None,
    };
    serde_json::to_vec(&json!({"title":title,"text":content})).ok()
}

pub(super) fn file(name: &str) -> String {
    line(name, 160, "")
}

pub(super) fn status(clipboard: bool, island: bool) -> &'static str {
    match (clipboard, island) {
        (true, true) => "剪贴板已连接 · 可接收灵动岛文件和提醒",
        (true, false) => "剪贴板已连接 · 正在等待灵动岛",
        (false, true) => "灵动岛已连接 · 正在等待剪贴板",
        (false, false) => "正在等待电脑连接",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rendered(input: Value) -> Value {
        serde_json::from_slice(&work(&input.to_string()).unwrap()).unwrap()
    }
    #[test]
    fn notifications_collapse_controls_and_limit_visible_choices() {
        let card =
            rendered(json!({"kind":"choice","app":"Lens","options":vec!["  a\u{ad} b  ";10]}));
        assert_eq!(card["title"], "待选择 · Codex 任务");
        let rows: Vec<_> = card["text"].as_str().unwrap().lines().collect();
        assert_eq!(rows.len(), 9);
        assert_eq!(rows[0], "请回电脑查看并选择");
        assert_eq!(rows[8], "8. a b");
        assert_eq!(file(" A\tB \u{200b} C "), "A B C");
        assert_eq!(line("A📱C", 2, ""), "A");
        assert_eq!(line("A📱C", 3, ""), "A📱");
    }

    #[test]
    fn typed_notices_and_connection_signals() {
        assert_eq!(
            rendered(json!({"app":"test","kind":"progress"})),
            json!({"title":"进度已完成","text":"test"})
        );
        assert_eq!(
            rendered(json!({"app":"test","kind":"done","title":"测试"})),
            json!({"title":"已完成 · 测试","text":"Codex 已完成本轮工作"})
        );
        assert!(status(true, false).contains("正在等待灵动岛"));
        assert!(status(false, true).contains("正在等待剪贴板"));
        assert!(status(true, true).contains("可接收"));
        assert_eq!(status(false, false), "正在等待电脑连接");
    }
}

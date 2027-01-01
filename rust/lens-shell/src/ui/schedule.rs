//! The host represents countdown dates as whole days since 1970-01-01.
//! Tasks use local calendar dates. Neither conversion needs a time zone.
use super::{canvas::*, *};
use lens_core::productivity::Date;

pub(super) const ALERTS: Id = "island-notifications";

fn digits(part: &str) -> Option<i32> {
    part.bytes()
        .all(|c| c.is_ascii_digit())
        .then(|| part.parse().ok())?
}
pub(super) fn parse_day(text: &str) -> Option<Date> {
    if text.len() != 10 || text.get(4..5) != Some("-") || text.get(7..8) != Some("-") {
        return None;
    }
    let d = Date::new(
        digits(&text[..4])?,
        digits(&text[5..7])?,
        digits(&text[8..])?,
    );
    d.valid().then_some(d)
}
pub(super) fn task_date(text: &str) -> bool {
    parse_day(text).is_some_and(|d| (1970..=2999).contains(&d.year))
}
fn countdown(text: &str) -> Option<i32> {
    let days = parse_day(text)?.epoch_days();
    (1..=2932896).contains(&days).then_some(days)
}
fn date_text(value: &Value) -> Option<String> {
    let days = i32::try_from(value.as_i64()?).ok()?;
    if days <= 0 {
        return None;
    }
    let d = Date::from_epoch(days)?;
    Some(format!("{:04}-{:02}-{:02}", d.year, d.month, d.day))
}
pub(super) fn clock(text: &str) -> bool {
    text.len() == 5
        && text.get(2..3) == Some(":")
        && digits(&text[..2]).is_some_and(|n| n < 24)
        && digits(&text[3..]).is_some_and(|n| n < 60)
}

impl Ui {
    pub(super) fn edit_state(&self, scope: Id) -> &Value {
        if scope == board::SCOPE {
            self.task
                .map_or(&Value::Null, |i| &self.state(scope)["tasks"][i])
        } else {
            self.state(scope)
        }
    }
    pub(super) fn edit_allowed(&self, scope: Id, key: Id) -> bool {
        let state = self.state(scope);
        if self.busy(scope) {
            return false;
        }
        match (scope, key) {
            ("weather", "query") => self.cities.is_some(),
            ("countdown", "date") => {
                self.point.page == scope && state["preset"] == "custom" && state[key].is_u64()
            }
            ("dynamicIsland", "countdownDate") => self.point.page == scope && state[key].is_u64(),
            (ALERTS, "offWorkTime" | "sleepTime") => {
                self.point.page == "dynamicIsland"
                    && self.point.tab == "notifications"
                    && state[if key == "offWorkTime" {
                        "offWorkEnabled"
                    } else {
                        "sleepEnabled"
                    }] == true
                    && state[key].is_string()
            }
            (board::SCOPE, _) => self.task_editable(key),
            _ => false,
        }
    }
    pub(super) fn edit_limit(&self) -> usize {
        match self.prompt {
            Some(Prompt::Edit(board::SCOPE, "add" | "title") | Prompt::Step(_)) => 500,
            Some(Prompt::Edit(board::SCOPE, "notes")) => 10_000,
            Some(Prompt::Edit(_, "date" | "countdownDate")) => 10,
            Some(Prompt::Edit(_, "sleepTime" | "offWorkTime" | "time" | "end")) => 5,
            Some(Prompt::Number(_)) => 12,
            Some(Prompt::Edit(_, "days")) => 3,
            Some(Prompt::Edit(_, "reminder")) => 6,
            _ => 80,
        }
    }
    pub(super) fn edit_valid(&self) -> bool {
        let text = self.name.text();
        match self.prompt {
            Some(Prompt::Number(n)) => n.parse(&text).is_some(),
            Some(Prompt::Edit(board::SCOPE, "date")) => task_date(&text),
            Some(Prompt::Edit(_, "date" | "countdownDate")) => countdown(&text).is_some(),
            Some(Prompt::Edit(_, "sleepTime" | "offWorkTime" | "time" | "end")) => clock(&text),
            Some(Prompt::Edit(_, "days")) => digits(&text).is_some_and(|v| (1..=366).contains(&v)),
            Some(Prompt::Edit(_, "reminder")) => digits(&text).is_some_and(|v| v <= 525600),
            Some(Prompt::Edit(_, "query")) => true,
            Some(Prompt::Edit(board::SCOPE, "notes")) => {
                self.board_writable() && board::valid_notes(&self.name.raw())
            }
            Some(Prompt::Edit(board::SCOPE, "add" | "title") | Prompt::Step(_)) => {
                self.name.valid() && text.encode_utf16().count() <= 500
            }
            _ => self.name.valid(),
        }
    }
    fn edit_text(&self, scope: Id, key: Id) -> String {
        let val = &self.edit_state(scope)[key];
        match (scope, key) {
            (board::SCOPE, "query") => self.board_query.clone(),
            ("weather", "query") => self
                .cities
                .as_ref()
                .map(|v| v.query.clone())
                .unwrap_or_default(),
            ("countdown", "date") | ("dynamicIsland", "countdownDate") => {
                date_text(val).unwrap_or_default()
            }
            (board::SCOPE, "days" | "reminder") => {
                val.as_u64().map(|v| v.to_string()).unwrap_or_default()
            }
            _ => val.as_str().unwrap_or_default().to_owned(),
        }
    }
    pub(super) fn begin_edit(&mut self, scope: Id, key: Id) {
        if self.edit_allowed(scope, key) {
            self.reset_focus();
            self.prompt = Some(Prompt::Edit(scope, key));
            self.focus = "dialog/name".into();
            self.name = collections::Name::selected(&self.edit_text(scope, key), self.edit_limit());
            if self.memo() {
                self.name.key(36);
            }
        }
    }
    pub(super) fn save_edit(&mut self, scope: Id, key: Id, text: &str) -> Option<Action> {
        match (scope, key) {
            (board::SCOPE, "query") => {
                self.board_query = text.to_owned();
                self.offset = 0;
                self.filter();
                None
            }
            ("weather", "query") => {
                self.cities.as_mut()?.search(text);
                self.offset = 0;
                self.filter();
                None
            }
            ("countdown", "date") | ("dynamicIsland", "countdownDate") => {
                self.send(scope, key, json!(countdown(text)?))
            }
            (ALERTS, _) => self.send(scope, key, json!(text)),
            (board::SCOPE, "days" | "reminder") => self.board_action(key, json!(digits(text)?)),
            (board::SCOPE, _) => self.board_action(key, json!(text)),
            _ => None,
        }
    }
}
impl Scene<'_> {
    pub fn edit_dialog(&self, scope: Id, key: Id) -> (Id, [Id; 3], Id) {
        let title = match key {
            "query" if scope == board::SCOPE => self.t("查找待办", "Find tasks"),
            "query" => self.t("查找城市", "Find a city"),
            "add" if self.ui.board_day.is_some() => {
                self.t("添加所选日期的待办", "Add for selected day")
            }
            "add" => self.t("添加今天的待办", "Add a task for today"),
            "notes" => self.t("待办备注", "Task notes"),
            "title" => self.t("修改待办标题", "Edit task title"),
            "sleepTime" => self.t("睡眠时间", "Bedtime"),
            "offWorkTime" => self.t("下班时间", "End of work"),
            "time" => self.t("开始时间", "Start time"),
            "end" => self.t("结束时间", "End time"),
            "days" => self.t("持续天数", "Days"),
            "reminder" => self.t("提前提醒", "Reminder"),
            _ => self.t("设置日期", "Set date"),
        };
        let hint = match (scope, key) {
            (board::SCOPE, "query") => self.t(
                "查找标题或备注，留空显示全部。",
                "Search titles or notes. Clear to show all.",
            ),
            ("weather", "query") => self.t(
                "输入地名或拼音，留空显示全部地区。",
                "Enter a name or pinyin. Clear to show all locations.",
            ),
            (board::SCOPE, "notes") if !self.ui.board_writable() => self.t(
                "只读 · 上下方向键或滚轮翻阅",
                "Read only · Scroll or use the arrow keys",
            ),
            (board::SCOPE, "notes") => self.t(
                "Enter 换行，Ctrl + Enter 保存",
                "Enter for a new line, Ctrl + Enter to save",
            ),
            (board::SCOPE, "add" | "title") => self.t("待办标题", "Task title"),
            (board::SCOPE, "date") => "YYYY-MM-DD    ·    1970-01-01 — 2999-12-31",
            (board::SCOPE, "days") => self.t("1 至 366 天", "1 to 366 days"),
            (board::SCOPE, "reminder") => self.t(
                "0 至 525600 分钟，0 表示准时提醒。",
                "0 to 525600 minutes. Use 0 for start time.",
            ),
            (_, "date" | "countdownDate") => "YYYY-MM-DD    ·    1970-01-02 — 9999-12-31",
            _ => "HH:mm    ·    00:00 — 23:59",
        };
        (
            title,
            [hint, "", ""],
            if key == "query" {
                self.t("搜索", "Search")
            } else {
                self.t("保存", "Save")
            },
        )
    }
    pub fn edit_row(&mut self, scope: Id, key: Id, label: &str) {
        let text = self.ui.edit_text(scope, key);
        let b = self.row(57., label);
        self.button(
            rect(b.right() - 170., b.mid() - 17., 151., 34.),
            &format!("edit/{scope}/{key}"),
            if text.is_empty() {
                self.t("设置", "Set")
            } else {
                &text
            },
            Control::Edit(scope, key),
            false,
            self.ui.edit_allowed(scope, key),
        );
    }
    pub fn pages(&mut self, total: usize, per: usize) -> usize {
        let n = total.div_ceil(per);
        if n <= 1 {
            return 0;
        }
        let page = (self.ui.offset / per).min(n - 1);
        let b = self.main;
        let y = self.y;
        self.button(
            rect(b.x, y, 96., 33.),
            "page/prev",
            self.t("上一页", "Previous"),
            Control::Page(page.saturating_sub(1) * per),
            false,
            page > 0,
        );
        self.label(
            rect(b.x + 96., y, b.w - 192., 33.),
            &format!("{} / {}     ·     {}", page + 1, n, total),
            14.,
            DIM,
            true,
            1,
        );
        self.button(
            rect(b.right() - 96., y, 96., 33.),
            "page/next",
            self.t("下一页", "Next"),
            Control::Page((page + 1) * per),
            false,
            page + 1 < n,
        );
        self.y += 43.;
        page * per
    }
}

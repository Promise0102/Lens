use super::{board::SCOPE, canvas::*, *};

impl Scene<'_> {
    pub fn task_board(&mut self) {
        let state = self.ui.state(SCOPE);
        if state["available"] != true {
            self.note(self.t("待办服务暂不可用", "Task service unavailable"), DIM);
            return;
        }
        if state["writable"] != true {
            self.note(
                self.t(
                    "只读模式，当前无法更改待办。",
                    "Read only. Tasks cannot be changed.",
                ),
                DIM,
            );
        }
        if let Some(index) = self.ui.task {
            self.task_details(&state["tasks"][index]);
            return;
        }
        let Some(rows) = state["tasks"].as_array() else {
            return;
        };
        let today = state["today"].as_str().unwrap_or("");
        let query = self.ui.board_query.to_lowercase();
        let filter = if self.ui.board_day.is_some() {
            0
        } else {
            self.ui.point.filter
        };
        let mut shown: Vec<_> = rows
            .iter()
            .enumerate()
            .filter(|(_, row)| {
                let done = row["completed"] == true;
                let date = row["date"].as_str().unwrap_or("");
                let visible = match filter {
                    1 => date == today || (!done && !date.is_empty() && date < today),
                    2 => !done && date > today,
                    3 => done,
                    4 => calendar::this_week(today, date),
                    5 => !done && !date.is_empty() && date < today,
                    _ => true,
                };
                visible
                    && (query.is_empty()
                        || ["title", "notes"].iter().any(|k| {
                            row[*k]
                                .as_str()
                                .is_some_and(|s| s.to_lowercase().contains(&query))
                        }))
            })
            .collect();
        shown.sort_by_key(|(_, row)| {
            if row["completed"] == true {
                (true, "", "")
            } else {
                (
                    false,
                    row["date"].as_str().unwrap_or(""),
                    row["time"].as_str().unwrap_or(""),
                )
            }
        });
        let b = self.main;
        self.label(
            rect(b.x + 3., self.y, b.w - 345., 36.),
            &format!("{today}   ·   {}", shown.len()),
            15.,
            TEXT,
            true,
            0,
        );
        let month = self.ui.board_day.is_some();
        self.button(
            rect(b.right() - 330., self.y, 95., 36.),
            "tasks/month",
            if month {
                self.t("列表", "List")
            } else {
                self.t("月历", "Calendar")
            },
            Control::Day(if month {
                None
            } else {
                schedule::parse_day(today)
            }),
            month,
            !self.ui.busy(SCOPE) && schedule::task_date(today),
        );
        self.button(
            rect(b.right() - 227., self.y, 95., 36.),
            "tasks/search",
            self.t("查找", "Search"),
            Control::Edit(SCOPE, "query"),
            false,
            !self.ui.busy(SCOPE),
        );
        self.button(
            rect(b.right() - 124., self.y, 124., 36.),
            "tasks/add",
            self.t("添加待办", "Add task"),
            Control::Edit(SCOPE, "add"),
            true,
            self.ui.edit_allowed(SCOPE, "add"),
        );
        self.y += 45.;
        if !query.is_empty() {
            self.font(
                rect(b.x + 3., self.y, b.w - 6., 28.),
                &format!("{}   ·   {}", self.t("搜索", "Search"), self.ui.board_query),
                14.,
                DIM,
                false,
                0,
                "",
            );
            self.y += 34.;
        }
        if let Some(day) = self.ui.board_day {
            self.task_month(day, &shown);
            return;
        }
        let width = (b.w + 7.) / 6. - 7.;
        for (i, (cn, en)) in [
            ("全部", "All"),
            ("今天及逾期", "Today+late"),
            ("计划中", "Upcoming"),
            ("已完成", "Done"),
            ("本周", "This week"),
            ("已逾期", "Overdue"),
        ]
        .iter()
        .enumerate()
        {
            self.button(
                rect(b.x + i as f32 * (width + 7.), self.y, width, 34.),
                &format!("tasks/filter/{i}"),
                self.t(cn, en),
                Control::Filter(i as u8),
                filter == i as u8,
                true,
            );
        }
        self.y += 45.;
        if shown.is_empty() {
            self.note(self.t("这里还没有待办", "No tasks in this view"), DIM);
        }
        let start = self.pages(shown.len(), 12);
        for (i, (index, task)) in shown.into_iter().skip(start).take(12).enumerate() {
            let b = self.row(66., "");
            let done = task["completed"] == true;
            let color = match task["color"].as_str() {
                Some("red") => 0xfffe8283,
                Some("orange") => 0xfffeb26b,
                Some("yellow") => 0xfff1ce60,
                Some("green") => GOOD,
                Some("blue") => 0xff80b1ff,
                _ => DIM,
            };
            self.fill(rect(b.x + 14., b.y + 15., 5., 36.), 2.5, color);
            self.font(
                rect(b.x + 30., b.y + 6., b.w - 155., 27.),
                task["title"].as_str().unwrap_or(""),
                15.,
                if done { SUB } else { TEXT },
                true,
                0,
                "",
            );
            let date = task["date"].as_str().unwrap_or("");
            let time = if task["allDay"] == true {
                self.t("全天", "All day")
            } else {
                task["time"].as_str().unwrap_or("")
            };
            let overdue = !done && !date.is_empty() && date < today;
            let status = if done {
                self.t("已完成", "Done")
            } else if overdue {
                self.t("已逾期", "Overdue")
            } else if date.is_empty() {
                self.t("未安排", "Unscheduled")
            } else if date == today {
                self.t("今天", "Today")
            } else {
                self.t("计划中", "Upcoming")
            };
            self.label(
                rect(b.x + 30., b.y + 34., b.w - 155., 23.),
                &format!("{status}    {date}    {time}"),
                13.,
                if done {
                    GOOD
                } else if overdue {
                    0xffef9684
                } else {
                    DIM
                },
                false,
                0,
            );
            self.button(
                rect(b.right() - 108., b.mid() - 17., 92., 34.),
                &format!("tasks/detail/{i}"),
                self.t("详情", "Details"),
                Control::Set(SCOPE, "detail", json!(index)),
                false,
                !self.ui.busy(SCOPE),
            );
        }
    }
    fn task_details(&mut self, row: &Value) {
        let edit = self.ui.board_writable();
        let b = self.main;
        let done = row["completed"] == true;
        for (i, (key, label)) in [
            ("list", self.t("返回列表", "Back to list")),
            ("open", self.t("独立窗口", "Pop out")),
            (
                if done { "restore" } else { "complete" },
                if done {
                    self.t("恢复待办", "Restore")
                } else {
                    self.t("完成待办", "Complete")
                },
            ),
            ("remove", self.t("删除", "Delete")),
        ]
        .into_iter()
        .enumerate()
        {
            let width = (b.w + 7.) / 4. - 7.;
            self.button(
                rect(b.x + i as f32 * (width + 7.), self.y, width, 35.),
                &format!("tasks/{key}"),
                label,
                Control::Set(SCOPE, key, Value::Null),
                i == 2,
                edit || i == 0 && !self.ui.busy(SCOPE),
            );
        }
        self.y += 46.;
        let b = self.row(58., "");
        self.font(
            rect(b.x + 16., b.y, b.w - 160., b.h),
            row["title"].as_str().unwrap_or(""),
            16.,
            TEXT,
            true,
            0,
            "",
        );
        self.button(
            rect(b.right() - 132., b.mid() - 17., 116., 34.),
            "tasks/title",
            self.t("修改标题", "Rename"),
            Control::Edit(SCOPE, "title"),
            false,
            self.ui.edit_allowed(SCOPE, "title"),
        );
        let b = self.row(58., "");
        let note = row["notes"].as_str().filter(|s| !s.is_empty());
        self.font(
            rect(b.x + 16., b.y, b.w - 160., b.h),
            note.and_then(|s| s.lines().next())
                .unwrap_or(self.t("暂无备注", "No notes")),
            14.,
            DIM,
            false,
            0,
            "",
        );
        self.button(
            rect(b.right() - 132., b.mid() - 17., 116., 34.),
            "tasks/notes",
            if edit {
                self.t("编辑备注", "Edit notes")
            } else {
                self.t("查看备注", "View notes")
            },
            Control::Edit(SCOPE, "notes"),
            false,
            self.ui.edit_allowed(SCOPE, "notes"),
        );
        self.edit_row(SCOPE, "date", self.t("日期", "Date"));
        if row["date"].as_str().is_some_and(schedule::task_date) {
            if row["allDay"] == false {
                self.action(
                    SCOPE,
                    "allDay",
                    self.t("安排为全天", "All-day task"),
                    self.t("设为全天", "Set all day"),
                );
            }
            self.edit_row(
                SCOPE,
                "time",
                if row["allDay"] == true {
                    self.t("全天 · 改为定时", "Set start time")
                } else {
                    self.t("开始时间", "Start time")
                },
            );
            if row["allDay"] == false {
                self.edit_row(SCOPE, "end", self.t("结束时间", "End time"));
            }
            self.edit_row(SCOPE, "days", self.t("持续天数", "Days"));
            self.choice(
                SCOPE,
                "frequency",
                self.t("重复", "Repeat"),
                &[
                    ("none", "不重复", "None"),
                    ("daily", "每天", "Daily"),
                    ("weekdays", "工作日", "Weekdays"),
                    ("weekly", "每周", "Weekly"),
                    ("monthly", "每月", "Monthly"),
                ],
            );
            let reminder = row["reminder"].as_i64().unwrap_or(-1);
            let label = match reminder {
                -2 => self.t("固定时间提醒", "Fixed reminder").to_owned(),
                -1 => self.t("不提醒", "No reminder").to_owned(),
                0 => self.t("准时提醒", "At start").to_owned(),
                n => format!("{} {n} min", self.t("提前", "Before")),
            };
            let b = self.row(58., &label);
            self.button(
                rect(b.right() - 244., b.mid() - 17., 112., 34.),
                "tasks/reminder",
                self.t("修改提醒", "Reminder"),
                Control::Edit(SCOPE, "reminder"),
                false,
                self.ui.edit_allowed(SCOPE, "reminder"),
            );
            self.button(
                rect(b.right() - 125., b.mid() - 17., 108., 34.),
                "tasks/disable",
                self.t("不提醒", "Turn off"),
                Control::Set(SCOPE, "reminder", json!(-1)),
                false,
                edit && reminder != -1,
            );
        }
        self.choice(
            SCOPE,
            "color",
            self.t("标签颜色", "Label color"),
            &[
                ("none", "无", "None"),
                ("red", "红", "Red"),
                ("orange", "橙", "Orange"),
                ("yellow", "黄", "Yellow"),
                ("green", "绿", "Green"),
                ("blue", "蓝", "Blue"),
            ],
        );
        if let Some(steps) = row["subtasks"].as_array() {
            let done = steps
                .iter()
                .filter(|step| step["completed"] == true)
                .count();
            let b = self.row(
                55.,
                &format!(
                    "{}   {done} / {}",
                    self.t("子任务", "Subtasks"),
                    steps.len()
                ),
            );
            self.button(
                rect(b.right() - 132., b.mid() - 17., 116., 34.),
                "tasks/newStep",
                self.t("添加子任务", "Add subtask"),
                Control::Set(SCOPE, "newStep", Value::Null),
                false,
                self.ui.step_allowed(None),
            );
            for (i, step) in steps.iter().enumerate() {
                let b = self.row(54., "");
                let done = step["completed"] == true;
                self.font(
                    rect(b.x + 16., b.y, b.w - 305., b.h),
                    step["title"].as_str().unwrap_or(""),
                    14.,
                    if done { SUB } else { TEXT },
                    false,
                    0,
                    "",
                );
                self.button(
                    rect(b.right() - 267., b.mid() - 17., 84., 34.),
                    &format!("tasks/step/{i}"),
                    if done {
                        self.t("恢复", "Restore")
                    } else {
                        self.t("完成", "Complete")
                    },
                    Control::Set(SCOPE, "step", json!(i)),
                    done,
                    edit,
                );
                for (n, (key, label)) in [
                    ("renameStep", self.t("编辑", "Edit")),
                    ("removeStep", self.t("删除", "Delete")),
                ]
                .into_iter()
                .enumerate()
                {
                    self.button(
                        rect(b.right() - 175. + n as f32 * 84., b.mid() - 17., 76., 34.),
                        &format!("tasks/{key}/{i}"),
                        label,
                        Control::Set(SCOPE, key, json!(i)),
                        false,
                        edit,
                    );
                }
            }
        }
    }
}

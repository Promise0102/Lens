//! Local civil days, including cross-month tasks. The calendar only queues
//! date patches; the next board snapshot supplies the authoritative schedule.
use super::{board::SCOPE, canvas::*, *};
use lens_core::productivity::Date;

pub(super) fn wire_date(day: Date) -> String {
    format!("{:04}-{:02}-{:02}", day.year, day.month, day.day)
}
fn supported(day: Date) -> bool {
    day.valid() && (1970..=2999).contains(&day.year)
}
fn monday(day: Date) -> i32 {
    day.epoch_days() - (day.weekday() + 6) % 7
}
pub(super) fn this_week(today: &str, day: &str) -> bool {
    match (schedule::parse_day(today), schedule::parse_day(day)) {
        (Some(today), Some(day)) => monday(today) == monday(day),
        _ => false,
    }
}

impl Ui {
    pub(super) fn drop_task(&mut self, hit: &Hit, x: f32, y: f32) -> Option<Action> {
        let Control::Set(SCOPE, "detail", value) = &hit.action else {
            return None;
        };
        let target = self.find(x, y)?;
        if !target
            .id
            .strip_prefix("month/")
            .is_some_and(schedule::task_date)
        {
            return None;
        }
        let Control::Day(Some(day)) = target.action else {
            return None;
        };
        let index = usize::try_from(value.as_u64()?).ok()?;
        let task = self.state(SCOPE)["tasks"].get(index)?;
        if self.task.is_some()
            || !self.board_writable()
            || !supported(day)
            || task["date"] == wire_date(day)
            || task["completed"] == true
        {
            return None;
        }
        // Reuse normal date editing so timed/all-day durations are preserved.
        self.task = Some(index);
        let result = self.board_action("date", json!(wire_date(day)));
        self.task = None;
        result
    }
}
impl Scene<'_> {
    pub fn task_month(&mut self, day: Date, tasks: &[(usize, &Value)]) {
        let b = self.main;
        let top = self.y;
        let grid = (b.w * 0.48).min(500.);
        let width = grid / 7.;
        let cell_h = ((self.body.h - 126.) / 6.).clamp(31., 54.);
        let first = monday(Date::new(day.year, day.month, 1));
        let mut dots = [0u8; 42];
        let mut agenda = Vec::new();
        for &(i, task) in tasks {
            let Some(start) = task["date"].as_str().and_then(schedule::parse_day) else {
                continue;
            };
            let pos = start.epoch_days() - first;
            let days = task["days"].as_i64().unwrap_or(1).clamp(1, 366) as i32;
            for n in pos.max(0)..(pos + days).min(42) {
                dots[n as usize] |= if task["completed"] == true { 2 } else { 1 };
            }
            if (pos..pos + days).contains(&(day.epoch_days() - first)) {
                agenda.push((i, task));
            }
        }
        let today = self.ui.state(SCOPE)["today"]
            .as_str()
            .and_then(schedule::parse_day)
            .filter(|d| supported(*d));
        for (id, x, caption, dest) in [
            ("prev", b.x, "‹", day.step_month(-1)),
            ("next", b.x + grid - 103., "›", day.step_month(1)),
            ("today", b.x + grid - 65., self.t("今天", "Today"), today),
        ] {
            self.button(
                rect(x, top, if id == "today" { 63. } else { 34. }, 32.),
                &format!("month/{id}"),
                caption,
                Control::Day(dest),
                false,
                dest.is_some_and(supported) && dest != Some(day),
            );
        }
        self.label(
            rect(b.x + 35., top, grid - 140., 32.),
            &format!("{:04} / {:02}", day.year, day.month),
            15.,
            WHITE,
            true,
            1,
        );
        for (n, label) in self.t("一二三四五六日", "MTWTFSS").chars().enumerate() {
            self.label(
                rect(b.x + n as f32 * width, top + 35., width, 20.),
                &label.to_string(),
                12.,
                DIM,
                false,
                1,
            );
        }
        let dragging = self
            .ui
            .pressed
            .as_ref()
            .is_some_and(|hit| matches!(hit.action, Control::Set(SCOPE, "detail", _)))
            && self.ui.board_writable();
        for (index, progress) in dots.iter().enumerate() {
            let Some(date) = Date::from_epoch(first + index as i32) else {
                continue;
            };
            let id = format!("month/{}", wire_date(date));
            let cell = rect(
                b.x + (index % 7) as f32 * width,
                top + 56. + (index / 7) as f32 * cell_h,
                width,
                cell_h,
            )
            .pad(1.5);
            let selected = date == day;
            let enabled = supported(date);
            let hot = if enabled {
                self.hit(cell, &id, Control::Day(Some(date)))
            } else {
                0.
            };
            self.panel(
                cell,
                8.,
                if selected {
                    0xd85b6de4
                } else if dragging && self.ui.over == id {
                    0x8851bfac
                } else {
                    alpha(0x5794a5ff, 0.15 + 0.65 * hot)
                },
                if Some(date) == today { ACCENT } else { 0 },
            );
            self.label(
                rect(cell.x, cell.y, cell.w, cell.h - 3.),
                &date.day.to_string(),
                13.,
                if selected {
                    0xffffffff
                } else if !date.same_month(day) || !enabled {
                    SUB
                } else {
                    TEXT
                },
                selected,
                1,
            );
            if *progress != 0 {
                self.fill(
                    rect(cell.x + cell.w / 2. - 4., cell.end() - 6., 8., 3.),
                    1.5,
                    if *progress & 1 != 0 { GOOD } else { SUB },
                );
            }
            self.focus(cell, &id, 8.);
        }
        let x = b.x + grid + 13.;
        let w = b.w - grid - 13.;
        self.label(
            rect(x, top, w, 32.),
            &format!("{}   ·   {}", wire_date(day), agenda.len()),
            15.,
            WHITE,
            true,
            0,
        );
        let height = cell_h * 6.;
        let count = ((height / 60.) as usize).max(3);
        let total = agenda.len().div_ceil(count);
        let page = (self.ui.offset / count).min(total.saturating_sub(1));
        if total > 1 {
            for (n, glyph, target, enabled) in [
                (0, "‹", page.saturating_sub(1), page > 0),
                (1, "›", page + 1, page + 1 < total),
            ] {
                self.button(
                    rect(b.right() - 72. + n as f32 * 37., top, 34., 31.),
                    &format!("month/page/{n}"),
                    glyph,
                    Control::Page(target * count),
                    false,
                    enabled,
                );
            }
        }
        self.label(
            rect(x, top + 33., w, 20.),
            if !self.ui.board_writable() {
                self.t("点击查看待办", "Click to view")
            } else if agenda.is_empty() {
                self.t("这天暂无待办", "No tasks on this day")
            } else {
                self.t(
                    "点按查看，拖动未完成项改期",
                    "Click to view, drag open tasks to move",
                )
            },
            12.,
            DIM,
            false,
            0,
        );
        for (n, &(index, task)) in agenda.iter().skip(page * count).take(count).enumerate() {
            let row = rect(
                x,
                top + 56. + n as f32 * height / count as f32,
                w,
                height / count as f32 - 5.,
            );
            let id = format!("month/task/{n}");
            let hot = self.hit(row, &id, Control::Set(SCOPE, "detail", json!(index)));
            self.panel(
                row,
                11.,
                SURFACE,
                if hot > 0. { alpha(ACCENT, hot) } else { EDGE },
            );
            let done = task["completed"] == true;
            self.font(
                rect(x + 11., row.y + 4., w - 22., 24.),
                task["title"].as_str().unwrap_or(""),
                14.,
                if done { SUB } else { TEXT },
                true,
                0,
                "",
            );
            let status = if done {
                self.t("已完成", "Done")
            } else if task["allDay"] == true {
                self.t("全天", "All day")
            } else {
                task["time"].as_str().unwrap_or("")
            };
            self.label(
                rect(x + 11., row.y + 27., w - 22., 23.),
                status,
                12.,
                if done { GOOD } else { DIM },
                false,
                0,
            );
            self.focus(row, &id, 11.);
        }
        self.y = top + 56. + height;
    }
}

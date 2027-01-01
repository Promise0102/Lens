//! Native precision editors retain the original slider bounds and multiplier.
use super::{canvas::*, *};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Number {
    pub scope: Id,
    pub key: Id,
    low: i32,
    high: i32,
    scale: i32,
    current: i32,
}
impl Number {
    pub fn hint(self, label: &str) -> String {
        let unit = self.scale as f64;
        let step = if self.key == "hoverDelayMs" {
            50.
        } else {
            1. / unit
        };
        format!(
            "{label}  {} – {}   ·   Δ {step}",
            self.low as f64 / unit,
            self.high as f64 / unit
        )
    }
    pub fn parse(self, text: &str) -> Option<i32> {
        // Parse decimal ticks exactly. Exponents, sub-step values and
        // arithmetic overflow must not turn into valid controls by rounding.
        let unsigned = text.strip_prefix('-').unwrap_or(text);
        let (whole, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
        let fractional_digits = self.scale.ilog10() as usize;
        let fraction = fraction.trim_end_matches('0');
        if whole.is_empty()
            || fraction.len() > fractional_digits
            || !whole
                .bytes()
                .chain(fraction.bytes())
                .all(|c| c.is_ascii_digit())
        {
            return None;
        }
        let mut ticks = whole.parse::<i32>().ok()?.checked_mul(self.scale)?;
        if !fraction.is_empty() {
            let factor = 10_i32.pow((fractional_digits - fraction.len()) as u32);
            ticks = ticks.checked_add(fraction.parse::<i32>().ok()?.checked_mul(factor)?)?;
        }
        if text.starts_with('-') {
            ticks = ticks.checked_neg()?;
        }
        if !(self.low..=self.high).contains(&ticks) {
            return None;
        }
        if self.key == "hoverDelayMs" && ticks % 50 != 0 {
            return None;
        }
        Some(ticks)
    }
}
impl Ui {
    pub(super) fn number(&self, scope: Id, key: Id, low: i32, high: i32, current: i32) -> Number {
        let scale = if scope == glass::SCOPE {
            self.glass_param(key).map_or(1, |param| param.5)
        } else {
            1
        };
        Number {
            scope,
            key,
            low,
            high,
            scale,
            current,
        }
    }
    pub(super) fn number_allowed(&self, n: Number) -> bool {
        self.available(n.scope, n.key) && self.slider_value(n.scope, n.key) == Some(n.current)
    }
    pub(super) fn edit_number(&mut self, n: Number) {
        if !self.number_allowed(n) {
            return;
        }
        self.reset_focus();
        self.prompt = Some(Prompt::Number(n));
        self.focus = "dialog/name".into();
        self.name =
            collections::Name::selected(&self.slider_label(n.scope, n.key, n.current, ""), 12);
    }
    pub(crate) fn scale_draft(&self) -> Option<i32> {
        if !matches!(
            self.pressed.as_ref()?.action,
            Control::Range("applicationSettings", "interfaceScale", ..)
        ) {
            return None;
        }
        self.draft.filter(|n| (50..=75).contains(n))
    }
    pub(crate) fn confirmed_scale(&self) -> i32 {
        self.slider_value("applicationSettings", "interfaceScale")
            .unwrap_or(75)
            .clamp(50, 75)
    }
    pub(super) fn access_action(&self) -> Option<Id> {
        let p = self.state("island-notifications");
        if p["islandEnabled"] != true || self.enabled("dynamicIsland") != Some(true) {
            return None;
        }
        let mut action = None;
        for (key, channel) in [
            ("messagesQQ", "qq"),
            ("messagesWeChat", "wechat"),
            ("messagesAI", "ai"),
        ] {
            if p[key] != true {
                continue;
            }
            match p[channel].as_str() {
                Some("denied") => return Some("open-system-settings"),
                Some("attention" | "access-required" | "package-required") => {
                    action = Some("authorize")
                }
                _ => {}
            }
        }
        action
    }
}

impl Scene<'_> {
    fn path_line(&mut self, line: &str) {
        let b = rect(self.main.x, self.y, self.main.w, 32.);
        self.fill(b, 12., SURFACE);
        // Never transliterate a user path when Traditional Chinese is selected.
        self.font(
            rect(b.x + 16., b.y, b.w - 32., b.h),
            line,
            13.,
            TEXT,
            false,
            0,
            "",
        );
        self.y += 39.;
    }
    pub fn directory_info(&mut self) {
        let state = self.ui.state("applicationSettings");
        let pending = state["pendingDataDirectory"]
            .as_str()
            .filter(|s| !s.is_empty());
        for (label, path) in [
            (
                self.t("当前目录", "Current folder"),
                state["dataDirectory"].as_str(),
            ),
            (self.t("迁移目标", "Destination"), pending),
        ] {
            if let Some(path) = path.filter(|s| !s.is_empty()) {
                self.section(label);
                let budget = (self.main.w - 36.) as usize / 8;
                let mut width = 0;
                let mut line = String::new();
                for c in path.chars().filter(|c| !c.is_control()) {
                    let cells = if c.is_ascii() { 1 } else { 2 };
                    if width + cells > budget {
                        self.path_line(&line);
                        line.clear();
                        width = 0;
                    }
                    line.push(c);
                    width += cells;
                }
                if !line.is_empty() {
                    self.path_line(&line);
                }
            }
        }
        self.note(
            self.t(
                "更改目录后须完全退出并重启 Lens，设置和待办等数据才会迁移。",
                "Quit and restart Lens to move your settings, tasks and related data.",
            ),
            DIM,
        );
        if pending.is_some() {
            self.note(
                self.t(
                    "重新选择当前目录可以取消迁移。",
                    "Select the current folder again to cancel the move.",
                ),
                ACCENT,
            );
        }
        let error = match state["dataDirectoryError"].as_str() {
            Some("data-directory-invalid") => self.t(
                "请选择非磁盘根目录，且与当前目录互不包含。",
                "Choose a folder outside the current tree. Drive roots cannot be used.",
            ),
            Some("data-directory-unwritable") => self.t(
                "目标不可写，请选择有写入权限的目录。",
                "Choose a writable destination.",
            ),
            Some("data-directory-unavailable") => self.t(
                "原目录不可用，暂用备用目录。请检查磁盘后完全退出并重启。",
                "Using a fallback folder. Check the original drive and restart Lens.",
            ),
            Some("data-directory-conflict") => self.t(
                "目标目录已有同名数据，请选择空目录。",
                "The destination contains conflicting data. Choose an empty folder.",
            ),
            Some("data-directory-save") => self.t(
                "目录更改未保存，请重试。",
                "The folder change could not be saved.",
            ),
            Some("data-move") => self.t(
                "迁移失败，仍使用原目录。请重新选择。",
                "Move failed. The original folder is still in use.",
            ),
            Some(code) if !code.is_empty() => self.t(
                "目录更改失败，请重试。",
                "Could not change folder. Please retry.",
            ),
            _ => return,
        };
        self.note(error, 0xffeca29d);
    }
    pub fn backdrop_sample(&mut self, b: Box2) {
        let dark = if self.light { 0xffe8f0fc } else { 0xff151827 };
        let alpha_level = self
            .ui
            .preview_value("homeBackdrop", "transparency", 100)
            .clamp(0., 100.)
            / 100.;
        let tile = b.h / 7.;
        let width = (b.w * 0.5 / tile).floor() as usize;
        let grid = rect(b.x, b.y, tile * width as f32, b.h);
        for y in 0..7 {
            for x in 0..width {
                self.fill(
                    rect(
                        b.x + x as f32 * tile,
                        b.y + y as f32 * tile,
                        tile + 0.3,
                        tile + 0.3,
                    ),
                    0.,
                    if (x + y) % 2 == 0 {
                        0xff646c82
                    } else {
                        0xff464c62
                    },
                );
            }
        }
        let surface = match self.ui.state("homeBackdrop")["material"].as_str() {
            Some("none") => 0,
            Some("frosted-glass") => 0x86adc0e9,
            Some("acrylic") => 0xb1354778,
            _ => 0x475f83e5,
        };
        self.fill(grid, 0., surface);
        self.fill(grid, 0., alpha(dark, 1. - alpha_level));
        let sample = grid.pad(15.);
        self.panel(sample, 12., 0x2023376e, 0xa0d9e4ff);
        let mut y = sample.y + 15.;
        for ratio in [0.60, 0.34, 0.47] {
            self.fill(
                rect(sample.x + 16., y, sample.w * ratio, 5.),
                2.,
                0xc3ced8ff,
            );
            y += 18.;
        }
        let x = grid.right() + 20.;
        self.label(
            rect(x, b.y + 17., b.right() - x - 10., 38.),
            self.t("窗口背景", "Window backdrop"),
            18.,
            TEXT,
            true,
            0,
        );
        self.label(
            rect(x, b.y + 57., b.right() - x - 10., 30.),
            if alpha_level == 0. {
                self.t("纯色背景", "Solid background")
            } else {
                self.t("棋盘格表示透明区域", "Grid shows transparency")
            },
            14.,
            DIM,
            false,
            0,
        );
    }
}
impl Ui {
    pub(super) fn preview_value(&self, scope: Id, key: Id, default: i32) -> f32 {
        let dragging = self
            .pressed
            .as_ref()
            .is_some_and(|h| matches!(h.action,Control::Range(s,k,..) if s==scope && k==key));
        if dragging && let Some(value) = self.draft {
            return value as f32;
        }
        self.slider_value(scope, key).unwrap_or(default) as f32
    }
}

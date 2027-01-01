//! Native rendering policy. The shell owns executable selection and all paths.
//! Commands round-trip only a policy value and, for app rules, a validated row index.
use super::{canvas::*, *};

const SCOPE: Id = "applicationSettings";
const MODES: [(Id, Id, Id); 3] = [
    ("ignore", "保持运行", "Keep running"),
    ("monitor", "按显示器暂停", "Per display"),
    ("pause", "全部暂停", "Pause all"),
];
const RULES: [(Id, Id, Id, Id); 6] = [
    (
        "focusBehavior",
        "\u{e962}",
        "其他应用获得焦点时",
        "App in focus",
    ),
    (
        "maximizedBehavior",
        "\u{e922}",
        "其他应用最大化时",
        "App maximized",
    ),
    (
        "fullscreenBehavior",
        "\u{e740}",
        "其他应用全屏时",
        "Fullscreen app",
    ),
    (
        "audioBehavior",
        "\u{e767}",
        "其他应用播放音频时",
        "Audio playing",
    ),
    (
        "displayOffBehavior",
        "\u{e7f4}",
        "显示器息屏时",
        "Displays off",
    ),
    (
        "batteryBehavior",
        "\u{e83f}",
        "电脑使用电池时",
        "On battery",
    ),
];
const LIMIT: usize = 16;

pub(super) fn is_key(key: &str) -> bool {
    RULES.iter().any(|r| r.0 == key) || matches!(key, "chooseGame" | "removeGame" | "gameBehavior")
}
fn mode(value: &Value) -> bool {
    MODES.iter().any(|m| value == m.0)
}
fn valid_settings(settings: &Value) -> bool {
    settings
        .as_object()
        .is_some_and(|obj| obj.len() == RULES.len())
        && RULES.iter().all(|r| mode(&settings[r.0]))
}
fn programs(state: &Value) -> Option<(&[Value], &[Value])> {
    let paths = state["gamePrograms"].as_array()?;
    let actions = state["gameBehaviors"].as_array()?;
    (paths.len() <= LIMIT
        && paths.len() == actions.len()
        && paths.iter().all(|s| {
            s.as_str().is_some_and(|v| {
                !v.is_empty() && v.len() <= 2048 && !v.chars().any(char::is_control)
            })
        })
        && actions.iter().all(mode))
    .then_some((paths, actions))
}
impl Ui {
    pub(super) fn render_allowed(&self, key: Id) -> bool {
        if self.point.page != SCOPE || self.busy(SCOPE) {
            return false;
        }
        let state = self.state(SCOPE);
        if RULES.iter().any(|r| r.0 == key) {
            self.point.tab == "performance" && valid_settings(&state["performanceSettings"])
        } else {
            self.point.tab == "appRules"
                && programs(state).is_some_and(|(paths, _)| match key {
                    "chooseGame" => paths.len() < LIMIT,
                    "gameBehavior" | "removeGame" => !paths.is_empty(),
                    _ => false,
                })
        }
    }
    pub(super) fn render_command(&self, key: Id, value: Value) -> Option<Value> {
        if !self.render_allowed(key) {
            return None;
        }
        let state = self.state(SCOPE);
        let cmd = |key: &str, value: Value| json!({"version":1,"scope":"app-settings","action":key,"value":value});
        match key {
            "chooseGame" => value
                .is_null()
                .then(|| json!({"version":1,"scope":"app-settings","action":key})),
            "gameBehavior" | "removeGame" => {
                let (_, actions) = programs(state)?;
                if key == "removeGame" {
                    actions.get(usize::try_from(value.as_u64()?).ok()?)?;
                } else {
                    let old = actions.get(usize::try_from(value["index"].as_u64()?).ok()?)?;
                    if value.as_object()?.len() != 2
                        || !mode(&value["behavior"])
                        || old == &value["behavior"]
                    {
                        return None;
                    }
                }
                Some(cmd(key, value))
            }
            _ => {
                let mut settings = state["performanceSettings"].clone();
                if !mode(&value) || settings.get(key)? == &value {
                    return None;
                }
                settings[key] = value;
                Some(cmd("performanceSettings", settings))
            }
        }
    }
}

impl Scene<'_> {
    fn mode_selector(&mut self, area: Box2, key: Id, index: Option<usize>, active: &Value) {
        let gap = 5.;
        let width = (area.w - 2. * gap) / 3.;
        let enabled = self.ui.render_allowed(key);
        for (i, (value, cn, en)) in MODES.iter().copied().enumerate() {
            let (id, payload) = if let Some(index) = index {
                (
                    format!("rule/{index}/{i}"),
                    json!({"index":index,"behavior":value}),
                )
            } else {
                (format!("choice/{SCOPE}/{key}/{i}"), json!(value))
            };
            self.button(
                rect(area.x + (width + gap) * i as f32, area.y, width, area.h),
                &id,
                self.t(cn, en),
                Control::Set(SCOPE, key, payload),
                active == value,
                enabled,
            );
        }
    }
    fn rule_icon(&mut self, x: f32, mid: f32, glyph: &str) {
        let tile = rect(x, mid - 15., 30., 30.);
        self.fill(tile, 9., if self.light { 0x1b3f5fce } else { 0x236a86ec });
        self.glyph(tile, glyph, 16., ACCENT);
    }
    pub(super) fn render_policy(&mut self) {
        let state = self.ui.state(SCOPE);
        let wide = self.main.w >= 805.;
        let head = if wide { 65. } else { 72. };
        let row = if self.small { 50. } else { 54. };
        let card = self.row(head + RULES.len() as f32 * row + 7., "");
        self.label(
            rect(card.x + 18., card.y + 11., card.w - 36., 23.),
            self.t("组件渲染", "Widget rendering"),
            17.,
            WHITE,
            true,
            0,
        );
        self.label(
            rect(card.x + 18., card.y + 34., card.w - 36., 23.),
            self.t(
                "暂停时保留画面和内存，条件解除后自动恢复渲染。",
                "Pause keeps the last frame in memory. Rendering resumes automatically.",
            ),
            13.,
            DIM,
            false,
            0,
        );
        let width = (card.w * 0.59).clamp(318., 528.);
        for (i, (key, glyph, cn, en)) in RULES.iter().copied().enumerate() {
            let y = card.y + head + i as f32 * row;
            let mid = y + row * 0.5;
            self.line(
                card.x + 16.,
                y,
                card.right() - 16.,
                y,
                if self.light { 0x19283766 } else { 0x1affffff },
                1.,
            );
            self.rule_icon(card.x + 17., mid, glyph);
            let area = rect(card.right() - 17. - width, mid - 17., width, 34.);
            let label_width = area.x - card.x - 68.;
            self.label(
                rect(
                    card.x + 59.,
                    y + if wide { 4. } else { 0. },
                    label_width,
                    if wide { 24. } else { row },
                ),
                self.t(cn, en),
                15.,
                TEXT,
                false,
                0,
            );
            if wide {
                let description = match key {
                    "focusBehavior" => {
                        self.t("应用窗口所在的屏幕", "Display with the focused window")
                    }
                    "maximizedBehavior" => {
                        self.t("最大化窗口所在的屏幕", "Display with the maximized window")
                    }
                    "fullscreenBehavior" => self.t(
                        "全屏窗口覆盖的屏幕",
                        "Display covered by the fullscreen app",
                    ),
                    "audioBehavior" => self.t(
                        "播放窗口所在屏，无窗口时跟随前台",
                        "Audio app display or focused display",
                    ),
                    "displayOffBehavior" => self.t(
                        "系统报告全部屏幕熄灭时触发",
                        "When Windows reports all displays off",
                    ),
                    _ => self.t(
                        "前台窗口所在屏，无法定位时用主屏",
                        "Focused display or primary display",
                    ),
                };
                self.label(
                    rect(card.x + 59., y + 27., label_width, 21.),
                    description,
                    12.5,
                    DIM,
                    false,
                    0,
                );
            }
            self.mode_selector(area, key, None, &state["performanceSettings"][key]);
        }
        if !valid_settings(&state["performanceSettings"]) {
            self.note(
                self.t(
                    "无法读取渲染策略，请重新打开设置。",
                    "Rendering rules unavailable. Reopen settings.",
                ),
                SUB,
            );
        }
        let count = programs(state).map_or(0, |v| v.0.len());
        let apps = self.row(75., "");
        self.rule_icon(apps.x + 17., apps.mid(), "\u{e71d}");
        let available = apps.w - 206.;
        self.label(
            rect(apps.x + 59., apps.y + 12., available, 25.),
            &format!("{}  ·  {count}", self.t("应用程序规则", "App rules")),
            15.,
            WHITE,
            true,
            0,
        );
        self.label(
            rect(apps.x + 59., apps.y + 37., available, 24.),
            self.t(
                "指定应用在前台时，优先使用它的窗口规则。",
                "Override window rules for selected foreground apps.",
            ),
            13.,
            DIM,
            false,
            0,
        );
        self.button(
            rect(apps.right() - 125., apps.mid() - 17., 108., 34.),
            "render/rules",
            self.t("编辑", "Edit"),
            Control::Open(SCOPE, "appRules"),
            false,
            !self.ui.busy(SCOPE),
        );
        self.note(
            self.t(
                "按显示器暂停只影响对应屏幕。SnowShot 截图不会触发全屏暂停。",
                "Per display affects one screen. SnowShot does not trigger fullscreen pause.",
            ),
            DIM,
        );
    }
    pub(super) fn program_rules(&mut self) {
        let rows = programs(self.ui.state(SCOPE));
        let count = rows.map_or(0, |p| p.0.len());
        let header = self.row(76., "");
        self.label(
            rect(header.x + 18., header.y + 12., header.w - 195., 25.),
            &format!(
                "{}  ·  {count}/{LIMIT}",
                self.t("应用程序规则", "App rules")
            ),
            17.,
            WHITE,
            true,
            0,
        );
        self.label(
            rect(header.x + 18., header.y + 38., header.w - 195., 21.),
            self.t(
                "规则优先于焦点、最大化和全屏设置。",
                "Overrides focus, maximize and fullscreen settings.",
            ),
            13.,
            DIM,
            false,
            0,
        );
        self.button(
            rect(header.right() - 152., header.mid() - 17., 135., 34.),
            "cmd/applicationSettings/chooseGame",
            if count == LIMIT {
                self.t("已达上限", "Limit reached")
            } else {
                self.t("＋ 添加应用", "＋ Add app")
            },
            Control::Set(SCOPE, "chooseGame", Value::Null),
            false,
            self.ui.available(SCOPE, "chooseGame"),
        );
        self.note(
            self.t(
                "音频、息屏和电池规则独立生效。移除规则不会卸载应用。",
                "Audio, display power and battery rules still apply. Removal keeps the app.",
            ),
            DIM,
        );
        if let Some((paths, actions)) = rows {
            if paths.is_empty() {
                let empty = self.row(106., "");
                self.glyph(
                    rect(empty.x, empty.y + 18., empty.w, 28.),
                    "\u{e71d}",
                    22.,
                    ACCENT,
                );
                self.label(
                    rect(empty.x + 12., empty.y + 54., empty.w - 24., 28.),
                    self.t(
                        "尚未添加应用，当前使用通用规则。",
                        "No apps added. General rules apply.",
                    ),
                    14.,
                    DIM,
                    false,
                    1,
                );
            }
            for (i, (program, active)) in paths.iter().zip(actions).enumerate() {
                let path = program.as_str().unwrap_or_default();
                let (parent, exe) = path.rsplit_once(['\\', '/']).unwrap_or(("", path));
                let wide = self.main.w >= 798.;
                let b = self.row(if wide { 73. } else { 113. }, "");
                let width = if wide {
                    (b.w * 0.51).min(476.)
                } else {
                    b.w - 34.
                };
                let name_width = b.w - 122. - if wide { width + 12. } else { 0. };
                self.label(
                    rect(b.x + 18., b.y + 10., name_width, 25.),
                    exe,
                    15.,
                    TEXT,
                    true,
                    0,
                );
                self.label(
                    rect(b.x + 18., b.y + 35., name_width, 22.),
                    parent,
                    12.5,
                    DIM,
                    false,
                    0,
                );
                let sx = if wide {
                    b.right() - 104. - width
                } else {
                    b.x + 17.
                };
                let sy = if wide { b.mid() - 17. } else { b.y + 64. };
                self.mode_selector(rect(sx, sy, width, 34.), "gameBehavior", Some(i), active);
                self.button(
                    rect(
                        b.right() - 91.,
                        if wide { b.mid() - 17. } else { b.y + 15. },
                        74.,
                        34.,
                    ),
                    &format!("rule/{i}/remove"),
                    self.t("移除", "Remove"),
                    Control::Set(SCOPE, "removeGame", json!(i)),
                    false,
                    self.ui.available(SCOPE, "removeGame"),
                );
            }
        } else {
            self.note(
                self.t(
                    "无法读取应用列表，请重新打开设置。",
                    "App list unavailable. Reopen settings.",
                ),
                SUB,
            );
        }
        let done = self.row(55., "");
        self.button(
            rect(done.right() - 158., done.mid() - 17., 140., 34.),
            "render/done",
            self.t("返回性能设置", "Back to rules"),
            Control::Open(SCOPE, "performance"),
            false,
            true,
        );
    }
}

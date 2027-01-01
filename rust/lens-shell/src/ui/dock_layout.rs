//! Dock settings keep a single scroll owner. Related controls share one
//! line when both columns have enough room for labels and touch targets.
use super::{canvas::*, *};

impl Scene<'_> {
    fn dock_wide(&self) -> bool {
        self.main.w >= 900.
    }

    fn dock_pair(&mut self, left: impl FnOnce(&mut Self), right: impl FnOnce(&mut Self)) {
        if !self.dock_wide() {
            left(self);
            right(self);
            return;
        }
        let row = self.main;
        let y = self.y;
        self.main.w = (row.w - 12.) * 0.5;
        left(self);
        let left_end = self.y;
        self.main.x = self.main.right() + 12.;
        self.y = y;
        right(self);
        self.y = self.y.max(left_end);
        self.main = row;
    }

    // Fixed sets of three or four decisions fit a half-width panel. Unlike a
    // stacked selector, this never wraps the last choice onto a second line.
    pub(super) fn dock_segments(&mut self, key: Id, label: &str, choices: &[(Value, String)]) {
        let row = self.row(63., "");
        let start = row.x + 105.;
        self.label(
            rect(row.x + 18., row.y, 80., row.h),
            label,
            15.,
            TEXT,
            false,
            0,
        );
        let step = (row.right() - start - 10.) / choices.len() as f32;
        for (i, (value, text)) in choices.iter().enumerate() {
            self.button(
                rect(start + i as f32 * step, row.mid() - 17., step - 5., 34.),
                &format!("choice/dock/{key}/{i}"),
                text,
                Control::Set("dock", key, value.clone()),
                self.ui.edit_state("dock")[key] == *value,
                !self.ui.busy("dock"),
            );
        }
    }
    fn dock_choice(&mut self, key: Id, title: &str, choices: &[(Id, Id, Id)]) {
        if self.main.w >= self.body.w * 0.6 {
            self.choice("dock", key, title, choices);
        } else {
            let labels: Vec<_> = choices
                .iter()
                .map(|(v, cn, en)| (json!(v), self.t(cn, en).to_owned()))
                .collect();
            self.dock_segments(key, title, &labels);
        }
    }

    fn dock_interactions(&mut self) {
        let p = "dock";
        let m = self.ui.state(p);
        self.dock_pair(
            |s| s.toggle(p, "showRunning", s.t("显示运行区", "Running apps")),
            |s| {
                let b = s.row(59., s.t("显示窗口预览", "Show previews"));
                s.switch(
                    rect(b.right() - 62., b.mid() - 11., 41., 22.),
                    p,
                    "runningPreview",
                    m["showRunning"] != true,
                );
            },
        );
        self.dock_pair(
            |s| s.toggle(p, "systemTray", s.t("控制中心", "Control center")),
            |s| s.toggle(p, "showNotificationArea", s.t("系统托盘", "System tray")),
        );
        self.dock_pair(
            |s| {
                let b = s.row(69., s.t("开始菜单", "Start menu"));
                s.switch(
                    rect(b.right() - 62., b.mid() - 11., 41., 22.),
                    p,
                    "showStartMenu",
                    false,
                );
            },
            |s| {
                let b = s.row(69., "");
                let state = s.ui.state("middleClose");
                let (caption, ink) = match state["error"].as_str() {
                    Some("runtime") => (
                        s.t(
                            "任务栏快捷操作不可用，请重试",
                            "Taskbar control unavailable. Retry.",
                        ),
                        0xffffc1b3,
                    ),
                    Some("save") => (
                        s.t("未能保存，请重试", "Could not save. Retry."),
                        0xffffc1b3,
                    ),
                    _ => (
                        s.t(
                            "中键点击任务栏或 Dock 图标关闭对应窗口",
                            "Close a window from its taskbar or Dock icon",
                        ),
                        DIM,
                    ),
                };
                s.label(
                    rect(b.x + 18., b.y + 8., b.w - 94., 26.),
                    s.t("中键关闭窗口", "Middle-click to close"),
                    15.,
                    TEXT,
                    false,
                    0,
                );
                s.label(
                    rect(b.x + 18., b.y + 34., b.w - 94., 25.),
                    caption,
                    13.,
                    ink,
                    false,
                    0,
                );
                s.switch(
                    rect(b.right() - 62., b.mid() - 11., 41., 22.),
                    "middleClose",
                    "enabled",
                    false,
                );
            },
        );
        let control = |s: &mut Self| {
            let b = s.row(59., s.t("控制中心外观", "Control appearance"));
            s.button(
                rect(b.right() - 154., b.mid() - 17., 136., 34.),
                "control-center",
                s.t("设置", "Settings"),
                Control::Open("controlCenter", ""),
                false,
                true,
            );
        };
        self.dock_pair(
            |s| s.toggle(p, "summonEnabled", s.t("快速唤出 Dock", "Summon Dock")),
            control,
        );
        if m["summonEnabled"] == true {
            self.choice(
                p,
                "summonMode",
                self.t("唤出方式", "Summon method"),
                &[
                    ("shortcut", "快捷键", "Shortcut"),
                    ("edge", "屏幕边缘", "Screen edge"),
                ],
            );
            if m["summonMode"] == "edge" {
                self.note(
                    self.t(
                        "边缘唤出仅在本次运行期间生效。重新启动后恢复快捷键。",
                        "Edge summon lasts for this session. Restarting restores shortcut mode.",
                    ),
                    DIM,
                );
            }
            if m["summonMode"] == "shortcut" {
                self.shortcut_row(p);
                if m["summonHotkeyRegistered"] == false
                    && m["enabled"] == true
                    && m["summonShortcutCode"]
                        .as_u64()
                        .is_some_and(|code| code != 0)
                    && !self.ui.busy(p)
                {
                    self.note(
                        self.t(
                            "快捷键未注册，请检查冲突或重新录制。",
                            "Shortcut not registered. Check for conflicts or record another.",
                        ),
                        DIM,
                    );
                }
            }
        }
    }
    fn dock_effects(&mut self) {
        let p = "dock";
        let m = self.ui.state(p);
        let b = self.row(150., "");
        self.dock_sample(b.pad(12.));
        self.dock_pair(
            |s| s.toggle(p, "animation", s.t("过渡动画", "Motion")),
            |s| s.toggle(p, "reflection", s.t("图标倒影", "Reflection")),
        );
        if m["animation"] == true {
            self.dock_pair(
                |s| s.toggle(p, "animateRestore", s.t("还原窗口", "Restore")),
                |s| s.toggle(p, "animateLaunch", s.t("启动应用", "Launch")),
            );
            self.dock_pair(
                |s| s.toggle(p, "animateClose", s.t("关闭窗口", "Close")),
                |s| s.dock_range("animationDuration", s.t("动画时长", "Duration")),
            );
        }
        if m["reflection"] == true {
            self.dock_pair(
                |s| s.dock_range("reflectionRatio", s.t("倒影高度", "Reflection size")),
                |s| s.dock_range("reflectionTransparency", s.t("倒影透明度", "Transparency")),
            );
        }
    }
    fn dock_layout(&mut self) {
        let p = "dock";
        let snapshot = self.ui.state(p);
        let count = snapshot["screens"]
            .as_array()
            .map(Vec::len)
            .unwrap_or_else(|| snapshot["screenCount"].as_u64().unwrap_or(1) as usize);
        let master = |s: &mut Self| {
            let b = s.row(63., s.t("启用 Dock 栏", "Enable Dock"));
            s.switch(
                rect(b.right() - 62., b.mid() - 11., 41., 22.),
                p,
                "enabled",
                false,
            );
        };
        if count <= 2 {
            self.dock_pair(master, |s| s.screen(p));
        } else {
            master(self);
            self.screen(p);
        }
        let b = self.row(168., "");
        self.dock_sample(b.pad(12.));
        if self.dock_wide() && self.ui.state(glass::SCOPE)["components"][p].is_object() {
            self.dock_pair(
                |s| s.dock_choice("material", s.t("材质", "Material"), pages::MATERIALS),
                |s| s.surface_header(p, 63.),
            );
            self.surface_details(p);
        } else {
            self.material(p);
        }
        let vertical = matches!(snapshot["edge"].as_str(), Some("left" | "right"));
        self.dock_pair(
            |s| {
                s.dock_choice(
                    "edge",
                    s.t("停靠边缘", "Screen edge"),
                    &[
                        ("top", "顶部", "Top"),
                        ("bottom", "底部", "Bottom"),
                        ("left", "左侧", "Left"),
                        ("right", "右侧", "Right"),
                    ],
                )
            },
            |s| {
                s.dock_choice(
                    "positionMode",
                    s.t("对齐方式", "Alignment"),
                    if vertical {
                        &[
                            ("left", "上", "Top"),
                            ("center", "居中", "Center"),
                            ("right", "下", "Bottom"),
                        ]
                    } else {
                        &[
                            ("left", "左", "Left"),
                            ("center", "居中", "Center"),
                            ("right", "右", "Right"),
                        ]
                    },
                )
            },
        );
        self.dock_pair(
            |s| s.dock_range("iconScale", s.t("图标大小", "Icon size")),
            |s| s.dock_range("iconSpacing", s.t("图标间距", "Spacing")),
        );
        let edge_inset =
            |s: &mut Self| s.dock_range("bottomOffset", s.t("距屏幕边缘", "Edge inset"));
        if snapshot["positionMode"] != "center" {
            self.dock_pair(
                |s| s.dock_range("positionOffset", s.t("位置偏移", "Offset")),
                edge_inset,
            );
            self.reset(p)
        } else {
            self.dock_pair(edge_inset, |s| s.reset(p));
        }
    }
    fn dock_range(&mut self, key: Id, title: &str) {
        let info = &self.ui.dock["sliders"][key];
        if let Some(dep) = info["requires"].as_str().filter(|s| !s.is_empty()) {
            if self.ui.state("dock")[dep] != true {
                return;
            }
        }
        let limits = &self.ui.dock["protocol"]["rules"][key];
        if let (Some(min), Some(max)) = (limits[0].as_i64(), limits[1].as_i64()) {
            self.range(
                "dock",
                key,
                title,
                min as i32,
                max as i32,
                info["unit"].as_str().unwrap_or(""),
            );
        }
    }

    pub fn dock_settings(&mut self) {
        match self.ui.point.tab {
            "behavior" => self.dock_interactions(),
            "effects" => self.dock_effects(),
            "launchpad" => {
                self.toggle("dock", "launchpadEnabled", self.t("启动台", "Launchpad"));
                if self.ui.state("dock")["launchpadEnabled"] == true {
                    let b = self.row(156., "");
                    self.launchpad_sample(b.pad(10.));
                    self.dock_pair(
                        |s| s.dock_range("launchpadScale", s.t("启动台大小", "Panel scale")),
                        |s| s.dock_range("launchpadIconScale", s.t("图标大小", "Icon size")),
                    );
                }
            }
            _ => self.dock_layout(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(tab: Id) -> Ui {
        let mut ui = Ui::new();
        fixture(&mut ui);
        ui.apply_snapshot(
            &json!({"type":"glass-settings-state","version":1,"saved":true,
            "components":{"dock":{"cornerRadius":25,"refThickness":20,"blurEdge":true}}}),
        );
        ui.set_motion(false);
        ui.open("dock", tab);
        ui
    }
    fn bounds(ui: &Ui, key: &str) -> Box2 {
        ui.hits
            .iter()
            .find(|hit| hit.id == key)
            .unwrap_or_else(|| panic!("missing {key}"))
            .r
    }
    fn click(ui: &mut Ui, key: &str) -> Vec<Action> {
        let b = bounds(ui, key);
        assert!(ui.input(Event::Down(b.x + b.w / 2., b.mid())).is_empty());
        ui.input(Event::Up(b.x + b.w / 2., b.mid()))
    }
    #[test]
    fn paired_desktop_controls_stack_at_small_widths() {
        for (tab, left, right) in [
            ("", "switch/dock/enabled", "choice/dock/screen/0"),
            ("", "choice/dock/material/0", "glass/expand"),
            ("", "choice/dock/edge/3", "choice/dock/positionMode/0"),
            ("", "number/dock/iconScale", "range/dock/iconSpacing"),
            (
                "behavior",
                "switch/dock/showRunning",
                "switch/dock/runningPreview",
            ),
            (
                "behavior",
                "switch/dock/showStartMenu",
                "switch/middleClose/enabled",
            ),
            ("effects", "switch/dock/animation", "switch/dock/reflection"),
            (
                "effects",
                "switch/dock/animateRestore",
                "switch/dock/animateLaunch",
            ),
            (
                "launchpad",
                "number/dock/launchpadScale",
                "range/dock/launchpadIconScale",
            ),
        ] {
            let mut ui = setup(tab);
            for (w, h, wide) in [
                (1440., 810., true),
                (1280., 720., true),
                (820., 580., false),
                (660., 480., false),
            ] {
                ui.frame(w, h, ui.tick + 20);
                let a = bounds(&ui, left);
                let b = bounds(&ui, right);
                if wide {
                    assert!(
                        (a.mid() - b.mid()).abs() <= 3. && a.right() < b.x,
                        "{tab} {left} {right} {a:?} {b:?}"
                    );
                } else {
                    assert!(a.end() < b.y, "narrow {left} {right} {a:?} {b:?}");
                }
                for hit in ui.hits.iter().filter(|hit| hit.in_body) {
                    assert!(
                        hit.r.x >= ui.body.x - 0.5 && hit.r.right() <= ui.body.right() + 0.5,
                        "{} {:?}",
                        hit.id,
                        hit.r
                    );
                }
            }
        }
    }
    #[test]
    fn middle_click_routes_to_independent_taskbar_and_dock_setting() {
        let mut ui = setup("behavior");
        ui.apply_snapshot(
            &json!({"version":1,"type":"middleClose-state","enabled":true,"error":""}),
        );
        let frame = ui.frame(1440., 810., 100);
        assert!(
            frame
                .commands
                .iter()
                .any(|cmd| matches!(cmd,Draw::Text { text,.. } if text.contains("任务栏或 Dock")))
        );
        assert_eq!(
            click(&mut ui, "switch/middleClose/enabled"),
            vec![Action::Post(
                json!({"version":1,"scope":"middleClose","action":"disable"})
            )]
        );
        assert!(ui.busy("middleClose"));
        ui.apply_snapshot(
            &json!({"version":1,"type":"middleClose-state","enabled":false,"error":""}),
        );
        ui.frame(1440., 810., 200);
        assert_eq!(ui.enabled("middleClose"), Some(false));
        assert_eq!(ui.enabled("dock"), Some(true));
        assert_eq!(
            click(&mut ui, "switch/middleClose/enabled"),
            vec![Action::Post(
                json!({"version":1,"scope":"middleClose","action":"enable"})
            )]
        );
    }
    #[test]
    fn expanded_glass_settings_keep_full_width_and_the_next_row_follows() {
        let mut ui = setup("");
        ui.frame(1440., 810., 100);
        let before = bounds(&ui, "choice/dock/edge/0");
        assert!(click(&mut ui, "glass/expand").is_empty());
        ui.frame(1440., 810., 200);
        let after = bounds(&ui, "choice/dock/edge/0");
        let glass = bounds(&ui, "number/glass-settings/cornerRadius");
        assert!(after.y > before.y && after.y > glass.end());
        assert!(
            glass.x > ui.body.right() - 130.,
            "expanded tuning owns a full row"
        );
    }
}

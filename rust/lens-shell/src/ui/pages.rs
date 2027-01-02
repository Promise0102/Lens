use super::{canvas::*, protocol::WIDGETS, *};

type Choice = (Id, Id, Id);
pub(super) const MATERIALS: &[Choice] = &[
    ("liquid-glass", "液态玻璃", "Liquid glass"),
    ("frosted-glass", "磨砂玻璃", "Frosted"),
    ("acrylic", "亚克力", "Acrylic"),
    ("none", "无", "None"),
];
impl Scene<'_> {
    pub fn settings(&mut self) {
        let p = self.ui.point.page;
        let title = catalog::CARDS
            .iter()
            .find(|item| item.id == p)
            .map(|item| self.t(item.title[0], item.title[1]))
            .or_else(|| {
                WIDGETS
                    .iter()
                    .find(|item| item.0 == p)
                    .map(|item| self.t(item.1, item.2))
            })
            .unwrap_or(if p == "controlCenter" {
                self.t("控制中心", "Controls")
            } else {
                self.t("设置", "Settings")
            });
        self.heading(title, true);
        let b = self.main;
        if p == "calendar" {
            self.button(
                rect(b.right() - 112., b.y + 4., 112., 34.),
                "calendar/board",
                self.t("待办看板", "Task board"),
                Control::Open("todayTodo", "board"),
                false,
                true,
            );
        } else if matches!(p, "dock" | "dynamicIsland") {
            let about = self.ui.point.tab == "details";
            let island = p == "dynamicIsland";
            self.button(
                rect(b.right() - 235., b.y + 4., 116., 34.),
                "related",
                if island {
                    self.t("待办看板", "Task board")
                } else {
                    self.t("控制中心", "Controls")
                },
                if island {
                    Control::Open("todayTodo", "board")
                } else {
                    Control::Open("controlCenter", "")
                },
                false,
                true,
            );
            self.button(
                rect(b.right() - 112., b.y + 4., 112., 34.),
                "details",
                if about {
                    self.t("返回设置", "Settings")
                } else {
                    self.t("使用说明", "Guide")
                },
                Control::Open(p, if about { "" } else { "details" }),
                about,
                true,
            );
        }
        let tabs: &[Choice] = match p {
            "link" => &[
                ("", "互联设置", "Settings"),
                ("devices", "设备与提醒", "Devices"),
            ],
            "clipboard" => &[
                ("", "快捷粘贴", "Quick paste"),
                ("appearance", "浮窗外观", "Appearance"),
                ("history", "灵动岛历史", "Island history"),
            ],
            "todayTodo" => &[
                ("", "桌面组件", "Widget"),
                ("board", "待办看板", "Task board"),
            ],
            "weather" => &[
                ("", "桌面组件", "Widget"),
                ("cities", "选择城市", "Select city"),
            ],
            "applicationSettings" => &[
                ("general", "通用", "General"),
                ("background", "背景", "Background"),
                ("performance", "性能", "Performance"),
            ],
            "dynamicIsland" => &[
                ("", "外观", "Appearance"),
                ("expanded", "组件", "Widgets"),
                ("lyrics", "滚动歌词", "Lyrics"),
                ("time", "时间", "Time"),
                ("notifications", "通知", "Alerts"),
                ("tools", "工具", "Tools"),
            ],
            "dock" => &[
                ("", "布局", "Layout"),
                ("behavior", "交互", "Behavior"),
                ("effects", "动画", "Motion"),
                ("launchpad", "启动台", "Launchpad"),
            ],
            _ => &[],
        };
        let mut top = b.y + 56.;
        if !tabs.is_empty() {
            let gap = 7.;
            let width = ((b.w + gap) / tabs.len() as f32 - gap).min(119.);
            for (i, (tab, cn, en)) in tabs.iter().enumerate() {
                let active = self.ui.point.tab == *tab
                    || (self.ui.point.tab.is_empty() && i == 0)
                    || (p == "applicationSettings"
                        && self.ui.point.tab == "appRules"
                        && *tab == "performance");
                self.button(
                    rect(b.x + i as f32 * (width + gap), top, width, 36.),
                    &format!("tab/{tab}"),
                    self.t(cn, en),
                    Control::Open(p, tab),
                    active,
                    true,
                );
            }
            top += 49.;
        }
        self.start_body(top);
        let scope = match (p, self.ui.point.tab) {
            ("applicationSettings", "background") => "homeBackdrop",
            ("todayTodo", "board") => board::SCOPE,
            ("dynamicIsland", "notifications") => "island-notifications",
            ("dynamicIsland", "tools") => "island-tools",
            ("dynamicIsland", "lyrics") => "lyricOverlay",
            ("clipboard", "history") => "island-tools",
            ("clipboard", _) => "link",
            _ => p,
        };
        if self.ui.point.tab == "details" && matches!(p, "dock" | "dynamicIsland") {
            self.guide(p);
            return;
        }
        let state = self.ui.state(scope);
        if (state.is_null() || state["error"].as_str().is_some_and(|e| !e.is_empty()))
            && matches!(
                scope,
                "homeBackdrop"
                    | "applicationSettings"
                    | "lyricOverlay"
                    | "island-notifications"
                    | "island-tools"
                    | "controlCenter"
            )
        {
            let row = self.row(56., self.t("重新读取", "Reload settings"));
            self.button(
                rect(row.right() - 131., row.mid() - 17., 112., 34.),
                "retry",
                self.t("重试", "Retry"),
                Control::Refresh(if scope == "applicationSettings" {
                    "app-settings"
                } else {
                    scope
                }),
                false,
                true,
            );
        }
        if state.is_null() {
            self.note(
                self.t("正在读取模块设置…", "Waiting for module settings…"),
                DIM,
            );
            return;
        }
        let bad = state["error"].as_str().is_some_and(|e| !e.is_empty())
            || state["loadStatus"] == "failed";
        if bad {
            let text = match state["error"].as_str() {
                Some("screen") => self.t(
                    "显示器已断开，请重新选择。",
                    "Display disconnected. Select another screen.",
                ),
                Some("runtime") => self.t(
                    "启动失败，请检查安装文件并重试。",
                    "Could not start. Check installation files.",
                ),
                Some("rollback") => {
                    self.t("恢复失败，请重新启用。", "Recovery failed. Enable again.")
                }
                Some("limit") if p == "dock" => self.t(
                    "Dock 最多固定 32 项，启动台最多添加 200 项。",
                    "Limit reached. Pin up to 32 items or add up to 200 to Launchpad.",
                ),
                Some("launchpad") => self.t(
                    "启动台打开失败，请检查可用屏幕空间。",
                    "Not enough space to open Launchpad.",
                ),
                Some("autostart-conflict") => self.t(
                    "启动项来自其他安装目录或无法识别，未更改。",
                    "Existing startup entry belongs to another installation. No change made.",
                ),
                Some("autostart-rollback" | "startup-rollback" | "performance-rollback") => self.t(
                    "恢复以前的设置失败，请重试。",
                    "Could not restore previous settings. Retry.",
                ),
                Some("performance-runtime") => self.t(
                    "性能设置未能应用，请重试。",
                    "Could not apply performance settings.",
                ),
                Some("island") if scope == "lyricOverlay" => {
                    self.t("请先启用灵动岛。", "Turn on the island first.")
                }
                Some("folder") if scope == "lyricOverlay" => self.t(
                    "无法打开歌词目录，请检查文件夹权限。",
                    "Could not open the lyrics folder. Check permissions.",
                ),
                Some("missing") if p == "bongoCat" => self.t(
                    "未找到本地 BongoCat，请检查外置程序。",
                    "The external BongoCat program is missing.",
                ),
                Some("conflict") => self.t(
                    "与其他任务栏工具冲突",
                    "Another taskbar tool conflicts with Lens.",
                ),
                Some("system-effects-disabled") => self.t(
                    "需要在 Windows 中开启透明效果",
                    "Turn on transparency in Windows.",
                ),
                _ => self.t(
                    "上次修改未生效，请检查模块设置。",
                    "The previous change could not be applied.",
                ),
            };
            self.note(text, 0xffeca29d);
        } else if self.ui.busy(scope) {
            self.note(self.t("正在应用…", "Applying…"), DIM);
        }
        if matches!(p, "dock" | "dynamicIsland") && state["loadStatus"] == "recovered" {
            self.note(
                self.t(
                    "已从备份恢复，下次修改后保存。",
                    "Restored from backup. Changes save the configuration.",
                ),
                DIM,
            );
        }
        if p == "dock" {
            match state["materialStatus"].as_str() {
                Some("transparent-fallback") => self.note(
                    self.t("正在使用兼容材质。", "Using a compatible material."),
                    DIM,
                ),
                Some("native-starting") => {
                    self.note(self.t("正在准备材质…", "Preparing material…"), DIM)
                }
                _ => {}
            }
        }
        // Dock pairs its master switch with the monitor selector.
        if p != "dock"
            && self.ui.enabled(p).is_some()
            && tabs.first().is_none_or(|t| self.ui.point.tab == t.0)
        {
            self.toggle(p, "enabled", self.t("启用", "Enable"));
        }
        match p {
            "todayTodo" if scope == board::SCOPE => self.task_board(),
            "weather" if self.ui.point.tab == "cities" => self.city_list(),
            "applicationSettings" => self.global(),
            "dock" => self.dock_settings(),
            "dynamicIsland" => self.island_settings(),
            "taskbar" => {
                self.toggle(
                    p,
                    "transparentTaskbar",
                    self.t("任务栏透明", "Transparent taskbar"),
                );
                self.toggle(p, "autoHideTaskbar", self.t("自动隐藏", "Auto-hide"));
                self.choice(
                    p,
                    "hideBehavior",
                    self.t("隐藏方式", "Hide behavior"),
                    &[
                        ("auto-hide", "移到底边时呼出", "Reveal at edge"),
                        ("fully-hidden", "完全隐藏", "Always hidden"),
                    ],
                );
                if state["effectiveAutoHide"] == true && state["autoHideDemand"] == true {
                    self.note(
                        self.t(
                            "其他模块也在请求隐藏任务栏",
                            "Another module is requesting auto-hide.",
                        ),
                        DIM,
                    );
                }
                self.reset(p)
            }
            "icons" => {
                self.note(
                    self.t(
                        "双击桌面空白处即可显示或隐藏图标",
                        "Double-click the desktop to show or hide icons.",
                    ),
                    DIM,
                );
                self.toggle(
                    p,
                    "enableAutoHide",
                    self.t("空闲时自动隐藏", "Hide when idle"),
                );
                if state["enableAutoHide"] == true {
                    self.range(
                        p,
                        "autoHideDelay",
                        self.t("隐藏延迟", "Delay"),
                        3,
                        60,
                        self.t(" 秒", " s"),
                    );
                    self.toggle(
                        p,
                        "showIconsOnAnyInput",
                        self.t("任意输入后显示", "Reveal on input"),
                    );
                }
                self.reset(p)
            }
            "systemGlass" => self.glass(),
            "controlCenter" => {
                self.toggle(
                    "dock",
                    "systemTray",
                    self.t("在 Dock 中显示", "Show in Dock"),
                );
                let follow = state["material"] == "follow";
                if follow {
                    let dock = self.ui.state("dock")["material"].as_str().unwrap_or("");
                    let material = MATERIALS
                        .iter()
                        .find(|item| item.0 == dock)
                        .map_or("—", |item| self.t(item.1, item.2));
                    self.note(
                        &format!("{}   ·   {material}", self.t("跟随 Dock", "Following Dock")),
                        DIM,
                    );
                }
                self.choice(
                    p,
                    "material",
                    self.t("材质", "Material"),
                    &[
                        ("follow", "跟随 Dock", "Follow Dock"),
                        MATERIALS[0],
                        MATERIALS[1],
                        MATERIALS[2],
                        MATERIALS[3],
                    ],
                );
                self.choice(
                    p,
                    "trayPanel",
                    self.t("托盘面板", "Tray panel"),
                    &[
                        ("follow", "跟随控制中心", "Follow Control Center"),
                        ("system", "系统原样", "Windows default"),
                    ],
                );
                self.note(
                    if state["trayPanel"] == "system" {
                        self.t(
                            "使用 Windows 原生托盘，Lens 不读取托盘图标。",
                            "Windows shows the tray. Lens does not read its icons.",
                        )
                    } else {
                        self.t(
                            "再次打开先显示缓存图标，确认位置后可点击。锁屏或退出会清除缓存。",
                            "Icons appear from memory. Input waits for the live layout. Lock or exit to clear.",
                        )
                    },
                    DIM,
                );
                if !follow {
                    self.surface_controls(p);
                    self.note(
                        self.t(
                            "设备电量页共用此材质。切回「跟随 Dock」会清除独立参数。",
                            "Device pages share this material. Following Dock resets it.",
                        ),
                        DIM,
                    );
                }
            }
            "bongoCat" => self.note(
                self.t(
                    "单独启动或停止本地桌宠",
                    "Start or stop the local desktop pet independently.",
                ),
                DIM,
            ),
            "mifi" => {
                self.toggle(
                    p,
                    "showButton",
                    self.t("显示管理入口", "Show management button"),
                );
                self.material(p);
                self.action(
                    p,
                    "open",
                    self.t("路由器管理", "Router management"),
                    self.t("打开", "Open"),
                );
                self.action(p, "sms", self.t("短信", "Messages"), self.t("打开", "Open"));
                self.action(
                    p,
                    "resetMaterial",
                    self.t("恢复卡片默认材质", "Restore card appearance"),
                    self.t("恢复默认", "Reset"),
                );
            }
            "organizer" => self.organizer(),
            "link" if self.ui.point.tab == "devices" => self.devices(),
            "clipboard" if self.ui.point.tab == "history" => self.history(),
            "clipboard" if self.ui.point.tab == "appearance" => self.paste_style(),
            "link" | "clipboard" => self.link(),
            "radial" => self.radial_settings(),
            "minimize" => {
                self.choice(
                    p,
                    "engine",
                    self.t("动画引擎", "Engine"),
                    &[("modern", "现代", "Modern"), ("classic", "经典", "Classic")],
                );
                self.range(p, "durationMs", self.t("时长", "Duration"), 50, 2000, " ms");
                for (key, cn, en) in [
                    ("launch", "启动动画", "Launch"),
                    ("restore", "还原动画", "Restore"),
                    ("multiMonitor", "多个显示器", "Multiple displays"),
                    ("unhideTaskbar", "临时显示任务栏", "Reveal taskbar"),
                ] {
                    self.toggle(p, key, self.t(cn, en));
                }
                self.range(
                    p,
                    "unhideDurationMs",
                    self.t("显示时长", "Reveal duration"),
                    0,
                    5000,
                    " ms",
                );
                self.reset(p)
            }
            _ => self.widget(p),
        }
    }

    pub fn row(&mut self, h: f32, title: &str) -> Box2 {
        let b = self.main;
        let r = rect(b.x, self.y, b.w, h);
        self.panel(r, 15., SURFACE, EDGE);
        self.label(
            rect(r.x + 18., r.y, (b.w * 0.34).max(164.) - 18., r.h),
            title,
            15.,
            TEXT,
            false,
            0,
        );
        self.y += h + 10.;
        r
    }
    pub fn section(&mut self, text: &str) {
        self.fill(
            rect(self.main.x, self.y + 1., self.main.w, 32.),
            12.,
            SURFACE,
        );
        self.label(
            rect(self.main.x + 16., self.y, self.main.w - 28., 34.),
            text,
            14.,
            DIM,
            true,
            0,
        );
        self.y += 40.;
    }
    pub fn note(&mut self, text: &str, color: u32) {
        self.fill(rect(self.main.x, self.y, self.main.w, 32.), 12., SURFACE);
        self.label(
            rect(self.main.x + 16., self.y, self.main.w - 32., 32.),
            text,
            13.,
            color,
            false,
            0,
        );
        self.y += 39.;
    }
    pub fn toggle(&mut self, p: Id, key: Id, title: &str) {
        let r = self.row(59., title);
        self.switch(
            rect(r.right() - 62., r.mid() - 11., 41., 22.),
            p,
            key,
            false,
        );
    }
    pub fn action(&mut self, p: Id, key: Id, title: &str, label: &str) {
        let r = self.row(59., title);
        self.button(
            rect(r.right() - 157., r.mid() - 17., 137., 34.),
            &format!("cmd/{p}/{key}"),
            label,
            Control::Set(p, key, Value::Null),
            false,
            self.ui.available(p, key),
        );
    }
    pub fn reset(&mut self, p: Id) {
        self.action(
            p,
            "reset",
            self.t("恢复默认设置", "Restore defaults"),
            self.t("重置", "Reset"),
        )
    }
    pub fn choice(&mut self, p: Id, key: Id, title: &str, options: &[Choice]) {
        let entries: Vec<_> = options
            .iter()
            .map(|(val, cn, en)| (json!(val), self.t(cn, en).to_owned()))
            .collect();
        self.select(p, key, title, &entries)
    }
    pub fn select(&mut self, p: Id, key: Id, title: &str, options: &[(Value, String)]) {
        if options.is_empty() {
            return;
        }
        let count = options.len();
        let width = self.main.w;
        let available = (width * 0.64 - 20.).min(675.);
        let widest = options
            .iter()
            .map(|(_, t)| {
                t.chars()
                    .map(|c| if c.is_ascii() { 7 } else { 14 })
                    .sum::<i32>()
            })
            .max()
            .unwrap_or(0);
        let n = ((available / (widest + 24).max(76) as f32).floor() as usize).clamp(1, count);
        let rows = count.div_ceil(n);
        let r = self.row(23. + (rows * 40) as f32, title);
        let w = (available + 6.) / n as f32 - 6.;
        for (i, (value, name)) in options.iter().enumerate() {
            let b = rect(
                r.right() - 18. - available + (i % n) as f32 * (w + 6.),
                r.y + 14. + (i / n) as f32 * 40.,
                w,
                34.,
            );
            let active = self.ui.edit_state(p)[key] == *value;
            self.button(
                b,
                &format!("choice/{p}/{key}/{i}"),
                name,
                Control::Set(p, key, value.clone()),
                active,
                if p == board::SCOPE {
                    !active && self.ui.board_writable()
                } else {
                    !self.ui.busy(p)
                },
            );
        }
    }
    pub fn material(&mut self, p: Id) {
        let material = self.t("材质", "Material");
        if matches!(p, "calendar" | "todayTodo") {
            self.choice(
                p,
                "material",
                material,
                &[
                    MATERIALS[0],
                    MATERIALS[1],
                    MATERIALS[2],
                    MATERIALS[3],
                    ("solid", "纯色", "Solid"),
                ],
            );
        } else if p == "music" {
            self.choice(p, "material", material, &MATERIALS[..3])
        } else {
            self.choice(p, "material", material, MATERIALS)
        }
        self.surface_controls(p);
    }
    pub fn range(&mut self, p: Id, key: Id, title: &str, min: i32, max: i32, unit: &str) {
        let Some(current) = self.ui.slider_value(p, key) else {
            return;
        };
        let r = self.row(61., title);
        let id = format!("range/{p}/{key}");
        let width = (r.w * 0.54 - 88.).clamp(96., 536.);
        let b = rect(r.right() - 105. - width, r.mid() - 13., width, 26.);
        let dragging = self.ui.pressed.as_ref().is_some_and(|h| h.id == id);
        let val = if dragging {
            self.ui.draft.unwrap_or(current)
        } else {
            current
        };
        let u = ((val.clamp(min, max) - min) as f32 / (max - min).max(1) as f32).clamp(0., 1.);
        let hot = if self.ui.busy(p) {
            0.
        } else {
            self.hit(b, &id, Control::Range(p, key, min, max))
        };
        self.fill(rect(b.x, b.mid() - 2., b.w, 4.), 2., 0x534f5e87);
        self.fill(rect(b.x, b.mid() - 2., b.w * u, 4.), 2., ACCENT);
        let d = 14. + 3. * hot;
        self.panel(
            rect(b.x + b.w * u - d * 0.5, b.mid() - d * 0.5, d, d),
            d * 0.5,
            0xff8291ff,
            0xffc8d3ff,
        );
        self.focus(b, &id, 7.);
        let number = rect(r.right() - 93., r.mid() - 17., 82., 34.);
        if !self.ui.busy(p) {
            let id = format!("number/{p}/{key}");
            let hot = self.hit(
                number,
                &id,
                Control::Number(self.ui.number(p, key, min, max, current)),
            );
            self.panel(number, 9., alpha(0x408596ef, hot), EDGE);
            self.focus(number, &id, 9.);
        }
        self.label(
            rect(number.x, r.y, 73., r.h),
            &self.ui.slider_label(p, key, val, unit),
            14.,
            TEXT,
            true,
            2,
        );
    }
}

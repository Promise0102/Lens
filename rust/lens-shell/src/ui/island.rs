use super::{canvas::*, *};
impl Scene<'_> {
    fn screen(&mut self, p: Id) {
        let m = self.ui.state(p);
        let mut ids: Vec<usize> = if let Some(screens) = m["screens"].as_array() {
            screens
                .iter()
                .filter_map(|v| v.as_u64().map(|x| x as usize))
                .filter(|v| *v > 0 && *v <= 64)
                .collect()
        } else {
            (1..=m["screenCount"].as_u64().unwrap_or(1).min(64) as usize).collect()
        };
        let disconnected = m["screen"]
            .as_u64()
            .is_some_and(|id| id > 0 && !ids.contains(&(id as usize)));
        let mut entries: Vec<_> = ids
            .drain(..)
            .map(|id| {
                let name = m["screenNames"][id - 1]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(|name| format!("{id} · {name}"))
                    .unwrap_or_else(|| format!("{} {id}", self.t("屏幕", "Screen")));
                (json!(id), name)
            })
            .collect();
        entries.push((json!(0), self.t("全部屏幕", "All screens").to_owned()));
        self.select(p, "screen", self.t("显示器", "Display"), &entries);
        if disconnected {
            self.note(
                self.t(
                    "所选屏幕已断开，暂时显示在主屏。",
                    "The selected display is disconnected. Using the primary screen.",
                ),
                DIM,
            );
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
        let p = "dock";
        let m = self.ui.state(p);
        match self.ui.point.tab {
            "behavior" => {
                self.toggle(p, "showRunning", self.t("显示运行区", "Running apps"));
                if m["showRunning"] == true {
                    self.toggle(p, "runningPreview", self.t("显示窗口预览", "Show previews"));
                }
                self.toggle(
                    "middleClose",
                    "enabled",
                    self.t("中键关闭窗口", "Middle-click to close"),
                );
                self.toggle(p, "showStartMenu", self.t("开始菜单", "Start menu"));
                self.toggle(p, "systemTray", self.t("控制中心", "Control center"));
                self.toggle(p, "showNotificationArea", self.t("系统托盘", "System tray"));
                self.toggle(p, "summonEnabled", self.t("快速唤出 Dock", "Summon Dock"));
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
                        self.note(self.t("边缘唤出仅在本次运行期间生效。重新启动后恢复快捷键。","Edge summon lasts for this session. Restarting restores shortcut mode."),DIM);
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
                            self.note(self.t("快捷键未注册，请检查冲突或重新录制。","Shortcut not registered. Check for conflicts or record another."),DIM);
                        }
                    }
                }
                let b = self.row(60., self.t("控制中心外观", "Control appearance"));
                self.button(
                    rect(b.right() - 154., b.y + 13., 136., 34.),
                    "control-center",
                    self.t("设置", "Settings"),
                    Control::Open("controlCenter", ""),
                    false,
                    true,
                );
            }
            "effects" => {
                let b = self.row(150., "");
                self.dock_sample(b.pad(12.));
                self.toggle(p, "animation", self.t("过渡动画", "Motion"));
                if m["animation"] == true {
                    for (key, cn, en) in [
                        ("animateRestore", "还原窗口", "Restore"),
                        ("animateLaunch", "启动应用", "Launch"),
                        ("animateClose", "关闭窗口", "Close"),
                    ] {
                        self.toggle(p, key, self.t(cn, en))
                    }
                }
                self.dock_range("animationDuration", self.t("动画时长", "Duration"));
                self.toggle(p, "reflection", self.t("图标倒影", "Reflection"));
                self.dock_range("reflectionRatio", self.t("倒影高度", "Reflection size"));
                self.dock_range(
                    "reflectionTransparency",
                    self.t("倒影透明度", "Transparency"),
                );
            }
            "launchpad" => {
                self.toggle(p, "launchpadEnabled", self.t("启动台", "Launchpad"));
                if m["launchpadEnabled"] == true {
                    let b = self.row(156., "");
                    self.launchpad_sample(b.pad(10.));
                }
                self.dock_range("launchpadScale", self.t("启动台大小", "Panel scale"));
                self.dock_range("launchpadIconScale", self.t("图标大小", "Icon size"));
            }
            _ => {
                let b = self.row(168., "");
                self.dock_sample(b.pad(12.));
                self.material(p);
                self.screen(p);
                self.choice(
                    p,
                    "edge",
                    self.t("停靠边缘", "Screen edge"),
                    &[
                        ("top", "顶部", "Top"),
                        ("bottom", "底部", "Bottom"),
                        ("left", "左侧", "Left"),
                        ("right", "右侧", "Right"),
                    ],
                );
                let vertical = matches!(m["edge"].as_str(), Some("left" | "right"));
                self.choice(
                    p,
                    "positionMode",
                    self.t("对齐方式", "Alignment"),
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
                );
                for (key, cn, en) in [
                    ("positionOffset", "位置偏移", "Offset"),
                    ("bottomOffset", "距屏幕边缘", "Edge inset"),
                    ("iconScale", "图标大小", "Icon size"),
                    ("iconSpacing", "图标间距", "Spacing"),
                ] {
                    if key != "positionOffset" || m["positionMode"] != "center" {
                        self.dock_range(key, self.t(cn, en));
                    }
                }
                self.reset(p);
            }
        }
    }
    fn time_section(&mut self) {
        let p = "dynamicIsland";
        let m = self.ui.state(p);
        self.toggle(
            p,
            "compactTimeEnabled",
            self.t("表情与时间", "Face and clock"),
        );
        let b = self.row(128., "");
        self.island_preview(b.pad(12.));
        let busy = self.ui.busy(p);
        let enabled = m["compactTimeEnabled"] == true;
        let flags = &self.ui.island["controls"][usize::from(enabled)][usize::from(busy)];
        if !enabled {
            self.note(
                self.t(
                    "收起时显示黑色短条，播放音乐时显示单行歌词。",
                    "Compact bar with single-line lyrics during playback.",
                ),
                DIM,
            );
        }
        for (group, key) in ["compactFace", "compactTimeFont"]
            .iter()
            .copied()
            .enumerate()
        {
            let data = &self.ui.island["groups"][group];
            let locale = usize::from(self.ui.state("applicationSettings")["language"] == "en");
            self.section(data["label"][locale].as_str().unwrap_or(""));
            let n = if self.main.w < 814. { 4 } else { 7 };
            let gap = 10.;
            let width = (self.main.w + gap) / n as f32 - gap;
            let disabled = flags["choicesDisabled"] == true;
            for (i, item) in data["choices"].as_array().unwrap().iter().enumerate() {
                let col = i % n;
                let r = rect(
                    self.main.x + col as f32 * (width + gap),
                    self.y,
                    width,
                    105.,
                );
                let id = format!("pick/{key}/{i}");
                let active = m[key] == i;
                let f = if disabled {
                    0.
                } else {
                    self.hit(r, &id, Control::Set(p, key, json!(i)))
                };
                self.panel(r, 15., SURFACE, if active { ACCENT } else { EDGE });
                if f > 0. {
                    self.fill(r, 15., alpha(0x319cabff, f));
                }
                let demo = rect(r.x + 8., r.y + 8., r.w - 16., 56.);
                self.fill(demo, 11., 0xff0b0c0f);
                if group == 0 {
                    self.face(demo.pad(4.), i, false)
                } else {
                    self.clock(demo.pad(7.), i, "12:08:36")
                }
                self.label(
                    rect(r.x + 11., r.y + 67., r.w - 26., 32.),
                    item["label"][locale].as_str().unwrap_or(""),
                    13.,
                    if active { ACCENT } else { TEXT },
                    active,
                    0,
                );
                if active {
                    let dot = rect(r.right() - 22., r.y + 75., 14., 14.);
                    self.fill(dot, 7., 0xff627afa);
                    self.glyph(dot, "\u{e73e}", 9., 0xffffffff)
                }
                if disabled {
                    self.fill(r, 15., 0x6524283a);
                }
                self.focus(r, &id, 15.);
                if col == n - 1 || i == 6 {
                    self.y += 115.;
                }
            }
        }
    }
    pub fn island_settings(&mut self) {
        let p = "dynamicIsland";
        match self.ui.point.tab {
            "time" => self.time_section(),
            "expanded" => self.expanded_widgets(),
            "lyrics" => {
                let p = "lyricOverlay";
                self.lyric_status();
                for (key, cn, en) in [
                    ("enabled", "滚动歌词", "Scrolling lyrics"),
                    ("fullscreen", "全屏时显示", "Show in fullscreen"),
                    ("online", "在线歌词", "Online lyrics"),
                    ("localPlayer", "识别本机网易云", "Detect NetEase"),
                ] {
                    if self.ui.state(p)[key].is_boolean() {
                        self.toggle(p, key, self.t(cn, en));
                        if key == "localPlayer" {
                            self.note(self.t("读取网易云本机播放日志中的歌曲编号、封面地址、时长与进度。","Reads the local NetEase log for the track ID, cover URL, duration and position."),DIM);
                            self.note(
                                self.t(
                                    "关闭后只使用 Windows 媒体会话。",
                                    "Turn off to use Windows media sessions only.",
                                ),
                                DIM,
                            );
                        }
                        if key == "online" {
                            self.note(self.t("通过网易云歌曲编号获取封面和歌词。缺少本地歌词、编号不匹配时，按歌名和歌手搜索。",
                                "NetEase receives the track ID. If there is no local or ID match, it searches by song and artist."), DIM);
                        }
                    }
                }
                self.range(p, "fontSize", self.t("字号", "Font size"), 11, 17, " px");
                self.range(
                    p,
                    "offsetMs",
                    self.t("歌词时间偏移", "Timing offset"),
                    -3000,
                    3000,
                    " ms",
                );
                self.note(
                    self.t(
                        "正数提前，负数延后。优先读取本地「歌手 - 歌名.lrc」。",
                        "Positive values advance lyrics. Local Artist - Title.lrc takes priority.",
                    ),
                    DIM,
                );
                self.action(
                    p,
                    "preview",
                    self.t("预览歌词", "Preview lyrics"),
                    self.t("预览", "Preview"),
                );
                self.action(
                    p,
                    "openFolder",
                    self.t("本地歌词目录", "Lyrics folder"),
                    self.t("打开", "Open"),
                );
                self.reset(p);
            }
            "tools" => {
                let p = "island-tools";
                self.toggle(
                    p,
                    "clipboardEnabled",
                    self.t("剪贴板历史", "Clipboard history"),
                );
                if self.ui.state(p)["clipboardEnabled"] == true {
                    self.range(
                        p,
                        "clipboardLimit",
                        self.t("保留记录", "History limit"),
                        1,
                        1000,
                        "",
                    );
                }
                self.toggle(p, "stashEnabled", self.t("文件暂存", "File stash"));
                let b = self.row(56., self.t("灵动岛历史", "Island history"));
                self.button(
                    rect(b.right() - 157., b.mid() - 17., 137., 34.),
                    "history/open",
                    self.t("查看记录", "View history"),
                    Control::Open("clipboard", "history"),
                    false,
                    self.ui.state(p)["clipboardEnabled"] == true,
                );
            }
            "notifications" => {
                let p = "island-notifications";
                for (key, cn, en) in [
                    ("waterEnabled", "喝水提醒", "Water"),
                    ("standEnabled", "久坐提醒", "Stand up"),
                    ("sleepEnabled", "睡眠提醒", "Sleep"),
                    ("offWorkEnabled", "下班提醒", "End of work"),
                    ("weatherSevere", "天气预警", "Weather alerts"),
                    ("weatherRain", "降雨提醒", "Rain"),
                    ("weatherTemperatureDrop", "降温提醒", "Temperature drop"),
                    ("messagesQQ", "QQ", "QQ"),
                    ("messagesWeChat", "微信", "WeChat"),
                    ("messagesAI", "AI 消息", "AI messages"),
                    ("codexTasks", "Codex 任务", "Codex tasks"),
                    ("messagePreview", "预览消息", "Message preview"),
                    ("wechatSummaries", "微信摘要", "WeChat summaries"),
                ] {
                    if !self.ui.state(p)[key].is_boolean() {
                        continue;
                    }
                    self.toggle(p, key, self.t(cn, en));
                    if key == "wechatSummaries" && !self.ui.available(p, key) && !self.ui.busy(p) {
                        self.note(
                            self.t(
                                "先开启灵动岛、微信提醒和消息正文预览。",
                                "Enable the island, WeChat alerts and message previews first.",
                            ),
                            DIM,
                        );
                    }
                    if key == "codexTasks" {
                        self.note(self.t("只读取开启后的本机任务事件。开启消息预览后，可显示任务回复或待回答的问题。",
                            "New local tasks only. Message previews can include replies and pending questions."),DIM);
                    }
                    if self.ui.state(p)[key] != true {
                        continue;
                    }
                    match key {
                        "waterEnabled" => {
                            self.range(
                                p,
                                "waterIntervalMinutes",
                                self.t("间隔", "Interval"),
                                15,
                                240,
                                " min",
                            );
                            self.range(p, "waterGoal", self.t("每日目标", "Daily goal"), 1, 20, "");
                        }
                        "standEnabled" => self.range(
                            p,
                            "standIntervalMinutes",
                            self.t("间隔", "Interval"),
                            15,
                            240,
                            " min",
                        ),
                        "sleepEnabled" => {
                            self.edit_row(p, "sleepTime", self.t("睡眠时间", "Bedtime"));
                            self.range(
                                p,
                                "sleepLeadMinutes",
                                self.t("提前提醒", "Lead time"),
                                0,
                                120,
                                " min",
                            );
                        }
                        "offWorkEnabled" => {
                            self.edit_row(p, "offWorkTime", self.t("下班时间", "Alert time"));
                            self.choice(
                                p,
                                "offWorkStyle",
                                self.t("提醒方式", "Alert style"),
                                &[
                                    ("default", "默认", "Default"),
                                    ("countdown", "倒计时音效", "Countdown sound"),
                                ],
                            );
                        }
                        "weatherTemperatureDrop" => self.range(
                            p,
                            "temperatureDropDegrees",
                            self.t("下降温度", "Temperature drop"),
                            1,
                            15,
                            "°C",
                        ),
                        "messagesQQ" | "messagesWeChat" | "messagesAI" => self.range(
                            p,
                            match key {
                                "messagesQQ" => "historyQQLimit",
                                "messagesAI" => "historyAILimit",
                                _ => "historyWeChatLimit",
                            },
                            self.t("历史消息数", "History"),
                            1,
                            15,
                            "",
                        ),
                        _ => {}
                    }
                }
                self.notification_status();
                self.reset(p)
            }
            _ => {
                let b = self.row(134., "");
                self.island_sample(b.pad(10.));
                self.choice(
                    p,
                    "shape",
                    self.t("形态", "Shape"),
                    &[
                        ("standard", "标准形态", "Standard"),
                        ("capsule", "胶囊形态", "Capsule"),
                    ],
                );
                self.material(p);
                self.choice(
                    p,
                    "size",
                    self.t("大小", "Size"),
                    &[
                        ("small", "小", "Small"),
                        ("standard", "标准", "Standard"),
                        ("large", "大", "Large"),
                    ],
                );
                self.screen(p);
                // The released island pins both lock commands to the top centre.
                self.note(
                    self.t(
                        "灵动岛位置固定在屏幕顶部中央。",
                        "The island is fixed at the top center of the screen.",
                    ),
                    DIM,
                );
                self.section(self.t("交互与动画", "Behavior and motion"));
                self.toggle(p, "hover", self.t("悬停展开", "Expand on hover"));
                self.range(
                    p,
                    "hoverDelayMs",
                    self.t("悬停延迟", "Hover delay"),
                    100,
                    1000,
                    " ms",
                );
                self.choice(
                    p,
                    "animationSpeed",
                    self.t("动画速度", "Motion speed"),
                    &[
                        ("slow", "慢", "Slow"),
                        ("normal", "标准", "Normal"),
                        ("fast", "快", "Fast"),
                    ],
                );
                self.choice(
                    p,
                    "bounce",
                    self.t("回弹", "Bounce"),
                    &[
                        ("subtle", "轻微", "Subtle"),
                        ("normal", "标准", "Normal"),
                        ("bouncy", "明显", "Bouncy"),
                    ],
                );
                for (key, cn, en) in [
                    ("hideFullscreen", "全屏时隐藏", "Hide in fullscreen"),
                    ("topmost", "置顶显示", "Always on top"),
                    ("autoHide", "自动隐藏", "Auto-hide"),
                    ("autoPopupEnabled", "自动弹出", "Auto-open"),
                ] {
                    self.toggle(p, key, self.t(cn, en));
                }
                self.note(
                    self.t(
                        "开始播放、切换音视频或复制内容时，自动弹出会显示胶囊。",
                        "Auto-open shows the island on media changes or clipboard copies.",
                    ),
                    DIM,
                );
                self.section(self.t("展开态样式", "Expanded styles"));
                for style in ["clock", "calendar-weather", "countdown"] {
                    self.island_style_choice(style);
                }
                self.action(
                    p,
                    "resetAppearance",
                    self.t("恢复默认外观", "Reset appearance"),
                    self.t("重置", "Reset"),
                );
                self.reset(p);
            }
        }
    }
    pub fn island_style_choice(&mut self, style: Id) {
        let p = "dynamicIsland";
        match style {
            "clock" => self.choice(
                p,
                "clockStyle",
                self.t("时间", "Time"),
                &[
                    ("simple", "简约时间", "Simple"),
                    ("progress", "时间进度", "Progress"),
                    ("digital", "数码时钟", "Digital"),
                    ("date", "大字日期", "Large date"),
                    ("flip", "翻页时钟", "Flip"),
                    ("pixel", "像素时钟", "Pixel"),
                ],
            ),
            "calendar-weather" => self.choice(
                p,
                "calendarStyle",
                self.t("日历", "Calendar"),
                &[
                    ("default", "默认", "Default"),
                    ("chinese-almanac", "黄历", "Almanac"),
                ],
            ),
            "countdown" => self.choice(
                p,
                "countdownStyle",
                self.t("倒数日", "Countdown"),
                &[
                    ("standard", "标准", "Standard"),
                    ("violet", "紫色", "Violet"),
                ],
            ),
            _ => {}
        }
    }
}

impl Scene<'_> {
    fn notification_status(&mut self) {
        let scope = "island-notifications";
        let p = self.ui.state(scope);
        self.section(self.t("接收状态", "Connection status"));
        if p["islandEnabled"] != true {
            self.note(
                self.t(
                    "灵动岛已关闭，接收与提醒暂停。",
                    "The island is off. Listening and alerts are paused.",
                ),
                DIM,
            );
            return;
        }
        if p["weather"] == "waiting" {
            self.note(
                self.t(
                    "正在等待所选城市的新天气数据。",
                    "Waiting for weather data for your selected city.",
                ),
                DIM,
            );
        }
        for (key, source, cn, en) in [
            ("messagesQQ", "qq", "QQ", "QQ"),
            ("messagesWeChat", "wechat", "微信", "WeChat"),
            ("messagesAI", "ai", "AI 消息", "AI messages"),
            ("codexTasks", "codex", "Codex 任务", "Codex tasks"),
        ] {
            if p[key] != true {
                continue;
            }
            let status = match p[source].as_str() {
                _ if source == "codex" && p["codexReady"] == false => {
                    self.t("等待本机会话目录", "Waiting for sessions folder")
                }
                _ if source == "codex" => self.t("已连接", "Connected"),
                Some("connected" | "listening") => self.t("接收中", "Listening"),
                Some("attention" | "access-required" | "package-required") => {
                    self.t("需要 Windows 通知权限", "Notification access required")
                }
                Some("waiting" | "disabled" | "requesting" | "starting") => {
                    self.t("正在连接", "Connecting")
                }
                Some("denied") => self.t("已拒绝访问", "Access denied"),
                _ => self.t("暂不可用", "Unavailable"),
            };
            self.note(&format!("{}   ·   {status}", self.t(cn, en)), DIM);
        }
        if let Some(key) = self.ui.access_action() {
            self.action(
                scope,
                key,
                self.t("Windows 通知权限", "Notification access"),
                if key == "authorize" {
                    self.t("请求授权", "Request access")
                } else {
                    self.t("打开设置", "Open settings")
                },
            );
        }
        if p["wechatSummaries"] == true && p["summaryAvailable"] != true {
            self.note(
                self.t(
                    "等待微信会话列表，请打开聊天列表后保留或最小化窗口。",
                    "Waiting for the WeChat conversation list. Keep it open or minimized.",
                ),
                DIM,
            );
        }
        if p["messagesWeChat"] == true || p["messagesQQ"] == true {
            self.note(
                self.t(
                    "请开启应用内消息横幅。仅任务栏闪动时无法获取正文。",
                    "Enable message banners. Taskbar flashes alone contain no message.",
                ),
                DIM,
            );
        }
        let b = self.row(62., self.t("提醒示例", "Sample alert"));
        self.label(
            rect(b.x + b.w * 0.36, b.y, b.w * 0.60, b.h),
            if p["messagePreview"] == true {
                self.t("会议改到明天下午三点。", "The meeting is at 3 PM tomorrow.")
            } else {
                self.t("有一条新消息", "You have a new message")
            },
            14.,
            TEXT,
            false,
            2,
        );
    }
    fn lyric_status(&mut self) {
        let source = match self.ui.state("lyricOverlay")["source"].as_str() {
            Some("off") => self.t("已关闭", "Off"),
            Some("local") => self.t("本地 LRC", "Local LRC"),
            Some("live") => self.t("网易云桌面歌词", "NetEase desktop"),
            Some("online") => self.t("网易云在线歌词", "NetEase online"),
            Some("searching") => self.t("正在匹配", "Matching"),
            Some("nomatch") => self.t("未找到匹配项", "No match"),
            Some("offline") => self.t("在线歌词不可用", "Online lyrics unavailable"),
            Some("preview") => self.t("正在预览", "Previewing"),
            Some("timing") => self.t("等待播放器提供进度", "Waiting for playback time"),
            _ => self.t("等待歌词", "Waiting for lyrics"),
        };
        self.section(&format!(
            "{}   ·   {source}",
            self.t("歌词来源", "Lyrics source")
        ));
    }
    pub fn guide(&mut self, p: Id) {
        if p == "dock" {
            let b = self.row(160., "");
            self.dock_sample(b.pad(12.));
            self.section(self.t("启动台", "Launchpad"));
            self.note(
                self.t(
                    "搜索桌面图标，或用「添加」加入文件和文件夹，桌面保持原样。",
                    "Search desktop icons or add files and folders without changing the desktop.",
                ),
                DIM,
            );
            self.section(self.t("固定应用", "Pin apps"));
            self.note(
                self.t(
                    "拖动运行区图标越过分隔线，在目标位置松开即可固定。",
                    "Drag a running app across the divider. Drop it at the desired position.",
                ),
                DIM,
            );
            self.note(
                self.t(
                    "也可右键图标固定或移除。",
                    "Right-click an icon to pin or remove it.",
                ),
                DIM,
            );
        } else {
            let b = self.row(132., "");
            self.island_sample(b.pad(10.));
            self.section(self.t("展开与收起", "Expand and collapse"));
            self.note(
                self.t(
                    "点击顶部胶囊展开或收起。点击外部，或移开鼠标几秒后自动收起。",
                    "Click the capsule to toggle. Click elsewhere or move away to collapse.",
                ),
                DIM,
            );
            self.note(self.t("右键胶囊切换材质。播放时可以查看进度和切歌。","Right-click to change material. During playback, view progress or skip tracks."),DIM);
        }
    }
}

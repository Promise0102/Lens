use super::{canvas::*, *};
impl Scene<'_> {
    pub fn global(&mut self) {
        let p = "applicationSettings";
        match self.ui.point.tab {
            "background" => {
                let p = "homeBackdrop";
                let card = self.row(136., "");
                self.backdrop_sample(card.pad(12.));
                self.material(p);
                self.range(
                    p,
                    "transparency",
                    self.t("背景透明度", "Transparency"),
                    0,
                    100,
                    "%",
                );
                self.note(
                    self.t(
                        "0% 显示纯色，100% 完整显示所选材质。仅影响管理界面。",
                        "0% is solid. 100% shows the full material. Manager only.",
                    ),
                    DIM,
                );
                self.reset(p)
            }
            "performance" => {
                self.choice(
                    p,
                    "fullscreenBehavior",
                    self.t("全屏应用", "Fullscreen apps"),
                    &[
                        ("pause", "暂停桌面渲染", "Pause rendering"),
                        ("ignore", "保持桌面渲染", "Keep rendering"),
                    ],
                );
                self.note(
                    self.t(
                        "使用 SnowShot 截图时继续渲染。被完全遮住的组件仍会暂停绘制。",
                        "SnowShot captures keep rendering. Fully covered widgets can still pause.",
                    ),
                    DIM,
                );
                self.resource_report();
                self.section(self.t("动态壁纸预设", "Live wallpaper presets"));
                self.note(
                    self.t(
                        "本版已停用动态壁纸，以下选项仅保存预设。",
                        "Live wallpaper is disabled. Options below only save presets.",
                    ),
                    DIM,
                );
                for (key, cn, en) in [
                    ("focusBehavior", "应用获得焦点", "Focused apps"),
                    ("batteryBehavior", "使用电池", "On battery"),
                    ("powerSaverBehavior", "节电模式", "Power saver"),
                    ("remoteDesktopBehavior", "远程桌面", "Remote desktop"),
                ] {
                    self.choice(
                        p,
                        key,
                        self.t(cn, en),
                        &[("pause", "暂停", "Pause"), ("ignore", "忽略", "Ignore")],
                    );
                }
                self.toggle(
                    p,
                    "restartAfterLockScreen",
                    self.t("解锁后恢复壁纸", "Resume on unlock"),
                );
                self.choice(
                    p,
                    "displayPausePolicy",
                    self.t("屏幕策略", "Display policy"),
                    &[
                        ("per-display", "独立暂停", "Per display"),
                        ("all", "共同暂停", "All displays"),
                    ],
                );
                self.choice(
                    p,
                    "algorithm",
                    self.t("检测方式", "Detection"),
                    &[
                        ("foreground", "前台窗口", "Foreground"),
                        ("all", "全部窗口", "All windows"),
                        ("grid", "网格检测", "Grid"),
                    ],
                );
            }
            _ => {
                self.toggle(p, "autostart", self.t("开机启动", "Start on login"));
                self.toggle(
                    "mifi",
                    "showButton",
                    self.t("显示 WiFi 管理按钮", "WiFi button"),
                );
                self.note(
                    self.t(
                        "隐藏后可右键桌面卡片，从菜单打开管理窗口。",
                        "When hidden, right-click the desktop card to open management.",
                    ),
                    DIM,
                );
                self.choice(
                    p,
                    "language",
                    self.t("语言", "Language"),
                    &[
                        ("zh-CN", "简体中文", "简体中文"),
                        ("zh-TW", "繁體中文", "繁體中文"),
                        ("en", "English", "English"),
                    ],
                );
                self.choice(
                    p,
                    "uiTheme",
                    self.t("主题", "Theme"),
                    &[
                        ("dark-violet", "深色", "Dark"),
                        ("light-blue", "浅色", "Light"),
                    ],
                );
                self.range(
                    p,
                    "interfaceScale",
                    self.t("界面缩放", "Interface scale"),
                    50,
                    75,
                    "%",
                );
                self.action(
                    p,
                    "chooseDataDirectory",
                    self.t("数据目录", "Data directory"),
                    self.t("选择目录", "Choose folder"),
                );
                self.directory_info();
            }
        }
    }
    fn resource_report(&mut self) {
        let waiting = self.ui.pending.contains_key("resources");
        self.action(
            "applicationSettings",
            "resources",
            self.t("Lens 资源占用", "Lens resources"),
            if waiting {
                self.t("正在读取…", "Loading…")
            } else {
                self.t("获取快照", "Get snapshot")
            },
        );
        let data = self.ui.state("resources");
        if !data.is_object() {
            return;
        }
        self.section(self.t(
            "上次快照 · 进程数 / 工作集 / 专用内存",
            "Last sample · Processes / Working set / Private bytes",
        ));
        for (key, cn, en) in [
            ("shell", "主程序", "Shell"),
            ("webview", "网页视图", "WebView"),
            ("music", "音乐", "Music"),
            ("gpu", "GPU 进程", "GPU process"),
            ("wallpaper", "壁纸", "Wallpaper"),
            ("nonWallpaper", "除壁纸外合计", "Excl. wallpaper"),
        ] {
            let row = &data[key];
            let Some(count) = row["count"].as_u64() else {
                continue;
            };
            let b = self.row(49., self.t(cn, en));
            let usage = |k: &str| {
                row[k]
                    .as_u64()
                    .map(|n| format!("{:.1} MiB", n as f64 / 1048576.))
                    .unwrap_or_else(|| "—".into())
            };
            let value = match row["coverage"].as_str() {
                Some("unavailable") => self.t("不可用", "Unavailable").to_owned(),
                status => format!(
                    "{}{}  /  {}  /  {}",
                    if status == Some("partial") {
                        self.t("部分 · ", "Partial · ")
                    } else {
                        ""
                    },
                    count,
                    usage("resident"),
                    usage("private")
                ),
            };
            self.label(
                rect(b.x + 170., b.y, b.w - 190., b.h),
                &value,
                14.,
                TEXT,
                false,
                2,
            );
        }
    }
    pub fn glass(&mut self) {
        let p = "systemGlass";
        self.choice(
            p,
            "shellStyle",
            self.t("面板风格", "Shell style"),
            &[
                ("zen", "原版", "Original"),
                ("liquid", "液态玻璃", "Liquid glass"),
                ("clear", "清透", "Clear"),
                ("soft", "磨砂", "Frosted"),
            ],
        );
        for (key, cn, en) in [
            ("start", "开始菜单", "Start menu"),
            ("search", "搜索", "Search"),
            ("notifications", "通知中心", "Notifications"),
            ("quickSettings", "快速设置", "Quick settings"),
            ("settings", "设置", "Settings"),
            ("explorer", "文件资源管理器", "Explorer"),
        ] {
            if self.ui.state(p)[key].is_boolean() {
                self.toggle(p, key, self.t(cn, en));
            }
        }
        self.choice(
            p,
            "explorerMode",
            self.t("资源管理器样式", "Explorer style"),
            &[
                ("zen", "原版", "Original"),
                ("frost", "深色整窗", "Dark glass"),
                ("lite", "浅色整窗", "Light glass"),
                ("frame", "仅框架", "Frame"),
            ],
        );
        self.range(
            p,
            "explorerOpacity",
            self.t("不透明度", "Opacity"),
            45,
            100,
            "%",
        );
        self.select(
            p,
            "material",
            self.t("材质", "Material"),
            &[
                (json!(2), self.t("云母", "Mica").into()),
                (json!(3), self.t("亚克力", "Acrylic").into()),
                (json!(4), self.t("选项卡云母", "Mica Alt").into()),
            ],
        );
        self.reset(p)
    }
    pub fn organizer(&mut self) {
        let p = "organizer";
        self.collection_list();
        if self.ui.state(p)["collections"]
            .as_array()
            .is_some_and(Vec::is_empty)
        {
            return;
        }
        self.material(p);
        self.toggle(p, "showNames", self.t("显示图标名称", "Show icon labels"));
        self.range(
            p,
            "iconScale",
            self.t("图标大小", "Icon size"),
            50,
            120,
            "%",
        );
        self.range(
            p,
            "iconSpacing",
            self.t("图标间距", "Icon gap"),
            0,
            24,
            " px",
        );
        self.reset(p)
    }
    pub fn link(&mut self) {
        let p = "link";
        if self.ui.point.page == "clipboard" {
            self.note(
                self.t(
                    "长按 Ctrl+V，滚轮或 V 切换，松开两键粘贴，Esc 取消。",
                    "Hold Ctrl+V. Wheel or V selects, release both to paste, Esc cancels.",
                ),
                DIM,
            );
            self.range(
                p,
                "pasteLimit",
                self.t("保留条数", "History limit"),
                1,
                50,
                "",
            );
            if let Some(count) = self.ui.state(p)["pasteCount"].as_u64() {
                self.action(
                    p,
                    "clearPasteHistory",
                    &format!("{}   ·   {count}", self.t("快捷粘贴记录", "Quick paste")),
                    self.t("清空记录", "Clear history"),
                );
                self.note(
                    self.t(
                        "记录仅存于内存，锁屏、关闭快捷粘贴或退出 Lens 后清空。",
                        "In memory only. Lock, disable or quit Lens to clear the list.",
                    ),
                    DIM,
                );
                self.note(
                    self.t(
                        "调低上限会移除超出的旧记录，不影响系统剪贴板和灵动岛历史。",
                        "Lower limits remove older clips only from this list.",
                    ),
                    DIM,
                );
            }
        } else {
            self.toggle(p, "codex", self.t("Codex 提醒", "Codex alerts"));
            self.note(self.t("只转发开启后的新事件，可能包含对话名称、问题和选项。",
                "Only new events are forwarded. They can include chat titles, questions and options."),DIM);
            self.action(
                p,
                "openApk",
                self.t("Android 安装包", "Android package"),
                self.t("打开", "Open"),
            );
            self.action(
                p,
                "chooseReceiveFolder",
                self.t("接收目录", "Received files"),
                self.t("选择目录", "Choose folder"),
            );
            self.action(
                p,
                "openReceiveFolder",
                self.t("查看接收的文件", "Received files"),
                self.t("打开", "Open"),
            );
            self.action(
                p,
                "refresh",
                self.t("设备列表", "Devices"),
                self.t("刷新", "Refresh"),
            );
            if self.ui.state(p)["receivePending"] == true && self.ui.enabled(p) == Some(true) {
                self.action(
                    p,
                    "restartLink",
                    self.t("重启后应用新目录", "Apply new folder"),
                    self.t("重启互联", "Restart Link"),
                );
            }
        }
    }
    pub fn widget(&mut self, p: Id) {
        let state = self.ui.state(p);
        if let Some(n) = state["instances"]
            .as_u64()
            .filter(|n| p != "music" && *n > 1 && state["instance"].is_u64())
        {
            let entries: Vec<_> = (1..=n.min(32)).map(|i| (json!(i), i.to_string())).collect();
            self.select(p, "instance", self.t("组件实例", "Instance"), &entries);
        }
        let style = self.t("样式", "Style");
        let color = self.t("文字颜色", "Text color");
        let pick = self.t("选择颜色", "Pick color");
        match p {
            "clock" => {
                self.choice(
                    p,
                    "style",
                    style,
                    &[
                        ("welfare", "福利", "Welfare"),
                        ("mond", "Mond", "Mond"),
                        ("insideDream", "梦境", "Dream"),
                        ("simple", "简约", "Simple"),
                        ("largeDate", "大字日期", "Large date"),
                        ("analogClassic", "经典表盘", "Classic"),
                        ("digitalCard", "数字卡片", "Digital"),
                        ("analogMinimal", "简约表盘", "Minimal"),
                        ("analogSquare", "方形表盘", "Square"),
                        ("cityCard", "城市卡片", "City"),
                    ],
                );
                self.action(
                    p,
                    "position",
                    self.t("位置坐标", "Coordinates"),
                    self.t("设置位置", "Set position"),
                );
                self.action(
                    p,
                    "center",
                    self.t("居中", "Center"),
                    self.t("屏幕居中", "Center"),
                );
                self.action(
                    p,
                    "centerHorizontal",
                    self.t("水平居中", "Align"),
                    self.t("水平居中", "Horizontal"),
                );
            }
            "calendar" => {
                self.choice(
                    p,
                    "theme",
                    style,
                    &[
                        ("spacious", "宽松", "Spacious"),
                        ("split", "分栏", "Split"),
                        ("todo", "待办", "To-do"),
                        ("island", "灵动岛", "Island"),
                        ("tile", "磁贴", "Tile"),
                        ("grid", "网格", "Grid"),
                        ("countdown", "倒数日", "Countdown"),
                        ("remaining", "剩余", "Remaining"),
                    ],
                );
                self.action(p, "panelColor", self.t("面板颜色", "Panel color"), pick);
                self.action(p, "textColor", color, pick);
                self.action(p, "highlightColor", self.t("强调色", "Accent"), pick);
            }
            "weather" => {
                self.choice(
                    p,
                    "style",
                    style,
                    &[
                        ("1", "1", "1"),
                        ("2", "2", "2"),
                        ("3", "3", "3"),
                        ("4", "4", "4"),
                    ],
                );
                self.choice(
                    p,
                    "city",
                    self.t("城市", "City"),
                    &[
                        ("auto", "自动", "Auto"),
                        ("beijing", "北京", "Beijing"),
                        ("shanghai", "上海", "Shanghai"),
                        ("guangzhou", "广州", "Guangzhou"),
                        ("shenzhen", "深圳", "Shenzhen"),
                        ("hangzhou", "杭州", "Hangzhou"),
                        ("chengdu", "成都", "Chengdu"),
                        ("wuhan", "武汉", "Wuhan"),
                        ("nanjing", "南京", "Nanjing"),
                        ("zhengzhou", "郑州", "Zhengzhou"),
                    ],
                );
                self.action(
                    p,
                    "refresh",
                    self.t("刷新天气", "Weather"),
                    self.t("立即刷新", "Refresh"),
                );
                self.action(
                    p,
                    "location-settings",
                    self.t("系统定位", "Location"),
                    self.t("打开设置", "Open settings"),
                );
            }
            "performance" => self.choice(
                p,
                "style",
                style,
                &[("1", "1", "1"), ("2", "2", "2"), ("3", "3", "3")],
            ),
            "spectrum" => self.choice(
                p,
                "style",
                style,
                &[
                    ("pulse", "脉冲", "Pulse"),
                    ("blocks", "方块", "Blocks"),
                    ("waves", "波浪", "Waves"),
                ],
            ),
            "pomodoro" => {
                self.choice(p, "style", style, &[("1", "1", "1"), ("2", "2", "2")]);
                self.range(p, "focus", self.t("专注时长", "Focus"), 1, 120, " min");
                self.range(
                    p,
                    "shortBreak",
                    self.t("短休息", "Short break"),
                    1,
                    60,
                    " min",
                );
                self.range(
                    p,
                    "longBreak",
                    self.t("长休息", "Long break"),
                    1,
                    60,
                    " min",
                );
                self.range(p, "rounds", self.t("轮次", "Rounds"), 2, 8, "");
                self.toggle(p, "autoStart", self.t("自动开始", "Auto start"));
                self.toggle(p, "sound", self.t("提示音", "Sound"));
                self.action(
                    p,
                    "toggle",
                    self.t("计时器", "Timer"),
                    if state["timing"] == true {
                        self.t("暂停", "Pause")
                    } else {
                        self.t("开始", "Start")
                    },
                );
                self.action(
                    p,
                    "skip",
                    self.t("当前阶段", "Phase"),
                    self.t("跳过", "Skip"),
                );
                self.action(
                    p,
                    "restart",
                    self.t("轮次和今日计数", "Round and daily total"),
                    self.t("全部重置", "Reset all"),
                );
            }
            "moments" => {
                self.choice(p, "style", style, &[("1", "1", "1"), ("2", "2", "2")]);
                self.range(p, "interval", self.t("切换间隔", "Interval"), 3, 600, " s");
                self.toggle(p, "shuffle", self.t("随机播放", "Shuffle"));
                self.action(
                    p,
                    "add",
                    self.t("照片和视频", "Photos and videos"),
                    self.t("添加", "Add"),
                );
                self.media_list();
            }
            "countdown" => {
                self.choice(
                    p,
                    "style",
                    style,
                    &[("1", "1", "1"), ("2", "2", "2"), ("3", "3", "3")],
                );
                self.choice(
                    p,
                    "mode",
                    self.t("计时方式", "Direction"),
                    &[("down", "倒计时", "Down"), ("up", "正计时", "Up")],
                );
                self.choice(
                    p,
                    "preset",
                    self.t("节日", "Preset"),
                    &[
                        ("custom", "自定义", "Custom"),
                        ("newYear", "元旦", "New year"),
                        ("springFestival", "春节", "Spring festival"),
                        ("labourDay", "劳动节", "Labour day"),
                        ("dragonBoat", "端午节", "Dragon boat"),
                        ("midAutumn", "中秋节", "Mid-autumn"),
                        ("nationalDay", "国庆节", "National day"),
                        ("christmas", "圣诞节", "Christmas"),
                    ],
                );
                if self.ui.state(p)["preset"] == "custom" {
                    self.edit_row(p, "date", self.t("自定义日期", "Custom date"));
                }
                self.toggle(p, "yearly", self.t("每年重复", "Repeat yearly"));
                self.action(
                    p,
                    "edit",
                    self.t("标题与日期", "Edit event"),
                    self.t("编辑", "Edit"),
                );
                self.action(p, "accent", self.t("强调色", "Accent"), pick);
            }
            _ => {}
        }
        if matches!(
            p,
            "clock" | "countdown" | "performance" | "pomodoro" | "todayTodo" | "spectrum"
        ) {
            self.action(p, "color", color, pick);
        }
        if !matches!(p, "spectrum") {
            self.material(p);
        }
        if p != "music" {
            if state["scale"].is_number() {
                self.range(
                    p,
                    "scale",
                    self.t("大小", "Size"),
                    if p == "clock" { 40 } else { 50 },
                    300,
                    "%",
                );
            }
            self.reset(p);
        }
    }
}

//! Map control intentions to the existing desktop bridge. Only trusted, fixed
//! keys produce commands. UI captions, search strings and paths are never commands.
use super::*;

pub(super) const WIDGETS: &[(Id, Id, Id, Id, Id)] = &[
    (
        "clock",
        "时间",
        "Clock",
        "样式、尺寸与位置",
        "Style, size and alignment",
    ),
    (
        "calendar",
        "日历",
        "Calendar",
        "日期、颜色与布局",
        "Date, colors and layout",
    ),
    (
        "weather",
        "天气",
        "Weather",
        "定位与城市预报",
        "Location and forecast",
    ),
    (
        "todayTodo",
        "待办清单",
        "Tasks",
        "今天要做的事",
        "Plan your day",
    ),
    (
        "almanac",
        "黄历",
        "Almanac",
        "农历与每日宜忌",
        "Lunar calendar",
    ),
    (
        "performance",
        "性能",
        "Performance",
        "处理器、显卡与网络",
        "CPU, GPU and network",
    ),
    (
        "music",
        "桌面音乐",
        "Media",
        "播放信息与控制",
        "Now playing and controls",
    ),
    (
        "spectrum",
        "音频频谱",
        "Spectrum",
        "音频可视化",
        "Audio visualization",
    ),
    (
        "pomodoro",
        "番茄钟",
        "Focus timer",
        "专注与休息",
        "Work and break sessions",
    ),
    (
        "moments",
        "时光",
        "Moments",
        "轮播照片和视频",
        "Photos and videos",
    ),
    (
        "countdown",
        "倒数日",
        "Countdown",
        "纪念日与倒计时",
        "Anniversaries and dates",
    ),
];

pub(super) fn page_id(name: &str) -> Option<Id> {
    match name {
        "applicationSettings" => Some("applicationSettings"),
        "controlCenter" => Some("controlCenter"),
        "desktopBeauty" | "home" => Some("home"),
        "musicDesktop" => Some("music"),
        _ => catalog::CARDS
            .iter()
            .find(|c| c.id == name)
            .map(|c| c.id)
            .or_else(|| WIDGETS.iter().find(|w| w.0 == name).map(|w| w.0)),
    }
}

fn scope(message: &str) -> Option<Id> {
    match message {
        "glass-settings-state" => Some(glass::SCOPE),
        "lyric-overlay-state" => Some("lyricOverlay"),
        "island-notifications-state" => Some("island-notifications"),
        "island-tools-state" => Some("island-tools"),
        "settings" => Some("clock"),
        "calendar-settings" => Some("calendar"),
        "home-backdrop-state" => Some("homeBackdrop"),
        "app-settings-state" => Some("applicationSettings"),
        "system-glass-state" => Some("systemGlass"),
        // The command belongs to Dock interactions but has its own service.
        "middleClose-state" => Some("middleClose"),
        "music-desktop-state" => Some("music"),
        other => page_id(other.strip_suffix("-state")?),
    }
}

fn scoped(scope: Id, action: &str, value: Value) -> Value {
    let mut out = json!({"version":1,"scope":scope,"action":action});
    if !value.is_null() {
        out["value"] = value;
    }
    out
}
fn local_toggle(scope: Id, value: &Value) -> Option<Value> {
    Some(scoped(
        scope,
        if value.as_bool()? {
            "enable"
        } else {
            "disable"
        },
        Value::Null,
    ))
}

impl Ui {
    pub fn apply_snapshot(&mut self, snapshot: &Value) -> Option<String> {
        if snapshot["version"] != 1 {
            return None;
        }
        let kind = snapshot["type"].as_str()?;
        if kind == "clipboard-count" {
            // A count notification is independent from the settings response.
            // Never retain clipboard content or acknowledge in-flight changes.
            self.quick_count(snapshot["count"].as_u64()?);
            return None;
        }
        if kind == "island-clip-preview" {
            self.receive_clip(snapshot);
            return None;
        }
        if kind == "todo-board-state" {
            self.apply_board(snapshot);
            return None;
        }
        if kind == "resource-snapshot" {
            // Keep group totals only. Do not retain PID, executable or process trees.
            if snapshot["schemaVersion"] == 1 && self.pending.remove("resources").is_some() {
                let mut totals = json!({});
                for key in ["shell", "webview", "music", "nonWallpaper", "gpu"] {
                    let group = &snapshot[key];
                    if let Some(coverage @ ("complete" | "partial" | "unavailable")) =
                        group["coverage"].as_str()
                    {
                        totals[key] = json!({"coverage":coverage,"count":group["processCount"].as_u64(),
                            "private":group["privateBytes"].as_u64(),"resident":group["workingSetBytes"].as_u64()});
                    }
                }
                self.states.insert("resources".into(), totals);
            }
            return None;
        }
        if kind == "manager-change" {
            if snapshot["saved"] == false {
                self.error = Some((
                    self.t(
                        "设置未生效，请检查模块状态",
                        "Change failed. Check module status.",
                    )
                    .into(),
                    self.tick,
                ));
            }
            return None;
        }
        if kind == "navigate" {
            if self.prompt.is_some() {
                self.reset_focus();
            }
            let raw = snapshot["page"].as_str()?;
            let section = snapshot["section"].as_str().unwrap_or("");
            let unsupported = |ui: &mut Self| {
                ui.error = Some((
                    ui.t(
                        "此版本不支持这个页面。",
                        "This page is unavailable in this edition.",
                    )
                    .into(),
                    ui.tick,
                ));
                Some(raw.to_owned())
            };
            let Some(name) = page_id(raw) else {
                return unsupported(self);
            };
            let (name, section) = match (name, section) {
                ("dynamicIsland", "todo") => ("todayTodo", "board"),
                ("dock", "controlCenter" | "control-center") => ("controlCenter", ""),
                value => value,
            };
            let tab = match (name, section) {
                ("applicationSettings", "autostart" | "general" | "") => "general",
                ("applicationSettings", "background") => "background",
                ("applicationSettings", "performance") => "performance",
                ("dynamicIsland", "time") => "time",
                ("dynamicIsland", "home" | "settings" | "appearance")
                | ("dock", "layout" | "dock") => "",
                ("dynamicIsland", "expanded") => "expanded",
                ("dock" | "dynamicIsland", "details") => "details",
                ("todayTodo", "board") => "board",
                ("weather", "cities") => "cities",
                ("link", "devices") => "devices",
                ("clipboard", "history") => "history",
                ("clipboard", "appearance") => "appearance",
                ("dynamicIsland", "tools") => "tools",
                ("dock", "behavior" | "settings") => "behavior",
                ("dock", "effects") => "effects",
                ("dock", "launchpad") => "launchpad",
                ("dynamicIsland", section) if expanded::section(section).is_some() => "expanded",
                ("dynamicIsland", "lyrics") => "lyrics",
                ("dynamicIsland", "notifications") => "notifications",
                ("radial", "shortcut") => "shortcut",
                ("music", "desktop") | (_, "") => "",
                _ => return unsupported(self),
            };
            if self.scale_draft().is_some() {
                self.pressed = None;
                self.draft = None;
            }
            if name == "radial" && tab == "shortcut" {
                self.open("radial", "");
                self.begin_recording();
            } else {
                self.open(name, tab);
                if let Some(style) = expanded::section(section) {
                    self.point.style = style;
                    self.hits.clear();
                }
            }
            return None;
        }
        if kind == "window" {
            self.is_maximized = snapshot["fullscreen"] == true;
            return None;
        }
        if kind == "visibility" {
            self.hidden = snapshot["visible"] == false;
            if self.hidden {
                self.reset_focus();
                self.clear_board();
                self.clear_details();
            }
            return None;
        }
        let name = scope(kind)?;
        let last = self.state(name);
        if let (Some(prev), Some(next)) = (last["revision"].as_u64(), snapshot["revision"].as_u64())
        {
            if next < prev {
                return None;
            }
        }
        let failed = (name == glass::SCOPE && snapshot["saved"] == false)
            || snapshot["error"].as_str().is_some_and(|s| !s.is_empty())
            || snapshot["loadStatus"] == "failed";
        let pending = self.pending.contains_key(name);
        let wait = !failed
            && (snapshot["applying"] == true
                || snapshot["result"] == "snapshot"
                || (name == "taskbar"
                    && last["revision"].is_number()
                    && last["revision"] == snapshot["revision"]));
        let mut data = match kind {
            "settings" | "calendar-settings" => {
                let mut m = snapshot[name].as_object()?.clone();
                for key in [
                    "instance",
                    "instances",
                    "error",
                    "loadStatus",
                    "materialStatus",
                ] {
                    if let Some(value) = snapshot.get(key) {
                        m.insert(key.to_owned(), value.clone());
                    }
                }
                Value::Object(m)
            }
            "island-notifications-state" | "island-tools-state" => {
                let mut settings = snapshot["preferences"].as_object()?.clone();
                if name == "island-tools" {
                    settings.retain(|key, _| {
                        matches!(
                            key.as_str(),
                            "clipboardEnabled" | "clipboardLimit" | "stashEnabled"
                        )
                    });
                } else {
                    let r = &snapshot["runtime"];
                    for key in ["qq", "ai", "wechat", "weather", "care"] {
                        if let Some(status) = r[key].as_str().filter(|s| {
                            matches!(
                                *s,
                                "connected"
                                    | "listening"
                                    | "attention"
                                    | "disabled"
                                    | "starting"
                                    | "requesting"
                                    | "waiting"
                                    | "access-required"
                                    | "package-required"
                                    | "denied"
                                    | "island-off"
                            )
                        }) {
                            settings.insert(key.into(), json!(status));
                        }
                    }
                    for key in ["summaryAvailable", "codexReady"] {
                        if let Some(flag) = r[key].as_bool() {
                            settings.insert(key.into(), json!(flag));
                        }
                    }
                    settings.insert(
                        "islandEnabled".into(),
                        json!(snapshot["runtime"]["islandEnabled"] == true),
                    );
                }
                for key in ["revision", "error", "saved", "result"] {
                    if let Some(v) = snapshot.get(key) {
                        settings.insert(key.into(), v.clone());
                    }
                }
                Value::Object(settings)
            }
            "link-state" => {
                // A settings card needs neither the local path nor paired devices.
                let mut settings = serde_json::Map::new();
                for key in [
                    "enabled",
                    "codex",
                    "pasteLimit",
                    "pasteCount",
                    "pasteHistory",
                    "receivePending",
                    "error",
                    "revision",
                    "busy",
                    "applying",
                ] {
                    if let Some(v) = snapshot.get(key) {
                        settings.insert(key.into(), v.clone());
                    }
                }
                if paste::valid(&snapshot["pasteAppearance"]) {
                    settings.insert(
                        "pasteAppearance".into(),
                        snapshot["pasteAppearance"].clone(),
                    );
                }
                let path = snapshot["receiveFolder"].as_str();
                settings.insert("folderSupported".into(), json!(path.is_some()));
                settings.insert(
                    "folderAvailable".into(),
                    json!(path.is_some_and(|p| !p.is_empty())),
                );
                Value::Object(settings)
            }
            _ => snapshot.clone(),
        };
        if !data.is_object() {
            return None;
        }
        if name == "controlCenter" && data.get("trayPanel").is_none() {
            data["trayPanel"] = json!("follow");
        }
        if name == "applicationSettings" {
            if let Some(settings) = data["performanceSettings"].as_object().cloned() {
                for (k, v) in settings {
                    data[k] = v;
                }
            }
        }
        if name == "dynamicIsland" {
            if let Some(defaults) = self.island["defaults"].as_object() {
                for (k, v) in defaults {
                    if data.get(k).is_none() {
                        data[k] = v.clone();
                    }
                }
            }
        }
        if pending && !wait {
            self.pending.remove(name);
            if failed {
                let message = self.t(
                    "设置未生效，请检查模块状态",
                    "Change failed. Check module status.",
                );
                self.error = Some((message.into(), self.tick));
            }
        }
        // A confirmation is valid only for the exact collection or media list shown.
        // Also invalidate stale hit targets between a new snapshot and the next paint.
        self.transfer_snapshot(name, snapshot, &data);
        let previous = self.state(name);
        let changed = match name {
            "applicationSettings" if matches!(self.point.tab, "performance" | "appRules") => {
                previous["gamePrograms"] != data["gamePrograms"]
                    || previous["gameBehaviors"] != data["gameBehaviors"]
                    || previous["performanceSettings"] != data["performanceSettings"]
            }
            "organizer" => ["selectedCollectionId", "collections", "title", "enabled"]
                .iter()
                .any(|k| previous[*k] != data[*k]),
            "moments" => {
                previous["items"] != data["items"] || previous["instance"] != data["instance"]
            }
            "pomodoro" => previous["instance"] != data["instance"],
            "weather" => {
                previous["instance"] != data["instance"] || previous["city"] != data["city"]
            }
            "dynamicIsland" if self.point.tab == "expanded" => {
                previous["expandedLayout"] != data["expandedLayout"]
            }
            _ => false,
        };
        if let Some(Prompt::Number(n)) = self.prompt
            && (n.scope == name || self.point.page == name)
            && (previous[n.key] != data[n.key]
                || previous["instance"] != data["instance"]
                || previous["material"] != data["material"]
                || previous["components"] != data["components"])
        {
            self.reset_focus();
        }
        let previous = self.state(name);
        if let Some(Prompt::Edit(scope, key)) = self.prompt
            && scope == name
            && (previous[key] != data[key]
                || previous["instance"] != data["instance"]
                || previous["preset"] != data["preset"])
        {
            self.reset_focus();
        }
        let previous = self.state(name);
        if self.point.glass.is_some()
            && ((self.point.page == name
                && (previous["instance"] != data["instance"]
                    || previous["material"] != data["material"]))
                || (name == glass::SCOPE
                    && previous["components"][self.point.page]
                        != data["components"][self.point.page]))
        {
            self.pressed = None;
            self.draft = None;
            self.hits.clear();
            if matches!(
                self.prompt,
                Some(Prompt::Confirm(transfer::Confirm::Group(_)))
            ) {
                self.reset_focus();
            }
        }
        if changed && self.point.page == name {
            self.pressed = None;
            self.hits.clear();
            if matches!(
                self.prompt,
                Some(
                    Prompt::RemoveCollection
                        | Prompt::Rename
                        | Prompt::RemoveMedia(_)
                        | Prompt::ResetTimer
                )
            ) {
                self.reset_focus();
            }
        }
        self.states.insert(name.to_owned(), data);
        // Any new folder snapshot invalidates the restart consent. Do not retain
        // the full folder path just to compare it after a modal was opened.
        if self.prompt.is_some_and(|p| {
            !self.prompt_allowed(p) || (p == Prompt::RestartLink && name == "link")
        }) {
            self.reset_focus();
        }
        None
    }

    fn wire(&self, scope: Id, key: Id, value: Value) -> Option<Value> {
        let action = match (scope, key) {
            ("dock", "summonShortcut") if value.is_null() => json!("v1|dock|summonShortcut|0"),
            (glass::SCOPE, _) => return self.glass_wire(key, value),
            ("applicationSettings", "resources") => json!("v1|performance|resource-snapshot"),
            ("homeBackdrop", "snapshot") => scoped(scope, "snapshot", Value::Null),
            ("homeBackdrop", _) => {
                let prev = self.state(scope);
                let opacity = if key == "transparency" {
                    value.as_i64()?
                } else if key == "reset" {
                    100
                } else {
                    prev["transparency"].as_i64()?
                };
                let material = match key {
                    "material" => value.as_str()?,
                    "reset" => "liquid-glass",
                    _ => prev["material"].as_str().unwrap_or("liquid-glass"),
                };
                let mut out = scoped(scope, "set", json!(opacity.clamp(0, 100)));
                out["material"] = json!(material);
                out
            }
            ("applicationSettings", field) if render_rules::is_key(field) => {
                self.render_command(field, value)?
            }
            (
                "applicationSettings",
                "chooseDataDirectory"
                | "language"
                | "uiTheme"
                | "autostart"
                | "interfaceScale"
                | "previewInterfaceScale",
            ) => scoped("app-settings", key, value),
            ("applicationSettings", _) => return None,
            ("lyricOverlay" | "island-notifications" | "island-tools", _) => {
                if value.is_null() {
                    scoped(scope, key, value)
                } else {
                    let mut out = scoped(scope, "set", value);
                    out["key"] = json!(key);
                    out
                }
            }
            ("systemGlass", "reset" | "zen") => scoped(scope, key, Value::Null),
            ("systemGlass", _) => {
                let mut out = scoped(scope, "set", value);
                out["key"] = json!(key);
                out
            }
            ("controlCenter", "material") => scoped(scope, value.as_str()?, Value::Null),
            ("controlCenter", "trayPanel") => {
                let action = match value.as_str()? {
                    "follow" => "tray-follow",
                    "system" => "tray-system",
                    _ => return None,
                };
                scoped(scope, action, Value::Null)
            }
            (paste::SCOPE, _) => scoped("link", "pasteAppearance", self.paste_wire(key, value)?),
            ("clipboard", "enabled") => scoped("link", "pasteHistory", value),
            ("link" | "mifi" | "middleClose" | "bongoCat", "enabled") => {
                local_toggle(scope, &value)?
            }
            ("mifi", "showButton") => scoped(
                scope,
                if value.as_bool()? {
                    "showButton"
                } else {
                    "hideButton"
                },
                Value::Null,
            ),
            (
                "link",
                "scanProgress"
                | "stopProgress"
                | "watchProgress"
                | "clearPasteHistory"
                | "refresh"
                | "openApk"
                | "chooseReceiveFolder"
                | "openReceiveFolder"
                | "restartLink"
                | "codex"
                | "pasteLimit",
            )
            | ("mifi", _) => scoped(scope, key, value),
            ("link" | "clipboard", _) => return None,
            ("music", "enabled") => scoped("music-desktop", "setEnabled", value),
            ("music", "material") => scoped("music-desktop", "setMaterial", value),
            ("music", _) => return None,
            (
                "organizer",
                "show" | "select" | "hide" | "create" | "remove" | "detach" | "rename",
            ) => {
                return self.collection_command(key, value);
            }
            _ => {
                let command = match (scope, key) {
                    ("taskbar", "transparentTaskbar") => "transparent",
                    ("taskbar", "autoHideTaskbar") => "autoHide",
                    ("icons", "enableAutoHide") => "autoHide",
                    ("icons", "autoHideDelay") => "delay",
                    ("icons", "showIconsOnAnyInput") => "restoreOnInput",
                    ("spectrum", "scale") => "size",
                    _ => key,
                };
                let mut out = format!("v1|{scope}|{command}");
                if !value.is_null() {
                    let s = if let Some(s) = value.as_str() {
                        s.to_owned()
                    } else if value.is_boolean() || value.is_number() {
                        value.to_string()
                    } else {
                        return None;
                    };
                    if s.is_empty() || s.contains('|') || s.chars().any(char::is_control) {
                        return None;
                    }
                    out.push('|');
                    out.push_str(&s);
                }
                Value::String(out)
            }
        };
        Some(action)
    }
    pub(super) fn available(&self, scope: Id, key: Id) -> bool {
        if self.busy(scope) {
            return false;
        }
        let data = self.state(scope);
        match (scope, key) {
            (glass::SCOPE, "resetCorner" | "resetGroup") => {
                self.group_changes(key == "resetCorner").is_some()
            }
            (board::SCOPE, "detail" | "list") => true,
            (board::SCOPE, _) => self.board_writable(),
            ("applicationSettings", "resources") => !self.pending.contains_key("resources"),
            ("applicationSettings", field) if render_rules::is_key(field) => {
                self.render_allowed(field)
            }
            ("organizer", "create") => self.collection_allowed(Prompt::Create),
            ("dock", "summonShortcut" | "record") => self.shortcut_available(),
            ("moments", "add") => data["items"].as_array().is_none_or(|v| v.len() < 60),
            ("pomodoro", "restart" | "toggle" | "skip") => data["running"] == true,
            ("island-notifications", key @ ("authorize" | "open-system-settings")) => {
                self.access_action() == Some(key)
            }
            ("island-notifications", "offWorkStyle") => data["offWorkEnabled"] == true,
            ("island-notifications", "wechatSummaries") => {
                data[key] == true
                    || (data[key] == false
                        && data["messagesWeChat"] == true
                        && data["messagePreview"] == true
                        && data["islandEnabled"] == true
                        && self.enabled("dynamicIsland") == Some(true)
                        && !self.busy("dynamicIsland")
                        && data["error"] != "load")
            }
            (paste::SCOPE, _) => {
                self.point.page == "clipboard"
                    && self.point.tab == "appearance"
                    && self.state("link")["error"] != "offline"
                    && paste::valid(data)
            }
            ("link", "scanProgress" | "stopProgress" | "watchProgress") => {
                self.progress_allowed(key)
            }
            ("link", "clearPasteHistory") => {
                self.point.page == "clipboard"
                    && self.point.tab.is_empty()
                    && data["error"] != "offline"
                    && data["pasteCount"]
                        .as_u64()
                        .is_some_and(|c| c > 0 && c <= 50)
            }
            ("link", "codex") => data["enabled"] == true && data["error"] != "offline",
            ("link", "restartLink") => {
                data["enabled"] == true
                    && data["error"] != "offline"
                    && data["receivePending"] == true
                    && data["folderSupported"] == true
            }
            ("link", "chooseReceiveFolder") => {
                data["folderSupported"] == true && data["error"] != "offline"
            }
            ("link", "openReceiveFolder") => {
                data["folderAvailable"] == true && data["error"] != "offline"
            }
            ("link", _) | ("clipboard", _) => self.state("link")["error"] != "offline",
            ("music", _) => matches!(key, "enabled" | "material"),
            ("island-tools", "clipboardLimit") => data["clipboardEnabled"] == true,
            ("lyricOverlay", "online") => data["online"].is_boolean(),
            _ => true,
        }
    }
    fn prompt_allowed(&self, question: Prompt) -> bool {
        match question {
            Prompt::Confirm(op) => self.confirm_allowed(op),
            Prompt::WeChat => {
                self.state("island-notifications")["wechatSummaries"] == false
                    && self.available("island-notifications", "wechatSummaries")
            }
            Prompt::StopLink => {
                self.enabled("link") == Some(true) && self.available("link", "enabled")
            }
            Prompt::RestartLink => self.available("link", "restartLink"),
            Prompt::Number(n) => self.number_allowed(n),
            Prompt::Edit(scope, key) => self.edit_allowed(scope, key),
            Prompt::Step(index) => self.step_allowed(index),
            Prompt::DropStep(i) => self.step_allowed(Some(i)),
            Prompt::DropTodo => self.board_writable() && self.task.is_some(),
            Prompt::Record => self.shortcut_available(),
            Prompt::ResetTimer => {
                self.point.page == "pomodoro" && self.available("pomodoro", "restart")
            }
            _ => self.collection_allowed(question),
        }
    }
    pub(super) fn answer(&mut self, yes: bool) -> Option<Action> {
        let prompt = self.prompt?;
        if yes && self.editing_name() && !self.edit_valid() {
            return None;
        }
        let name = std::mem::take(&mut self.name);
        let shortcut = self.shortcut;
        let selected = self.state("organizer")["selectedCollectionId"].clone();
        self.reset_focus();
        if !yes || !self.prompt_allowed(prompt) {
            return None;
        }
        match prompt {
            Prompt::Confirm(op) => self.confirm_action(op),
            Prompt::WeChat => self.send("island-notifications", "wechatSummaries", json!(true)),
            Prompt::StopLink => self.send("link", "enabled", json!(false)),
            Prompt::RestartLink => self.send("link", "restartLink", Value::Null),
            Prompt::Step(i) => self.step_patch(i, Some(&name.text())),
            Prompt::DropStep(i) => self.step_patch(Some(i), None),
            Prompt::Edit(board::SCOPE, "notes") => {
                self.save_edit(board::SCOPE, "notes", &name.raw())
            }
            Prompt::Number(n) => self.dispatch(n.scope, n.key, json!(n.parse(&name.text())?)),
            Prompt::Edit(scope, key) => self.save_edit(scope, key, &name.text()),
            Prompt::DropTodo => self.board_action("delete", Value::Null),
            Prompt::Create => self.send("organizer", "create", json!(name.text())),
            Prompt::Rename => self.send("organizer", "rename", json!(name.text())),
            Prompt::RemoveCollection => self.send("organizer", "remove", selected),
            Prompt::RemoveMedia(Some(i)) => self.send("moments", "remove", json!(i + 1)),
            Prompt::RemoveMedia(None) => self.send("moments", "clear", Value::Null),
            Prompt::ResetTimer => self.send("pomodoro", "restart", Value::Null),
            Prompt::Record => {
                let code = shortcut.filter(|code| self.valid_shortcut(*code))?;
                if self.point.page == "dock" {
                    self.send("dock", "summonShortcut", json!(code))
                } else {
                    self.send("radial", "shortcut", json!(code))
                }
            }
        }
    }
    pub(super) fn dispatch(&mut self, scope: Id, key: Id, value: Value) -> Option<Action> {
        if self.prompt.is_some() || !self.available(scope, key) {
            return None;
        }
        if scope == board::SCOPE {
            if key == "delete" {
                return None;
            } // Delete only after the confirmation dialog.
            return self.board_action(key, value);
        }
        use transfer::Confirm;
        let prompt = match (scope, key) {
            ("link", "codex") if value == true => Prompt::Confirm(Confirm::Codex),
            ("link", "watchProgress") => {
                Prompt::Confirm(Confirm::Watch(usize::try_from(value.as_u64()?).ok()?))
            }
            ("link", "scanProgress") => Prompt::Confirm(Confirm::Scan),
            ("link", "copyAddress") => {
                Prompt::Confirm(Confirm::Address(usize::try_from(value.as_u64()?).ok()?))
            }
            ("link", "clearPasteHistory") => Prompt::Confirm(Confirm::Clear),
            ("clipboard", "enabled") if value == false => Prompt::Confirm(Confirm::Disable),
            ("link", "pasteLimit") | ("island-tools", "clipboardLimit")
                if value.as_u64()? < self.state(scope)[key].as_u64()? =>
            {
                Prompt::Confirm(Confirm::Limit(scope, key, value.as_u64()?))
            }
            (paste::SCOPE, "reset") => Prompt::Confirm(Confirm::Appearance),
            ("island-tools", "copy" | "remove") => {
                Prompt::Confirm(Confirm::Clip(key, usize::try_from(value.as_u64()?).ok()?))
            }
            (glass::SCOPE, "resetGroup" | "resetCorner") => {
                Prompt::Confirm(Confirm::Group(key == "resetCorner"))
            }
            ("island-notifications", "wechatSummaries") if value == true => Prompt::WeChat,
            ("link", "enabled") if value == false => Prompt::StopLink,
            ("link", "restartLink") => Prompt::RestartLink,
            ("organizer", "enabled")
                if value == true
                    && self.state("organizer")["collections"]
                        .as_array()
                        .is_some_and(Vec::is_empty) =>
            {
                Prompt::Create
            }
            ("organizer", "create") => Prompt::Create,
            ("organizer", "rename" | "remove")
                if self.state(scope)["selectedCollectionId"] != value =>
            {
                return None;
            }
            ("organizer", "rename") => Prompt::Rename,
            ("organizer", "remove") => Prompt::RemoveCollection,
            ("moments", "remove") => {
                Prompt::RemoveMedia(Some(usize::try_from(value.as_u64()?).ok()?))
            }
            ("moments", "clear") => Prompt::RemoveMedia(None),
            ("pomodoro", "restart") => Prompt::ResetTimer,
            ("radial" | "dock", "record") => Prompt::Record,
            _ => return self.send(scope, key, value),
        };
        if self.prompt_allowed(prompt) {
            self.reset_focus();
            self.prompt = Some(prompt);
            self.focus = "dialog/cancel".into();
            if self.editing_name() {
                self.focus = "dialog/name".into();
                if prompt == Prompt::Rename {
                    self.name =
                        collections::Name::selected(self.state("organizer")["title"].as_str()?, 80);
                }
            }
        }
        None
    }
    pub(super) fn send(&mut self, scope: Id, key: Id, value: Value) -> Option<Action> {
        let action = self.wire(scope, key, value)?;
        let name = match (scope, key) {
            ("applicationSettings", "resources") => "resources",
            ("clipboard" | paste::SCOPE, _) => "link",
            _ => scope,
        };
        if scope == paste::SCOPE
            || !matches!(
                (scope, key),
                ("mifi", "open" | "sms" | "monitor" | "advanced" | "traffic")
                    | ("link", "openApk" | "openReceiveFolder")
                    | ("lyricOverlay", "openFolder" | "preview")
                    | ("island-notifications", "open-system-settings" | "authorize")
                    | (
                        _,
                        "instance"
                            | "color"
                            | "accent"
                            | "textColor"
                            | "panelColor"
                            | "highlightColor"
                            | "position"
                            | "edit"
                    )
                    | ("moments", "add")
                    | ("pomodoro", "restart" | "toggle" | "skip")
                    | ("dynamicIsland", "expand" | "collapse")
                    | ("weather", "location-settings" | "refresh")
            )
        {
            self.pending.insert(name.to_owned(), self.tick);
        }
        Some(Action::Post(action))
    }
}

#[cfg(test)]
pub(crate) fn fixture(ui: &mut Ui) {
    ui.set_time(17, 33, 30);
    for (id, flag) in [
        ("dock", true),
        ("dynamicIsland", true),
        ("taskbar", true),
        ("system-glass", true),
        ("icons", true),
        ("middleClose", true),
        ("mifi", false),
        ("organizer", false),
        ("bongoCat", false),
        ("link", false),
    ] {
        ui.apply_snapshot(&json!({"version":1,"type":format!("{id}-state"),"enabled":flag,"pasteHistory":false,"running":flag,
            "transparentTaskbar":true,"autoHideTaskbar":true,"effectStatus":"applied","hideBehavior":"auto-hide",
            "iconScale":88,"iconSpacing":12,"material":"liquid-glass","animation":true,
            "compactFace":2,"compactTimeFont":5,"compactTimeEnabled":true,"edge":"bottom","positionMode":"center",
            "revision":4,"showRunning":true,"runningPreview":true,"animationDuration":350,"reflection":false,
            "expandedLayout":8, "showButton":true,
            "hoverDelayMs":300,"size":"standard","shape":"capsule","animationSpeed":"normal","bounce":"normal"}));
    }
    let mut dock = ui.state("dock").clone();
    let fields = json!({"summonEnabled":true,"summonMode":"shortcut","summonShortcutCode":2093,
        "launchpadEnabled":true,"launchpadScale":98,"launchpadIconScale":85,"showStartMenu":true,
        "systemTray":true,"showNotificationArea":true,"screen":1,"screenCount":2,"screenNames":["Studio","Workspace"],
        "animateLaunch":true,"animateRestore":true,"animateClose":true,"reflectionRatio":54,"reflectionTransparency":52,"positionOffset":15,"bottomOffset":5});
    dock.as_object_mut()
        .unwrap()
        .extend(fields.as_object().unwrap().clone());
    ui.apply_snapshot(&dock);
    ui.apply_snapshot(&json!({"version":1,"type":"home-backdrop-state","transparency":100,"material":"liquid-glass"}));
    ui.apply_snapshot(&json!({"version":1,"type":"app-settings-state","language":"zh-CN","uiTheme":"dark-violet","autostart":true,"interfaceScale":75,"dataDirectory":"D:\\Codex\\Fixture",
        "gamePrograms":[],"gameBehaviors":[],
        "performanceSettings":{"focusBehavior":"ignore","maximizedBehavior":"monitor","fullscreenBehavior":"monitor","audioBehavior":"ignore","displayOffBehavior":"pause","batteryBehavior":"ignore"}}));
}

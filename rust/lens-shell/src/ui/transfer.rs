//! Only the explicitly opened panel may retain device names or clip labels.
//! Host actions use opaque identifiers from that exact snapshot, never labels.
use super::{canvas::*, *};
use std::collections::HashSet;

const TOOLS: Id = "island-tools";
const LINK: Id = "link";

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Confirm {
    Clip(Id, usize),
    Address(usize),
    Watch(usize),
    Scan,
    Codex,
    Limit(Id, Id, u64),
    Clear,
    Disable,
    Appearance,
    Group(bool),
}

fn printable(c: char) -> bool {
    !c.is_control() && !matches!(c,'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
}
fn name(value: &Value, limit: usize) -> Option<&str> {
    value.as_str().filter(|s| {
        !s.trim().is_empty() && s.encode_utf16().count() <= limit && s.chars().all(printable)
    })
}
fn private_ip(input: &str) -> Option<std::net::Ipv4Addr> {
    let ip: std::net::Ipv4Addr = input.parse().ok()?;
    (ip.is_private() || matches!(ip.octets(), [100, 64..=127, _, _])).then_some(ip)
}
fn addresses(data: &Value) -> Option<Value> {
    let port = data["port"].as_u64().filter(|n| (1..=65535).contains(n))?;
    let mut rows = Vec::new();
    for row in data["addresses"].as_array().filter(|v| v.len() <= 128)? {
        let ip = private_ip(row["ip"].as_str()?)?;
        let label = row["name"]
            .as_str()
            .filter(|v| v.encode_utf16().count() <= 512 && v.chars().all(printable))?;
        rows.push(json!({"ip":ip.to_string(),"name":label}));
    }
    Some(json!({"port":port, "rows":rows}))
}
fn devices(data: &Value) -> Option<Value> {
    let channel = data["channel"]
        .as_str()
        .filter(|s| matches!(*s, "off" | "starting" | "ready" | "unavailable"))?;
    let status = data["progressStatus"].as_str().filter(|s| {
        matches!(
            *s,
            "" | "scanning" | "watching" | "done" | "lost" | "unsupported"
        )
    })?;
    let mut phones = vec![];
    for phone in data["phones"].as_array().filter(|v| v.len() <= 2)? {
        phones.push(json!({"name":name(&phone["name"],512)?,"online":phone["online"].as_bool()? && channel=="ready"}));
    }
    let mut seen = HashSet::new();
    let mut progress = vec![];
    for row in data["progress"].as_array().filter(|v| v.len() <= 16)? {
        let id = row["id"].as_str()?;
        if id.len() != 16
            || !id
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || !seen.insert(id)
        {
            return None;
        }
        let percent = row["percent"].as_u64().filter(|n| *n <= 100)?;
        progress.push(json!({"name":name(&row["name"],80)?,"id":id,"percent":percent}));
    }
    let watching = data["watching"].as_str()?;
    if (status == "watching" && !seen.contains(watching))
        || (status != "watching" && !watching.is_empty())
    {
        return None;
    }
    Some(
        json!({"channel":channel,"status":status,"phones":phones,"progress":progress,"watching":watching,"network":addresses(data)}),
    )
}
fn history(data: &Value) -> Option<Value> {
    let revision = data["revision"].as_u64()?;
    let mut items = vec![];
    let mut seen = HashSet::new();
    for row in data["items"].as_array().filter(|v| v.len() <= 1000)? {
        let id = row["id"].as_str()?;
        if id.starts_with('0')
            || !id.bytes().all(|b| b.is_ascii_digit())
            || id.parse::<u64>().is_err()
            || !seen.insert(id)
        {
            return None;
        }
        let kind = row["kind"]
            .as_str()
            .filter(|s| matches!(*s, "text" | "files" | "image"))?;
        // Keep one short single-line label. Never retain full file paths, image data
        // or the additional raw clipboard text field.
        let mut chars = row["label"].as_str()?.chars();
        let mut label: String = chars
            .by_ref()
            .take(72)
            .map(|c| if printable(c) { c } else { ' ' })
            .collect();
        if chars.next().is_some() {
            label.push('…');
        }
        items.push(json!({"id":id,"kind":kind,"label":label}));
    }
    Some(json!({"revision":revision,"items":items}))
}
impl Ui {
    pub(super) fn quick_count(&mut self, count: u64) {
        let Some(link) = self.states.get_mut(LINK) else {
            return;
        };
        let Some(limit @ 1..=50) = link["pasteLimit"].as_u64() else {
            return;
        };
        if count > limit || (count != 0 && link["pasteHistory"] != true) {
            return;
        }
        link["pasteCount"] = json!(count);
        // A full list can receive a different clip without changing its count.
        // Never reuse consent for the previous list. Leave unrelated dialogs
        // and an in-progress appearance slider untouched.
        if matches!(
            self.prompt,
            Some(Prompt::Confirm(
                Confirm::Clear | Confirm::Disable | Confirm::Limit(LINK, "pasteLimit", _)
            ))
        ) {
            self.reset_focus();
        }
    }
    fn panel_active(&self, scope: Id) -> bool {
        !self.hidden
            && matches!(
                (scope, self.point.page, self.point.tab),
                (TOOLS, "clipboard", "history") | (LINK, LINK, "devices")
            )
    }
    pub(super) fn transfer_snapshot(&mut self, scope: Id, data: &Value, next: &Value) {
        if !matches!(scope, LINK | TOOLS) {
            return;
        }
        let old = self.state(scope);
        let settings_changed = if scope == LINK {
            [
                "pasteHistory",
                "pasteLimit",
                "pasteCount",
                "pasteAppearance",
                "enabled",
                "codex",
                "error",
            ]
            .iter()
            .any(|k| old[*k] != next[*k])
        } else {
            old["revision"] != next["revision"]
                || old["clipboardEnabled"] != next["clipboardEnabled"]
                || old["clipboardLimit"] != next["clipboardLimit"]
        };
        let mut content_changed = false;
        if self.panel_active(scope) {
            let updated = match scope {
                LINK if next["enabled"] == true && next["error"] != "offline" => devices(data),
                TOOLS if next["clipboardEnabled"] == true => history(data),
                _ => None,
            }
            .unwrap_or(Value::Null);
            if updated != self.details {
                self.clear_details();
                self.details = updated;
                content_changed = true;
            }
        }
        if content_changed
            || settings_changed && matches!(self.point.page, "clipboard" | LINK | "dynamicIsland")
        {
            self.pressed = None;
            self.draft = None;
            self.hits.clear();
        }
        if let Some(Prompt::Confirm(op)) = self.prompt {
            let invalidate = match op {
                Confirm::Clip(..) => scope == TOOLS && (content_changed || settings_changed),
                Confirm::Address(_) | Confirm::Scan | Confirm::Watch(_) | Confirm::Codex => {
                    scope == LINK && (content_changed || settings_changed)
                }
                Confirm::Limit(s, ..) => scope == s,
                // Quick paste exposes a count, not stable item IDs. A new snapshot
                // can represent different clips even when the counter is unchanged.
                Confirm::Clear | Confirm::Disable => scope == LINK,
                Confirm::Appearance => scope == LINK && settings_changed,
                Confirm::Group(_) => false,
            };
            if invalidate {
                self.reset_focus();
            }
        }
    }
    pub(super) fn progress_allowed(&self, key: Id) -> bool {
        if !self.panel_active(LINK)
            || self.details.is_null()
            || self.state(LINK)["enabled"] != true
            || self.busy(LINK)
        {
            return false;
        }
        let active = matches!(
            self.details["status"].as_str(),
            Some("scanning" | "watching")
        );
        if key == "stopProgress" {
            active
        } else {
            !active && self.details["channel"] == "ready"
        }
    }
    pub(super) fn confirm_allowed(&self, op: Confirm) -> bool {
        match op {
            Confirm::Watch(i) => {
                self.progress_allowed("watchProgress")
                    && self.details["progress"][i]["percent"]
                        .as_u64()
                        .is_some_and(|n| n < 100)
            }
            Confirm::Address(i) => {
                self.panel_active(LINK)
                    && !self.busy(LINK)
                    && self.enabled(LINK) == Some(true)
                    && self.details["network"]["rows"][i]["ip"]
                        .as_str()
                        .and_then(private_ip)
                        .is_some()
            }
            Confirm::Scan => self.progress_allowed("scanProgress"),
            Confirm::Codex => self.available(LINK, "codex") && self.state(LINK)["codex"] == false,
            Confirm::Clip(key, i) => {
                self.panel_active(TOOLS)
                    && !self.busy(TOOLS)
                    && self.state(TOOLS)["clipboardEnabled"] == true
                    && matches!(key, "copy" | "remove")
                    && self.details["items"][i]["id"].is_string()
            }
            Confirm::Clear => self.available(LINK, "clearPasteHistory"),
            Confirm::Disable => {
                self.available("clipboard", "enabled") && self.enabled("clipboard") == Some(true)
            }
            Confirm::Limit(scope, key, n) => {
                self.available(scope, key)
                    && n >= 1
                    && self.state(scope)[key].as_u64().is_some_and(|v| n < v)
            }
            Confirm::Appearance => self.available(paste::SCOPE, "reset"),
            Confirm::Group(corner) => self.group_changes(corner).is_some(),
        }
    }
    pub(super) fn confirm_label(&self, op: Confirm) -> Option<String> {
        match op {
            Confirm::Address(i) => Some(
                self.details["network"]["rows"][i]["ip"]
                    .as_str()?
                    .to_owned(),
            ),
            Confirm::Watch(i) => Some(self.details["progress"][i]["name"].as_str()?.to_owned()),
            Confirm::Clip(_, i) => Some(format!(
                "#{}   ·   {}",
                i + 1,
                self.details["items"][i]["label"].as_str()?
            )),
            Confirm::Limit(scope, key, n) => {
                Some(format!("{}   →   {n}", self.state(scope)[key].as_u64()?))
            }
            Confirm::Clear | Confirm::Disable => Some(format!(
                "{}   ·   {}",
                self.t("当前条数", "Current clips"),
                self.state(LINK)["pasteCount"].as_u64()?
            )),
            _ => None,
        }
    }
    pub(super) fn confirm_action(&mut self, op: Confirm) -> Option<Action> {
        match op {
            Confirm::Clip(key, i) => {
                let id = self.details["items"][i]["id"].as_str()?;
                self.pending.insert(TOOLS.into(), self.tick);
                Some(Action::Post(
                    json!({"version":1,"scope":TOOLS,"action":key,"id":id}),
                ))
            }
            Confirm::Watch(i) => self.send(
                LINK,
                "watchProgress",
                self.details["progress"][i]["id"].clone(),
            ),
            Confirm::Address(i) => Some(Action::CopyAddress(private_ip(
                self.details["network"]["rows"][i]["ip"].as_str()?,
            )?)),
            Confirm::Scan => self.send(LINK, "scanProgress", Value::Null),
            Confirm::Codex => self.send(LINK, "codex", json!(true)),
            Confirm::Clear => self.send(LINK, "clearPasteHistory", Value::Null),
            Confirm::Disable => self.send("clipboard", "enabled", json!(false)),
            Confirm::Limit(scope, key, n) => self.send(scope, key, json!(n)),
            Confirm::Appearance => self.send(paste::SCOPE, "reset", Value::Null),
            Confirm::Group(corner) => {
                let changes = self.group_changes(corner)?;
                self.pending.insert(glass::SCOPE.into(), self.tick);
                Some(Action::GlassGroup(changes))
            }
        }
    }
}
impl Scene<'_> {
    pub fn confirm_dialog(&self, op: Confirm) -> (Id, [Id; 3], Id) {
        let (title,line,confirm)=match op{
            Confirm::Clear=>(self.t("清空快捷粘贴记录？","Clear quick paste history?"),self.t("只清空 Lens 快捷粘贴列表，保留系统剪贴板和灵动岛历史。","Windows clipboard and Island history will be kept."),self.t("确认清空","Clear history")),
            Confirm::Disable=>(self.t("关闭快捷粘贴？","Disable quick paste?"),self.t("关闭时会清空当前的快捷粘贴记录。","This clears the current quick paste list."),self.t("关闭并清空","Disable and clear")),
            Confirm::Limit(scope,..)=>(if scope==TOOLS{self.t("缩小灵动岛历史上限？","Reduce Island history limit?")}else{self.t("缩小快捷粘贴上限？","Reduce quick paste limit?")},self.t("超过新上限的旧记录将被移除。","Older entries above the new limit will be discarded."),self.t("确认调整","Change limit")),
            Confirm::Watch(_)=>(self.t("监测这个进度条？","Watch this progress bar?"),self.t("完成时将向所有在线的已配对手机发送应用名称。","At completion, all online paired phones will receive the app name."),self.t("开始监测","Watch")),
            Confirm::Scan=>(self.t("查找进度条？","Find progress bars?"),self.t("通过 Windows 辅助功能读取可见应用的名称和进度。","Uses Windows accessibility to read visible app names and progress."),self.t("开始查找","Scan")),
            Confirm::Codex=>(self.t("开启 Codex 手机提醒？","Enable Codex alerts?"),self.t("新事件会发送至已配对手机，可能包含对话名称、问题或选项。","New events can include chat titles, questions or choices sent to paired phones."),self.t("开启提醒","Enable")),
            Confirm::Address(_)=>(self.t("复制电脑地址？","Copy PC address?"),self.t("系统剪贴板内容会被替换。已开启的同步服务可能转发此地址。","Clipboard sync services may share this address."),self.t("确认复制","Copy address")),
            Confirm::Clip("copy",_)=>(self.t("写入系统剪贴板？","Replace Windows clipboard?"),self.t("现有剪贴板内容会被替换。已开启的同步服务可能转发这条记录。","Clipboard sync services may share the copied item."),self.t("确认拷贝","Copy")),
            Confirm::Clip(..)=>(self.t("移除这条灵动岛历史？","Remove this Island history item?"),self.t("仅移除这条历史记录，原文件和系统剪贴板会保留。","Original files and Windows clipboard will be kept."),self.t("确认移除","Remove")),
            Confirm::Appearance=>(self.t("恢复浮窗外观？","Reset popup appearance?"),self.t("恢复位置、尺寸、材质和高亮色。保留粘贴历史。","Resets position, size, material and color. Keeps all clips."),self.t("恢复默认","Reset")),
            Confirm::Group(corner)=>(if corner{self.t("恢复默认圆角？","Reset corner radius?")}else{self.t("恢复当前材质分组？","Reset this material group?")},self.t("仅恢复当前分组，其他参数保持不变。","Only this group changes. Other settings will be kept."),self.t("恢复默认","Reset")),
        };
        (title, ["", line, ""], confirm)
    }
    pub fn devices(&mut self) {
        let data = &self.ui.details;
        self.action(
            LINK,
            "refresh",
            self.t("灵动岛投送", "Island transfers"),
            self.t("刷新", "Refresh"),
        );
        if self.ui.enabled(LINK) != Some(true) {
            self.note(
                self.t(
                    "请先在互联设置中启用互联。",
                    "Enable Link in Settings first.",
                ),
                DIM,
            );
            self.connection_guide();
            return;
        }
        let status = match data["channel"].as_str() {
            Some("ready") => self.t(
                "将文件拖到灵动岛，再选择在线手机投送。",
                "Drag files to Dynamic Island and select an online phone.",
            ),
            Some("starting") => self.t("正在连接投送服务…", "Connecting to transfer service…"),
            Some("unavailable") => self.t(
                "投送服务暂不可用，请稍后刷新。",
                "Transfer service unavailable. Refresh to retry.",
            ),
            _ => self.t("设备信息尚未就绪。", "Device information is not ready."),
        };
        self.note(status, DIM);
        if let Some(phones) = data["phones"].as_array() {
            if phones.is_empty() {
                self.note(self.t("暂无配对手机", "No paired phones"), DIM);
            }
            for phone in phones {
                let b = self.row(50., "");
                let online = phone["online"] == true;
                self.font(
                    rect(b.x + 16., b.y, b.w - 150., b.h),
                    phone["name"].as_str().unwrap_or(""),
                    15.,
                    TEXT,
                    true,
                    0,
                    "",
                );
                self.label(
                    rect(b.right() - 126., b.y, 110., b.h),
                    if online {
                        self.t("在线", "Online")
                    } else {
                        self.t("离线", "Offline")
                    },
                    14.,
                    if online { GOOD } else { DIM },
                    true,
                    2,
                );
            }
        }
        let watching = data["status"] == "watching";
        let active = watching || data["status"] == "scanning";
        self.action(
            LINK,
            if active {
                "stopProgress"
            } else {
                "scanProgress"
            },
            self.t("进度完成提醒", "Progress alerts"),
            if active {
                self.t("停止监测", "Stop")
            } else {
                self.t("扫描进度条", "Find progress")
            },
        );
        self.note(
            match data["status"].as_str() {
                Some("watching") => self.t(
                    "监测中，完成时通知所有在线的已配对手机。",
                    "Watching. All online paired phones will be notified.",
                ),
                Some("scanning") => self.t("正在查找进度条…", "Finding progress bars…"),
                Some("done") => self.t("已完成，可选择下一项。", "Completed. Pick another task."),
                Some("lost") => self.t(
                    "未找到原进度条，请重新扫描。",
                    "Progress bar lost. Scan again.",
                ),
                Some("unsupported") => {
                    self.t("未发现可读取的进度条。", "No accessible progress bars.")
                }
                _ => self.t(
                    "选择一项监测，完成时通知手机。",
                    "Choose a task to receive a completion alert on your phone.",
                ),
            },
            DIM,
        );
        if let Some(rows) = data["progress"].as_array() {
            for (i, row) in rows.iter().enumerate() {
                if watching && data["watching"] != row["id"] || data["status"] == "scanning" {
                    continue;
                }
                let percent = row["percent"].as_u64().unwrap_or(0);
                let b = self.row(62., "");
                self.font(
                    rect(b.x + 16., b.y + 4., b.w - 215., 36.),
                    row["name"].as_str().unwrap_or(""),
                    15.,
                    TEXT,
                    true,
                    0,
                    "",
                );
                self.label(
                    rect(b.right() - 205., b.y + 4., 60., 36.),
                    &format!("{percent}%"),
                    14.,
                    GOOD,
                    false,
                    2,
                );
                self.fill(rect(b.x + 16., b.y + 43., b.w - 160., 5.), 2., TILE);
                self.fill(
                    rect(
                        b.x + 16.,
                        b.y + 43.,
                        (b.w - 160.) * percent as f32 / 100.,
                        5.,
                    ),
                    2.,
                    GOOD,
                );
                self.button(
                    rect(b.right() - 129., b.mid() - 17., 113., 34.),
                    &format!("progress/{i}"),
                    if watching {
                        self.t("监测中", "Watching")
                    } else if percent == 100 {
                        self.t("已完成", "Done")
                    } else {
                        self.t("监测", "Watch")
                    },
                    Control::Set(LINK, "watchProgress", json!(i)),
                    watching,
                    self.ui.confirm_allowed(Confirm::Watch(i)),
                );
            }
        }
        self.connection_guide();
    }
    pub fn history(&mut self) {
        if let Some(preview) = &self.ui.clip {
            self.clip_details(preview);
            return;
        }
        let b = self.row(55., self.t("灵动岛历史", "Island history"));
        self.button(
            rect(b.right() - 128., b.mid() - 17., 110., 34.),
            "history/refresh",
            self.t("刷新", "Refresh"),
            Control::Open("clipboard", "history"),
            false,
            !self.ui.busy(TOOLS),
        );
        if self.ui.state(TOOLS)["clipboardEnabled"] != true {
            self.note(
                self.t(
                    "请先在灵动岛工具中开启剪贴板历史。",
                    "Enable clipboard history in Island tools first.",
                ),
                DIM,
            );
            return;
        }
        let Some(rows) = self.ui.details["items"].as_array() else {
            self.note(
                self.t(
                    "记录尚未就绪，请刷新。",
                    "History is not available. Refresh to retry.",
                ),
                DIM,
            );
            return;
        };
        if rows.is_empty() {
            self.note(self.t("暂无历史记录", "No history yet"), DIM);
        }
        let start = self.pages(rows.len(), 12);
        for (i, row) in rows.iter().enumerate().skip(start).take(12) {
            let b = self.row(65., "");
            let kind = match row["kind"].as_str() {
                Some("files") => self.t("文件", "Files"),
                Some("image") => self.t("图片", "Image"),
                _ => self.t("文本", "Text"),
            };
            self.font(
                rect(b.x + 16., b.y + 5., b.w - 290., 30.),
                row["label"].as_str().unwrap_or(""),
                15.,
                TEXT,
                true,
                0,
                "",
            );
            self.label(
                rect(b.x + 16., b.y + 34., b.w - 204., 24.),
                &format!("{}   ·   {kind}", i + 1),
                13.,
                DIM,
                false,
                0,
            );
            self.button(
                rect(b.right() - 262., b.mid() - 17., 78., 34.),
                &format!("clip/detail/{i}"),
                self.t("详情", "Details"),
                Control::PreviewClip(Some(i)),
                false,
                !self.ui.busy(TOOLS),
            );
            for (key, caption, x) in [
                ("copy", self.t("拷贝", "Copy"), 178.),
                ("remove", self.t("移除", "Remove"), 94.),
            ] {
                self.button(
                    rect(b.right() - x, b.mid() - 17., 78., 34.),
                    &format!("clip/{key}/{i}"),
                    caption,
                    Control::Set(TOOLS, key, json!(i)),
                    false,
                    self.ui.confirm_allowed(Confirm::Clip(key, i)),
                );
            }
        }
    }
}

const PREVIEW: Id = "clip-preview";
pub(super) struct Clip {
    index: usize,
    saved_offset: usize,
    lines: Vec<String>,
    image: Option<(u32, u32, std::sync::Arc<[u32]>)>,
}
impl Ui {
    pub(crate) fn awaiting_clip(&self) -> bool {
        self.clip.is_some() && self.panel_active(TOOLS) && self.pending.contains_key(PREVIEW)
    }
    pub(crate) fn address_result(&mut self, ok: bool) {
        self.error = Some((
            if ok {
                self.t("已复制电脑地址", "PC address copied")
            } else {
                self.t("复制失败，请重试", "Could not copy. Try again.")
            }
            .into(),
            self.tick,
        ));
    }
    pub(super) fn clear_details(&mut self) {
        self.details = Value::Null;
        self.clip = None;
        self.pending.remove(PREVIEW);
    }
    pub(super) fn preview_clip(&mut self, index: Option<usize>) -> Option<Action> {
        let Some(index) = index else {
            self.offset = self.clip.take()?.saved_offset;
            self.pending.remove(PREVIEW);
            self.reset_focus();
            self.filter();
            return None;
        };
        if !self.panel_active(TOOLS)
            || self.clip.is_some()
            || self.busy(TOOLS)
            || self.state(TOOLS)["clipboardEnabled"] != true
        {
            return None;
        }
        let id = self.details["items"][index]["id"]
            .as_str()?
            .parse::<u64>()
            .ok()?;
        let revision = self.details["revision"].as_u64()?;
        self.clip_request = self.clip_request.wrapping_add(1).max(1);
        self.clip = Some(Clip {
            index,
            saved_offset: self.offset,
            lines: vec![],
            image: None,
        });
        self.offset = 0;
        self.pending.insert(PREVIEW.into(), self.tick);
        self.reset_focus();
        self.filter();
        Some(Action::ClipPreview {
            id,
            revision,
            request: self.clip_request,
        })
    }
    pub(super) fn receive_clip(&mut self, data: &Value) {
        if !self.panel_active(TOOLS)
            || data["requestId"] != self.clip_request
            || !self.pending.contains_key(PREVIEW)
        {
            return;
        }
        let Some(clip) = self.clip.as_mut() else {
            return;
        };
        let row = &self.details["items"][clip.index];
        if data["id"] != row["id"] {
            return;
        }
        self.pending.remove(PREVIEW);
        if data["revision"] != self.details["revision"] || data["kind"] != row["kind"] {
            return;
        }
        let Some(text) = data["text"]
            .as_str()
            .filter(|t| t.encode_utf16().count() <= 65536)
        else {
            return;
        };
        for line in text.lines() {
            let mut row = String::new();
            let mut width = 0;
            for c in line.chars().map(|c| if printable(c) { c } else { ' ' }) {
                let span = if c.is_ascii() { 1 } else { 2 };
                if width + span > 50 {
                    clip.lines.push(std::mem::take(&mut row));
                    width = 0;
                }
                row.push(c);
                width += span;
            }
            clip.lines.push(row);
        }
        if data["kind"] == "image" {
            let dimension = |key: &str| data[key].as_u64().filter(|v| (1..=64).contains(v));
            if let (Some(w), Some(h), Some(words)) = (
                dimension("width"),
                dimension("height"),
                data["pixels"].as_array(),
            ) && words.len() == (w * h) as usize
                && let Some(pixels) = words
                    .iter()
                    .map(|v| u32::try_from(v.as_u64()?).ok())
                    .collect::<Option<Vec<_>>>()
            {
                clip.image = Some((w as u32, h as u32, pixels.into()));
            }
        }
    }
}

impl Scene<'_> {
    fn connection_guide(&mut self) {
        let network = &self.ui.details["network"];
        if let Some(port) = network["port"].as_u64() {
            self.section(&format!(
                "{}   ·   {} {port}",
                self.t("本机地址", "PC addresses"),
                self.t("端口", "Port")
            ));
            if let Some(rows) = network["rows"].as_array() {
                if rows.is_empty() {
                    self.note(
                        self.t(
                            "未检测到私网地址，连接后请刷新。",
                            "No private address. Connect and refresh.",
                        ),
                        DIM,
                    );
                }
                for (i, row) in rows.iter().enumerate() {
                    let rect_row = self.row(54., "");
                    self.font(
                        rect(rect_row.x + 16., rect_row.y, rect_row.w - 311., 54.),
                        row["name"].as_str().unwrap_or(""),
                        14.,
                        DIM,
                        false,
                        0,
                        "",
                    );
                    self.font(
                        rect(rect_row.right() - 282., rect_row.y, 148., 54.),
                        row["ip"].as_str().unwrap_or(""),
                        14.,
                        TEXT,
                        true,
                        2,
                        "Consolas",
                    );
                    self.button(
                        rect(rect_row.right() - 122., rect_row.mid() - 17., 108., 34.),
                        &format!("address/{i}"),
                        self.t("复制地址", "Copy IP"),
                        Control::Set(LINK, "copyAddress", json!(i)),
                        false,
                        self.ui.confirm_allowed(Confirm::Address(i)),
                    );
                }
            }
        }
        self.section(self.t("使用指南", "Using Link"));
        for (zh, en) in [
            (
                "1. 安装随 Lens 提供的安卓端，手机和电脑连入同一可信网络。",
                "1. Install the bundled Android app. Use the same trusted network.",
            ),
            (
                "2. 右键点击电脑托盘里的风传图标，选择「快速配对」。",
                "2. Right-click WindSend in the system tray and choose Quick pairing.",
            ),
            (
                "3. 在手机端点「＋」自动发现，或手动填写电脑地址和端口。",
                "3. Tap + on your phone. Discover this PC or enter its IP and port.",
            ),
            (
                "要保持后台连接，在手机「连续剪贴板同步」中开启「后台互联」。",
                "Enable Background Link in Live clipboard sync to stay connected.",
            ),
            (
                "在电脑复制文件，在手机点「复制」接收。反向发送请点「文件」。",
                "Copy PC files and tap Copy on the phone. Tap File to send to the PC.",
            ),
            (
                "手机点「复制」获取电脑剪贴板，点「推送」发回电脑。",
                "Tap Copy for the PC clipboard. Tap Push to send yours to the PC.",
            ),
            (
                "跨网可加入同一 Tailscale 私网，填写电脑的 Tailscale IP。",
                "For remote access, join one Tailscale network and use its PC IP.",
            ),
            (
                "灵动岛和手机提醒需要直连。中继支持常规互传和剪贴板。",
                "Island and alerts need a direct link. Relay supports files and clips.",
            ),
        ] {
            self.note(self.t(zh, en), DIM);
        }
    }
    fn clip_details(&mut self, clip: &Clip) {
        let b = self.row(52., self.t("记录详情", "Clip details"));
        self.button(
            rect(b.right() - 132., b.mid() - 17., 116., 34.),
            "clip/back",
            self.t("返回历史", "Back to list"),
            Control::PreviewClip(None),
            false,
            true,
        );
        if self.ui.pending.contains_key(PREVIEW) {
            self.note(self.t("正在读取…", "Loading…"), DIM);
            return;
        }
        if clip.lines.is_empty() && clip.image.is_none() {
            self.note(
                self.t(
                    "记录不可用，请返回列表并刷新。",
                    "Unavailable. Go back and refresh.",
                ),
                DIM,
            );
            return;
        }
        if let Some((width, height, ref pixels)) = clip.image {
            let scale = 150. / width.max(height) as f32;
            let (w, h) = (width as f32 * scale, height as f32 * scale);
            let b = self.row(176., "");
            self.frame.commands.push(Draw::Thumbnail {
                x: b.x + (b.w - w) * 0.5,
                y: b.mid() - h * 0.5,
                w,
                h,
                width,
                height,
                pixels: pixels.clone(),
            });
        }
        let start = self.pages(clip.lines.len(), 8);
        for text in clip.lines.iter().skip(start).take(8) {
            self.font(
                rect(b.x + 12., self.y, b.w - 24., 25.),
                text,
                14.,
                TEXT,
                false,
                0,
                "",
            );
            self.y += 25.;
        }
    }
}

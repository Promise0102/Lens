//! Operations supported by OrganizerSession::WindowMessage and MomentsSession.
//! Keep opaque identifiers out of labels and never interpret file names as paths.
use super::{canvas::*, *};
use std::collections::HashSet;
use std::fmt::Write;

#[derive(Default)]
pub(super) struct Name {
    pub(super) chars: Vec<char>,
    pub(super) cursor: usize,
    pub(super) selected: bool,
    // Soft wrapping gives one insertion index two possible visual positions.
    pub(super) wrap_end: bool,
}
impl Name {
    pub fn selected(text: &str, limit: usize) -> Self {
        let chars: Vec<_> = text.chars().take(limit).collect();
        Self {
            cursor: chars.len(),
            chars,
            selected: true,
            wrap_end: false,
        }
    }
    pub fn raw(&self) -> String {
        self.chars.iter().collect()
    }
    pub fn text(&self) -> String {
        self.chars.iter().collect::<String>().trim().to_owned()
    }
    pub fn valid(&self) -> bool {
        !self.text().is_empty() && !self.chars.iter().any(|c| c.is_control())
    }
    pub fn insert(&mut self, c: char, limit: usize) {
        if c.is_control() {
            return;
        }
        if self.selected {
            *self = Self::default()
        }
        if self.chars.len() < limit {
            self.chars.insert(self.cursor, c);
            self.cursor += 1;
        }
    }
    pub fn key(&mut self, key: u32) {
        let len = self.chars.len();
        match key {
            0x20041 => {
                self.selected = true;
                self.cursor = len;
                return;
            }
            8 | 46 if self.selected => *self = Self::default(),
            8 if self.cursor > 0 => {
                self.cursor -= 1;
                self.chars.remove(self.cursor);
            }
            46 if self.cursor < len => {
                self.chars.remove(self.cursor);
            }
            37 if self.selected => self.cursor = 0,
            37 => self.cursor = self.cursor.saturating_sub(1),
            39 => self.cursor = (self.cursor + 1).min(len),
            36 => self.cursor = 0,
            35 => self.cursor = len,
            _ => return,
        }
        self.selected = false;
    }
}
fn valid_id(id: &str) -> bool {
    id == "default"
        || (id.len() == 36
            && id.bytes().enumerate().all(|(i, c)| {
                if matches!(i, 8 | 13 | 18 | 23) {
                    c == b'-'
                } else {
                    c.is_ascii_hexdigit()
                }
            }))
}
fn host(item: &Value) -> &Value {
    item.get("hostId").unwrap_or(&item["id"])
}
fn windows(items: &[Value]) -> usize {
    items
        .iter()
        .filter_map(|v| host(v).as_str())
        .collect::<HashSet<_>>()
        .len()
}
fn grouped(items: &[Value], item: &Value) -> bool {
    items
        .iter()
        .filter(|v| host(v) == host(item))
        .nth(1)
        .is_some()
}
impl Ui {
    pub(super) fn editing_name(&self) -> bool {
        matches!(
            self.prompt,
            Some(
                Prompt::Create
                    | Prompt::Rename
                    | Prompt::Edit(..)
                    | Prompt::Step(_)
                    | Prompt::Number(_)
            )
        )
    }
    fn selected_collection(&self) -> Option<&Value> {
        let state = self.state("organizer");
        let id = state["selectedCollectionId"]
            .as_str()
            .filter(|s| valid_id(s))?;
        state["collections"]
            .as_array()?
            .iter()
            .find(|v| v["id"] == id)
    }
    pub(super) fn collection_allowed(&self, prompt: Prompt) -> bool {
        if let Prompt::RemoveMedia(index) = prompt {
            return self.point.page == "moments"
                && !self.busy("moments")
                && self.state("moments")["items"]
                    .as_array()
                    .is_some_and(|items| {
                        (1..=60).contains(&items.len()) && index.is_none_or(|i| i < items.len())
                    });
        }
        if self.busy("organizer") {
            return false;
        }
        let state = self.state("organizer");
        match prompt {
            Prompt::Create => state["collections"]
                .as_array()
                .is_some_and(|v| v.len() < 64 && windows(v) < 16),
            Prompt::Rename => self
                .selected_collection()
                .is_some_and(|v| v["title"].is_string() && v["title"] == state["title"]),
            Prompt::RemoveCollection => self
                .selected_collection()
                .is_some_and(|v| v["id"] != "default"),
            _ => false,
        }
    }
    pub(super) fn collection_command(&self, key: Id, value: Value) -> Option<Value> {
        let data = self.state("organizer");
        let items = data["collections"].as_array()?;
        let arg = value.as_str()?;
        let mut out = json!({"version":1,"scope":"organizerWindows","action":key});
        match key {
            "create" | "rename" => {
                if arg.trim().is_empty()
                    || arg.chars().count() > 80
                    || arg.chars().any(char::is_control)
                {
                    return None;
                }
                if key == "rename" {
                    let item = self.selected_collection()?;
                    let id = item["id"].as_str()?;
                    if item["title"] == arg {
                        return None;
                    }
                    // ParseOrganizerRenamePageJson requires lowercase hexadecimal UTF-8.
                    let mut wire = format!("v1|organizer|rename|{id}|");
                    for b in arg.as_bytes() {
                        write!(wire, "{b:02x}").ok()?;
                    }
                    return Some(Value::String(wire));
                }
                out["title"] = value;
            }
            "show" | "hide" | "select" | "detach" | "remove" => {
                let item = items.iter().find(|v| v["id"] == arg && valid_id(arg))?;
                if matches!(key, "detach" | "remove") && data["selectedCollectionId"] != arg {
                    return None;
                }
                if key == "detach" && (!grouped(items, item) || windows(items) >= 16) {
                    return None;
                }
                if key == "remove" && arg == "default" {
                    return None;
                }
                out["id"] = value;
            }
            _ => return None,
        }
        Some(out)
    }
}

impl Scene<'_> {
    pub fn collection_list(&mut self) {
        let p = "organizer";
        let data = self.ui.state(p);
        let Some(items) = data["collections"].as_array() else {
            return;
        };
        let count = windows(items);
        let ready = !self.ui.busy(p);
        self.action(
            p,
            "create",
            &format!("{}  {count} / 16", self.t("收纳窗口", "Windows")),
            self.t("新建窗口", "New window"),
        );
        if items.is_empty() {
            self.note(
                self.t(
                    "先创建分类，再将应用快捷方式、文件或文件夹拖入窗口。",
                    "Create a window, then drag in shortcuts, files or folders.",
                ),
                DIM,
            );
            return;
        }
        if let Some(current) = self.ui.selected_collection() {
            let can_detach = grouped(items, current);
            let b = self.row(96., "");
            self.font(
                rect(b.x + 18., b.y + 9., b.w - 36., 28.),
                current["title"].as_str().unwrap_or(""),
                16.,
                WHITE,
                true,
                0,
                "",
            );
            let mut x = b.x + 18.;
            for (key, cn, en, show, enabled) in [
                (
                    "rename",
                    "重命名",
                    "Rename",
                    true,
                    self.ui.collection_allowed(Prompt::Rename),
                ),
                ("detach", "独立成窗", "Detach", can_detach, count < 16),
                (
                    "remove",
                    "移除分类",
                    "Remove",
                    current["id"] != "default",
                    true,
                ),
            ] {
                if show {
                    self.button(
                        rect(x, b.y + 45., 118., 34.),
                        &format!("cmd/{p}/{key}"),
                        self.t(cn, en),
                        Control::Set(p, key, current["id"].clone()),
                        false,
                        ready && enabled,
                    );
                    x += 126.;
                }
            }
        }
        let mut shown = HashSet::new();
        for group in items {
            let Some(h) = host(group).as_str() else {
                continue;
            };
            if !shown.insert(h) {
                continue;
            }
            let visible = group["visible"] == true && data["enabled"] == true;
            let title = format!(
                "{} {} · {}",
                self.t("窗口", "Window"),
                shown.len(),
                if visible {
                    self.t("已显示", "Visible")
                } else {
                    self.t("已隐藏", "Hidden")
                }
            );
            self.section(&title);
            for (i, item) in items.iter().enumerate().filter(|(_, v)| host(v) == h) {
                let id = &item["id"];
                let active = data["selectedCollectionId"] == *id;
                let b = self.row(58., "");
                self.font(
                    rect(b.x + 18., b.y, b.w - 285., b.h),
                    item["title"].as_str().unwrap_or(""),
                    15.,
                    TEXT,
                    active,
                    0,
                    "",
                );
                self.label(
                    rect(b.right() - 260., b.y, 58., b.h),
                    &item["count"].as_u64().unwrap_or(0).to_string(),
                    14.,
                    DIM,
                    false,
                    2,
                );
                self.button(
                    rect(b.right() - 191., b.y + 12., 81., 34.),
                    &format!("group/{i}"),
                    if active {
                        self.t("已选中", "Selected")
                    } else {
                        self.t("选择", "Select")
                    },
                    Control::Set(p, "select", id.clone()),
                    active,
                    ready && !active,
                );
                self.button(
                    rect(b.right() - 101., b.y + 12., 81., 34.),
                    &format!("visibility/{i}"),
                    if visible {
                        self.t("隐藏", "Hide")
                    } else {
                        self.t("显示", "Show")
                    },
                    Control::Set(p, if visible { "hide" } else { "show" }, id.clone()),
                    false,
                    ready,
                );
            }
        }
        self.note(
            self.t(
                "按住 Shift 拖动窗口标题到另一个标题上，可合并分类。",
                "Shift-drag a window title onto another to merge tabs.",
            ),
            DIM,
        );
        self.section(self.t("所选窗口外观", "Selected window"));
    }
    pub fn media_list(&mut self) {
        let Some(items) = self.ui.state("moments")["items"].as_array() else {
            return;
        };
        if items.is_empty() {
            return;
        }
        self.action(
            "moments",
            "clear",
            &format!("{}  {} / 60", self.t("播放列表", "Playlist"), items.len()),
            self.t("清空列表", "Clear playlist"),
        );
        for (i, item) in items.iter().take(60).enumerate() {
            let b = self.row(56., "");
            let kind = if item["video"] == true {
                self.t("视频", "Video")
            } else {
                self.t("照片", "Photo")
            };
            self.label(
                rect(b.x + 18., b.y, 75., b.h),
                &format!("{} · {kind}", i + 1),
                13.,
                DIM,
                false,
                0,
            );
            self.font(
                rect(b.x + 98., b.y, b.w - 222., b.h),
                item["name"].as_str().unwrap_or(""),
                14.,
                TEXT,
                false,
                0,
                "",
            );
            self.button(
                rect(b.right() - 106., b.mid() - 17., 88., 34.),
                &format!("media/remove/{i}"),
                self.t("移除", "Remove"),
                Control::Set("moments", "remove", json!(i)),
                false,
                !self.ui.busy("moments"),
            );
        }
    }
    pub fn name_field(&mut self, b: Box2) {
        let id = "dialog/name";
        let editor = &self.ui.name;
        let focused = self.ui.focus == id;
        self.hit(b, id, Control::NameField);
        self.panel(
            b,
            9.,
            if focused && editor.selected {
                0x77536ef2
            } else {
                TILE
            },
            if focused { ACCENT } else { EDGE },
        );
        let start = editor.cursor.saturating_sub(23);
        let mut text: String = editor.chars.iter().skip(start).take(24).collect();
        if focused && !editor.selected {
            let offset = text
                .char_indices()
                .nth(editor.cursor - start)
                .map_or(text.len(), |(i, _)| i);
            text.insert(offset, '│');
        }
        if start > 0 {
            text.insert(0, '…');
        }
        if start + 24 < editor.chars.len() {
            text.push('…');
        }
        self.font(
            rect(b.x + 12., b.y, b.w - 90., b.h),
            &text,
            15.,
            TEXT,
            false,
            0,
            "",
        );
        let length = if matches!(
            self.ui.prompt,
            Some(Prompt::Edit(board::SCOPE, "add" | "title") | Prompt::Step(_))
        ) {
            editor.chars.iter().map(|ch| ch.len_utf16()).sum()
        } else {
            editor.chars.len()
        };
        self.label(
            rect(b.right() - 78., b.y, 65., b.h),
            &format!("{length} / {}", self.ui.edit_limit()),
            13.,
            DIM,
            false,
            2,
        );
    }
}

//! Device-independent paint list, transition timing and hit geometry.
use super::*;

pub(super) const WHITE: u32 = 0xfff5f7ff;
pub(super) const TEXT: u32 = 0xffe3e6f2;
pub(super) const DIM: u32 = 0xffd7deed;
pub(super) const SUB: u32 = 0xffbdc7dc;
pub(super) const ACCENT: u32 = 0xff8799ff;
pub(super) const GOOD: u32 = 0xff71dfbd;
pub(super) const EDGE: u32 = 0x32f4f8ff;
pub(super) const SURFACE: u32 = 0xc0151b29;
pub(super) const TILE: u32 = 0x13ffffff;

pub(super) struct Scene<'a> {
    pub ui: &'a Ui,
    pub frame: Frame,
    hits: Vec<Hit>,
    pub main: Box2,
    pub body: Box2,
    pub y: f32,
    pub light: bool,
    pub small: bool,
    pub side: f32,
    pub w: f32,
    pub h: f32,
    in_body: bool,
    motion: HashMap<String, Movement>,
}
pub(super) fn alpha(c: u32, a: f32) -> u32 {
    (c & 0xffffff) | (((((c >> 24) as f32) * a.clamp(0., 1.)).round() as u32) << 24)
}
fn mix(a: u32, b: u32, u: f32) -> u32 {
    let mut color = 0;
    for i in [0, 8, 16, 24] {
        let x = ((a >> i) & 255) as f32;
        let y = ((b >> i) & 255) as f32;
        color |= ((x + (y - x) * u).round() as u32) << i;
    }
    color
}

// Translate common UI labels, retaining the original filenames and module IDs.
fn traditional(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        out.push(match c {
            '设' => '設',
            '开' => '開',
            '关' => '關',
            '动' => '動',
            '岛' => '島',
            '状' => '狀',
            '态' => '態',
            '栏' => '欄',
            '务' => '務',
            '图' => '圖',
            '标' => '標',
            '显' => '顯',
            '间' => '間',
            '应' => '應',
            '乐' => '樂',
            '键' => '鍵',
            '启' => '啟',
            '复' => '復',
            '归' => '歸',
            '时' => '時',
            '当' => '當',
            '钟' => '鐘',
            '选' => '選',
            '择' => '擇',
            '爱' => '愛',
            '点' => '點',
            '击' => '擊',
            '组' => '組',
            '页' => '頁',
            '缩' => '縮',
            '数' => '數',
            '调' => '調',
            '颜' => '顏',
            '质' => '質',
            '亚' => '亞',
            '风' => '風',
            '简' => '簡',
            '体' => '體',
            '过' => '過',
            '滤' => '濾',
            '隐' => '隱',
            '语' => '語',
            '录' => '錄',
            '与' => '與',
            '网' => '網',
            '络' => '絡',
            '猫' => '貓',
            '单' => '單',
            '题' => '題',
            '观' => '觀',
            '锁' => '鎖',
            '丝' => '絲',
            '读' => '讀',
            '阴' => '陰',
            '阳' => '陽',
            '适' => '適',
            '无' => '無',
            '屏' => '螢',
            '为' => '為',
            '连' => '連',
            '线' => '線',
            '频' => '頻',
            '专' => '專',
            '迟' => '遲',
            '预' => '預',
            '览' => '覽',
            '认' => '認',
            '对' => '對',
            '错' => '錯',
            '删' => '刪',
            '确' => '確',
            '还' => '還',
            '转' => '轉',
            '册' => '冊',
            '台' => '臺',
            '随' => '隨',
            '弹' => '彈',
            '气' => '氣',
            '历' => '曆',
            '头' => '頭',
            '换' => '換',
            '种' => '種',
            '滚' => '滾',
            '将' => '將',
            '长' => '長',
            '备' => '備',
            '从' => '從',
            '宠' => '寵',
            '夹' => '夾',
            '链' => '鏈',
            '机' => '機',
            '优' => '優',
            '则' => '則',
            '强' => '強',
            '轻' => '輕',
            '驱' => '驅',
            '装' => '裝',
            '访' => '訪',
            '进' => '進',
            '据' => '據',
            '条' => '條',
            '听' => '聽',
            '总' => '總',
            '导' => '導',
            '级' => '級',
            '输' => '輸',
            '圆' => '圓',
            '载' => '載',
            '视' => '視',
            '内' => '內',
            '测' => '測',
            '记' => '記',
            '径' => '徑',
            '别' => '別',
            '区' => '區',
            '层' => '層',
            '资' => '資',
            '办' => '辦',
            '贴' => '貼',
            '纳' => '納',
            '终' => '終',
            '云' => '雲',
            '宽' => '寬',
            '余' => '餘',
            '处' => '處',
            '类' => '類',
            '独' => '獨',
            '称' => '稱',
            '现' => '現',
            '唤' => '喚',
            '冲' => '衝',
            '细' => '細',
            '蓝' => '藍',
            '红' => '紅',
            '绿' => '綠',
            '边' => '邊',
            '侧' => '側',
            '浓' => '濃',
            '渐' => '漸',
            '颗' => '顆',
            '范' => '範',
            '围' => '圍',
            '盘' => '盤',
            '占' => '佔',
            '缘' => '緣',
            '获' => '獲',
            _ => c,
        });
    }
    out
}

pub(super) fn render(ui: &mut Ui, w: f32, h: f32) -> Frame {
    let side = if w < 870. {
        68.
    } else {
        (w * 0.168).clamp(170., 228.)
    };
    let margin = if w < 850. {
        20.
    } else {
        (w * 0.025).clamp(22., 46.)
    };
    let light = ui.state("applicationSettings")["uiTheme"] == "light-blue";
    let shift = ui.page_at.map_or(0., |at| {
        if ui.reduced {
            0.
        } else {
            12. * (1. - (ui.tick.saturating_sub(at) as f32 / 185.).min(1.)).powi(3)
        }
    });
    let main = rect(
        side + margin,
        48. + shift,
        (w - side - margin * 2.).max(1.),
        (h - 48.).max(1.),
    );
    let motion = std::mem::take(&mut ui.motion);
    let mut s = Scene {
        ui,
        frame: Frame::default(),
        hits: Vec::with_capacity(48),
        main,
        body: main,
        y: 0.,
        light,
        small: w < 870.,
        side,
        w,
        h,
        in_body: false,
        motion,
    };
    s.frame.animate = shift > 0. || (ui.target - ui.point.scroll).abs() >= 0.5;
    s.shell();
    if matches!(ui.point.page, "home" | "widgets") {
        s.home()
    } else {
        s.settings()
    }
    let content_h = (s.y - s.body.y + ui.point.scroll + 20.).max(0.);
    let limit = (content_h - s.body.h).max(0.);
    s.frame.commands.push(Draw::PopClip);
    s.in_body = false;
    if limit > 0. {
        let height = (s.body.h * s.body.h / content_h).max(30.);
        let pos = (s.body.h - height) * (ui.point.scroll / limit).min(1.);
        let track = rect(s.w - 16., s.body.y, 16., s.body.h);
        let hot = s.hit(track, "scroll", Control::Scroll);
        s.fill(
            rect(s.w - 9., s.body.y + pos, 4., height),
            2.,
            mix(0x49aeb9d7, 0xaab9c9ff, hot),
        );
    }
    if s.small {
        let id = if ui.over.starts_with("nav/") {
            &ui.over
        } else {
            &ui.focus
        };
        if let Some(hit) = s
            .hits
            .iter()
            .find(|h| h.id == *id && h.id.starts_with("nav/"))
        {
            let label = match id.as_str() {
                "nav/home/" => s.t("桌面美化", "Desktop"),
                "nav/widgets/" => s.t("桌面组件", "Widgets"),
                "nav/dock/" => "Dock",
                "nav/dynamicIsland/" => s.t("灵动岛", "Island"),
                "nav/taskbar/" => s.t("任务栏", "Taskbar"),
                "nav/applicationSettings/background" => s.t("背景", "Background"),
                _ => s.t("设置", "Settings"),
            };
            let hint = rect(hit.r.right() + 10., hit.r.mid() - 18., 114., 36.);
            s.panel(hint, 12., 0xff111522, 0x738fa6ff);
            s.label(hint, label, 14., 0xffffffff, false, 1);
        }
    }
    if let Some((message, t)) = &ui.error {
        let a = if ui.reduced {
            1.
        } else {
            (ui.tick.saturating_sub(*t) as f32 / 125.).min(1.)
        };
        let r = rect(
            main.x + main.w / 2. - 176.,
            h - 72. + 8. * (1. - a),
            352.,
            46.,
        );
        s.panel(r, 18., 0xf52d2a38, 0xffa15c5d);
        s.label(r.pad(5.), message, 14., WHITE, true, 1);
        s.frame.animate |= a < 1.;
    }
    if let Some(prompt) = ui.prompt {
        s.confirmation(prompt);
    }
    let Scene {
        body,
        hits,
        motion,
        mut frame,
        ..
    } = s;
    ui.hits = hits;
    ui.body = body;
    ui.motion = motion;
    ui.limit = limit;
    if ui.target > limit || ui.point.scroll > limit {
        ui.target = ui.target.min(limit);
        ui.point.scroll = ui.point.scroll.min(limit);
        frame.animate = true;
    }
    frame
}
impl Scene<'_> {
    fn confirmation(&mut self, prompt: Prompt) {
        // Only these buttons participate in pointer hit-testing and keyboard traversal.
        self.hits.clear();
        let limits;
        let (title, lines, confirm) = match prompt {
            Prompt::Number(n) => {
                limits = n.hint(self.t("可输入范围", "Allowed range"));
                (self.t("输入精确数值","Enter a value"), [limits.as_str(), "", ""], self.t("应用","Apply"))
            }
            Prompt::Confirm(op)=>self.confirm_dialog(op),
            Prompt::Edit(scope,key) => self.edit_dialog(scope,key),
            Prompt::Step(i) => (
                if i.is_some(){self.t("编辑子任务","Edit subtask")}else{self.t("添加子任务","Add subtask")},
                [self.t("子任务标题", "Subtask title"), "", ""],
                self.t("保存","Save")
            ),
            Prompt::DropStep(_) => (
                self.t("删除子任务？","Delete subtask?"),
                ["", self.t("仅删除这条子任务。","Only this subtask will be deleted."), ""],
                self.t("确认删除","Delete")
            ),
            Prompt::DropTodo => (
                self.t("删除待办？","Delete task?"),
                ["", self.t("子任务及相关提醒也将删除。","This will also delete its subtasks and reminders."), ""],
                self.t("确认删除","Delete")
            ),
            Prompt::Create | Prompt::Rename => (
                if prompt == Prompt::Create {self.t("新建收纳窗口","New organizer window")}else{self.t("重命名分类","Rename category")},
                [self.t("分类名称","Category name"), "", ""],
                if prompt == Prompt::Create {self.t("创建并显示","Create and show")}else{self.t("保存","Save")}
            ),
            Prompt::RemoveCollection | Prompt::RemoveMedia(_) => (
                match prompt {
                    Prompt::RemoveMedia(None) => self.t("清空播放列表？","Clear playlist?"),
                    Prompt::RemoveMedia(Some(_)) => self.t("从播放列表移除？","Remove from playlist?"),
                    _ => self.t("移除收纳分类？","Remove category?"),
                },
                ["", self.t("仅移除列表中的记录，保留原文件。","Original files will stay on disk."), ""],
                self.t("确认移除","Remove")
            ),
            Prompt::ResetTimer => (
                self.t("重置全部计时？","Reset all sessions?"),
                [self.t("计时器会回到第一轮，并清零今天已完成的番茄数。","This returns to round one and clears today’s completed sessions."),"",""],
                self.t("全部重置","Reset all")
            ),
            Prompt::Record => (
                if self.ui.point.page=="dock"{self.t("录制 Dock 唤出快捷键","Record Dock shortcut")}else{self.t("录制轮盘快捷键","Record radial shortcut")},
                [self.t("按下组合键，松开主键后保存。按 Esc 取消。","Press a shortcut and release its key to save. Esc cancels."), "", ""],
                ""
            ),
            Prompt::WeChat => (
                self.t("允许读取微信新消息摘要吗？", "Allow new WeChat summaries?"),
                [
                    self.t("Lens 会通过辅助功能检查已登录微信的会话列表，包括最小化的窗口。","Lens checks accessible WeChat conversation lists, even in minimized windows."),
                    self.t("仅提醒新消息，不会打开会话或读取聊天记录。","Only new messages are reported. Lens does not open chats or read history."),
                    self.t("摘要仅保存在内存中，不写入磁盘。","Summaries stay in memory and are never written to disk."),
                ],
                self.t("允许并开启","Allow and enable")
            ),
            Prompt::StopLink => (
                self.t("关闭互联？","Turn off Link?"),
                [
                    self.t("风传将退出，文件传输、剪贴板同步和手机提醒将停止。","WindSend will quit. File transfers, clipboard sync and phone alerts will stop."),
                    self.t("请先确认文件已传输完成。","Check that your transfers have finished."),
                    "",
                ],
                self.t("关闭互联","Turn off Link")
            ),
            Prompt::RestartLink => (
                self.t("重启互联？","Restart Link?"),
                [
                    self.t("重启会中断文件传输，并暂时暂停剪贴板同步和手机提醒。","Restarting interrupts transfers and briefly pauses clipboard sync and alerts."),
                    self.t("请先确认文件已传输完成。","Check that your transfers have finished."),
                    "",
                ],
                self.t("重启互联","Restart Link")
            ),
        };
        let width = 594_f32.min(self.w - 24.);
        let u = self.tween("dialog", 1.);
        let height = if self.ui.memo() { 380. } else { 221. };
        let card = rect(
            (self.w - width) * 0.5,
            (self.h - height) * 0.5 + 6. * (1. - u),
            width,
            height,
        );
        self.panel(
            card,
            22.,
            if self.light { 0xfff6f7ff } else { 0xff181c2b },
            0xff6472b1,
        );
        self.label(
            rect(card.x + 24., card.y + 18., width - 48., 34.),
            title,
            19.,
            WHITE,
            true,
            0,
        );
        for (i, line) in lines.iter().enumerate() {
            self.label(
                rect(
                    card.x + 24.,
                    card.y + 58. + i as f32 * 25.,
                    width - 48.,
                    25.,
                ),
                line,
                13.,
                DIM,
                false,
                0,
            );
        }
        let field = rect(card.x + 24., card.y + 88., width - 48., 43.);
        let summary = if let Prompt::Confirm(op) = prompt {
            self.ui.confirm_label(op)
        } else {
            None
        };
        let item = match prompt {
            Prompt::Confirm(_) => summary.as_deref(),
            Prompt::DropTodo => self.ui.edit_state(board::SCOPE)["title"].as_str(),
            Prompt::DropStep(i) => {
                self.ui.edit_state(board::SCOPE)["subtasks"][i]["title"].as_str()
            }
            Prompt::RemoveCollection => self.ui.state("organizer")["title"].as_str(),
            Prompt::RemoveMedia(Some(i)) => self.ui.state("moments")["items"][i]["name"].as_str(),
            _ => None,
        };
        if let Some(text) = item {
            self.font(
                rect(field.x, card.y + 54., field.w, 26.),
                text,
                15.,
                TEXT,
                true,
                0,
                "",
            );
        }
        if self.ui.memo() {
            self.memo_field(rect(field.x, field.y, field.w, 210.));
        } else if self.ui.editing_name() {
            self.name_field(field);
        }
        if prompt == Prompt::Record {
            let label = match self.ui.shortcut {
                Some(0) => self.t("此快捷键不可用", "Shortcut unavailable").to_owned(),
                Some(code) => radial::label(code),
                None => self.t("正在录制…", "Recording…").to_owned(),
            };
            self.label(field, &label, 17., ACCENT, true, 1);
        }
        let offset = if prompt == Prompt::Record { 136. } else { 299. };
        self.button(
            rect(card.right() - offset, card.end() - 62., 112., 38.),
            "dialog/cancel",
            self.t("取消", "Cancel"),
            Control::Respond(false),
            false,
            true,
        );
        if prompt == Prompt::Record {
            return;
        }
        self.button(
            rect(card.right() - 175., card.end() - 62., 151., 38.),
            "dialog/allow",
            confirm,
            Control::Respond(true),
            true,
            !self.ui.editing_name() || self.ui.edit_valid(),
        );
    }
    pub fn t<'a>(&self, cn: &'a str, en: &'a str) -> &'a str {
        self.ui.t(cn, en)
    }
    pub fn fill(&mut self, r: Box2, radius: f32, color: u32) {
        self.panel(r, radius, color, 0)
    }
    pub fn panel(&mut self, r: Box2, radius: f32, fill: u32, stroke: u32) {
        if r.w <= 0. || r.h <= 0. {
            return;
        }
        // The companion window supplies blur and refraction. A single
        // translucent tint keeps labels legible without painting a second
        // opaque plate over the material. Flat mode has no specular layer.
        let fill = if fill == SURFACE {
            let colors = match (
                self.light,
                self.ui.state("homeBackdrop")["material"].as_str(),
            ) {
                (false, Some("liquid-glass")) => Some((0xbc283248, 0xb60e1422)),
                (true, Some("liquid-glass")) => Some((0xeaffffff, 0xc8e0eafa)),
                (false, Some("frosted-glass")) => Some((0xca242c3b, 0xc1161c29)),
                (true, Some("frosted-glass")) => Some((0xeaf8fbff, 0xdde7effe)),
                _ => None,
            };
            if let Some((start, end)) = colors {
                self.gradient(r, radius.min(r.h.min(r.w) * 0.5), start, end, 65.);
                if stroke == 0 {
                    return;
                }
                0
            } else {
                fill
            }
        } else {
            fill
        };
        let (fill, stroke) = if self.light {
            (
                match fill {
                    SURFACE => 0xd9ffffff,
                    TILE => 0x1c51618c,
                    _ => fill,
                },
                if stroke == EDGE { 0x2629396e } else { stroke },
            )
        } else {
            (fill, stroke)
        };
        self.frame.commands.push(Draw::Rect {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            r: radius.min(r.h.min(r.w) * 0.5),
            fill,
            stroke,
            thickness: if stroke != 0 { 1. } else { 0. },
        });
    }
    pub fn gradient(&mut self, r: Box2, radius: f32, a: u32, b: u32, angle: f32) {
        self.frame.commands.push(Draw::Gradient {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            r: radius,
            first: a,
            last: b,
            angle,
        })
    }
    pub fn label(&mut self, r: Box2, text: &str, size: f32, color: u32, bold: bool, align: u8) {
        let text = if self.ui.state("applicationSettings")["language"] == "zh-TW" {
            traditional(text)
        } else {
            text.to_owned()
        };
        self.font(r, &text, size, color, bold, align, "")
    }
    pub fn font(
        &mut self,
        r: Box2,
        text: &str,
        size: f32,
        color: u32,
        bold: bool,
        align: u8,
        font: &str,
    ) {
        if r.w <= 0. || r.h <= 0. || text.is_empty() {
            return;
        }
        let color = if self.light {
            match color {
                WHITE | TEXT => 0xff17223d,
                DIM => 0xff415070,
                SUB => 0xff526384,
                GOOD => 0xff087456,
                ACCENT => 0xff394ecd,
                _ => color,
            }
        } else {
            color
        };
        self.frame.commands.push(Draw::Text {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            text: text.into(),
            size,
            color,
            bold,
            align,
            font: font.into(),
        })
    }
    pub fn image(&mut self, r: Box2, path: &str) {
        self.image_with_reflection(r, path, None);
    }
    pub fn image_with_reflection(&mut self, r: Box2, path: &str, reflection: Option<(f32, f32)>) {
        self.frame.commands.push(Draw::Image {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            path: path.to_owned(),
            radius: 0.,
            reflection,
        });
    }
    pub fn glyph(&mut self, r: Box2, icon: &str, size: f32, color: u32) {
        self.font(r, icon, size, color, false, 1, "Segoe MDL2 Assets")
    }
    pub fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, color: u32, thickness: f32) {
        self.frame.commands.push(Draw::Line {
            x1,
            y1,
            x2,
            y2,
            color,
            thickness,
        });
    }
    pub fn tween(&mut self, id: &str, goal: f32) -> f32 {
        if self.ui.reduced {
            return goal;
        }
        let movement = self.motion.entry(id.to_owned()).or_insert(Movement {
            from: goal,
            to: goal,
            at: self.ui.tick,
        });
        let current = movement.value(self.ui.tick);
        if movement.to != goal {
            movement.from = current;
            movement.to = goal;
            movement.at = self.ui.tick;
        }
        self.frame.animate |= (current - goal).abs() > 0.001;
        current
    }
    pub fn hit(&mut self, r: Box2, id: &str, action: Control) -> f32 {
        self.hits.push(Hit {
            r,
            id: id.to_owned(),
            action,
            in_body: self.in_body,
        });
        let hot = self.ui.over == id;
        let down = self.ui.pressed.as_ref().is_some_and(|h| h.id == id);
        self.tween(
            id,
            if down {
                0.62
            } else if hot {
                1.
            } else {
                0.
            },
        )
    }
    pub fn focus(&mut self, r: Box2, id: &str, radius: f32) {
        if self.ui.focus == id {
            self.frame.commands.push(Draw::Rect {
                x: r.x - 2.,
                y: r.y - 2.,
                w: r.w + 4.,
                h: r.h + 4.,
                r: radius + 2.,
                fill: 0,
                stroke: ACCENT,
                thickness: 2.,
            });
        }
    }
    pub fn button(
        &mut self,
        r: Box2,
        id: &str,
        caption: &str,
        cmd: Control,
        selected: bool,
        enabled: bool,
    ) {
        let u = if enabled { self.hit(r, id, cmd) } else { 0. };
        let k = self.tween(&format!("active/{id}"), if selected { 1. } else { 0. });
        let base = if self.light { 0x175572a9 } else { TILE };
        let bg = mix(mix(base, 0x39a0afff, u), 0xd85b6de4, k);
        self.fill(r, 10., alpha(bg, if enabled { 1. } else { 0.65 }));
        let color = if !enabled {
            SUB
        } else if selected {
            0xffffffff
        } else {
            TEXT
        };
        self.label(
            r,
            caption,
            if r.w >= 80. { 14. } else { 13. },
            color,
            selected,
            1,
        );
        self.focus(r, id, 10.);
    }
    pub fn switch(&mut self, r: Box2, scope: Id, key: Id, disabled: bool) {
        let checked = if key == "enabled" {
            self.ui.enabled(scope)
        } else {
            if scope == glass::SCOPE {
                self.ui.state(scope)["components"][self.ui.point.page][key].as_bool()
            } else {
                self.ui.state(scope)[key].as_bool()
            }
        };
        let active = !disabled && checked.is_some() && self.ui.available(scope, key);
        let id = format!("switch/{scope}/{key}");
        let hit = if active {
            self.hit(
                r.pad(-5.),
                &id,
                Control::Set(scope, key, json!(!checked.unwrap_or(false))),
            )
        } else {
            0.
        };
        let u = self.tween(
            &format!("checked/{id}"),
            if checked == Some(true) { 1. } else { 0. },
        );
        let base = if self.light { 0x66566a91 } else { 0x4b979eb4 };
        let color = mix(base, 0xff6478f3, u);
        self.panel(
            r,
            r.h * 0.5,
            alpha(
                mix(color, 0xff8493ff, hit * 0.35),
                if active { 1. } else { 0.58 },
            ),
            EDGE,
        );
        if checked.is_some() {
            let d = r.h - 6.;
            self.fill(
                rect(r.x + 3. + (r.w - r.h) * u, r.y + 3., d, d),
                d * 0.5,
                if active { 0xffffffff } else { 0xaad4d8e5 },
            );
        } else {
            self.label(r, "···", 13., DIM, true, 1);
        }
        self.focus(r, &id, r.h * 0.5);
    }
    pub fn start_body(&mut self, y: f32) {
        self.body = rect(
            self.main.x - 5.,
            y,
            self.main.w + 10.,
            (self.h - y - 6.).max(1.),
        );
        let Box2 { x, y, w, h } = self.body;
        self.frame.commands.push(Draw::Clip { x, y, w, h });
        self.in_body = true;
        self.y = y + 5. - self.ui.point.scroll;
    }
}

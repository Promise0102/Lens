use super::*;

pub(super) const COLORS: [u32; 24] = [
    0x000000, 0x808080, 0x800000, 0xff0000, 0xff8000, 0xffff00, 0x008000, 0x00a0e9, 0x0055aa,
    0x4444aa, 0x804080, 0xeeeeee, 0xffffff, 0xc0c0c0, 0xc08080, 0xff8080, 0xffc080, 0xffff80,
    0x80c080, 0x80d8ee, 0x80a8d0, 0xaaaadd, 0xc080c0, 0x333333,
];
pub(super) const VARIANTS: [i32; 4] = [2, 3, 0, 1];
pub(super) const FONTS: [&str; 8] = [
    "Microsoft YaHei UI",
    "Microsoft YaHei",
    "SimSun",
    "SimHei",
    "KaiTi",
    "Arial",
    "Segoe UI",
    "Times New Roman",
];
pub(super) const SIZES: [i32; 17] = [
    10, 12, 14, 16, 18, 20, 24, 28, 32, 36, 48, 64, 72, 96, 128, 160, 200,
];
const ARROWS: [&str; 4] = ["箭头", "直线", "双向箭头", "渐粗箭头"];
const COMMANDS: [&str; 13] = [
    "形状",
    "箭头 / 直线",
    "画笔",
    "荧光笔",
    "马赛克 / 模糊",
    "文字",
    "橡皮擦",
    "撤销",
    "重做",
    "关闭",
    "贴图",
    "保存",
    "复制",
];
const OPTIONS: [&str; 14] = [
    "大小",
    "颜色",
    "矩形",
    "椭圆",
    "实心矩形",
    "实心椭圆",
    "颜色",
    "粗体",
    "斜体",
    "描边文字",
    "涂抹马赛克",
    "涂抹模糊",
    "矩形马赛克",
    "矩形模糊",
];
pub(super) const SAVE_ERROR: &str = "保存失败，请重试或更换目录";
#[repr(C)]
pub(super) struct Controls {
    pub strength_min: i32,
    pub strength_max: i32,
    pub stroke_min: i32,
    pub stroke_max: i32,
    pub digits: i32,
    pub text_limit: i32,
    pub background: u32,
    pub foreground: u32,
}
pub(super) const CONTROLS: Controls = Controls {
    strength_min: 2,
    strength_max: 20,
    stroke_min: 1,
    stroke_max: 100,
    digits: 3,
    text_limit: MAX_TEXT as i32,
    background: 0xfafafa,
    foreground: 0x323232,
};
#[unsafe(no_mangle)]
extern "C" fn lens_shot_controls() -> Controls {
    CONTROLS
}
const PIN: [&str; 4] = ["复制", "保存", "100%", "关闭"];

// Native tooltip windows retain the pointer after TTM_UPDATETIPTEXTW.
#[unsafe(no_mangle)]
pub(super) extern "C" fn lens_shot_label(group: i32, i: i32) -> *const u16 {
    use std::sync::OnceLock;
    static LABELS: OnceLock<Vec<Vec<Vec<u16>>>> = OnceLock::new();
    let labels = LABELS.get_or_init(|| {
        let mut lists = vec![
            COMMANDS.to_vec(),
            (0..45)
                .map(|id| {
                    if id == 44 {
                        "自定义颜色"
                    } else {
                        OPTIONS.get(id).copied().unwrap_or("颜色")
                    }
                })
                .collect(),
            FONTS.to_vec(),
            vec![],
            ARROWS.to_vec(),
            PIN.to_vec(),
            vec!["Lens 截图", "Lens 贴图", SAVE_ERROR],
        ];
        let sizes = SIZES.map(|size| size.to_string());
        lists[3] = sizes.iter().map(String::as_str).collect();
        lists
            .into_iter()
            .map(|list| {
                list.into_iter()
                    .map(|s| s.encode_utf16().chain([0]).collect())
                    .collect()
            })
            .collect()
    });
    labels
        .get(group as usize)
        .and_then(|list| list.get(i as usize))
        .map_or(std::ptr::null(), |s| s.as_ptr())
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub(super) struct OptionButton {
    pub area: Rect,
    pub id: i32,
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub(super) struct Layout {
    pub toolbar: Rect,
    pub options: Rect,
    pub popup: Rect,
    pub strength: Rect,
    pub buttons: [Rect; 13],
    pub choices: [OptionButton; 30],
    pub count: i32,
    pub controls: [Rect; 6],
    pub ui: f32,
    pub font_height: i32,
    pub item_height: i32,
}
impl Layout {
    pub fn options(&self) -> &[OptionButton] {
        &self.choices[..self.count as usize]
    }
    pub fn button(&self, p: Point) -> Option<i32> {
        self.buttons
            .iter()
            .position(|b| b.contains(p))
            .map(|i| i as i32)
    }
}
#[derive(Default)]
struct Row {
    x: i32,
    y: i32,
    right: i32,
    cell: i32,
    area: i32,
}
impl Row {
    fn reserve(&mut self, width: i32) -> Rect {
        let w = width.min(self.area - 2);
        if self.x + w > self.area - 1 && self.x > 1 {
            self.x = 1;
            self.y += self.cell
        }
        let r = xywh(self.x, self.y, w, self.cell);
        self.x += w;
        self.right = self.right.max(self.x);
        r
    }
}
impl Editor {
    pub fn layout(&mut self, work: Rect) -> Layout {
        let mut out = Layout::default();
        let sel = self.selection;
        if !sel.valid() {
            self.size_open = false;
            return out;
        }
        let mut area = self.bounds.intersect(work);
        if !area.valid() {
            area = self.bounds
        }
        let scale = self.scale;
        let ui = scale.min((area.w() as f32 / 500.).max(0.65));
        out.ui = ui;
        let size = |n: i32| (n as f32 * ui) as i32;
        out.font_height = size(12).max(10);
        out.item_height = size(18).max(16);
        let cell = size(32).min(area.w() - 2).max(20);
        let group = size(4).max(2);
        let single = area.w() >= 13 * cell + 2 + group * 2;
        let cols = if single {
            13
        } else {
            ((area.w() - 2) / cell).clamp(1, 12)
        };
        let height = ((12 + cols) / cols) * cell + 2;
        let width = cols * cell + 2 + if single { group * 2 } else { 0 };
        let gap = size(3).max(2);
        let mut row = Row {
            x: 1,
            y: 1,
            right: 1,
            cell,
            area: area.w(),
        };
        let mut add = |id, area| {
            out.choices[out.count as usize] = OptionButton { area, id };
            out.count += 1;
        };
        let tool = self.style.tool;
        let settings = tool != SELECT;
        let mut controls = [EMPTY; 6];
        if settings {
            if tool != TEXT {
                add(0, row.reserve(cell))
            }
            match tool {
                SHAPE => {
                    for id in 2..=5 {
                        add(id, row.reserve(cell))
                    }
                }
                ARROW => controls[5] = row.reserve(size(100).max(88)),
                MOSAIC => {
                    for id in 10..=13 {
                        add(id, row.reserve(cell))
                    }
                    controls[2] = row.reserve(size(120).max(100))
                }
                TEXT => {
                    for id in 7..=9 {
                        add(id, row.reserve(cell))
                    }
                    controls[0] = row.reserve(size(150).max(120));
                    controls[1] = row.reserve(size(60).max(54))
                }
                _ => (),
            }
            if !matches!(tool, MOSAIC | ERASER) {
                let swatch = size(12).max(9);
                let p = row.reserve(cell + 12 * swatch + 4);
                add(
                    44,
                    rect(p.left + 2, p.top + 3, p.left + cell - 2, p.bottom - 3),
                );
                for i in 0..24 {
                    let x = p.left + cell + (i % 12) * swatch;
                    let y = p.top + (i / 12) * (cell / 2);
                    add(20 + i, rect(x + 1, y + 2, x + swatch - 1, y + cell / 2 - 1))
                }
            }
        }
        let ow = if settings {
            area.w().min(row.right + 1)
        } else {
            0
        };
        let oh = if settings { row.y + cell + 1 } else { 0 };
        let total = height + if settings { gap + oh } else { 0 };
        let panel = lens_shot_toolbar(
            sel,
            area,
            width.max(ow),
            total,
            ((4. * scale) as i32).max(2),
        );
        let x = (sel.right - width).min(area.right - width).max(area.left);
        out.toolbar = xywh(x, panel.top, width, height);
        for i in 0..13 {
            let extra = if single {
                group * ((i >= 7) as i32 + (i >= 9) as i32)
            } else {
                0
            };
            out.buttons[i as usize] = xywh(
                x + 1 + (i % cols) * cell + extra,
                panel.top + 1 + (i / cols) * cell,
                cell,
                cell,
            )
        }
        if settings {
            out.options = xywh(
                x.min(area.right - ow).max(area.left),
                out.toolbar.bottom + gap,
                ow,
                oh,
            )
        }
        let place = |r: &mut Rect| {
            if r.valid() {
                *r = xywh(
                    out.options.left + r.left,
                    out.options.top + r.top,
                    r.w(),
                    r.h(),
                )
            }
        };
        for b in &mut out.choices {
            place(&mut b.area)
        }
        for r in &mut controls {
            place(r)
        }
        out.strength = controls[2];
        controls[2].right -= size(28).max(25);
        let visible = settings && !self.moving();
        if self.size_open && visible && tool != TEXT {
            let w = area.w().min(size(200).max(180));
            let h = cell + 8;
            let x = out.options.left.min(area.right - w).max(area.left);
            let mut y = out.options.bottom + 3;
            if y + h > area.bottom {
                y = area.top.max(out.toolbar.top - h - 3)
            }
            out.popup = xywh(x, y, w, h);
            controls[3] = xywh(x, y, w - 50, h);
            controls[4] = xywh(x + w - 48, y, 48, h)
        }
        if visible {
            let h = size(22).max(18);
            for (i, r) in controls.into_iter().enumerate() {
                if r.valid() {
                    out.controls[i] = xywh(
                        r.left + 2,
                        r.top + ((cell - h) / 2).max(1),
                        (r.w() - 4).max(1),
                        if matches!(i, 0 | 1 | 5) {
                            size(220).max(180)
                        } else {
                            h
                        },
                    )
                }
            }
        }
        out
    }
}

//! Quick paste and Island history have separate backing stores. Only the
//! nine appearance parameters and counts are available for quick paste.
use super::{canvas::*, *};

pub(super) const SCOPE: Id = "paste-appearance";
const FIELDS: &[(Id, i32, i32, i32)] = &[
    ("position", 0, 4, 0),
    ("material", 0, 3, 0),
    ("offsetX", -400, 400, 0),
    ("offsetY", -400, 400, 0),
    ("radius", 0, 28, 15),
    ("fontSize", 11, 18, 13),
    ("width", 260, 480, 316),
    ("opacity", 20, 100, 85),
    ("accent", 0, 0xffffff, 0x6769ee),
];
pub(super) fn valid(value: &Value) -> bool {
    value.as_object().is_some_and(|o| o.len() == FIELDS.len())
        && FIELDS.iter().all(|&(key, lo, hi, _)| {
            value[key]
                .as_i64()
                .is_some_and(|n| (i64::from(lo)..=i64::from(hi)).contains(&n))
        })
}
pub(super) fn shift(key: &str) -> Option<u32> {
    match key {
        "red" => Some(16),
        "green" => Some(8),
        "blue" => Some(0),
        _ => None,
    }
}
impl Ui {
    fn sample_count(&self) -> usize {
        self.state("link")["pasteLimit"]
            .as_u64()
            .unwrap_or(5)
            .clamp(1, 50) as usize
    }
    pub(super) fn select_sample(&mut self, index: usize) {
        if self.point.page == "clipboard"
            && self.point.tab == "appearance"
            && !self.hidden
            && self.prompt.is_none()
        {
            self.paste_sample = index.min(self.sample_count() - 1);
            self.focus = format!("sample/{}", self.paste_sample);
        }
    }
    pub(super) fn cycle_sample(&mut self, forward: bool) {
        let n = self.sample_count();
        let current = self.paste_sample.min(n - 1);
        self.select_sample((current + if forward { 1 } else { n - 1 }) % n);
    }
    pub(super) fn paste_wire(&self, key: Id, value: Value) -> Option<Value> {
        if !self.available(SCOPE, key) {
            return None;
        }
        let mut out = self.state(SCOPE).clone();
        if key == "reset" {
            for &(k, _, _, v) in FIELDS {
                out[k] = json!(v);
            }
        } else if let Some(bits) = shift(key) {
            let rgb = out["accent"].as_u64()?;
            let byte = value.as_u64().filter(|n| *n <= 255)?;
            out["accent"] = json!((rgb & !(255 << bits)) | (byte << bits));
        } else if FIELDS.iter().any(|field| field.0 == key) {
            out[key] = value;
        } else {
            return None;
        }
        valid(&out).then_some(out)
    }
}
impl Scene<'_> {
    pub fn paste_style(&mut self) {
        let data = self.ui.state(SCOPE);
        if !valid(data) {
            self.note(
                self.t("浮窗设置暂不可用", "Popup settings unavailable"),
                DIM,
            );
            return;
        }
        let numeric = |k: &str| data[k].as_u64().unwrap_or_default();
        let count = self.ui.sample_count();
        let selected = self.ui.paste_sample.min(count - 1);
        let samples = [
            self.t("示例文本", "Sample text"),
            self.t("周五会议", "Friday meeting"),
            self.t("本周计划", "Weekly plan"),
            self.t("初稿已更新", "Draft updated"),
            self.t("预订自习室", "Book study room"),
            self.t("准备材料", "Prepare notes"),
            self.t("周末骑行", "Weekend ride"),
        ];
        let b = self.row(262., "");
        self.label(
            rect(b.x + 16., b.y + 6., b.w - 140., 28.),
            self.t(
                "浮窗预览 · 点击示例后按 V、方向键或滚动滚轮",
                "Sample popup · Click, then use V, arrows or wheel",
            ),
            14.,
            DIM,
            false,
            0,
        );
        self.label(
            rect(b.right() - 122., b.y + 6., 106., 28.),
            &format!("{} / {count}", selected + 1),
            14.,
            TEXT,
            true,
            2,
        );
        let pitch = numeric("fontSize") as f32 + 19.;
        let width = (numeric("width") as f32).min(b.w - 28.);
        let height = 18. + pitch * count.min(5) as f32;
        let (x, y) = match numeric("position") {
            0 => (0.2, 0.38),
            1 => (0.76, 0.25),
            2 => (0.5, 0.5),
            3 => (0.5, 1.),
            _ => (1., 1.),
        };
        let left = b.x + 14.;
        let top = b.y + 39.;
        let free_x = b.w - width - 28.;
        let free_y = b.h - height - 51.;
        let offset = |key: &str| data[key].as_i64().unwrap_or_default() as f32;
        let r = rect(
            left + (free_x * x + offset("offsetX")).clamp(0., free_x),
            top + (free_y * y + offset("offsetY")).clamp(0., free_y),
            width,
            height,
        );
        let base = match numeric("material") {
            1 => 0x243056,
            2 => 0x434767,
            3 => 0x37384c,
            _ => 0x15151d,
        };
        let radius = numeric("radius") as f32;
        self.panel(
            r,
            radius,
            (((numeric("opacity") * 255 / 100) as u32) << 24) | base,
            EDGE,
        );
        let from = selected.saturating_sub(2).min(count.saturating_sub(5));
        let accent = numeric("accent") as u32;
        let bright =
            299 * (accent >> 16) + 587 * ((accent >> 8) & 255) + 114 * (accent & 255) > 135000;
        for (n, i) in (from..count).take(5).enumerate() {
            let line = rect(
                r.x + 10.,
                r.y + 9. + n as f32 * pitch,
                r.w - 20.,
                pitch - 2.,
            );
            let id = format!("sample/{i}");
            let hot = self.hit(line, &id, Control::PasteSample(i));
            self.fill(
                line,
                radius.min(9.),
                if selected == i {
                    0xff000000 | accent
                } else {
                    alpha(0x385577aa, hot)
                },
            );
            self.label(
                rect(line.x + 12., line.y, line.w - 24., line.h),
                &format!("{}   {}", i + 1, samples[i % samples.len()]),
                numeric("fontSize") as f32,
                if selected == i && bright {
                    0xff080912
                } else {
                    0xffffffff
                },
                false,
                0,
            );
            self.focus(line, &id, 8.);
        }
        self.select(
            SCOPE,
            "position",
            self.t("位置", "Position"),
            &[
                (json!(0), self.t("输入光标旁", "Text caret").into()),
                (json!(1), self.t("鼠标旁", "Pointer").into()),
                (json!(2), self.t("屏幕居中", "Center").into()),
                (json!(3), self.t("底部居中", "Bottom").into()),
                (json!(4), self.t("右下角", "Bottom right").into()),
            ],
        );
        // The paste host reserves 0 for no material.
        self.select(
            SCOPE,
            "material",
            self.t("材质", "Material"),
            &[
                (json!(1), self.t("液态玻璃", "Liquid glass").into()),
                (json!(2), self.t("磨砂玻璃", "Frosted").into()),
                (json!(3), self.t("亚克力", "Acrylic").into()),
                (json!(0), self.t("无材质", "None").into()),
            ],
        );
        for (key, cn, en, unit) in [
            ("offsetX", "水平偏移", "Horizontal offset", " DIP"),
            ("offsetY", "垂直偏移", "Vertical offset", " DIP"),
            ("width", "面板宽度", "Panel width", " px"),
            ("radius", "圆角", "Radius", " px"),
            ("fontSize", "文字大小", "Font size", " px"),
            ("opacity", "背景不透明度", "Opacity", "%"),
        ] {
            if let Some(&(_, lo, hi, _)) = FIELDS.iter().find(|v| v.0 == key) {
                self.range(SCOPE, key, self.t(cn, en), lo, hi, unit);
            }
        }
        self.section(&format!(
            "{}   ·   #{:06X}",
            self.t("高亮色", "Highlight"),
            numeric("accent")
        ));
        for (key, cn, en) in [
            ("red", "红", "Red"),
            ("green", "绿", "Green"),
            ("blue", "蓝", "Blue"),
        ] {
            self.range(SCOPE, key, self.t(cn, en), 0, 255, "");
        }
        self.action(
            SCOPE,
            "reset",
            self.t("浮窗外观", "Popup appearance"),
            self.t("恢复默认", "Reset"),
        );
    }
}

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
            self.paste_wheel = 0;
            self.paste_sample = index.min(self.sample_count() - 1);
            self.focus = format!("sample/{}", self.paste_sample);
        }
    }
    pub(super) fn cycle_sample(&mut self, forward: bool) {
        let n = self.sample_count();
        let current = self.paste_sample.min(n - 1);
        self.select_sample((current + if forward { 1 } else { n - 1 }) % n);
    }
    pub(super) fn scroll_samples(&mut self, delta: f32) {
        // Native input carries signed WM_MOUSEWHEEL deltas. One multi-notch
        // event and a stream of fractional notches must match the live picker.
        let total = self.paste_wheel.saturating_add(delta as i32);
        let steps = total / 120;
        if steps != 0 {
            let n = self.sample_count() as i32;
            let current = (self.paste_sample as i32).min(n - 1);
            self.select_sample((current - steps).rem_euclid(n) as usize);
        }
        self.paste_wheel = total % 120;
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
    fn paste_palette(&mut self, accent: u32) {
        const COLORS: [u32; 6] = [0x6769ee, 0x418cf6, 0x37bba5, 0xf4ba54, 0xf17884, 0xab75ef];
        let b = self.row(62., "");
        let step = ((b.w - 134.) / 6.).clamp(20., 41.);
        let active = self.ui.available(SCOPE, "accent");
        for (i, rgb) in COLORS.into_iter().enumerate() {
            let cell = rect(b.x + 10. + step * i as f32, b.mid() - 18., step, 36.);
            let id = format!("paste-preset/{i}");
            let hot = if active {
                self.hit(cell, &id, Control::Set(SCOPE, "accent", json!(rgb)))
            } else {
                0.
            };
            let radius = (step * 0.40).min(13.) + hot;
            let x = cell.x + step * 0.5;
            let dot = rect(x - radius, b.mid() - radius, 2. * radius, 2. * radius);
            if rgb == accent {
                self.panel(dot.pad(-3.), radius + 3., 0, ACCENT);
            }
            self.fill(dot, radius, 0xff000000 | rgb);
            if rgb == accent {
                self.glyph(
                    dot,
                    "\u{e73e}",
                    13.,
                    0xff000000 | lens_core::island::picker_colors(rgb).1,
                );
            }
            self.focus(dot, &id, radius);
        }
        self.panel(
            rect(b.right() - 112., b.mid() - 10., 20., 20.),
            6.,
            0xff000000 | accent,
            EDGE,
        );
        self.label(
            rect(b.right() - 86., b.y, 74., b.h),
            &format!("#{accent:06X}"),
            13.,
            TEXT,
            true,
            0,
        );
    }

    fn paste_preview(&mut self, accent: u32) {
        let ui = self.ui;
        let value = |k| ui.preview_value(SCOPE, k, 0);
        let count = ui.sample_count();
        let selected = ui.paste_sample.min(count - 1);
        let samples = [
            self.t("示例文本", "Sample text"),
            self.t("周五会议", "Friday meeting"),
            self.t("本周计划", "Weekly plan"),
            self.t("初稿已更新", "Draft updated"),
            self.t("预订自习室", "Book study room"),
            self.t("准备材料", "Prepare notes"),
            self.t("周末骑行", "Weekend ride"),
        ];
        let b = self.row(330., "");
        self.label(
            rect(b.x + 16., b.y + 6., b.w - 32., 28.),
            self.t(
                "浮窗预览 · 仅使用示例文本",
                "Popup preview · Sample text only",
            ),
            14.,
            DIM,
            true,
            0,
        );
        let stage = rect(b.x + 12., b.y + 40., b.w - 24., b.h - 88.);
        if stage.w < 64. {
            return;
        }
        self.gradient(stage, 12., 0xff5178c7, 0xff493365, 32.);
        self.label(
            rect(stage.x, stage.end() + 6., stage.w, 32.),
            self.t(
                "点选示例，按 V、方向键或滚动滚轮切换",
                "Click a sample, then use V, arrows or wheel",
            ),
            13.,
            DIM,
            false,
            1,
        );

        // Scale a synthetic desktop, not the user's desktop. Keep a fixed scale
        // as width and font change so the preview shows the actual difference.
        let scale = (stage.w / 504.).min((stage.h - 18.) / 260.);
        let font = value("fontSize");
        let pitch = (font + 20.) * scale;
        let width = value("width") * scale;
        let height = 70. * scale + pitch * count.min(5) as f32;
        let (x, y) = match value("position") as i32 {
            0 => (0.16, 0.38),
            1 => (0.76, 0.25),
            2 => (0.5, 0.5),
            3 => (0.5, 1.),
            _ => (1., 1.),
        };
        let area = stage.pad(8. * scale);
        let free_x = (area.w - width).max(0.);
        let free_y = (area.h - height).max(0.);
        let r = rect(
            area.x + (free_x * x + value("offsetX") * scale).clamp(0., free_x),
            area.y + (free_y * y + value("offsetY") * scale).clamp(0., free_y),
            width,
            height,
        );
        let material = value("material") as usize;
        let base = if material == 0 {
            0xff14151c
        } else {
            0xff080a19
        };
        let tint = [1., 0.66, 0.56, 0.45][material];
        let opacity = value("opacity") * tint / 100.;
        let radius = value("radius") * scale;
        self.panel(r, radius, alpha(base, opacity), 0x6fdeeaff);
        let placed = |x, y, w, h| rect(r.x + x * scale, r.y + y * scale, w * scale, h * scale);
        self.label(
            placed(16., 6., 114., 25.),
            self.t("剪贴板", "Clipboard"),
            13. * scale,
            0xfff1f1fb,
            true,
            0,
        );
        self.label(
            placed(value("width") - 105., 6., 88., 25.),
            &format!("{} / {count}", selected + 1),
            12. * scale,
            0xfff1f2fe,
            false,
            2,
        );
        let top = r.y + 36. * scale;
        let from = selected.saturating_sub(2).min(count.saturating_sub(5));
        let (highlight, ink, pale) = lens_core::island::picker_colors(accent);
        let inner = (radius * 0.55).min(10. * scale);
        for (n, i) in (from..count).take(5).enumerate() {
            let active = selected == i;
            let line = rect(
                r.x + 8. * scale,
                top + n as f32 * pitch + scale,
                r.w - if count > 5 { 24. } else { 17. } * scale,
                pitch - 2. * scale,
            );
            let id = format!("sample/{i}");
            let hot = self.hit(line.pad(-scale), &id, Control::PasteSample(i));
            let color = if active { 0xff000000 | ink } else { 0xffe7e8f2 };
            if active {
                self.fill(line, inner, 0xff000000 | highlight);
                self.fill(
                    rect(
                        line.x + 3. * scale,
                        line.mid() - 6.5 * scale,
                        2.5 * scale,
                        13. * scale,
                    ),
                    scale,
                    0xff000000 | if ink == 0 { ink } else { pale },
                );
            } else {
                self.fill(
                    line,
                    inner,
                    alpha(0x5910111c, if opacity < 0.47 { 0.8 } else { hot }),
                );
            }
            let chip = rect(
                line.x + 10. * scale,
                line.mid() - 10. * scale,
                24. * scale,
                20. * scale,
            );
            self.fill(
                chip,
                inner.min(5. * scale),
                if active {
                    if ink == 0 { 0x33ffffff } else { 0x3306070d }
                } else {
                    0xef303142
                },
            );
            self.label(chip, &(i + 1).to_string(), 12. * scale, color, true, 1);
            self.label(
                rect(line.x + 41. * scale, line.y, line.w - 48. * scale, line.h),
                samples[i % samples.len()],
                font * scale,
                color,
                active,
                0,
            );
            self.focus(line, &id, inner);
        }
        if count > 5 {
            let track = rect(
                r.right() - 9.5 * scale,
                top + 4. * scale,
                2.5 * scale,
                pitch * 5. - 8. * scale,
            );
            let thumb = (track.h * 5. / count as f32).max(18. * scale);
            self.fill(track, 1.5, 0x22ffffff);
            self.fill(
                rect(
                    track.x,
                    track.y + (track.h - thumb) * from as f32 / (count - 5) as f32,
                    track.w,
                    thumb,
                ),
                1.5,
                0xd9000000 | pale,
            );
        }
        self.line(
            r.x + 15. * scale,
            r.end() - 31. * scale,
            r.right() - 15. * scale,
            r.end() - 31. * scale,
            0x22ffffff,
            1.,
        );
        self.label(
            rect(r.x, r.end() - 29. * scale, r.w, 24. * scale),
            self.t(
                "V / 滚轮切换 · 松开粘贴 · Esc 取消",
                "V / scroll · Release to paste · Esc",
            ),
            11. * scale,
            0xffe1e4f4,
            false,
            1,
        );
    }
    pub fn paste_style(&mut self) {
        let data = self.ui.state(SCOPE);
        if !valid(data) {
            self.note(
                self.t("浮窗设置暂不可用", "Popup settings unavailable"),
                DIM,
            );
            return;
        }
        let main = self.main;
        let start = self.y;
        let wide = main.w >= 896. && self.body.h >= 458.;
        if wide {
            // Keep the sample visible while scrolling through the sliders.
            self.main.w = (main.w * 0.46).min(588.);
            self.y = start.max(self.body.y + 5.);
        }
        let channel = |key| self.ui.preview_value(SCOPE, key, 0) as u32;
        let accent = (channel("red") << 16) | (channel("green") << 8) | channel("blue");
        self.paste_preview(accent);
        self.paste_palette(accent);
        if wide {
            self.y = start;
            self.main.x = self.main.right() + 16.;
            self.main.w = main.right() - self.main.x;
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
            accent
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
        self.main = main;
    }
}

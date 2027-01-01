//! Ordered expanded widgets use the host's historical integer layout codes.
//! ID 2 (focus) is reserved. Only the six widgets shipped by the host are editable.
use super::{canvas::*, *};
use lens_core::pages::{decode_layout, encode_layout as encode};
const ISLAND: Id = "dynamicIsland";
const WIDGETS: &[(u32, Id, Id, Id)] = &[
    (0, "music", "音乐", "Music"),
    (1, "calendar-weather", "日历天气", "Calendar"),
    (4, "todos", "待办事项", "To-dos"),
    (5, "clock", "时间", "Clock"),
    (3, "system", "性能", "Performance"),
    (6, "countdown", "倒数日", "Countdown"),
];
pub(super) fn section(name: &str) -> Option<Id> {
    WIDGETS.iter().find(|w| w.1 == name).map(|w| w.1)
}
// Older profiles may have a hidden focus widget. Match the host projection
// without writing the normalized layout while browsing.
fn visible(code: u32) -> Option<Vec<u32>> {
    let mut ids = decode_layout(code)?;
    let had_items = !ids.is_empty();
    ids.retain(|id| *id != 2);
    if ids.is_empty() && had_items {
        ids.push(0);
    }
    Some(ids)
}
type GalleryCard = (Id, Id, Id, Id, f32);
fn gallery(widget: Id) -> (Id, &'static [GalleryCard]) {
    if widget == "clock" {
        (
            "clockStyle",
            &[
                ("simple", "clock-simple", "简约时间", "Simple", 400. / 288.),
                (
                    "progress",
                    "clock-progress",
                    "时间进度",
                    "Progress",
                    400. / 288.,
                ),
                (
                    "digital",
                    "clock-digital",
                    "数码时钟",
                    "Digital",
                    400. / 288.,
                ),
                ("date", "clock-date", "大字日期", "Large date", 400. / 288.),
                ("flip", "clock-flip", "翻页时钟", "Flip", 400. / 288.),
                ("pixel", "clock-pixel", "像素时钟", "Pixel", 400. / 288.),
            ],
        )
    } else {
        (
            "calendarStyle",
            &[
                (
                    "default",
                    "calendar-weather",
                    "日历天气",
                    "Calendar",
                    359. / 173.,
                ),
                (
                    "chinese-almanac",
                    "calendar-chinese-almanac",
                    "中华万年历",
                    "Almanac",
                    1.,
                ),
            ],
        )
    }
}
impl Ui {
    pub(super) fn drop_widget(&mut self, index: usize, x: f32, y: f32) -> Option<Action> {
        let Control::Reorder(to) = self.find(x, y)?.action else {
            return None;
        };
        if self.point.page != ISLAND || self.point.tab != "expanded" || index == to {
            return None;
        }
        let mut ids = visible(
            self.state(ISLAND)["expandedLayout"]
                .as_u64()?
                .try_into()
                .ok()?,
        )?;
        if index >= ids.len() || to >= ids.len() {
            return None;
        }
        let moved = ids.remove(index);
        ids.insert(to, moved);
        self.dispatch(ISLAND, "expandedLayout", json!(encode(&ids)))
    }
}
impl Scene<'_> {
    pub fn expanded_widgets(&mut self) {
        let state = self.ui.state(ISLAND);
        let Some(ids) = state["expandedLayout"]
            .as_u64()
            .and_then(|v| u32::try_from(v).ok())
            .and_then(visible)
        else {
            self.note(
                self.t(
                    "无法识别当前组件布局，未修改原设置。",
                    "The widget layout is unavailable. Settings were left unchanged.",
                ),
                DIM,
            );
            return;
        };
        let ready = !self.ui.busy(ISLAND);
        let current = self.ui.point.style;
        let gap = 6.;
        let width = (self.main.w + gap) / 6. - gap;
        for (i, &(_, key, cn, en)) in WIDGETS.iter().enumerate() {
            self.button(
                rect(self.main.x + i as f32 * (width + gap), self.y, width, 35.),
                &format!("style/{key}"),
                self.t(cn, en),
                Control::Style(key),
                current == key,
                true,
            );
        }
        self.y += 44.;
        self.style_sample(current);
        match current {
            "music" => {
                let b = self.row(56., self.t("滚动歌词", "Scrolling lyrics"));
                self.button(
                    rect(b.right() - 157., b.mid() - 17., 137., 34.),
                    "lyrics/link",
                    self.t("设置", "Settings"),
                    Control::Open(ISLAND, "lyrics"),
                    false,
                    true,
                );
            }
            "todos" => {
                let b = self.row(56., self.t("待办看板", "Task board"));
                self.button(
                    rect(b.right() - 157., b.mid() - 17., 137., 34.),
                    "board/link",
                    self.t("管理待办", "Manage tasks"),
                    Control::Open("todayTodo", "board"),
                    false,
                    true,
                );
            }
            "countdown" => {
                self.island_style_choice(current);
                if state["countdownDate"].is_u64() {
                    self.edit_row(
                        ISLAND,
                        "countdownDate",
                        self.t("倒数日日期", "Countdown date"),
                    );
                }
            }
            "clock" | "calendar-weather" => self.style_gallery(current),
            _ => {}
        }
        self.section(&format!(
            "{}  {} / 5",
            self.t("展开态组件", "Expanded widgets"),
            ids.len()
        ));
        let order = ids
            .iter()
            .copied()
            .chain(WIDGETS.iter().map(|w| w.0).filter(|id| !ids.contains(id)));
        for (index, id) in order.enumerate() {
            let Some(&(_, key, cn, en)) = WIDGETS.iter().find(|w| w.0 == id) else {
                continue;
            };
            let active = index < ids.len();
            let b = self.row(56., "");
            if active && ready && ids.len() > 1 {
                let id = format!("layout/{key}/drag");
                let f = self.hit(b, &id, Control::Reorder(index));
                let dragging = matches!(
                    self.ui.pressed.as_ref().map(|h| &h.action),
                    Some(Control::Reorder(_))
                );
                if f > 0. || dragging && self.ui.over == id {
                    self.panel(
                        b,
                        13.,
                        alpha(0x389390ff, f),
                        if dragging { ACCENT } else { EDGE },
                    );
                }
                self.glyph(rect(b.x + 3., b.y, 18., b.h), "\u{e700}", 11., DIM);
            }
            let rank = if active {
                (index + 1).to_string()
            } else {
                "·".to_owned()
            };
            self.label(
                rect(b.x + 19., b.y, 32., b.h),
                &rank,
                16.,
                if active { GOOD } else { DIM },
                true,
                1,
            );
            self.label(
                rect(b.x + 55., b.y, b.w - 345., b.h),
                self.t(cn, en),
                15.,
                TEXT,
                active,
                0,
            );
            if active {
                for (i, dir, cn, en) in [(0, -1, "上移", "Up"), (1, 1, "下移", "Down")] {
                    let mut next = ids.clone();
                    let target = index.checked_add_signed(dir).filter(|n| *n < ids.len());
                    if let Some(n) = target {
                        next.swap(index, n)
                    }
                    self.button(
                        rect(b.right() - 274. + i as f32 * 81., b.mid() - 17., 75., 34.),
                        &format!("layout/{key}/{i}"),
                        self.t(cn, en),
                        Control::Set(ISLAND, "expandedLayout", json!(encode(&next))),
                        false,
                        ready && target.is_some(),
                    );
                }
            }
            let mut next = ids.clone();
            if active {
                next.remove(index);
            } else if next.len() < 5 {
                next.push(id);
            }
            self.button(
                rect(b.right() - 111., b.mid() - 17., 94., 34.),
                &format!("layout/{key}/toggle"),
                if active {
                    self.t("移除", "Remove")
                } else {
                    self.t("添加", "Add")
                },
                Control::Set(ISLAND, "expandedLayout", json!(encode(&next))),
                !active,
                ready && (active || ids.len() < 5),
            );
        }
        if state["running"] == true && state["expanded"].is_boolean() {
            if state["expanded"] == true {
                self.action(
                    ISLAND,
                    "collapse",
                    self.t("灵动岛", "Island"),
                    self.t("收起", "Collapse"),
                );
            } else {
                self.action(
                    ISLAND,
                    "expand",
                    self.t("灵动岛", "Island"),
                    self.t("展开", "Expand"),
                );
            }
        }
    }
    // All alternatives are visible before a style is chosen. Browsing a
    // category never enables a widget or sends a preview command to the host.
    fn style_gallery(&mut self, widget: Id) {
        let (key, cards) = gallery(widget);
        let per_row = if cards.len() == 2 {
            2
        } else if self.main.w < 870. {
            3
        } else {
            6
        };
        let width = (self.main.w + 8.) / per_row as f32 - 8.;
        let suffix = self.t("", "-en");
        let current = self.ui.state(ISLAND)[key].as_str().unwrap_or(cards[0].0);
        for (i, &(value, asset, cn, en, ratio)) in cards.iter().enumerate() {
            let b = rect(
                self.main.x + (width + 8.) * (i % per_row) as f32,
                self.y,
                width,
                137.,
            );
            let id = format!("choice/{ISLAND}/{key}/{i}");
            let active = current == value;
            let hot = if self.ui.busy(ISLAND) {
                0.
            } else {
                self.hit(b, &id, Control::Set(ISLAND, key, json!(value)))
            };
            self.panel(b, 14., SURFACE, if active { ACCENT } else { EDGE });
            if hot > 0. {
                self.fill(b, 14., alpha(0x329394f9, hot));
            }
            let height = ((width - 16.) / ratio).min(92.);
            let w = height * ratio;
            let sample = rect(
                b.x + (width - w) / 2.,
                b.y + 55. - height / 2. - 2. * hot,
                w,
                height,
            );
            let inset = if asset == "calendar-weather" { 6. } else { 0. };
            let radius = (height * 0.135).min(13.);
            self.fill(sample, radius, 0xff000000);
            let inner = sample.pad(inset);
            let picture = rect(
                sample.x + (w - inner.h * ratio) / 2.,
                inner.y,
                inner.h * ratio,
                inner.h,
            );
            self.round_sample(
                picture,
                &format!("island-styles/{asset}{suffix}.png"),
                (radius - 1.8 * inset).max(2.),
            );
            self.label(
                rect(b.x + 8., b.y + 105., width - 16., 24.),
                self.t(cn, en),
                14.,
                if active { ACCENT } else { TEXT },
                active,
                1,
            );
            self.focus(b, &id, 14.);
            if i % per_row + 1 == per_row {
                self.y += 145.;
            }
        }
    }
    // Decode the same style IDs as the island. The bundled calendar and
    // clock frames are outputs of the native renderer with fixed test data.
    fn style_sample(&mut self, key: Id) {
        let settings = self.ui.state(ISLAND);
        let violet = key == "countdown" && settings["countdownStyle"] == "violet";
        let (asset, ratio, tagline) = match key {
            "music" => (
                "music",
                232. / 144.,
                self.t("封面与滚动歌词", "Artwork and lyrics"),
            ),
            "todos" => ("todos", 278. / 173., self.t("今日清单", "Today's list")),
            "system" => (
                "system",
                276. / 144.,
                self.t("系统负载与外设电量", "System and batteries"),
            ),
            "countdown" => (
                "countdown",
                200. / 144.,
                if violet {
                    self.t("紫色", "Violet")
                } else {
                    self.t("标准", "Standard")
                },
            ),
            "clock" | "calendar-weather" => {
                let (field, cards) = gallery(key);
                let active = settings[field].as_str().unwrap_or_default();
                let &(_, asset, cn, en, ratio) =
                    cards.iter().find(|c| c.0 == active).unwrap_or(&cards[0]);
                (
                    asset,
                    ratio,
                    if asset == "calendar-weather" {
                        self.t("月历与天气", "Month and weather")
                    } else {
                        self.t(cn, en)
                    },
                )
            }
            _ => return,
        };
        let &(_, _, name, english) = WIDGETS.iter().find(|item| item.1 == key).unwrap();
        let height = if self.small { 148. } else { 166. };
        let box_rect = self.row(height + 24., "");
        let left = box_rect.x + 21.;
        let space = box_rect.w - 176.;
        let h = height.min((space - 28.) / ratio);
        let w = ratio * h;
        let x = box_rect.right() - w - (space - w) * 0.45;
        let outer = rect(x.round(), box_rect.mid() - h / 2., w, h);
        let width = outer.x - left - 8.;
        let label_y = box_rect.mid() - 17.;
        let tile = rect(left, label_y - 35., 28., 28.);
        if key == "countdown" {
            self.gradient(tile, 8., 0xffffae59, 0xffe04e67, 60.);
            self.glyph(tile, "\u{e787}", 16., 0xffffffff);
        } else {
            self.round_sample(tile, &format!("icons/island-expanded/{key}.png"), 7.);
        }
        self.label(
            rect(left + 37., tile.y, width - 37., 28.),
            self.t("样式预览", "Preview"),
            13.,
            DIM,
            false,
            0,
        );
        self.label(
            rect(left, label_y, width, 32.),
            self.t(name, english),
            20.,
            WHITE,
            true,
            0,
        );
        self.label(
            rect(left, label_y + 33., width, 24.),
            tagline,
            14.,
            DIM,
            false,
            0,
        );
        let radius = (h * 0.155).min(25.);
        self.fill(outer, radius, 0xff000000);
        match key {
            "music" => self.preview_song(outer),
            "countdown" => self.preview_countdown(outer, violet),
            _ => {
                let suffix = self.t("", "-en");
                let inset = if matches!(asset, "calendar-weather" | "system" | "todos") {
                    11.
                } else {
                    0.
                };
                let path = format!("island-styles/{asset}{suffix}.png");
                let inner = outer.pad(inset);
                let w = inner.h * ratio;
                self.round_sample(
                    rect(outer.x + (outer.w - w) / 2., inner.y, w, inner.h),
                    &path,
                    (radius - inset * 1.8).max(2.),
                );
            }
        }
        self.panel(outer, radius, 0, 0x42dae6ff);
    }
    fn round_sample(&mut self, r: Box2, path: &str, radius: f32) {
        self.frame.commands.push(Draw::Image {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            path: path.to_owned(),
            radius,
            reflection: None,
        })
    }

    fn preview_song(&mut self, b: Box2) {
        let cx = b.x + b.w / 2.;
        let title = self.t("林间来信", "Forest Letters");
        let w = if title.is_ascii() { 120. } else { 96. };
        self.round_sample(
            rect(cx - w / 2., b.y + 12., 24., 24.),
            "island-preview/cover.png",
            5.,
        );
        self.label(
            rect(cx - w / 2. + 31., b.y + 10., w - 25., 28.),
            title,
            14.,
            0xffd4d9dc,
            false,
            0,
        );
        let current = self.t("晴光落在窗台", "Sunlight at the window");
        let next = self.t("云影慢慢走远", "Clouds drift away");
        self.label(
            rect(b.x + 9., b.mid() - 29., b.w - 18., 32.),
            current,
            18.,
            0xff95ddd9,
            true,
            1,
        );
        self.label(
            rect(b.x + 9., b.mid() + 4., b.w - 18., 25.),
            next,
            14.,
            0xffb0b7bd,
            false,
            1,
        );
        for (i, h) in [6., 13., 19., 10., 6.].iter().copied().enumerate() {
            self.fill(
                rect(
                    cx + (i as f32 - 2.) * 6. - 1.5,
                    b.end() - 20. - h / 2.,
                    3.,
                    h,
                ),
                1.5,
                0xff95ddd9,
            );
        }
    }
    fn preview_countdown(&mut self, b: Box2, violet: bool) {
        let accent = if violet { 0xffc4a3ff } else { 0xffff7868 };
        let title = self.t("新年", "New Year");
        let cx = b.x + b.w / 2.;
        let w = if title.is_ascii() { 100. } else { 58. };
        self.glyph(
            rect(cx - w / 2., b.y + 12., 21., 26.),
            "\u{e787}",
            17.,
            accent,
        );
        self.label(
            rect(cx - w / 2. + 25., b.y + 12., w, 26.),
            title,
            16.,
            accent,
            true,
            0,
        );
        let days = self.t("天", "days");
        let left = cx - if days.is_ascii() { 63. } else { 54. };
        self.label(
            rect(left, b.mid() - 45., 88., 84.),
            "26",
            63.,
            0xffffffff,
            true,
            1,
        );
        self.label(
            rect(left + 88., b.mid() + 3., 52., 28.),
            days,
            16.,
            0xffccccce,
            true,
            0,
        );
        self.label(
            rect(b.x, b.end() - 38., b.w, 25.),
            self.t("2028.01.01  ·  周六", "2028.01.01  ·  Sat"),
            14.,
            0xffb3b3b8,
            false,
            1,
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn host_codes_are_canonical_and_hidden_focus_is_never_offered() {
        let mut count = 0;
        for code in 0..=11032 {
            if let Some(ids) = visible(code) {
                if decode_layout(code).is_some_and(|items| items.contains(&2)) {
                    assert!(!ids.contains(&2));
                    continue;
                }
                assert!(!ids.contains(&2));
                assert!(ids.len() <= 5);
                assert_eq!(encode(&ids), code);
                count += 1;
            }
        }
        // 6P0 + ... + 6P5
        assert_eq!(count, 1237);
        assert_eq!(visible(encode(&[2])), Some(vec![0]));
        assert_eq!(visible(encode(&[1, 2, 5])), Some(vec![1, 5]));
        for (ids, code) in [
            (&[0, 1][..], 8),
            (&[5][..], 1302),
            (&[6][..], 4424),
            (&[0, 1, 3, 4, 5][..], 3706),
        ] {
            assert_eq!(encode(ids), code);
        }
    }
}

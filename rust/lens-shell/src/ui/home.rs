use super::{canvas::*, protocol::WIDGETS, *};

impl Ui {
    /// Search input and keyboard activation may precede the next WM_PAINT.
    /// Always resolve both the painted cards and Enter from current state.
    pub(super) fn matching_cards(&self) -> Vec<(Id, Id, Id)> {
        let widgets = self.point.page == "widgets";
        let search = self.point.query.to_lowercase();
        let matches = |page: &str, words: &[&str]| {
            let flag = self.enabled(page);
            let ok = match self.point.filter {
                1 => flag == Some(true),
                2 => flag == Some(false),
                _ => true,
            };
            ok && (search.is_empty()
                || words
                    .iter()
                    .any(|word| word.to_lowercase().contains(&search)))
        };
        let mut cards = Vec::new();
        if !widgets {
            for (item, meta) in catalog::CARDS.iter().zip(self.catalog.iter()) {
                if meta["hidden"] == true {
                    continue;
                }
                let alias_match = meta["aliases"].as_array().is_some_and(|v| {
                    v.iter().any(|a| {
                        a.as_str()
                            .is_some_and(|s| s.to_lowercase().contains(&search))
                    })
                });
                if matches(
                    item.id,
                    &[
                        item.id,
                        item.title[0],
                        item.title[1],
                        item.description[0],
                        item.description[1],
                        if alias_match { &search } else { "" },
                    ],
                ) {
                    let title = if item.id == "dock" {
                        self.t("Dock 栏", "Dock")
                    } else {
                        self.t(item.title[0], item.title[1])
                    };
                    let desc = if item.id == "bongoCat" {
                        self.t("互动桌面伙伴", "Interactive desktop pet")
                    } else if item.caption[0].is_empty() {
                        self.t(item.description[0], item.description[1])
                    } else {
                        self.t(item.caption[0], item.caption[1])
                    };
                    cards.push((item.id, title, desc));
                }
            }
        }
        if widgets || !search.is_empty() {
            for &(id, cn, en, short, long) in WIDGETS {
                if matches(id, &[id, cn, en, short, long]) {
                    cards.push((id, self.t(cn, en), self.t(short, long)));
                }
            }
        }
        cards
    }
}

pub(super) fn is_middle_search(query: &str) -> bool {
    let q = query.trim().to_ascii_lowercase();
    !q.is_empty()
        && (q.contains("中键")
            || q.contains("中鍵")
            || q.contains("滚轮键")
            || q.contains("middle"))
}

fn icon(id: &str) -> (&'static str, u32, u32) {
    match id {
        "taskbar" => ("\u{e7f4}", 0xff63c9ff, 0xff2865ec),
        "systemGlass" => ("\u{e8b9}", 0xff59bdd4, 0xff187eaa),
        "organizer" => ("\u{e8b7}", 0xffffcf75, 0xffe68b20),
        "icons" => ("\u{ed1a}", 0xfff59095, 0xffc64783),
        "mifi" => ("\u{e701}", 0xff47c7ed, 0xff296be0),
        "link" => ("\u{e71b}", 0xff65accd, 0xff664eca),
        "widgets" => ("\u{e80a}", 0xffac8df7, 0xff7543da),
        "bongoCat" => ("\u{e76e}", 0xffffb969, 0xffce6579),
        "clipboard" => ("\u{e7c3}", 0xffb890fb, 0xff8748bd),
        "dock" => ("\u{e821}", 0xff609fff, 0xff495ad9),
        "dynamicIsland" => ("\u{e7f6}", 0xff9a88f4, 0xff53459d),
        "weather" => ("\u{e706}", 0xff76cfff, 0xff2186e7),
        "calendar" => ("\u{e787}", 0xffff8b92, 0xffcb306f),
        "almanac" => ("\u{ecca}", 0xffcc96fc, 0xff8148cf),
        "music" => ("\u{e8d6}", 0xffff88be, 0xffbd357e),
        "spectrum" => ("\u{e9d9}", 0xff5889eb, 0xff7541dd),
        "todayTodo" => ("\u{e73a}", 0xff6eb9f0, 0xff384fd1),
        "moments" => ("\u{eb9f}", 0xfff9a660, 0xffec5975),
        "countdown" => ("\u{e823}", 0xff779ef9, 0xff7945d7),
        "performance" => ("\u{e9d9}", 0xff5fcadf, 0xff23859e),
        _ => ("\u{e917}", 0xfffea65e, 0xffed5b50),
    }
}
impl Scene<'_> {
    pub fn shell(&mut self) {
        let pane = self.ui.state("homeBackdrop");
        let confirmed = pane["transparency"].as_u64().unwrap_or(100).min(100) as f32;
        let dragging = self
            .ui
            .pressed
            .as_ref()
            .is_some_and(|h| h.id == "range/homeBackdrop/transparency");
        let opacity = if dragging {
            self.ui.draft.map_or(confirmed, |x| x as f32)
        } else {
            confirmed
        };
        let radius = if self.ui.is_maximized {
            0.
        } else {
            WINDOW_RADIUS
        };
        let base = if self.light { 0xffe8f0fc } else { 0xff10121c };
        let backdrop = rect(0., 0., self.w, self.h);
        // At 100% the DWM surface alone supplies the backdrop. Only acrylic
        // adds the tinted layer specified by the original page theme.
        self.fill(backdrop, radius, alpha(base, (100. - opacity) / 100.));
        if pane["material"] == "acrylic" {
            self.fill(
                backdrop,
                radius,
                alpha(
                    if self.light { 0x78f7f8ff } else { 0x63161f34 },
                    opacity / 100.,
                ),
            );
        }
        if radius > 0. {
            // A single inset rim. No opaque window frame at the outer corners.
            self.panel(
                backdrop.pad(0.75),
                radius - 0.75,
                0,
                if self.light { 0x9bffffff } else { 0x57edf4ff },
            );
        }
        // Keep the workspace itself clear. Dark and light panels only sit
        // behind controls which need contrast against the user's wallpaper.
        let pad = if self.small { 5. } else { 8. };
        self.panel(
            rect(pad, 10., self.side - 2. * pad, self.h - 20.),
            22.,
            SURFACE,
            EDGE,
        );
        self.panel(rect(self.w - 148., 4., 138., 36.), 16., SURFACE, EDGE);
        self.hit(rect(0., 0., self.w - 152., 43.), "drag", Control::Drag);
        self.image(
            rect(if self.small { 18. } else { 23. }, 23., 32., 32.),
            "lume-prism.png",
        );
        if !self.small {
            self.label(
                rect(65., 21., self.side - 65., 36.),
                "Lens",
                22.,
                WHITE,
                true,
                0,
            );
        }
        for (i, (symbol, action)) in [
            ("\u{e921}", Control::Min),
            (
                if self.ui.is_maximized {
                    "\u{e923}"
                } else {
                    "\u{e922}"
                },
                Control::Max,
            ),
            ("\u{e8bb}", Control::Close),
        ]
        .into_iter()
        .enumerate()
        {
            let r = rect(self.w - 143. + i as f32 * 43., 8., 39., 31.);
            let key = format!("window/{i}");
            let hover = self.hit(r, &key, action);
            self.fill(
                r,
                8.,
                alpha(if i == 2 { 0xffd74851 } else { 0x2eafbaff }, hover),
            );
            self.glyph(r, symbol, 12., TEXT);
            self.focus(r, &key, 8.);
        }
        let first = if self.h < 556. { 72. } else { 90. };
        let step = if self.h < 570. { 42. } else { 50. };
        for (i, (page, tab, symbol, cn, en)) in [
            ("home", "", "\u{e80f}", "桌面美化", "Desktop"),
            ("widgets", "", "\u{e80a}", "桌面组件", "Widgets"),
            ("dock", "", "\u{e821}", "Dock 栏", "Dock"),
            ("dynamicIsland", "", "\u{e7f6}", "灵动岛", "Island"),
            ("taskbar", "", "\u{e7f4}", "任务栏", "Taskbar"),
            (
                "applicationSettings",
                "background",
                "\u{e790}",
                "背景",
                "Background",
            ),
            (
                "applicationSettings",
                "general",
                "\u{e713}",
                "设置",
                "Settings",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let y = if i < 2 {
                first + i as f32 * step
            } else if i < 5 {
                first + i as f32 * step + 27.
            } else {
                self.h - 24. - (7 - i) as f32 * step
            };
            if i == 2 {
                self.line(23., y - 15., self.side - 23., y - 15., EDGE, 1.);
            }
            let r = rect(
                if self.small { 12. } else { 14. },
                y,
                self.side - if self.small { 24. } else { 28. },
                step - 6.,
            );
            let id = format!("nav/{page}/{tab}");
            let selected = self.ui.point.page == page
                && (tab.is_empty() || (tab == "background") == (self.ui.point.tab == "background"));
            let hot = self.hit(r, &id, Control::Open(page, tab));
            let f = self.tween(&format!("selected/{id}"), if selected { 1. } else { 0. });
            if hot > 0. {
                self.fill(r, 13., alpha(TILE, hot));
            }
            if f > 0.001 {
                self.gradient(r, 13., alpha(0xce5a6eea, f), alpha(0xb45e6acc, f), 15.);
                self.panel(r, 13., 0, alpha(0x4fbdc8ff, f));
            }
            let tint = if selected { 0xffffffff } else { DIM };
            self.glyph(
                rect(r.x + if self.small { 0. } else { 6. }, r.y, 44., r.h),
                symbol,
                18.,
                tint,
            );
            if !self.small {
                self.label(
                    rect(r.x + 51., y, r.w - 53., r.h),
                    self.t(cn, en),
                    16.,
                    tint,
                    selected,
                    0,
                );
            }
            self.focus(r, &id, 12.);
        }
    }
    pub fn heading(&mut self, title: &str, can_back: bool) {
        let b = self.main;
        let two_rows = !can_back
            || matches!(
                self.ui.point.page,
                "dock" | "dynamicIsland" | "applicationSettings"
            );
        self.panel(
            rect(
                b.x - 8.,
                b.y - 5.,
                b.w + 16.,
                if two_rows { 106. } else { 54. },
            ),
            18.,
            SURFACE,
            EDGE,
        );
        let shift = if can_back { 46. } else { 0. };
        if can_back {
            let r = rect(b.x, b.y + 3., 35., 35.);
            let fade = self.hit(r, "back", Control::Back);
            self.fill(r, 11., alpha(0x3a97a2d9, 0.48 + fade * 0.52));
            self.glyph(r, "\u{e72b}", 16., WHITE);
            self.focus(r, "back", 11.);
        }
        self.label(
            rect(b.x + shift + 5., b.y, b.w - shift - 143., 42.),
            title,
            if self.small { 23. } else { 27. },
            WHITE,
            true,
            0,
        );
    }
    fn search(&mut self) {
        let b = self.main;
        let width = if self.small {
            214.
        } else {
            (b.w * 0.34).clamp(232., 340.)
        };
        let r = rect(b.right() - width, b.y + 2., width, 39.);
        let hot = self.hit(r, "search", Control::Search);
        self.panel(
            r,
            14.,
            if self.light { 0xaaffffff } else { 0x72090913 },
            alpha(0x64a0aef5, 0.38 + 0.62 * hot),
        );
        self.glyph(rect(r.x + 7., r.y, 32., r.h), "\u{e721}", 15., DIM);
        let entered = &self.ui.point.query;
        let placeholder = self.t("搜索模块和组件", "Search");
        let text = if entered.is_empty() {
            placeholder
        } else {
            entered.as_str()
        };
        self.label(
            rect(r.x + 39., r.y, r.w - 80., r.h),
            text,
            14.,
            if entered.is_empty() { DIM } else { TEXT },
            false,
            0,
        );
        if !entered.is_empty() {
            let clear = rect(r.right() - 34., r.y + 4., 30., r.h - 8.);
            self.hit(clear, "clear", Control::Clear);
            self.glyph(clear, "\u{e711}", 12., TEXT);
            self.focus(clear, "clear", 8.);
        } else {
            self.label(
                rect(r.right() - 60., r.y, 50., r.h),
                "Ctrl+F",
                12.,
                SUB,
                false,
                1,
            );
        }
        self.focus(r, "search", 14.);
    }
    pub fn home(&mut self) {
        let widgets = self.ui.point.page == "widgets";
        self.heading(
            if widgets {
                self.t("桌面组件", "Widgets")
            } else {
                self.t("桌面美化", "Desktop")
            },
            false,
        );
        self.search();
        let b = self.main;
        let y = b.y + 60.;
        for (i, (cn, en)) in [
            ("全部", "All"),
            ("已开启", "Enabled"),
            ("未开启", "Disabled"),
        ]
        .into_iter()
        .enumerate()
        {
            let r = rect(b.x + i as f32 * 91., y, 83., 33.);
            self.button(
                r,
                &format!("filter/{i}"),
                self.t(cn, en),
                Control::Filter(i as u8),
                self.ui.point.filter == i as u8,
                true,
            );
        }
        let mut cards = self.ui.matching_cards();
        self.label(
            rect(b.right() - 120., y, 120., 34.),
            &format!("{} {}", cards.len(), self.t("项", "items")),
            14.,
            DIM,
            false,
            2,
        );
        self.start_body(y + 49.);
        let gap = if self.small { 12. } else { 17. };
        let hero = !widgets && self.ui.point.query.is_empty() && self.ui.point.filter == 0;
        if hero {
            let width = (b.w - gap) * 0.5;
            let height = (self.h * 0.223).clamp(154., 201.);
            for (i, (id, title, desc)) in cards.drain(..2).enumerate() {
                self.card(
                    rect(b.x + i as f32 * (width + gap), self.y, width, height),
                    id,
                    title,
                    desc,
                    true,
                )
            }
            self.y += height + gap;
        }
        let n = if b.w >= 1210. {
            4
        } else if b.w >= 822. {
            3
        } else {
            2
        };
        let wide = hero && b.w >= 822.;
        let height = if self.small {
            99.
        } else {
            (self.h * 0.143).clamp(104., 140.)
        };
        if cards.is_empty() && !hero {
            self.label(
                rect(b.x, self.y + 40., b.w, 56.),
                self.t("没有匹配的模块", "No results"),
                16.,
                DIM,
                false,
                1,
            );
        }
        let mut col = 0;
        for (i, (id, title, desc)) in cards.iter().copied().enumerate() {
            let count = if wide { 3 } else { n };
            let width = (b.w - (count - 1) as f32 * gap) / count as f32;
            let r = rect(b.x + col as f32 * (width + gap), self.y, width, height);
            self.card(r, id, title, desc, false);
            col += 1;
            if col == count || i + 1 == cards.len() {
                self.y += height + if i + 1 == cards.len() { 0. } else { gap };
                col = 0;
            }
        }
    }
    fn card(&mut self, r: Box2, id: Id, title: &str, desc: &str, large: bool) {
        let name = format!("card/{id}");
        let hot = self.hit(
            r,
            &name,
            Control::Open(
                id,
                if id == "dock" && is_middle_search(&self.ui.point.query) {
                    "behavior"
                } else {
                    ""
                },
            ),
        );
        let r = rect(r.x, r.y - hot * 2., r.w, r.h);
        if large {
            let c = match (self.light, id == "dock") {
                (true, true) => (0xe0f5fbff, 0xc4c2dcff),
                (true, false) => (0xe1f8f5ff, 0xc6dad2ff),
                (false, true) => (0xc1355077, 0xb015213b),
                (false, false) => (0xbc4e4079, 0xb31e1d3a),
            };
            self.gradient(r, 21., c.0, c.1, 47.);
        } else {
            self.fill(r, 18., SURFACE);
        }
        let radius = if large { 21. } else { 18. };
        self.panel(
            r,
            radius,
            alpha(0x176e8eff, hot),
            if hot > 0.1 {
                0x89a4bcff
            } else if large && !self.light {
                0x50e2efff
            } else {
                EDGE
            },
        );
        self.focus(r, &name, radius);
        let inset = if r.w < 255. { 13. } else { 19. };
        let top = r.y + if large { 19. } else { (r.h - 70.) / 2. };
        let mut tx = r.x + inset;
        if !large {
            let tile = rect(tx, top, 36., 36.);
            let (mark, c1, c2) = icon(id);
            self.gradient(tile, 11., c1, c2, 55.);
            self.glyph(tile, mark, 19., 0xffffffff);
            tx += 47.;
        }
        let size = if large {
            20.
        } else if r.w < 246. {
            15.
        } else if r.w < 300. {
            16.
        } else {
            17.
        };
        self.label(
            rect(tx, top, r.right() - tx - inset - 47., 35.),
            title,
            size,
            WHITE,
            true,
            0,
        );
        if id == "widgets" {
            self.glyph(
                rect(r.right() - inset - 27., top, 28., 36.),
                "\u{e76c}",
                14.,
                DIM,
            )
        } else {
            self.switch(
                rect(r.right() - inset - 39., top + 7., 39., 22.),
                id,
                "enabled",
                false,
            );
        }
        if large {
            let sample = rect(r.x + 12., top + 38., r.w - 24., r.h - 78.);
            if id == "dock" {
                self.dock_preview(sample)
            } else {
                self.island_preview(sample)
            }
        } else {
            let status = self.ui.state(id);
            let error = status["error"].as_str().filter(|s| !s.is_empty());
            let missing_pet = id == "bongoCat" && error == Some("missing");
            let desc = if missing_pet {
                self.t("尚未安装桌宠", "Desktop pet not installed")
            } else if error.is_some() {
                self.t("设置异常，打开查看", "Check module status")
            } else {
                desc
            };
            self.label(
                rect(r.x + inset, top + 43., r.w - 2. * inset, 27.),
                desc,
                if r.w < 240. { 13.5 } else { 14.5 },
                if error.is_some() && !missing_pet {
                    if self.light { 0xff94293b } else { 0xffffc5ba }
                } else {
                    DIM
                },
                false,
                0,
            );
        }
    }
}

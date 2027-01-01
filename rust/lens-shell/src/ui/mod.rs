//! Native manager. State comes from the same desktop snapshots as the web view;
//! a click never substitutes an optimistic value for an acknowledged setting.
use serde_json::json;
use std::collections::HashMap;

mod board;
mod board_view;
mod calendar;
mod canvas;
mod catalog;
mod cities;
mod collections;
mod dock_layout;
mod expanded;
mod feature;
mod glass;
mod home;
mod inspector;
mod island;
mod memo;
mod pages;
mod paste;
mod previews;
mod protocol;
mod radial;
mod render_rules;
mod schedule;
mod transfer;

#[path = "../bin/home_view/dock.rs"]
mod dock;
#[path = "../bin/home_view/island_time.rs"]
mod island_time;

use serde_json::Value;

/// Shared between native hit testing, DWM companion placement and the DIB.
pub(crate) const WINDOW_RADIUS: f32 = 34.;

#[derive(Clone, Debug)]
pub enum Draw {
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        fill: u32,
        stroke: u32,
        thickness: f32,
    },
    Gradient {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        first: u32,
        last: u32,
        angle: f32,
    },
    Text {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        text: String,
        size: f32,
        color: u32,
        bold: bool,
        align: u8,
        font: String,
    },
    Line {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        color: u32,
        thickness: f32,
    },
    Thumbnail {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        width: u32,
        height: u32,
        pixels: std::sync::Arc<[u32]>,
    },
    Image {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        path: String,
        radius: f32,
        reflection: Option<(f32, f32)>,
    },
    Clip {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    },
    PopClip,
}

#[derive(Default, Debug)]
pub struct Frame {
    pub commands: Vec<Draw>,
    pub animate: bool,
}

#[derive(Clone, Copy, Debug)]
pub enum Event {
    Move(f32, f32),
    Down(f32, f32),
    Up(f32, f32),
    Wheel(f32, f32, f32),
    Key(u32),
    KeyUp(u32),
    Blur,
    Text(char),
    Leave,
}

#[derive(Debug, PartialEq)]
pub enum Action {
    Post(Value),
    GlassGroup(Vec<Value>),
    CopyAddress(std::net::Ipv4Addr),
    ClipPreview {
        id: u64,
        revision: u64,
        request: u32,
    },
    Minimize,
    Maximize,
    Close,
    Drag,
}

// UTF-16 units, excluding the terminator. A patch may contain 100
// subtasks with 200-unit IDs and 500-unit titles, including JSON escaping.
pub(crate) const BOARD_MAX_UNITS: usize = 262144;

type Id = &'static str;

#[derive(Clone, Debug, PartialEq)]
enum Control {
    Open(Id, Id),
    Back,
    Search,
    Clear,
    Filter(u8),
    Page(usize),
    Edit(Id, Id),
    Glass(Option<usize>),
    Style(Id),
    Reorder(usize),
    Number(inspector::Number),
    Replay,
    Refresh(Id),
    Scroll,
    Min,
    Max,
    Close,
    Drag,
    Set(Id, Id, Value),
    Respond(bool),
    NameField,
    Region(cities::Region),
    PreviewClip(Option<usize>),
    PasteSample(usize),
    Day(Option<lens_core::productivity::Date>),
    Range(Id, Id, i32, i32),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Prompt {
    WeChat,
    StopLink,
    RestartLink,
    Create,
    Rename,
    RemoveCollection,
    RemoveMedia(Option<usize>),
    ResetTimer,
    Edit(Id, Id),
    Number(inspector::Number),
    DropTodo,
    Step(Option<usize>),
    DropStep(usize),
    Confirm(transfer::Confirm),
    Record,
}

#[derive(Clone, Copy, Debug, Default)]
struct Box2 {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}
fn rect(x: f32, y: f32, w: f32, h: f32) -> Box2 {
    Box2 { x, y, w, h }
}
impl Box2 {
    fn within(self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
    fn pad(self, p: f32) -> Self {
        rect(self.x + p, self.y + p, self.w - 2. * p, self.h - 2. * p)
    }
    fn mid(self) -> f32 {
        self.y + self.h * 0.5
    }
    fn right(self) -> f32 {
        self.x + self.w
    }
    fn end(self) -> f32 {
        self.y + self.h
    }
}

#[derive(Clone, Debug)]
struct Hit {
    r: Box2,
    id: String,
    action: Control,
    in_body: bool,
}
#[derive(Clone)]
struct Point {
    page: Id,
    tab: Id,
    scroll: f32,
    filter: u8,
    glass: Option<usize>,
    style: Id,
    query: String,
}
#[derive(Default)]
struct Movement {
    at: u64,
    from: f32,
    to: f32,
}
impl Movement {
    fn value(&self, t: u64) -> f32 {
        let u = (t.saturating_sub(self.at) as f32 / 170.).min(1.);
        self.to + (self.from - self.to) * (1. - u).powi(3)
    }
}

pub struct Ui {
    point: Point,
    history: Vec<Point>,
    states: HashMap<String, Value>,
    pending: HashMap<String, u64>,
    body: Box2,
    limit: f32,
    target: f32,
    hits: Vec<Hit>,
    over: String,
    focus: String,
    pressed: Option<Hit>,
    draft: Option<i32>,
    demo_start: Option<u64>,
    motion: HashMap<String, Movement>,
    tick: u64,
    page_at: Option<u64>,
    reduced: bool,
    time: Option<[u8; 3]>,
    is_maximized: bool,
    error: Option<(String, u64)>,
    prompt: Option<Prompt>,
    name: collections::Name,
    shortcut: Option<u32>,
    task: Option<usize>,
    board_request: u32,
    board_query: String,
    board_day: Option<lens_core::productivity::Date>,
    hidden: bool,
    offset: usize,
    cities: Option<cities::Cities>,
    details: Value,
    clip: Option<transfer::Clip>,
    clip_request: u32,
    paste_sample: usize,
    paste_wheel: i32,
    dock: Value,
    island: Value,
    catalog: Vec<Value>,
}

impl Default for Ui {
    fn default() -> Self {
        Self::new()
    }
}
impl Ui {
    pub fn new() -> Self {
        Self {
            point: Point {
                page: "home",
                tab: "",
                scroll: 0.,
                filter: 0,
                glass: None,
                style: "clock",
                query: String::new(),
            },
            history: vec![],
            states: HashMap::new(),
            pending: HashMap::new(),
            body: Box2::default(),
            limit: 0.,
            target: 0.,
            hits: vec![],
            over: String::new(),
            focus: String::new(),
            pressed: None,
            draft: None,
            demo_start: None,
            motion: HashMap::new(),
            tick: 0,
            page_at: None,
            reduced: false,
            time: None,
            is_maximized: false,
            error: None,
            prompt: None,
            name: collections::Name::default(),
            shortcut: None,
            task: None,
            board_request: 0x5000_0000,
            board_query: String::new(),
            board_day: None,
            hidden: false,
            offset: 0,
            cities: None,
            details: Value::Null,
            clip: None,
            clip_request: 0,
            paste_sample: 0,
            paste_wheel: 0,
            dock: dock::model(),
            island: island_time::model(),
            catalog: catalog::CARDS.iter().map(catalog::module).collect(),
        }
    }
    pub fn set_time(&mut self, h: u8, m: u8, s: u8) {
        if h < 24 && m < 60 && s < 60 {
            self.time = Some([h, m, s])
        }
    }
    pub fn set_motion(&mut self, enabled: bool) {
        self.reduced = !enabled;
    }
    fn state(&self, key: &str) -> &Value {
        if key == paste::SCOPE {
            return &self.state("link")["pasteAppearance"];
        }
        self.states.get(key).unwrap_or(&Value::Null)
    }
    fn enabled(&self, key: &str) -> Option<bool> {
        if key == "clipboard" {
            self.state("link")["pasteHistory"].as_bool()
        } else {
            self.state(key)["enabled"].as_bool()
        }
    }
    fn busy(&self, key: &str) -> bool {
        if key == glass::SCOPE && self.point.page != key && self.busy(self.point.page) {
            return true;
        }
        let key = if matches!(key, "clipboard" | paste::SCOPE) {
            "link"
        } else {
            key
        };
        let s = self.state(key);
        s.is_null() || self.pending.contains_key(key) || s["busy"] == true || s["applying"] == true
    }
    fn t<'a>(&self, cn: &'a str, en: &'a str) -> &'a str {
        if self.state("applicationSettings")["language"] == "en" {
            en
        } else {
            cn
        }
    }
    fn reset_focus(&mut self) {
        self.prompt = None;
        self.name = collections::Name::default();
        self.shortcut = None;
        self.focus.clear();
        self.over.clear();
        self.pressed = None;
        self.draft = None;
        self.motion.clear();
        self.demo_start = None;
        self.paste_wheel = 0;
        self.hits.clear();
        self.page_at = Some(self.tick);
    }
    fn open(&mut self, page: Id, tab: Id) {
        if self.prompt.is_some() {
            self.reset_focus();
        }
        if self.point.page == page
            && self.point.tab == tab
            && self.point.query.is_empty()
            && self.point.filter == 0
        {
            self.target = 0.;
            return;
        }
        if self.point.page != page {
            if page == "home" {
                self.history.clear()
            } else {
                if self.history.len() >= 32 {
                    self.history.remove(0);
                }
                self.history.push(self.point.clone());
            }
        }
        self.point = Point {
            page,
            tab,
            scroll: 0.,
            filter: 0,
            glass: None,
            style: "clock",
            query: String::new(),
        };
        self.target = 0.;
        self.change_view();
    }
    fn change_view(&mut self) {
        self.reset_focus();
        self.offset = 0;
        self.clear_board();
        self.clear_details();
        self.cities =
            (self.point.page == "weather" && self.point.tab == "cities").then(cities::Cities::load);
    }
    fn back(&mut self) -> Option<Action> {
        if self.point.page == "applicationSettings" && self.point.tab == "appRules" {
            self.open("applicationSettings", "performance");
            return None;
        }
        if self.clip.is_some() {
            return self.preview_clip(None);
        }
        if self.task.take().is_some() {
            self.reset_focus();
            self.filter();
            return None;
        }
        if let Some(last) = self.history.pop() {
            self.point = last;
            self.target = self.point.scroll;
            self.change_view();
            return self.current_request();
        }
        None
    }
    fn find(&self, x: f32, y: f32) -> Option<&Hit> {
        self.hits
            .iter()
            .rev()
            .find(|h| (!h.in_body || self.body.within(x, y)) && h.r.within(x, y))
    }
    fn move_pointer(&mut self, x: f32, y: f32) {
        self.over = self.find(x, y).map_or_else(String::new, |h| h.id.clone());
        if let Some(h) = self.pressed.as_ref() {
            match h.action {
                Control::Range(_, _, min, max) => {
                    let u = ((x - h.r.x) / h.r.w.max(1.)).clamp(0., 1.);
                    let step = if matches!(
                        h.action,
                        Control::Range("dynamicIsland", "hoverDelayMs", ..)
                    ) {
                        50
                    } else {
                        1
                    };
                    self.draft =
                        Some(min + (((max - min) as f32 * u / step as f32).round() as i32 * step));
                }
                Control::Scroll => {
                    self.target =
                        self.limit * ((y - self.body.y) / self.body.h.max(1.)).clamp(0., 1.);
                    self.point.scroll = self.target;
                }
                _ => {}
            }
        }
    }
    fn select_focus(&mut self, backwards: bool) {
        let items: Vec<_> = self
            .hits
            .iter()
            .filter(|h| {
                !matches!(
                    h.action,
                    Control::Drag | Control::Scroll | Control::Reorder(_)
                )
            })
            .collect();
        if items.is_empty() {
            return;
        }
        let n = items.len();
        let i = items.iter().position(|h| h.id == self.focus);
        let item = items[if backwards {
            i.map_or(n - 1, |i| (i + n - 1) % n)
        } else {
            i.map_or(0, |i| (i + 1) % n)
        }];
        self.focus = item.id.clone();
        if item.in_body {
            let d = (item.r.y - self.body.y - 5.).min(0.)
                + (item.r.end() - self.body.end() + 5.).max(0.);
            self.target = (self.point.scroll + d).clamp(0., self.limit);
        }
    }
    fn filter(&mut self) {
        self.point.scroll = 0.;
        self.target = 0.;
    }
    pub fn current_request(&self) -> Option<Action> {
        let scope = match (self.point.page, self.point.tab) {
            ("dynamicIsland", "notifications") => "island-notifications",
            ("dynamicIsland", "tools") => "island-tools",
            ("dynamicIsland", "lyrics") => "lyricOverlay",
            ("music", _) => "music-desktop",
            ("link", "devices") if !self.hidden => "link",
            ("clipboard", "history") if !self.hidden => "island-tools",
            ("todayTodo", "board") if !self.hidden => board::SCOPE,
            _ => return None,
        };
        Some(Action::Post(
            json!({"version":1,"scope":scope,"action":"snapshot"}),
        ))
    }
    pub fn render_error(&self) -> Id {
        self.t(
            "无法绘制管理界面。按 F5 重试，Alt+F4 关闭。",
            "Cannot draw the manager. F5 to retry, Alt+F4 to close.",
        )
    }
    fn trigger(&mut self, cmd: Control) -> Option<Action> {
        match cmd {
            Control::Respond(yes) => return self.answer(yes),
            Control::NameField => self.focus = "dialog/name".into(),
            Control::PreviewClip(index) => return self.preview_clip(index),
            Control::PasteSample(index) => self.select_sample(index),
            Control::Number(n) => self.edit_number(n),
            Control::Reorder(_) => {}
            Control::Replay => self.demo_start = Some(self.tick),
            Control::Refresh(scope) => {
                return Some(Action::Post(
                    json!({"version":1,"scope":scope,"action":"snapshot"}),
                ));
            }
            Control::Region(region) => {
                self.cities.as_mut()?.browse(region);
                self.offset = 0;
                self.filter();
                self.reset_focus();
            }
            Control::Day(day) => {
                self.board_day = day;
                self.offset = 0;
                self.filter();
                self.reset_focus();
            }
            Control::Open(page, tab) => {
                self.open(page, tab);
                return self.current_request();
            }
            Control::Back => return self.back(),
            Control::Edit(scope, key) => self.begin_edit(scope, key),
            Control::Page(offset) => {
                self.offset = offset;
                self.reset_focus();
                self.filter();
            }
            Control::Min => return Some(Action::Minimize),
            Control::Max => return Some(Action::Maximize),
            Control::Close => return Some(Action::Close),
            Control::Drag => return Some(Action::Drag),
            Control::Scroll | Control::Range(..) => {}
            Control::Search => self.focus = "search".into(),
            Control::Clear => {
                self.point.query.clear();
                self.filter();
                self.focus = "search".into()
            }
            Control::Style(name) => {
                self.point.style = name;
                self.hits.clear();
            }
            Control::Glass(group) => {
                self.point.glass = group;
                self.pressed = None;
                self.hits.clear();
            }
            Control::Filter(index) => {
                self.point.filter = index;
                self.offset = 0;
                self.reset_focus();
                self.filter()
            }
            Control::Set(scope, key, value) => return self.dispatch(scope, key, value),
        }
        None
    }
    fn key(&mut self, key: u32) -> Option<Action> {
        if self.recording() {
            return self.record_key(key);
        }
        if self.editing_name() && self.focus == "dialog/name" {
            if self.memo() {
                return self.memo_key(key);
            }
            match key {
                13 | 27 => return self.answer(key == 13),
                9 | 0x10009 => self.select_focus(key != 9),
                _ => self.name.key(key),
            }
            return None;
        }
        if self.focus.starts_with("sample/")
            && self.prompt.is_none()
            && matches!(key, 38 | 40 | 0x56)
        {
            self.cycle_sample(key != 38);
            return None;
        }
        let focused = self.hits.iter().find(|h| h.id == self.focus).cloned();
        if self.prompt.is_some() && !matches!(key, 9 | 0x10009 | 13 | 32) {
            if matches!(key, 27 | 8 | 0x20046) {
                return self.answer(false);
            }
            return None;
        }
        match key {
            9 | 0x10009 => self.select_focus(key != 9),
            27 => {
                if self.focus == "search" {
                    if self.point.query.is_empty() {
                        self.focus.clear()
                    } else {
                        self.point.query.clear();
                        self.filter()
                    }
                } else {
                    return self.back();
                }
            }
            8 if self.focus == "search" => {
                self.point.query.pop();
                self.filter()
            }
            8 => return self.back(),
            0x20046 => {
                if !matches!(self.point.page, "home" | "widgets") {
                    self.open("home", "")
                }
                self.focus = "search".into()
            }
            13 if self.focus == "search" => {
                if let Some(&(id, _, _)) = self.matching_cards().first() {
                    let tab = if id == "dock" && home::is_middle_search(&self.point.query) {
                        "behavior"
                    } else {
                        ""
                    };
                    return self.trigger(Control::Open(id, tab));
                }
            }
            13 | 32 if self.focus != "search" => {
                if let Some(h) = focused {
                    return self.trigger(h.action);
                }
            }
            37..=40 | 35 | 36 => {
                if let Some(Hit {
                    action: Control::Range(scope, keyname, min, max),
                    ..
                }) = focused
                {
                    let current = self.slider_value(scope, keyname)?;
                    let step = if scope == "dynamicIsland" && keyname == "hoverDelayMs" {
                        50
                    } else {
                        1
                    };
                    let value = match key {
                        35 => max,
                        36 => min,
                        37 | 40 => current.saturating_sub(step),
                        _ => current.saturating_add(step),
                    };
                    return self.dispatch(scope, keyname, json!(value.clamp(min, max)));
                }
                if key == 36 {
                    self.target = 0.
                } else if key == 35 {
                    self.target = self.limit
                } else {
                    self.select_focus(matches!(key, 37 | 38));
                }
            }
            33 | 34 => {
                self.target = (self.target + if key == 33 { -self.body.h } else { self.body.h })
                    .clamp(0., self.limit)
            }
            _ => {}
        }
        None
    }
    pub fn input(&mut self, event: Event) -> Vec<Action> {
        let mut out = None;
        match event {
            Event::Move(x, y) => self.move_pointer(x, y),
            Event::Down(x, y) => {
                self.paste_wheel = 0;
                self.focus.clear();
                self.draft = None;
                self.pressed = self.find(x, y).cloned();
                if self.memo() && self.pressed.is_none() {
                    self.focus = "dialog/name".into();
                    return vec![];
                }
                if self.prompt.is_some() && self.pressed.is_none() {
                    let _ = self.answer(false);
                    return vec![];
                }
                if self
                    .pressed
                    .as_ref()
                    .is_some_and(|h| h.action == Control::Drag)
                {
                    self.pressed = None;
                    out = Some(Action::Drag);
                } else {
                    self.move_pointer(x, y);
                }
            }
            Event::Up(x, y) => {
                self.move_pointer(x, y);
                if let Some(hit) = self.pressed.take() {
                    if let Control::Range(scope, key, _, _) = hit.action {
                        if let Some(value) = self.draft.take() {
                            out = self.dispatch(scope, key, json!(value));
                        }
                    } else if self.over == hit.id {
                        if self.memo() && hit.action == Control::NameField {
                            self.memo_click(hit.r, x, y);
                        }
                        out = self.trigger(hit.action);
                    } else if let Control::Reorder(index) = hit.action {
                        out = self.drop_widget(index, x, y);
                    } else if self.board_day.is_some() {
                        out = self.drop_task(&hit, x, y);
                    }
                }
            }
            Event::Leave => {
                self.paste_wheel = 0;
                self.over.clear();
                self.pressed = None;
                self.draft = None;
            }
            Event::Wheel(x, y, amount) => {
                if amount.is_finite()
                    && amount != 0.
                    && self.pressed.is_none()
                    && self
                        .find(x, y)
                        .is_some_and(|h| matches!(h.action, Control::PasteSample(_)))
                {
                    self.scroll_samples(amount);
                } else if self.memo() && amount.is_finite() && amount != 0. {
                    self.memo_key(if amount < 0. { 34 } else { 33 });
                } else if self.prompt.is_none()
                    && x.is_finite()
                    && y.is_finite()
                    && amount.is_finite()
                    && x >= self.body.x
                {
                    self.pressed = None;
                    self.draft = None;
                    self.over.clear();
                    self.paste_wheel = 0;
                    self.target = (self.target - amount * 0.65).clamp(0., self.limit)
                }
            }
            Event::Key(27) if self.scale_draft().is_some() => {
                self.pressed = None;
                self.draft = None;
            }
            Event::Key(k) => out = self.key(k),
            Event::KeyUp(k) => {
                if self.recording() && self.shortcut.is_some_and(|code| code & 255 == k) {
                    out = self.answer(true);
                }
            }
            Event::Blur => {
                self.paste_wheel = 0;
                if self.recording() {
                    self.reset_focus();
                }
                self.pressed = None;
                self.draft = None;
                self.over.clear();
            }
            Event::Text(c) => {
                if self.editing_name() && self.focus == "dialog/name" {
                    if self.memo() {
                        self.memo_text(c);
                    } else {
                        self.name.insert(c, self.edit_limit());
                    }
                }
                if !c.is_control()
                    && self.focus == "search"
                    && self.point.query.chars().count() < 72
                {
                    self.point.query.push(c);
                    self.filter()
                }
            }
        }
        out.into_iter().collect()
    }
    pub fn frame(&mut self, width: f32, height: f32, now_ms: u64) -> Frame {
        let dt = now_ms.saturating_sub(self.tick).min(60) as f32;
        self.tick = now_ms;
        let expired = self
            .pending
            .iter()
            .any(|(_, t)| now_ms.saturating_sub(*t) > 10_000);
        if expired {
            self.pending
                .retain(|_, t| now_ms.saturating_sub(*t) <= 10_000);
            self.error = Some((
                self.t("设置未确认，请重试", "No response. Please try again.")
                    .to_owned(),
                now_ms,
            ));
        }
        if self
            .error
            .as_ref()
            .is_some_and(|(_, t)| now_ms.saturating_sub(*t) > 4500)
        {
            self.error = None;
        }
        let offset = self.target - self.point.scroll;
        if self.reduced || offset.abs() < 0.5 {
            self.point.scroll = self.target
        } else {
            self.point.scroll += offset * (1. - (-dt / 54.).exp())
        }
        canvas::render(self, width.max(1.), height.max(1.))
    }
}
#[cfg(test)]
pub(crate) fn fixture(ui: &mut Ui) {
    protocol::fixture(ui)
}

#[cfg(test)]
mod tests;

//! Build one immutable tree per invocation. The modal host borrows its rows,
//! including nested popups, until it releases the root after the last dispatch.
use super::{Item, Text, weather};
use crate::widgets::wire::Str;

#[repr(i32)]
#[derive(Clone, Copy, PartialEq, Default)]
#[allow(dead_code)] // Constructed by the C++ public API adapters.
pub(super) enum Source {
    #[default]
    Clock,
    Actions,
    Weather,
    Performance,
    Panel,
    Spectrum,
    Radial,
    Organizer,
    OrganizerSystem,
    Items,
    Notes,
    Dock,
    Island,
    DockItem,
    LaunchpadAdd,
    LaunchpadCollection,
    LaunchpadKind,
    Screenshot,
    Today,
}

#[repr(i32)]
#[derive(Clone, Copy, PartialEq, Default)]
pub(super) enum Kind {
    #[default]
    Root,
    Size,
    Position,
    Material,
    CalendarTheme,
    OrganizerDisplay,
    TimeStyle,
    SpectrumStyle,
    WeatherStyle,
    WeatherProvince,
    WeatherCity,
    WeatherDistrict,
    PerformanceStyle,
    PanelStyle,
}
#[repr(i32)]
#[derive(Clone, Copy)]
pub(super) enum Icon {
    Plain,
    Size,
    Position,
    Color,
    Lock,
    Close,
    Center,
    Refresh,
    Create,
    Material,
    Settings,
    Reset,
    Pin,
}
use Icon::*;
use Kind as K;

#[repr(C)]
#[derive(Clone, Copy)]
struct Span<T> {
    data: *const T,
    count: usize,
}
impl<T> Default for Span<T> {
    fn default() -> Self {
        Self {
            data: std::ptr::null(),
            count: 0,
        }
    }
}
impl<T> Span<T> {
    fn slice(&self) -> &[T] {
        if self.count == 0 {
            return &[];
        }
        // SAFETY: native vectors and nested label buffers remain live until lens_menu_new returns.
        unsafe { std::slice::from_raw_parts(self.data, self.count) }
    }
}
#[repr(C)]
struct Entry {
    label: Text,
    command: u32,
    icon: i32,
    enabled: bool,
}
#[repr(C)]
struct Group {
    title: Text,
    first: u32,
    selected: u32,
    labels: Span<Text>,
}

#[repr(C)]
#[derive(Default)]
struct Options {
    create: Text,
    title: Text,
    city: Str,
    entries: Span<Entry>,
    styles: Span<Text>,
    groups: Span<Group>,
    source: Source,
    style: i32,
    x: i32,
    y: i32,
    percent: i32,
    clock_material: i32,
    locked: bool,
    frosted: bool,
    none: bool,
    acrylic_available: bool,
    acrylic: bool,
    solid: bool,
    supports_none: bool,
    calendar: bool,
    material: bool,
    refresh: bool,
    create_organizer: bool,
    collapsed: bool,
    list: bool,
    compact: bool,
    pinned: bool,
    removable: bool,
    in_collection: bool,
    dock_actions: bool,
    running: bool,
    start_pinned: bool,
    reveal: bool,
    edit_countdown: bool,
    item: bool,
    writable: bool,
}

pub(super) struct Node {
    pub kind: Kind,
    pub rows: Vec<Item>,
    labels: Vec<Vec<u16>>,
    children: Vec<(usize, Node)>,
    pub compact: bool,
    pub percent: i32,
}
impl Node {
    pub fn new(kind: Kind) -> Self {
        Self {
            kind,
            rows: Vec::new(),
            labels: Vec::new(),
            children: Vec::new(),
            compact: false,
            percent: 100,
        }
    }
    pub fn child(&self, index: i32) -> Option<&Node> {
        self.children
            .iter()
            .find(|(i, _)| *i == index as usize)
            .map(|(_, child)| child)
    }
    fn wide(&mut self, label: Vec<u16>, command: u32, icon: Icon, submenu: Kind) -> &mut Item {
        // Each label has its own allocation, independent of vector reallocations.
        let text = Text {
            data: label.as_ptr(),
            len: label.len(),
        };
        self.labels.push(label);
        self.rows.push(Item {
            label: text,
            command,
            icon: icon as i32,
            submenu: submenu as i32,
            checked: false,
            separator: false,
            enabled: true,
        });
        self.rows.last_mut().unwrap()
    }
    pub(super) fn action(&mut self, label: &str, command: u32, icon: Icon) -> &mut Item {
        self.wide(label.encode_utf16().collect(), command, icon, K::Root)
    }
    pub fn choice(&mut self, label: &str, command: u32, selected: bool) {
        self.wide(label.encode_utf16().collect(), command, Plain, self.kind)
            .checked = selected;
    }
    fn separator(&mut self) {
        self.action("", 0, Plain).separator = true;
    }
    fn group(&mut self, label: Text, child: Node) {
        self.children.push((self.rows.len(), child));
        self.wide(label.units().into(), 0, Color, K::PanelStyle);
    }
    pub fn sub(&mut self, label: &str, icon: Icon, child: Node) {
        let kind = child.kind;
        self.children.push((self.rows.len(), child));
        self.wide(label.encode_utf16().collect(), 0, icon, kind);
    }
    fn settings(&mut self) {
        self.action("打开设置", 11, Settings);
    }
    fn finish(&mut self, locked: bool, close: &str) {
        if !self.rows.is_empty() {
            self.separator();
        }
        self.settings();
        self.action("锁定位置", 12, Lock).checked = locked;
        self.action(close, 1, Close);
    }
}

const ACRYLIC: u32 = 1461;
const STYLES: [&str; 8] = [
    "样式一",
    "样式二",
    "样式三",
    "样式四",
    "样式五",
    "样式六",
    "样式七",
    "样式八",
];

impl Options {
    fn material(&self, root: &mut Node) {
        let mut m = Node::new(K::Material);
        let clock = self.source == Source::Clock;
        let acrylic = self.acrylic_available || self.source == Source::Notes;
        if clock && self.clock_material >= 0 {
            for (i, (label, command)) in [
                ("无材质", 7),
                ("液态玻璃", 8),
                ("磨砂玻璃", 9),
                ("亚克力材质", ACRYLIC),
            ]
            .into_iter()
            .enumerate()
            {
                if i != 3 || acrylic {
                    m.choice(label, command, self.clock_material == i as i32);
                }
            }
        } else {
            let calendar = self.calendar || self.source == Source::Today;
            let none = match self.source {
                Source::Clock | Source::Notes => 0,
                Source::Actions if !calendar && !self.supports_none => 0,
                Source::Organizer => 93,
                _ => 7,
            };
            let selected = if acrylic && self.acrylic {
                ACRYLIC
            } else if none != 0 && self.none {
                none
            } else if calendar && self.solid {
                20
            } else if self.frosted {
                9
            } else {
                8
            };
            if calendar {
                m.choice("普通", 20, selected == 20);
            }
            m.choice("液态玻璃", 8, selected == 8);
            m.choice("磨砂玻璃", 9, selected == 9);
            if acrylic {
                m.choice("亚克力材质", ACRYLIC, selected == ACRYLIC);
            }
            if none != 0 {
                m.choice("无材质", none, selected == none);
            }
        }
        root.sub("材质设置", Material, m);
    }
    fn styles(&self, root: &mut Node, title: &str, kind: Kind, commands: &[u32], base: i32) {
        let mut node = Node::new(kind);
        for (i, &command) in commands.iter().enumerate() {
            node.choice(STYLES[i], command, self.style == base + i as i32);
        }
        root.sub(title, Color, node);
    }
    fn clock(&self, r: &mut Node) {
        r.action("新建时间", 1460, Create);
        let mut styles = Node::new(K::TimeStyle);
        // Preserve the gaps for retired styles (commands 18 and 19).
        for (style, label) in [
            (0, "样式一"),
            (1, "样式二"),
            (2, "样式三"),
            (5, "样式四"),
            (6, "样式五"),
            (7, "时钟·经典"),
            (8, "时钟·数字"),
            (9, "时钟·简约"),
            (10, "时钟·方形"),
            (11, "时钟·城市"),
        ] {
            styles.choice(label, 15 + style, self.style == style as i32);
        }
        r.sub("时间样式", Color, styles);
        self.material(r);
        r.separator();
        r.settings();
        r.action("锁定位置", 4109, Lock).checked = self.locked;
        r.separator();
        r.action("关闭组件", 4000, Close);
    }
    fn spectrum(&self, r: &mut Node) {
        self.styles(r, "音频样式", K::SpectrumStyle, &[30, 31, 32], 0);
        let mut size = Node::new(K::Size);
        size.percent = self.percent;
        for i in 0..=25 {
            let pct = 50 + i * 10;
            size.choice(&format!("{pct}%"), 4082 + i, self.percent == pct as i32);
        }
        r.sub("组件大小", Size, size);
        let mut pos = Node::new(K::Position);
        for label in [format!("X: {}", self.x), format!("Y: {}", self.y)] {
            pos.choice(&label, 4111, false);
        }
        pos.wide(Vec::new(), 0, Plain, K::Position).separator = true;
        pos.wide("居中".encode_utf16().collect(), 4110, Center, K::Position);
        pos.wide(
            "水平居中".encode_utf16().collect(),
            4112,
            Center,
            K::Position,
        );
        r.sub("位置", Position, pos);
    }
    fn actions(&self, r: &mut Node) {
        if self.calendar {
            self.styles(
                r,
                "日历样式",
                K::CalendarTheme,
                &[13, 14, 15, 16, 1470, 1471, 1472, 1473],
                0,
            );
        }
        if self.material {
            self.material(r);
        }
        if self.refresh {
            r.action("刷新天气", 2, Refresh);
        }
        if self.create_organizer {
            if self.collapsed {
                r.action("展开模式", 5, Size);
            } else {
                r.action("收缩模式", 4, Size);
            }
            if self.list {
                r.action("图标模式", 7, Size);
            } else {
                r.action("列表模式", 6, Size);
            }
            r.action("新建收纳", 3, Create);
        }
    }
    fn panel(&self, r: &mut Node) {
        for (i, entry) in self.entries.slice().iter().enumerate() {
            let icon = match entry.icon {
                1 => Refresh,
                2 => Reset,
                3 => Color,
                _ => Plain,
            };
            r.wide(entry.label.units().into(), 1500 + i as u32, icon, K::Root);
        }
        if self.entries.count > 0 {
            r.separator();
        }
        let mut styles = Node::new(K::PanelStyle);
        for (i, label) in self.styles.slice().iter().enumerate() {
            styles
                .wide(label.units().into(), 1480 + i as u32, Plain, K::PanelStyle)
                .checked = self.style == i as i32 + 1;
        }
        r.group(self.title, styles);
        self.material(r);
    }
    fn dock(&self, r: &mut Node) {
        let item = self.source == Source::DockItem;
        if !item || self.dock_actions {
            r.action("新建收纳", 40, Create);
            self.material(r);
            if item && !self.pinned {
                r.action("固定到 Dock", 20, Pin);
            }
            if !self.start_pinned {
                r.action("添加开始菜单", 60, Create);
            }
            r.separator();
            r.settings();
            if self.running {
                r.action("关闭窗口", 24, Close);
            }
            if item && self.pinned {
                r.action("移除图标", 21, Close);
            }
            r.action("关闭 Dock", 1, Close);
        } else {
            if self.pinned {
                r.action("移除图标", 21, Close);
            } else {
                r.action("固定到 Dock", 20, Pin);
            }
            if self.reveal {
                r.action("打开所在位置", 22, Position);
            }
            if self.in_collection {
                r.separator();
                r.action("移出收纳", 42, Close);
            } else if self.removable {
                r.separator();
                r.action("从启动台移除", 23, Close);
            }
            if self.running {
                r.separator();
                r.action("关闭窗口", 24, Close);
            }
        }
    }
    fn build(&self, locations: Option<&weather::Directory>) -> Node {
        use Source::*;
        let mut r = Node::new(K::Root);
        r.compact = self.compact;
        if !self.create.data.is_null() {
            r.wide(self.create.units().into(), 1460, Create, K::Root);
        }
        match self.source {
            Clock => self.clock(&mut r),
            Actions => self.actions(&mut r),
            Weather => {
                self.styles(
                    &mut r,
                    "天气样式",
                    K::WeatherStyle,
                    &[1440, 1441, 1442, 1443],
                    1,
                );
                self.material(&mut r);
                r.action("刷新天气", 2, Refresh);
                r.sub(
                    "手动定位",
                    Position,
                    weather::locations(locations, self.city.get().unwrap_or_default()),
                );
            }
            Performance => {
                self.styles(
                    &mut r,
                    "性能样式",
                    K::PerformanceStyle,
                    &[1450, 1451, 1452],
                    1,
                );
                self.material(&mut r);
            }
            Panel => self.panel(&mut r),
            Spectrum => self.spectrum(&mut r),
            Radial => {
                self.material(&mut r);
                r.action("自定义快捷键", 13, Settings);
                r.separator();
                r.settings();
                r.action("关闭轮盘", 1, Close);
            }
            Organizer => {
                let mut display = Node::new(K::OrganizerDisplay);
                display.action("折叠", 4, Plain).checked = self.collapsed;
                display.action("展开", 5, Plain).checked = !self.collapsed;
                display.separator();
                display.action("列表", 6, Plain).checked = self.list;
                display.action("图标", 7, Plain).checked = !self.list;
                r.sub("显示方式", Size, display);
                r.action("新建收纳", 3, Create);
                self.material(&mut r);
            }
            OrganizerSystem => {
                r.action("打开", 40, Plain);
                r.action("从收纳移除", 13, Close);
            }
            Items => {
                for e in self.entries.slice() {
                    let row = r.wide(e.label.units().into(), e.command, Plain, K::Root);
                    row.separator = e.label.len == 0 && e.command == 0;
                    row.enabled = e.enabled;
                }
            }
            Notes => {
                r.action("新建便签", 3, Create);
                self.material(&mut r);
                r.finish(self.locked, "关闭便签");
            }
            Dock | DockItem => self.dock(&mut r),
            Island => {
                if self.edit_countdown {
                    r.action("编辑倒数日", 12, Settings);
                }
                for group in self.groups.slice() {
                    if group.labels.count == 0 {
                        continue;
                    }
                    let mut styles = Node::new(K::PanelStyle);
                    for (i, label) in group.labels.slice().iter().enumerate() {
                        styles
                            .wide(
                                label.units().into(),
                                group.first.wrapping_add(i as u32),
                                Plain,
                                K::PanelStyle,
                            )
                            .checked = i as u32 == group.selected;
                    }
                    r.group(group.title, styles);
                }
                self.material(&mut r);
                r.separator();
                r.settings();
                r.action("关闭组件", 1, Close);
            }
            LaunchpadAdd => {
                r.action("添加文件…", 30, Create);
                r.action("新建收纳", 40, Create);
            }
            LaunchpadCollection => {
                if self.dock_actions {
                    if self.pinned {
                        r.action("从 Dock 移除", 45, Pin);
                    } else {
                        r.action("添加到 Dock", 44, Pin);
                    }
                }
                r.action("重命名", 40, Create);
                r.separator();
                r.action("删除收纳", 41, Close);
            }
            LaunchpadKind => {
                r.action("文件…", 30, Create);
                r.action("文件夹…", 31, Create);
            }
            Screenshot => {
                for (i, name) in ["复制", "保存", "100% 缩放", "关闭"]
                    .into_iter()
                    .enumerate()
                {
                    r.action(name, i as u32 + 1, Plain);
                }
            }
            Today => {
                if self.item {
                    r.action("编辑待办", 50, Settings).enabled = self.writable;
                    r.action("删除待办", 51, Close).enabled = self.writable;
                    r.separator();
                }
                r.action("新建待办", 52, Create).enabled = self.writable;
                self.material(&mut r);
            }
        }
        if matches!(
            self.source,
            Actions | Weather | Performance | Panel | Spectrum | Organizer | Today
        ) {
            r.finish(self.locked, "关闭组件");
        }
        r
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_menu_new(o: &Options, compare: weather::Compare) -> *mut Node {
    let directory = (o.source == Source::Weather).then(|| weather::directory(compare));
    let node = o.build(directory);
    if node.rows.is_empty() {
        std::ptr::null_mut()
    } else {
        Box::into_raw(Box::new(node))
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_menu_free(node: *mut Node) {
    if !node.is_null() {
        // SAFETY: only the root returned by lens_menu_new is released, exactly once.
        drop(unsafe { Box::from_raw(node) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn commands(node: &Node) -> Vec<u32> {
        node.rows.iter().map(|i| i.command).collect()
    }
    #[cfg(target_pointer_width = "64")]
    #[test]
    fn request_abi_matches_windows_host() {
        assert_eq!(size_of::<Options>(), 144);
        assert_eq!(size_of::<Entry>(), 32);
        assert_eq!(size_of::<Group>(), 40);
        assert_eq!(size_of::<Item>(), 32);
    }
    #[test]
    fn clock_keeps_retired_style_gaps_and_separate_commands() {
        let r = Options {
            source: Source::Clock,
            clock_material: 3,
            acrylic_available: true,
            style: 5,
            ..Default::default()
        }
        .build(None);
        assert_eq!(commands(&r), [1460, 0, 0, 0, 11, 4109, 0, 4000]);
        let styles = r.child(1).unwrap();
        assert_eq!(commands(styles), [15, 16, 17, 20, 21, 22, 23, 24, 25, 26]);
        assert!(styles.rows[3].checked);
        let material = r.child(2).unwrap();
        assert_eq!(commands(material), [7, 8, 9, 1461]);
        assert!(material.rows[3].checked);
    }
    #[test]
    fn source_specific_material_and_actions() {
        let mut o = Options {
            source: Source::Today,
            item: true,
            none: true,
            solid: true,
            ..Default::default()
        };
        let r = o.build(None);
        assert_eq!(commands(&r), [50, 51, 0, 52, 0, 0, 11, 12, 1]);
        assert!(!r.rows[0].enabled && !r.rows[3].enabled);
        let m = r.child(4).unwrap();
        assert_eq!(commands(m), [20, 8, 9, 7]);
        assert!(m.rows[3].checked);
        o.source = Source::Organizer;
        assert_eq!(commands(o.build(None).child(2).unwrap()), [8, 9, 93]);
        o.source = Source::Notes;
        assert_eq!(commands(o.build(None).child(1).unwrap()), [8, 9, 1461]);
    }
    #[test]
    fn dock_variants_keep_destructive_actions_distinct() {
        let mut o = Options {
            source: Source::DockItem,
            in_collection: true,
            removable: true,
            running: true,
            pinned: true,
            ..Default::default()
        };
        assert_eq!(commands(&o.build(None)), [21, 0, 42, 0, 24]);
        o.dock_actions = true;
        assert_eq!(commands(&o.build(None)), [40, 0, 60, 0, 11, 24, 21, 1]);
    }
}

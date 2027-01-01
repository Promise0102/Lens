use super::*;
use std::f32::consts::FRAC_PI_4;
use std::ops::Deref;

#[repr(C)]
pub struct Accessory {
    pub(super) name: Wide,
    pub(super) state: i32,
    pub(super) percent: i32,
    pub(super) receiver: i32,
    pub(super) last: i32,
}
#[repr(C)]
pub struct Power {
    pub(super) mouse: Accessory,
    pub(super) keyboard: Accessory,
    pub(super) checked: u64,
    pub(super) loading: bool,
}

struct View<'a> {
    center: &'a Center,
    panel: &'a Panel,
    hits: Vec<Hit>,
    scroll: usize,
    height: f32,
    liquid: bool,
    accent: u32,
}
impl Deref for View<'_> {
    type Target = Center;
    fn deref(&self) -> &Center {
        self.center
    }
}
impl View<'_> {
    fn hit(&mut self, area: Area, action: Action, enabled: bool) {
        self.hits.push(Hit {
            area,
            action,
            enabled,
        });
    }
    fn text(&self, text: &str, area: Area, size: f32, alpha: f32, weight: i32, align: i32) {
        let p = self.panel;
        let label = p.fit(text, size, weight, area[2], 0.);
        if self.liquid {
            let mut shadow = area;
            shadow[1] += 1.;
            p.label(&label, shadow, size, 0, alpha * 0.5, weight, align);
        }
        p.text(&label, area, size, alpha, weight, align);
    }
    fn card(&self, area: Area, r: f32, alpha: f32) {
        if self.liquid {
            self.panel.round(area, r, 0x121418, 0.34)
        } else {
            self.panel.round(area, r, WHITE, alpha)
        }
    }
    fn button(&mut self, area: Area, s: &str, action: Action, enabled: bool) {
        self.card(area, 10., if enabled { 0.09 } else { 0.035 });
        let [x, y, w, h] = area;
        self.text(
            s,
            [x + 5., y, w - 10., h],
            12.,
            if enabled { 1. } else { 0.42 },
            NORMAL,
            CENTER,
        );
        self.hit(area, action, enabled);
    }
    fn glyph(&self, key: &str, x: f32, y: f32, a: f32, level: i32) {
        let p = self.panel;
        let line = |x1, y1, x2, y2| p.line([x + x1, y + y1, x + x2, y + y2], WHITE, a, 1.6);
        let polygon = |points: &[f32]| {
            let xy: Vec<_> = points
                .chunks_exact(2)
                .flat_map(|v| [x + v[0], y + v[1]])
                .collect();
            p.polygon(&xy, WHITE, a, 0.3)
        };
        match key {
            "wifi" => {
                for i in 0..3 {
                    let r = 3. + i as f32 * 4.;
                    p.sector(
                        [x + 10., y + 16., r, r + 1.6],
                        -45.,
                        90.,
                        WHITE,
                        a * if level >= i + 2 { 1. } else { 0.28 },
                    );
                }
                p.ellipse([x + 8.4, y + 14.4, 3.2, 3.2], WHITE, a);
            }
            "bluetooth" => {
                line(9., 1., 9., 19.);
                line(9., 1., 16., 7.);
                line(16., 7., 4., 17.);
                line(4., 3., 16., 13.);
                line(16., 13., 9., 19.);
            }
            "airplane" => polygon(&[
                9., 1., 11., 1., 12., 8., 19., 12., 19., 14., 11., 12., 11., 17., 14., 19., 14.,
                20., 10., 19., 6., 20., 6., 19., 9., 17., 9., 12., 1., 14., 1., 12., 8., 8.,
            ]),
            "sun" | "settings" => {
                let settings = key == "settings";
                if settings {
                    p.sector([x + 10., y + 10., 6., 8.], 0., 360., WHITE, a);
                    p.sector([x + 10., y + 10., 2., 3.5], 0., 360., WHITE, a);
                } else {
                    p.sector([x + 10., y + 10., 3., 4.5], 0., 360., WHITE, a)
                }
                for i in 0..8 {
                    let (s, c) = (i as f32 * FRAC_PI_4).sin_cos();
                    p.line(
                        [
                            x + 10. + 7. * c,
                            y + 10. + 7. * s,
                            x + 10. + 10. * c,
                            y + 10. + 10. * s,
                        ],
                        WHITE,
                        a,
                        if settings { 3. } else { 1.5 },
                    );
                }
            }
            "monitor" => {
                line(1., 3., 19., 3.);
                line(19., 3., 19., 15.);
                line(19., 15., 1., 15.);
                line(1., 15., 1., 3.);
                line(10., 15., 10., 18.);
                line(6., 18., 14., 18.);
            }
            "volume" | "mute" => {
                polygon(&[2., 7., 6., 7., 11., 3., 11., 17., 6., 13., 2., 13.]);
                if key == "mute" {
                    line(14., 7., 19., 13.);
                    line(19., 7., 14., 13.);
                } else {
                    for r in [5., 9.] {
                        p.sector([x + 9., y + 10., r, r + 1.5], 45., 90., WHITE, a)
                    }
                }
            }
            "back" => {
                line(13., 3., 6., 10.);
                line(6., 10., 13., 17.);
            }
            "right" => {
                line(7., 4., 13., 10.);
                line(13., 10., 7., 16.);
            }
            _ => {}
        }
    }
    fn heading(&mut self, title: &str) {
        self.glyph("back", 20., 22., 1., 4);
        self.hit([16., 16., 32., 32.], Action::Page(Page::Main), true);
        self.text(title, [56., 16., 208., 32.], 16., 1., BOLD, LEFT);
    }
    fn tile(&mut self, x: f32, y: f32, index: usize, title: &str, detail: Option<Page>) {
        let key = RADIOS[index];
        let available = self.available(key);
        let on = self.on(key);
        let alpha = if available { 1. } else { 0.47 };
        let mix = if available {
            self.motion.switch[index]
        } else {
            0.
        };
        let area = [x, y, 165., 72.];
        if mix < 1. {
            self.card(area, 18., 0.075)
        }
        if mix > 0. {
            self.panel.round(area, 18., self.accent, mix)
        }
        self.panel
            .ellipse([x + 12., y + 19., 34., 34.], WHITE, 0.10 * alpha);
        self.glyph(key, x + 19., y + 26., alpha, 4);
        let text_width = if detail.is_some() { 72. } else { 104. };
        self.text(
            title,
            [x + 54., y + 13., text_width, 24.],
            self.panel
                .fitted(title, 13.5, text_width - 1., BOLD)
                .max(11.),
            alpha,
            BOLD,
            LEFT,
        );
        let ssid = field(&self.state["wifi"], "ssid");
        let subtitle = if !self.state.is_object() {
            self.t("正在读取…", "Loading…")
        } else if key == "wifi" && !ssid.is_empty() {
            ssid
        } else if !available && key == "wifi" && self.state["wifiAdapter"] != false {
            self.t("状态未知", "Unknown")
        } else if !available {
            self.t("不可用", "Unavailable")
        } else if on {
            self.t("已开启", "On")
        } else {
            self.t("已关闭", "Off")
        };
        self.text(
            subtitle,
            [x + 54., y + 39., text_width, 20.],
            11.5,
            alpha * 0.75,
            NORMAL,
            LEFT,
        );
        self.hit(
            [x, y, if detail.is_some() { 127. } else { 165. }, 72.],
            Action::Send(key, json!(!on)),
            available,
        );
        if let Some(page) = detail {
            self.panel
                .line([x + 127., y + 14., x + 127., y + 58.], WHITE, 0.17, 1.);
            self.glyph("right", x + 136., y + 26., 1., 4);
            self.hit([x + 127., y, 38., 72.], Action::Page(page), true);
        }
    }
    fn track(&mut self, key: String, left: f32, y: f32, bad: bool) {
        let level = self.level(&key);
        let w = 289. - left;
        let amount = w * level as f32 / 100.;
        let p = self.panel;
        p.round([left, y - 3., w, 6.], 3., WHITE, 0.19);
        if amount > 0. {
            p.round([left, y - 3., amount, 6.], 3., self.accent, 1.)
        }
        p.ellipse([left + amount - 9., y - 8., 18., 18.], 0, 0.20);
        p.ellipse([left + amount - 9., y - 9., 18., 18.], WHITE, 1.);
        if self.ui.drag.as_ref().is_some_and(|(k, _)| k == &key) {
            p.ellipse([left + amount - 4., y - 4., 8., 8.], self.accent, 1.);
        }
        let pct = format!("{level}%");
        self.text(
            if bad { self.t("失败", "Error") } else { &pct },
            [297., y - 16., 47., 32.],
            12.,
            0.88,
            NORMAL,
            RIGHT,
        );
        self.hit(
            [left - 9., y - 16., w + 18., 32.],
            Action::Slider(key, left),
            true,
        );
    }
    fn monitor(&self, m: &Value, y: f32, quick: bool) {
        let name = if internal(m) {
            self.t("内置屏", "Built-in")
        } else if field(m, "name").is_empty() {
            self.t("外接屏", "External")
        } else {
            field(m, "name")
        };
        self.glyph(
            if internal(m) { "sun" } else { "monitor" },
            28.,
            y + 10.,
            1.,
            4,
        );
        if quick {
            self.text(name, [56., y, 67., 40.], 11.5, 0.95, BOLD, LEFT)
        } else {
            self.text(name, [57., y + 4., 182., 32.], 13., 1., BOLD, LEFT)
        }
    }
    fn main(&mut self, power: &Power) {
        let c = self.center;
        let s = &c.state;
        let title = c.t("控制中心", "Control center");
        self.text(
            title,
            [16., 16., 98., 32.],
            self.panel.fitted(title, 14.5, 97., BOLD).max(11.),
            1.,
            BOLD,
            LEFT,
        );
        self.glyph("settings", 329., 22., 1., 4);
        self.hit([322., 16., 34., 32.], Action::Settings, true);
        let status = if c.failed {
            c.t("设置未能打开", "Settings unavailable")
        } else if flag(s, "ethernet") {
            c.t("以太网", "Ethernet")
        } else {
            field(&s["wifi"], "ssid")
        };
        if !status.is_empty() {
            self.card([118., 17., 143., 30.], 15., 0.08);
            self.text(status, [124., 16., 131., 32.], 12., 0.82, NORMAL, CENTER);
        }
        if c.available("battery") {
            let n = integer(&s["battery"], "percent").clamp(0, 100);
            self.text(
                &format!("{n}%"),
                [267., 16., 50., 32.],
                12.,
                0.8,
                NORMAL,
                CENTER,
            );
        }
        self.tile(16., 60., 0, "Wi-Fi", Some(Page::Wifi));
        self.tile(
            191.,
            60.,
            1,
            c.t("蓝牙", "Bluetooth"),
            Some(Page::Bluetooth),
        );
        self.power_tile(power);
        self.tile(191., 142., 2, c.t("飞行模式", "Airplane mode"), None);
        let muted = *c.value("mute") == true;
        self.card([16., 226., 340., 40.], 14., 0.06);
        self.glyph(
            if muted { "mute" } else { "volume" },
            28.,
            236.,
            if c.available("audio") { 1. } else { 0.45 },
            4,
        );
        if c.available("audio") {
            self.track("volume".into(), 64., 246., false);
            self.hit(
                [20., 230., 32., 32.],
                Action::Send("mute", json!(!muted)),
                true,
            );
        } else {
            self.text(
                c.t("没有可用的音频输出", "No audio output"),
                [62., 226., 280., 40.],
                12.,
                0.5,
                NORMAL,
                LEFT,
            );
        }
        let mut y = 278.;
        for built_in in [true, false] {
            if let Some(m) = c.quick(built_in) {
                self.card([16., y, 340., 40.], 14., 0.06);
                self.monitor(m, y, true);
                self.hit([16., y, 110., 40.], Action::Page(Page::Brightness), true);
                self.track(light(m), 137., y + 20., failed(s, m));
                y += 52.;
            }
        }
        let bottom = y.max(278. + 52. * c.reserved as f32);
        let audio = &s["audio"];
        let choices = rows(&audio["outputs"]);
        let name = choices
            .iter()
            .find(|a| id(a) == field(audio, "output"))
            .map(|a| field(a, "name"))
            .filter(|s| !s.is_empty())
            .unwrap_or(c.t("音频输出", "Audio output"));
        self.button(
            [16., bottom, 165., 34.],
            name,
            Action::OutputPicker,
            !choices.is_empty(),
        );
        self.card([191., bottom, 165., 34.], 10., 0.08);
        self.text(
            c.t("屏幕亮度", "Brightness"),
            [205., bottom, 120., 34.],
            12.,
            0.95,
            NORMAL,
            CENTER,
        );
        self.glyph("right", 324., bottom + 7., 0.75, 4);
        self.hit(
            [191., bottom, 165., 34.],
            Action::Page(Page::Brightness),
            true,
        );
        if c.ui.picker {
            // The picker is modal. Never leak a click or tab to a concealed toggle.
            self.hits.clear();
            let count = choices.len().min(8).min(((bottom - 12.) / 36.) as usize);
            self.scroll = self.scroll.min(choices.len() - count);
            let y = bottom - 4. - count as f32 * 36. + c.motion.lift;
            self.panel.round(
                [20., y - 4., 332., count as f32 * 36. + 8.],
                14.,
                0x2a2a30,
                1.,
            );
            for (i, item) in choices.iter().skip(self.scroll).take(count).enumerate() {
                let area = [24., y + i as f32 * 36., 324., 34.];
                if id(item) == field(audio, "output") {
                    self.panel.round(area, 10., self.accent, 0.55);
                }
                self.button(
                    area,
                    field(item, "name"),
                    Action::Send("output", json!(id(item))),
                    !id(item).is_empty(),
                );
            }
        }
    }
    fn scrollbar(&self, y: f32, height: f32, total: usize, visible: usize) {
        if total <= visible {
            return;
        }
        let unit = height / total as f32;
        self.panel.round(
            [
                361.,
                y + unit * self.scroll as f32,
                3.,
                unit * visible as f32,
            ],
            1.5,
            WHITE,
            0.55,
        );
    }
    fn brightness(&mut self) {
        let c = self.center;
        let s = &c.state;
        self.heading(c.t("屏幕亮度", "Display brightness"));
        self.button(
            [270., 16., 86., 32.],
            c.t("重新检测", "Rescan"),
            Action::Rescan,
            true,
        );
        let list = screens(s);
        let footer = self.height - 44.;
        if let Some(active) = list
            .iter()
            .find(|m| id(m) == field(&s["brightness"], "display"))
            .or_else(|| list.first())
        {
            if c.can_link() {
                let area = [16., 60., 120., 32.];
                self.card(area, 10., 0.08);
                self.text(
                    c.t("外屏联动", "Link ext."),
                    [26., 60., 68., 32.],
                    12.,
                    0.94,
                    BOLD,
                    LEFT,
                );
                self.panel.round([95., 67., 32., 18.], 9., WHITE, 0.2);
                self.panel
                    .round([95., 67., 32., 18.], 9., self.accent, c.motion.link);
                self.panel
                    .ellipse([97. + 14. * c.motion.link, 69., 14., 14.], WHITE, 1.);
                self.hit(area, Action::Link, true);
            } else {
                self.text(
                    c.t("快捷亮度", "Quick presets"),
                    [22., 60., 112., 32.],
                    12.,
                    0.8,
                    BOLD,
                    LEFT,
                );
            }
            for (i, n) in [25, 50, 75].into_iter().enumerate() {
                let area = [146. + 71. * i as f32, 60., 65., 32.];
                if n == c.level(&light(active)) {
                    self.panel.round(area, 10., self.accent, 0.94)
                } else {
                    self.card(area, 10., 0.09)
                }
                self.text(&format!("{n}%"), area, 12., 1., BOLD, CENTER);
                self.hit(area, Action::Preset(id(active).to_owned(), n), true);
            }
            let visible = (((footer - 98.) / 76.) as usize).clamp(1, 3);
            self.scroll = self.scroll.min(list.len().saturating_sub(visible));
            for (i, m) in list.iter().skip(self.scroll).take(visible).enumerate() {
                let y = 104. + i as f32 * 76.;
                let area = [16., y, 340., 69.];
                let marked = id(m) == id(active);
                self.card(area, 15., 0.078);
                if marked {
                    self.panel.round(area, 15., self.accent, 0.18)
                }
                self.monitor(m, y, false);
                self.text(
                    if marked {
                        c.t("已选中", "Selected")
                    } else {
                        c.t("选择", "Select")
                    },
                    [244., y + 4., 99., 32.],
                    11.5,
                    if marked { 0.96 } else { 0.59 },
                    NORMAL,
                    RIGHT,
                );
                self.hit([16., y, 340., 35.], Action::Select(id(m).to_owned()), true);
                self.glyph("sun", 28., y + 41., 0.75, 4);
                self.track(light(m), 64., y + 51., failed(s, m));
            }
            self.scrollbar(104., visible as f32 * 76. - 7., list.len(), visible);
        } else {
            self.card([16., 64., 340., (footer - 82.).max(0.)], 18., 0.08);
            self.glyph("monitor", 176., 115., 0.8, 4);
            self.text(
                if s.is_object() {
                    c.t("未检测到可调亮度的屏幕", "No adjustable display found")
                } else {
                    c.t("正在检测显示器…", "Checking displays…")
                },
                [24., 155., 324., 28.],
                14.,
                1.,
                BOLD,
                CENTER,
            );
            self.text(
                c.t(
                    "外接屏请确认电源、视频线与 DDC/CI 开关",
                    "Check power, cable and DDC/CI on the monitor.",
                ),
                [22., 190., 328., 22.],
                11.5,
                0.68,
                NORMAL,
                CENTER,
            );
        }
        let hint = if c.failed {
            c.t("设置未能打开", "Settings unavailable")
        } else if !rows(&s["brightness"]["failed"]).is_empty() {
            c.t("亮度设置失败，请重新检测", "Write failed. Rescan displays.")
        } else if integer(&s["brightness"], "externalUnavailable") > 0 {
            c.t(
                "部分外屏不可调，请检查 DDC/CI",
                "Check DDC/CI for missing displays",
            )
        } else if list.is_empty() {
            c.t("接通屏幕后可重新检测", "Reconnect and rescan")
        } else {
            c.t(
                "点击屏幕名称选择，滚轮微调",
                "Pick a screen. Scroll to adjust.",
            )
        };
        self.text(hint, [21., footer, 222., 30.], 11.4, 0.74, NORMAL, LEFT);
        self.button(
            [254., footer, 102., 30.],
            c.t("显示设置", "Display settings"),
            Action::Settings,
            true,
        );
    }
    fn details(&mut self) {
        let c = self.center;
        let wifi = c.page == Page::Wifi;
        let key = c.page.name();
        let available = c.available(key);
        let present = wifi && !available && c.state["wifiAdapter"] != false;
        let on = c.on(key);
        self.heading(if wifi {
            "Wi-Fi"
        } else {
            c.t("蓝牙", "Bluetooth")
        });
        let area = [302., 20., 54., 26.];
        if on && available {
            self.panel.round(area, 10., self.accent, 0.86);
        }
        self.button(
            area,
            if !available {
                "—"
            } else if on {
                c.t("开", "On")
            } else {
                c.t("关", "Off")
            },
            Action::Send(key, json!(!on)),
            available,
        );
        let data = if wifi || !c.dedicated {
            &c.state
        } else {
            &c.devices
        };
        let incomplete = !wifi && on && flag(data, "bluetoothListIncomplete");
        let refresh = wifi || incomplete;
        let footer = self.height - 44.;
        let label = if c.failed {
            c.t("设置未能打开，重试", "Couldn't open settings. Retry")
        } else if wifi {
            c.t("更多 Wi-Fi 设置", "More Wi-Fi settings")
        } else {
            c.t("更多蓝牙设置", "More Bluetooth settings")
        };
        self.button(
            [16., footer, if refresh { 248. } else { 340. }, 34.],
            label,
            Action::Settings,
            true,
        );
        if refresh {
            self.button(
                [270., footer, 86., 34.],
                c.t("刷新", "Refresh"),
                Action::Send(if wifi { "scan" } else { "retry-devices" }, Value::Null),
                available || present,
            );
        }
        let items = &data[if wifi { "networks" } else { "devices" }];
        let list = rows(items);
        let error = if wifi {
            integer(data, "wifiListError")
        } else {
            0
        };
        let msg = if !c.state.is_object() {
            c.t("正在读取…", "Loading…")
        } else if !available && !present {
            c.t("当前不可用", "Unavailable")
        } else if available && !on {
            c.t("已关闭", "Off")
        } else if error == 5 {
            c.t(
                "请检查 Windows 位置权限，或在设置中查看网络",
                "Check Windows location permissions",
            )
        } else if error != 0 {
            c.t(
                "网络读取失败，请刷新或打开设置",
                "Couldn't read networks. Refresh or open Settings.",
            )
        } else if !items.is_array() {
            c.t("正在读取…", "Loading…")
        } else if list.is_empty() && incomplete {
            c.t(
                "设备列表读取失败，请刷新",
                "Couldn't read devices. Refresh to try again.",
            )
        } else if list.is_empty() {
            c.t("未找到设备或网络", "Nothing found nearby")
        } else {
            ""
        };
        if !msg.is_empty() {
            self.text(
                msg,
                [16., 54., 340., (footer - 54.).max(20.)],
                13.,
                0.7,
                NORMAL,
                CENTER,
            );
            return;
        }
        let visible = (((footer - 54.) / 48.) as usize).max(1);
        self.scroll = self.scroll.min(list.len().saturating_sub(visible));
        for (i, m) in list.iter().skip(self.scroll).take(visible).enumerate() {
            let y = 54. + 48. * i as f32;
            let connected = flag(m, "connected");
            let name = field(m, if wifi { "ssid" } else { "name" });
            let signal = (integer(m, "signal").clamp(0, 99) / 25) + 1;
            let area = [16., y, 340., 44.];
            self.card(area, 11., 0.065);
            if connected {
                self.panel.round(area, 11., self.accent, 0.2)
            }
            self.glyph(key, 28., y + 13., 1., signal);
            self.text(name, [62., y + 2., 196., 22.], 13., 1., BOLD, LEFT);
            let mut status = if connected {
                c.t("已连接", "Connected")
            } else if wifi && flag(m, "secured") {
                c.t("安全", "Secured")
            } else if wifi {
                c.t("开放", "Open network")
            } else if m["paired"] != false {
                c.t("已配对 · 未连接", "Paired · Disconnected")
            } else {
                c.t("未配对", "Not paired")
            };
            if wifi && field(&data["join"], "ssid") == name {
                status = match field(&data["join"], "status") {
                    "started" => c.t("正在连接…", "Connecting…"),
                    "failed" | "needs-password" => {
                        c.t("连接失败，请重试", "Could not connect. Try again.")
                    }
                    "unsupported" => c.t("请在 Windows 设置中连接", "Use Windows settings"),
                    _ => status,
                };
            }
            if !wifi && id(&data["pair"]) == id(m) && data["pair"]["success"] == false {
                status = c.t("请在 Windows 设置中配对", "Pair in Windows settings");
            }
            self.text(status, [62., y + 23., 202., 18.], 11.5, 0.68, NORMAL, LEFT);
            let button = [265., y + 6., 83., 32.];
            if wifi {
                let action = if connected {
                    Action::Send("disconnect", Value::Null)
                } else if flag(m, "secured") && !flag(m, "known") {
                    Action::Password(name.to_owned())
                } else {
                    Action::Send("connect", json!({"ssid":name}))
                };
                self.button(
                    button,
                    if connected {
                        c.t("断开", "Disconnect")
                    } else {
                        c.t("连接", "Connect")
                    },
                    action,
                    available && !name.is_empty(),
                );
            } else if flag(m, "canPair") {
                self.button(
                    button,
                    c.t("配对", "Pair"),
                    Action::Send("pair", json!(id(m))),
                    !id(m).is_empty(),
                );
            }
        }
        self.scrollbar(54., visible as f32 * 48. - 4., list.len(), visible);
    }
    fn accessory(&self, keyboard: bool, x: f32, y: f32, k: f32) {
        let p = self.panel;
        let line = |a, b, d, e| {
            p.line(
                [x + a * k, y + b * k, x + d * k, y + e * k],
                WHITE,
                0.95,
                1.5 * k,
            )
        };
        if keyboard {
            line(-11., -7., 11., -7.);
            line(11., -7., 11., 7.);
            line(-11., 7., 11., 7.);
            line(-11., -7., -11., 7.);
            for top in [-4.5, -1.25] {
                for col in -2..=2 {
                    p.round(
                        [
                            x + (col as f32 * 3.7 - 0.9) * k,
                            y + top * k,
                            1.8 * k,
                            1.8 * k,
                        ],
                        0.4 * k,
                        WHITE,
                        1.,
                    );
                }
            }
            line(-5., 3.5, 5., 3.5);
        } else {
            for (offset, start) in [(-3., 270.), (3., 90.)] {
                p.sector(
                    [x, y + offset * k, 5.8 * k, 7.3 * k],
                    start,
                    180.,
                    WHITE,
                    0.95,
                );
            }
            line(-6.55, -3., -6.55, 3.);
            line(6.55, -3., 6.55, 3.);
            line(0., -6., 0., -2.);
        }
    }
    fn reading(&self, m: &Accessory, short: bool) -> String {
        if m.percent >= 0 {
            return format!("{}%", m.percent.min(100));
        }
        match (m.state, short) {
            (3, true) => self.t("充电", "Chg."),
            (3, false) => self.t("充电中", "Charging"),
            (4, true) => self.t("休眠", "Zzz"),
            (4, false) => self.t("休眠", "Asleep"),
            (1, true) => "…",
            _ => "—",
        }
        .into()
    }
    fn tint(m: &Accessory) -> u32 {
        match (m.state, m.percent) {
            (3, _) => 0x6af1be,
            (_, ..=-1) => 0xb2bac7,
            (_, 0..=15) => 0xff8380,
            (_, 16..=30) => 0xffc46c,
            _ => 0x71ebba,
        }
    }
    fn power_tile(&mut self, power: &Power) {
        let area = [16., 142., 165., 72.];
        self.card(area, 18., 0.075);
        let a = &power.mouse;
        let b = &power.keyboard;
        let low = if b.percent >= 0 && (a.percent < 0 || b.percent < a.percent) {
            b
        } else {
            a
        };
        let charging = a.state == 3 || b.state == 3;
        let color = if charging { 0x6af1be } else { Self::tint(low) };
        let p = self.panel;
        p.ellipse([28., 161., 34., 34.], color, 0.15);
        p.round([34.5, 172., 19., 12.], 3., color, 0.90);
        p.round([36., 173.5, 16., 9.], 1.65, 0x172c2c, 1.);
        p.round([54.5, 176., 1.8, 4.], 0.8, color, 0.94);
        if charging {
            p.polygon(
                &[
                    45., 173.9, 40.2, 178.5, 43.3, 178.5, 42.4, 182.2, 47.8, 177.1, 44.5, 177.1,
                ],
                color,
                1.,
                0.35,
            );
        } else if low.percent >= 0 {
            p.round(
                [37.4, 175., (0.13 * low.percent as f32).clamp(1., 13.), 6.],
                1.,
                color,
                1.,
            );
        }
        self.text(
            self.t("设备电量", "Batteries"),
            [70., 154., 86., 23.],
            13.5,
            1.,
            BOLD,
            LEFT,
        );
        self.glyph("right", 154., 156., 0.7, 4);
        self.accessory(false, 75., 191., 0.64);
        self.accessory(true, 126., 191., 0.65);
        self.text(
            &self.reading(a, true),
            [84., 181., 33., 20.],
            11.5,
            0.95,
            NORMAL,
            LEFT,
        );
        self.text(
            &self.reading(b, true),
            [137., 181., 38., 20.],
            11.5,
            0.95,
            NORMAL,
            LEFT,
        );
        self.hit(area, Action::Page(Page::Power), true);
    }
    fn batteries(&mut self, power: &Power, now: u64) {
        let c = self.center;
        self.heading(c.t("设备电量", "Device batteries"));
        let elapsed = now.saturating_sub(power.checked) / 1000;
        let cooling = power.checked != 0 && elapsed < 5;
        self.button(
            [277., 17., 79., 30.],
            if power.loading {
                c.t("读取中…", "Reading…")
            } else if cooling {
                c.t("已更新", "Updated")
            } else {
                c.t("刷新", "Refresh")
            },
            Action::Battery,
            !power.loading && !cooling,
        );
        let h = ((self.height - 126.) / 2.).clamp(88., 118.);
        for (keyboard, m, y) in [(false, &power.mouse, 60.), (true, &power.keyboard, 70. + h)] {
            let p = self.panel;
            let color = Self::tint(m);
            self.card([16., y, 340., h], 16., 0.082);
            p.ellipse([30., y + 15., 38., 38.], WHITE, 0.105);
            self.accessory(keyboard, 49., y + 34., 1.);
            let kind = if keyboard {
                c.t("键盘", "Keyboard")
            } else {
                c.t("鼠标", "Mouse")
            };
            let name = String::from_utf16_lossy(m.name.units());
            self.text(
                if name.is_empty() { kind } else { &name },
                [80., y + 11., 164., 23.],
                14.5,
                1.,
                BOLD,
                LEFT,
            );
            p.label(
                &self.reading(m, false),
                [245., y + 12., 94., 39.],
                if m.percent >= 0 { 24. } else { 16. },
                color,
                1.,
                700,
                RIGHT,
            );
            let status = match m.state {
                0 => c.t("接收器未连接", "No receiver").to_owned(),
                1 => c.t("正在读取…", "Reading…").to_owned(),
                4 => c.t("等待唤醒", "Waiting for wake").to_owned(),
                5 => c.t("设备未响应", "No response").to_owned(),
                6 => c.t("接口不可用", "Interface unavailable").to_owned(),
                7 => c.t("多个同型号接收器", "Multiple receivers").to_owned(),
                3 if m.percent == 100 => format!("{kind} · {}", c.t("已充满", "Full")),
                _ => format!("{kind} · 2.4 GHz"),
            };
            self.text(&status, [80., y + 35., 166., 17.], 12., 0.72, NORMAL, LEFT);
            let estimated = m.state == 3 && m.percent < 0 && m.receiver >= 0;
            let amount = if estimated { m.receiver } else { m.percent }.clamp(0, 100);
            let bar = y + h - 48.;
            p.round([32., bar, 308., 6.], 3., WHITE, 0.16);
            if amount > 0 {
                p.round(
                    [32., bar, 3.08 * amount as f32, 6.],
                    3.,
                    color,
                    if estimated { 0.53 } else { 1. },
                )
            }
            let note = match m.state {
                3 if estimated => format!(
                    "{}{amount}%{}",
                    c.t("接收器报告 ", "Reported "),
                    c.t(
                        "，充电时读数可能不更新",
                        " · may not update during charging"
                    )
                ),
                3 if m.percent == 100 => c.t("电量已满", "Fully charged").into(),
                3 => c
                    .t("充电时暂不提供实时百分比", "No live reading while charging")
                    .into(),
                2 if m.percent <= 15 => c
                    .t("电量较低，建议充电", "Low battery · charge soon")
                    .into(),
                2 => c.t("正在使用电池", "On battery").into(),
                _ if m.last >= 0 => format!(
                    "{}{}%{}",
                    c.t("上次读数 ", "Last reading "),
                    m.last,
                    c.t("，唤醒后刷新", " · wake and refresh")
                ),
                1 => c
                    .t("正在查询设备电量", "Requesting battery level")
                    .to_owned(),
                0 => c
                    .t(
                        "插入 2.4 GHz 接收器后刷新",
                        "Connect the receiver and refresh",
                    )
                    .into(),
                7 => c
                    .t("请只接入一个同型号接收器", "Use one receiver of this type")
                    .into(),
                _ => c
                    .t(
                        "请唤醒设备，或退出设备配置工具后刷新",
                        "Wake the device or close its configuration tool",
                    )
                    .into(),
            };
            self.text(
                &note,
                [32., y + h - 33., 308., 21.],
                11.8,
                0.78,
                NORMAL,
                LEFT,
            );
        }
        let updated = if power.loading {
            c.t("正在刷新设备电量…", "Updating batteries…").to_owned()
        } else if power.checked == 0 {
            String::new()
        } else if elapsed < 5 {
            c.t("刚刚更新", "Updated just now").into()
        } else {
            format!("{elapsed}{}", c.t(" 秒前更新", " seconds ago"))
        };
        self.text(
            &updated,
            [16., self.height - 47., 340., 25.],
            12.,
            0.65,
            NORMAL,
            CENTER,
        );
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_center_draw(
    c: &mut Center,
    p: &Panel,
    power: &Power,
    now: u64,
    height: f32,
    liquid: bool,
) {
    c.expire(now);
    let accent = field(&c.state, "accent")
        .strip_prefix('#')
        .filter(|s| s.len() == 6)
        .and_then(|s| u32::from_str_radix(s, 16).ok())
        .unwrap_or(0x0067c0);
    let mut view = View {
        center: c,
        panel: p,
        hits: Vec::with_capacity(c.ui.hits.len().max(16)),
        scroll: c.ui.scroll,
        height,
        liquid,
        accent,
    };
    match c.page {
        Page::Main => view.main(power),
        Page::Brightness => view.brightness(),
        Page::Power => view.batteries(power, now),
        _ => view.details(),
    }
    let View { hits, scroll, .. } = view;
    c.ui.scroll = scroll;
    if let Some(i) = c.ui.hover {
        if let Some(h) = hits
            .get(i)
            .filter(|h| h.enabled && c.ui.hits.get(i).is_some_and(|old| old.action == h.action))
        {
            c.ui.highlight = h.area;
        } else {
            c.ui.hover = None;
            c.motion.ink = 0.;
        }
    }
    if c.motion.ink > 0. {
        p.round(c.ui.highlight, 10., WHITE, 0.085 * c.motion.ink)
    }
    if let Some((i, a)) = &c.ui.pressed
        && let Some(h) = hits.get(*i).filter(|h| h.action == *a)
    {
        p.round(h.area, 10., 0, 0.10);
    }
    if let Some(i) = c.ui.focus
        && let Some(h) = hits.get(i).filter(|h| h.enabled)
    {
        let [x, y, w, height] = h.area;
        p.round([x + 5., y + height - 3., w - 10., 2.], 1., 0x9eb6ff, 1.);
    }
    c.ui.hits = hits;
}
#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<Power>() == 80);

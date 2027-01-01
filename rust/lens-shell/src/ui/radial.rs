//! Key codes and modifier bits match the desktop's ValidRadialShortcut.
//! Capture runs only while the recorder dialog owns focus.
use super::{canvas::*, *};

use lens_core::pages::valid_radial_shortcut as valid;
pub(super) fn label(code: u32) -> String {
    if !valid(code) {
        return "—".into();
    }
    let mut parts = vec![];
    for (bit, name) in [(2, "Ctrl"), (1, "Alt"), (4, "Shift"), (8, "Win")] {
        if code >> 8 & bit != 0 {
            parts.push(name.to_owned());
        }
    }
    let vk = code & 255;
    let key = match vk {
        8 => "Backspace",
        9 => "Tab",
        13 => "Enter",
        19 => "Pause",
        20 => "Caps Lock",
        32 => "Space",
        33 => "Page Up",
        34 => "Page Down",
        35 => "End",
        36 => "Home",
        37 => "Left",
        38 => "Up",
        39 => "Right",
        40 => "Down",
        44 => "Print Screen",
        45 => "Insert",
        46 => "Delete",
        144 => "Num Lock",
        145 => "Scroll Lock",
        106..=111 => ["Num *", "Num +", "Num ,", "Num -", "Num .", "Num /"][(vk - 106) as usize],
        186..=192 => [";", "=", ",", "-", ".", "/", "\x60"][(vk - 186) as usize],
        219..=222 => ["[", "\\", "]", "'"][(vk - 219) as usize],
        226 => "OEM 102",
        _ => "",
    };
    parts.push(match vk {
        48..=57 | 65..=90 => (vk as u8 as char).to_string(),
        96..=105 => format!("Num {}", vk - 96),
        112..=135 => format!("F{}", vk - 111),
        _ => key.into(),
    });
    parts.join(" + ")
}
impl Ui {
    pub fn recording(&self) -> bool {
        self.prompt == Some(Prompt::Record)
    }
    pub fn capture_command(&self) -> Option<Id> {
        self.recording().then_some(if self.point.page == "dock" {
            "dock|summonCapture"
        } else {
            "radial|capture"
        })
    }
    pub(super) fn shortcut_available(&self) -> bool {
        match self.point.page {
            "dock" => {
                !self.busy("dock")
                    && self.state("dock")["summonEnabled"] == true
                    && self.state("dock")["summonMode"] == "shortcut"
            }
            "radial" => !self.busy("radial"),
            _ => false,
        }
    }
    pub(super) fn valid_shortcut(&self, code: u32) -> bool {
        if self.point.page == "dock" {
            code != 0 && lens_core::dock::lens_dock_shortcut(code)
        } else {
            valid(code)
        }
    }
    pub(super) fn begin_recording(&mut self) {
        self.dispatch("radial", "record", Value::Null);
    }
    pub(super) fn record_key(&mut self, key: u32) -> Option<Action> {
        let vk = key & 255;
        match vk {
            27 | 229 | 231 => return self.answer(false),
            16..=18 | 91 | 92 | 160..=165 => return None,
            _ => {}
        }
        // Event bits are Shift, Ctrl, Alt, Win. The wire uses Alt, Ctrl, Shift, Win.
        let flags = key >> 16;
        let modifiers = (flags & 10) | ((flags & 1) << 2) | ((flags & 4) >> 2);
        let code = vk | (modifiers << 8);
        self.shortcut = Some(if self.valid_shortcut(code) { code } else { 0 });
        None
    }
}
impl Scene<'_> {
    pub fn shortcut_row(&mut self, p: Id) {
        let field = if p == "dock" {
            "summonShortcutCode"
        } else {
            "shortcutCode"
        };
        let code = self.ui.state(p)[field]
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .unwrap_or_default();
        let b = self.row(64., self.t("快捷键", "Shortcut"));
        self.label(
            rect(b.x + b.w * 0.32, b.y, b.w * 0.68 - 170., b.h),
            &label(code),
            15.,
            TEXT,
            true,
            1,
        );
        self.button(
            rect(b.right() - 149., b.mid() - 17., 129., 34.),
            &format!("cmd/{p}/record"),
            self.t("录制快捷键", "Record shortcut"),
            Control::Set(p, "record", Value::Null),
            false,
            !self.ui.busy(p),
        );
        if p == "dock" && code != 0 {
            self.action(
                p,
                "summonShortcut",
                self.t("移除快捷键", "Remove shortcut"),
                self.t("清除", "Clear"),
            );
            if self.ui.state(p)["enabled"] == true
                && self.ui.state(p)["summonHotkeyRegistered"] == false
                && !self.ui.recording()
                && !self.ui.busy(p)
            {
                self.note(
                    self.t(
                        "快捷键不可用，请换一组。",
                        "Shortcut unavailable. Choose another.",
                    ),
                    0xffeca29d,
                );
            }
        }
    }
    pub fn radial_settings(&mut self) {
        let p = "radial";
        self.shortcut_row(p);
        self.note(
            self.t(
                "第 7 格为截图工具，其余位置暂不可用。",
                "Slot 7 takes screenshots. Other slots are unavailable.",
            ),
            DIM,
        );
        self.material(p);
        self.reset(p);
    }
}

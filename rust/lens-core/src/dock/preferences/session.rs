//! Dock session policy. The host supplies its monitor inventory, file store,
//! and page command values so these routines never access the real desktop.
use super::{Settings, Text, View, bytes, strings, utf8};
use serde_json::{Value, json};
use std::ffi::c_void;

#[repr(C)]
pub struct Status {
    names: View<Text>,
    material: Text,
    load: Text,
    error: Text,
    visible: usize,
    missing: usize,
    cached: usize,
    pinned: usize,
    added: usize,
    removed: usize,
    selected: i32,
    running: bool,
    layers: bool,
    registered: bool,
    applied: bool,
    saved: bool,
}

pub(super) fn status(fields: &Settings, state: &Status) -> Option<String> {
    let mut map = fields.save();
    for name in [
        "frosted",
        "transparent",
        "acrylic",
        "controlCenter",
        "lumeVisible",
        "lumePosition",
    ] {
        map.remove(name);
    }
    let material = if fields.transparent {
        "none"
    } else if fields.acrylic {
        "acrylic"
    } else if fields.frosted {
        "frosted-glass"
    } else {
        "liquid-glass"
    };
    let edge = match fields.edge {
        1 => "top",
        2 => "left",
        3 => "right",
        _ => "bottom",
    };
    let position = match fields.positionMode {
        1 => "left",
        2 => "right",
        _ => "center",
    };
    let names = strings(&state.names)?;
    let mut extras = json!({
       "version":1,"type":"dock-state","screen":state.selected,"screenCount":names.len(),"screenNames":names,
       "running":state.running,"visibleItems":state.visible,"layersVisible":state.layers,"missingIcons":state.missing,
       "iconCachePaths":state.cached,"material":material,"systemTray":fields.controlCenter,
       "showNotificationArea":fields.showNotificationArea,"summonMode":if fields.summonMode==1{"edge"}else{"shortcut"},
       "summonHotkeyRegistered":state.registered,"launchpadRemoved":state.removed,"positionMode":position,"edge":edge,
       "pinned":state.pinned,"added":state.added,"materialStatus":utf8(&state.material)?,"loadStatus":utf8(&state.load)?,
       "error":utf8(&state.error)?,"result":if state.applied{"applied"}else{"snapshot"},"saved":state.saved
    });
    map.append(extras.as_object_mut()?);
    serde_json::to_string(&map).ok()
}

// Command ordinals are translated by name at the C++ boundary. Keep raw
// PageCommand enum offsets (shared with unrelated modules) out of this ABI.
pub(super) fn update(v: &mut Settings, code: usize, n: usize) -> bool {
    let Ok(n) = i32::try_from(n) else {
        return false;
    };
    match code {
        0 => v.enabled = true,
        1 => v.enabled = false,
        2..=5 => {
            v.acrylic = code == 4;
            v.transparent = code == 5;
            if code != 5 {
                v.frosted = code == 3;
            }
        }
        6 | 7 => v.reflection = code == 6,
        8 | 9 => v.animation = code == 8,
        10 | 11 => v.animateRestore = code == 10,
        12 | 13 => v.animateLaunch = code == 12,
        14 | 15 => v.animateClose = code == 14,
        16 | 17 => v.runningPreview = code == 17,
        18 | 19 => v.showRunning = code == 18,
        20 | 21 => v.controlCenter = code == 20,
        22 | 23 => v.showNotificationArea = code == 22,
        24 | 25 => v.summonEnabled = code == 24,
        26 | 27 => v.summonMode = (code - 26) as i32,
        28..=30 => v.positionMode = (code - 28) as i32,
        31..=34 => v.edge = (code - 31) as i32,
        35 | 36 => v.launchpadEnabled = code == 35,
        37 | 38 => v.showStartMenu = code == 37,
        39 => {
            v.frosted = false;
            v.transparent = false;
            v.acrylic = false;
            v.reflection = false;
            v.reflectionRatio = 50;
            v.reflectionTransparency = 50;
            v.showRunning = true;
            v.animation = false;
            v.animateRestore = true;
            v.animateLaunch = true;
            v.animateClose = true;
            v.animationDuration = 400;
            v.showStartMenu = true;
            v.launchpadEnabled = true;
            v.edge = 0;
            v.screen = -1;
            v.iconScale = 100;
            v.position = 50;
            v.positionMode = 0;
            v.positionOffset = 0;
            v.bottomOffset = 0;
            v.iconSpacing = 10;
            v.launchpadScale = 100;
            v.launchpadIconScale = 100;
            v.launchpadMaximized = false;
            v.lumeVisible = true;
            v.lumePosition = 0;
        }
        40 if n <= 1950 => v.animationDuration = 50 + n,
        41 if n <= 4095 => v.summonShortcutCode = n as u32,
        42 if n <= 80 => v.launchpadScale = 60 + n,
        43 if n <= 70 => v.launchpadIconScale = 50 + n,
        44 if n <= 50 => v.positionOffset = n,
        45 if n <= 100 => v.reflectionRatio = n,
        46 if n <= 100 => v.reflectionTransparency = n,
        47 if n <= 70 => v.iconScale = 50 + n,
        48 if n <= 100 => v.position = n,
        49 if n <= 160 => v.bottomOffset = n,
        50 if n <= 20 => v.iconSpacing = 4 + n,
        51 if n <= 1 => v.launchpadMaximized = n != 0,
        52 if v.summonMode==1=>v.summonMode=0,
        _ => return false,
    }
    true
}

/// # Safety
/// Message must refer to immutable UTF-8 data for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_dock_middle_message(message: Text) -> i32 {
    let Ok(Value::Object(cmd)) = serde_json::from_slice(message.slice()) else {
        return -1;
    };
    if cmd.len() != 3
        || cmd.get("version").and_then(Value::as_f64) != Some(1.)
        || cmd.get("scope").and_then(Value::as_str) != Some("middleClose")
    {
        return -1;
    }
    match cmd.get("action").and_then(Value::as_str) {
        Some("enable") => 1,
        Some("disable") => 0,
        _ => -1,
    }
}

#[repr(C)]
pub struct Files {
    context: *mut c_void,
    access: extern "C" fn(*mut c_void, u32, Text, Text) -> bool,
}
impl Files {
    fn call(&self, action: u32, path: &str, arg: &str) -> bool {
        (self.access)(self.context, action, bytes(path), bytes(arg))
    }
    fn exists(&self, path: &str) -> bool {
        self.call(0, path, "")
    }
    fn read_valid(&self, path: &str) -> bool {
        self.call(1, path, "")
    }
    fn rename(&self, a: &str, b: &str) -> bool {
        self.call(2, a, b)
    }
    fn save(&self) -> bool {
        let valid = if self.exists("") {
            if self.read_valid("") {
                true
            } else {
                let mut isolated = false;
                for i in 0..1024 {
                    let suffix = if i == 0 {
                        ".corrupt".to_string()
                    } else {
                        format!(".corrupt.{i}")
                    };
                    if !self.exists(&suffix) {
                        isolated = self.rename("", &suffix);
                        break;
                    }
                }
                if !isolated {
                    return false;
                }
                false
            }
        } else {
            false
        };
        if self.call(3, ".tmp", "")
            && (!valid || (self.call(4, ".bak.tmp", "") && self.rename(".bak.tmp", ".bak")))
            && self.rename(".tmp", "")
        {
            return true;
        }
        self.call(5, ".tmp", "");
        self.call(5, ".bak.tmp", "");
        false
    }
}
/// # Safety
/// Synchronous callbacks operate on the host's chosen file store only. Suffixes
/// are borrowed until the callback returns. Host must not allow unwinding.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_dock_files(files: &Files, save: bool) -> i32 {
    if save {
        return files.save() as i32;
    }
    let mut status = 0;
    for (suffix, loaded) in [("", 1), (".bak", 2)] {
        if !files.exists(suffix) {
            continue;
        }
        if files.read_valid(suffix) {
            return loaded;
        }
        status = 3;
    }
    status
}

/// # Safety
/// The host supplies a live, synchronous file store. No callbacks are retained.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_dock_middle_apply(
    files: &Files,
    current: bool,
    enabled: bool,
    verify: bool,
    has_path: bool,
) -> u32 {
    if enabled && !verify && !files.call(6, "", "") {
        return 1;
    }
    if current == enabled {
        return 0;
    }
    let data = if enabled {
        r#"{"enabled":true}"#
    } else {
        r#"{"enabled":false}"#
    };
    let temp = ".middle.json.tmp";
    if !has_path || !files.call(8, temp, data) || !files.rename(temp, ".middle.json") {
        if has_path {
            files.call(5, temp, "");
        }
        if enabled {
            files.call(7, "", "");
        }
        return 2;
    }
    if !enabled {
        files.call(7, "", "");
    }
    0
}

/// Static response strings remain valid for the lifetime of the program.
#[unsafe(no_mangle)]
pub extern "C" fn lens_dock_middle_state(
    enabled: bool,
    running: bool,
    verify: bool,
    error: u32,
) -> Text {
    macro_rules! state {
        ($enabled:literal,$failure:literal) => {
            bytes(concat!(
                r#"{"version":1,"type":"middleClose-state","enabled":"#,
                $enabled,
                r#","error":""#,
                $failure,
                r#""}"#
            ))
        };
    }
    let error = if error == 0 && enabled && !verify && !running {
        1
    } else {
        error
    };
    match (enabled, error) {
        (true, 1) => state!("true", "runtime"),
        (false, 1) => state!("false", "runtime"),
        (true, 2) => state!("true", "save"),
        (false, 2) => state!("false", "save"),
        (true, _) => state!("true", ""),
        (false, _) => state!("false", ""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    #[derive(Default)]
    struct Fixture {
        files: BTreeMap<String, String>,
        prior: String,
        fail: bool,
        middle: bool,
        fail_middle: bool,
    }
    extern "C" fn io(ctx: *mut c_void, op: u32, a: Text, b: Text) -> bool {
        // SAFETY: private fixture remains alive throughout lens_dock_files.
        let f = unsafe { &mut *ctx.cast::<Fixture>() };
        let a = utf8(&a).unwrap();
        let b = utf8(&b).unwrap();
        match op {
            0 => f.files.contains_key(a),
            1 => {
                f.prior = f.files.get(a).cloned().unwrap_or_default();
                f.prior.starts_with("good")
            }
            2 => {
                if f.fail && (b.is_empty() || b == ".middle.json") {
                    return false;
                }
                if let Some(v) = f.files.remove(a) {
                    f.files.insert(b.into(), v);
                    true
                } else {
                    false
                }
            }
            3 | 4 => {
                f.files.insert(
                    a.into(),
                    if op == 3 {
                        "good new".into()
                    } else {
                        f.prior.clone()
                    },
                );
                true
            }
            6 => {
                f.middle = !f.fail_middle;
                f.middle
            }
            7 => {
                f.middle = false;
                true
            }
            8 => {
                f.files.insert(a.into(), b.into());
                true
            }
            _ => f.files.remove(a).is_some(),
        }
    }
    #[test]
    fn backup_recovery_quarantine_and_failed_rename_leave_valid_copy() {
        let mut fx = Fixture::default();
        let f = Files {
            context: std::ptr::from_mut(&mut fx).cast(),
            access: io,
        };
        fx.files.insert("".into(), "bad".into());
        fx.files.insert(".bak".into(), "good previous".into());
        fx.files.insert(".corrupt".into(), "prior bad".into());
        // SAFETY: synchronous, fixture-owned memory only.
        unsafe {
            assert_eq!(lens_dock_files(&f, false), 2);
            assert_eq!(lens_dock_files(&f, true), 1);
            assert_eq!(fx.files[".corrupt.1"], "bad");
            assert_eq!(fx.files[".bak"], "good previous");
            fx.files.insert("".into(), "good current".into());
            fx.fail = true;
            assert_eq!(lens_dock_files(&f, true), 0);
            assert_eq!(fx.files[""], "good current");
            assert_eq!(fx.files[".bak"], "good current");
            assert!(!fx.files.contains_key(".tmp") && !fx.files.contains_key(".bak.tmp"));
        }
    }
    #[test]
    fn middle_close_rolls_back_new_hook_if_save_fails() {
        let mut fx = Fixture {
            fail: true,
            ..Default::default()
        };
        let f = Files {
            context: std::ptr::from_mut(&mut fx).cast(),
            access: io,
        };
        // SAFETY: synchronous in-memory store, no native hook or file system.
        unsafe {
            assert_eq!(lens_dock_middle_apply(&f, false, true, false, true), 2);
            assert!(!fx.middle && fx.files.is_empty());
            fx.fail = false;
            fx.fail_middle = true;
            assert_eq!(lens_dock_middle_apply(&f, false, true, false, true), 1);
            assert!(!fx.middle && fx.files.is_empty());
            fx.fail_middle = false;
            assert_eq!(lens_dock_middle_apply(&f, false, true, false, true), 0);
            assert!(fx.middle);
            assert_eq!(fx.files[".middle.json"], r#"{"enabled":true}"#);
            fx.fail = true;
            assert_eq!(lens_dock_middle_apply(&f, true, false, false, true), 2);
            assert!(fx.middle);
            fx.fail = false;
            assert_eq!(lens_dock_middle_apply(&f, true, false, false, true), 0);
            assert!(!fx.middle);
        }
        for enabled in [false, true] {
            for (status, error) in [(0, ""), (1, "runtime"), (2, "save")] {
                let text = lens_dock_middle_state(enabled, true, false, status);
                let value: Value = serde_json::from_slice(text.slice()).unwrap();
                assert_eq!(value["enabled"], enabled);
                assert_eq!(value["error"], error);
            }
        }
    }
}

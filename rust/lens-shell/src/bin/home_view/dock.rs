//! Shared Dock settings, native validation and view decisions for the manager.
use lens_core::dock::lens_dock_shortcut;
use serde_json::{Value, json};

fn defaults() -> Value {
    json!({
        "enabled":false,"running":false,"material":"liquid-glass","reflection":false,
        "reflectionRatio":50,"reflectionTransparency":50,"screen":1,"screenCount":1,
        "showRunning":true,"runningPreview":false,"animation":false,"animateRestore":true,
        "animateLaunch":true,"animateClose":true,"animationDuration":400,"showStartMenu":true,
        "launchpadEnabled":true,"edge":"bottom","systemTray":false,"showNotificationArea":true,
        "summonEnabled":false,"summonMode":"shortcut","summonShortcutCode":2093,
        "summonHotkeyRegistered":false,"iconScale":100,"position":50,"positionMode":"center",
        "positionOffset":0,"bottomOffset":0,"iconSpacing":10,"launchpadScale":100,
        "launchpadIconScale":100,"pinned":0,"added":0
    })
}

// Both the initial DOM and subsequent acknowledgements use these same controls.
const SLIDERS: &[(&str, &str, i32, i32, &str, &str)] = &[
    (
        "animationDuration",
        "animation-duration",
        50,
        2000,
        " ms",
        "animation",
    ),
    ("iconScale", "icon-scale", 50, 120, "%", ""),
    ("positionOffset", "position-offset", 0, 50, "%", ""),
    ("bottomOffset", "bottom-offset", 0, 160, " px", ""),
    ("iconSpacing", "icon-spacing", 4, 24, " px", ""),
    (
        "reflectionRatio",
        "reflection-ratio",
        0,
        100,
        "%",
        "reflection",
    ),
    (
        "reflectionTransparency",
        "reflection-transparency",
        0,
        100,
        "%",
        "reflection",
    ),
    (
        "launchpadScale",
        "launchpad-scale",
        60,
        140,
        "%",
        "launchpadEnabled",
    ),
    (
        "launchpadIconScale",
        "launchpad-icon-scale",
        50,
        120,
        "%",
        "launchpadEnabled",
    ),
];
const TOGGLES: &[(&str, &str)] = &[
    ("reflection", "reflection"),
    ("show-running", "showRunning"),
    ("animation", "animation"),
    ("animateRestore", "animateRestore"),
    ("animateLaunch", "animateLaunch"),
    ("animateClose", "animateClose"),
    ("launchpad-enabled", "launchpadEnabled"),
    ("show-start-menu", "showStartMenu"),
    ("system-tray", "systemTray"),
    ("show-notification-area", "showNotificationArea"),
    ("summon-enabled", "summonEnabled"),
];

fn protocol(initial: &Value, sliders: &mut Value) -> Value {
    let mut rules = json!({
        "version":[1,1],"type":["dock-state"],"saved":"boolean",
        "screen":[0,64],"screenCount":[0,64],"screenNames":"screens",
        "edge":["top","bottom","left","right"],"positionMode":["center","left","right"],
        "material":["liquid-glass","frosted-glass","acrylic","none"],
        "position":[0,100],"summonMode":["shortcut","edge"],"summonShortcutCode":"shortcut",
        "launchpadMaximized":"boolean","layersVisible":"boolean","iconCachePaths":[0,256],
        "materialStatus":["inactive","native-ready","native-starting","transparent-fallback"],
        "loadStatus":["fresh","loaded","recovered","failed"],
        "error":["","screen","runtime","save","rollback","launchpad","collection-popup","limit"],
        "result":["snapshot","applied"]
    });
    for (key, val) in initial.as_object().unwrap() {
        if val.is_boolean() {
            rules[key] = json!("boolean");
        }
    }
    for key in [
        "added",
        "pinned",
        "visibleItems",
        "launchpadRemoved",
        "missingIcons",
    ] {
        rules[key] = json!([0, 1000]);
    }
    for &(key, id, min, max, unit, requires) in SLIDERS {
        rules[key] = json!([min, max]);
        sliders[key] = json!({"id":format!("dock-{id}"),"unit":unit,"requires":requires});
    }
    let mut commands = json!({"summonCapture":"boolean","summonShortcut":"shortcut"});
    for key in initial.as_object().unwrap().keys() {
        if !matches!(
            key.as_str(),
            "added"
                | "pinned"
                | "running"
                | "screenCount"
                | "summonShortcutCode"
                | "summonHotkeyRegistered"
        ) {
            commands[key] = rules[key].clone();
        }
    }
    json!({
        "rules":rules, "commands":commands,
        "required":["version","type","enabled","running","material","reflection","systemTray","iconScale","position","bottomOffset","iconSpacing","pinned","added","materialStatus","loadStatus","error","result","saved"],
        // Older hosts can leave some optional JS fields explicitly undefined.
        "allowUndefined":["screen","screenCount","summonShortcutCode","positionMode","positionOffset","launchpadScale","launchpadIconScale","launchpadMaximized","launchpadRemoved","visibleItems","layersVisible","missingIcons","iconCachePaths"],
        "savedRequires":{"result":"applied","error":"","loadStatus":"loaded"}
    })
}

// Snapshot/error precedence is independent of the rest of the Dock settings.
fn status(waiting: bool, failed: bool, saved: bool, recovered: bool) -> &'static str {
    if failed {
        "error"
    } else if waiting {
        "saving"
    } else if saved {
        "saved"
    } else if recovered {
        "recovered"
    } else {
        "idle"
    }
}

fn shortcut_masks() -> Vec<u8> {
    // One bit for each modifier/key combination, generated by the host ABI.
    (0..4096)
        .step_by(8)
        .map(|start| {
            (0..8).fold(0, |bits, bit| {
                bits | (u8::from(lens_dock_shortcut(start + bit)) << bit)
            })
        })
        .collect()
}

pub(super) fn model() -> Value {
    let initial = defaults();
    let mut sliders = json!({});
    let protocol = protocol(&initial, &mut sliders);
    let mut toggles = json!({});
    for &(id, key) in TOGGLES {
        toggles[format!("dock-{id}")] = json!(["dock", key, key]);
    }
    let status: Vec<_> = (0..16)
        .map(|flags| {
            status(
                flags & 1 != 0,
                flags & 2 != 0,
                flags & 4 != 0,
                flags & 8 != 0,
            )
        })
        .collect();
    json!({
        "defaults":initial,"sliders":sliders,"toggles":toggles,"protocol":protocol,"shortcuts":shortcut_masks(),
        "status":status, "busy":["loading","saving"], "notices":["error","unavailable","recovered"],
        "animation":["animation","animateRestore","animateLaunch","animateClose"],
        "layout":{
            "top":{"axis":"horizontal","offset":"edge"},
            "bottom":{"axis":"horizontal","offset":"bottom"},
            "left":{"axis":"vertical","offset":"edge"},
            "right":{"axis":"vertical","offset":"edge"}
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn masks_match_every_native_key() {
        let masks = shortcut_masks();
        assert_eq!(masks.len(), 512);
        for code in 0..4096 {
            assert_eq!(
                lens_dock_shortcut(code),
                masks[code as usize / 8] & (1 << (code % 8)) != 0
            );
        }
    }
    #[test]
    fn defaults_are_accepted_and_read_only_fields_are_not_commands() {
        let view = model();
        let rules = &view["protocol"]["rules"];
        let actions = &view["protocol"]["commands"];
        for (key, val) in view["defaults"].as_object().unwrap() {
            assert!(!rules[key].is_null(), "{key}");
            if val.is_u64() && key != "summonShortcutCode" {
                let n = val.as_i64().unwrap();
                assert!(
                    (rules[key][0].as_i64().unwrap()..=rules[key][1].as_i64().unwrap())
                        .contains(&n)
                );
            }
        }
        for &(key, _, _, _, _, _) in SLIDERS {
            assert_eq!(rules[key], actions[key]);
        }
        for key in [
            "running",
            "screenCount",
            "added",
            "pinned",
            "saved",
            "summonShortcutCode",
            "__proto__",
        ] {
            assert!(actions[key].is_null());
        }
        assert_eq!(actions["summonShortcut"], rules["summonShortcutCode"]);
    }
    #[test]
    fn stale_snapshots_do_not_acknowledge_a_save() {
        assert_eq!(status(true, false, false, true), "saving");
        assert_eq!(status(true, true, false, false), "error");
        assert_eq!(status(false, false, true, true), "saved");
        assert_eq!(status(false, false, false, true), "recovered");
        assert_eq!(status(false, false, false, false), "idle");
    }
}

//! Manager feature switches. Data paths, process handles, and native material
//! application are supplied by the shell, never by a page command.
use super::*;
use crate::widgets::settings::Files;

pub(super) fn message(input: Wide, scope: &str, limit: usize) -> Option<Value> {
    if input.len > limit || input.len == 0 {
        return None;
    }
    let text = String::from_utf16(input.units()).ok()?;
    if !text.contains(&format!("\"{scope}\"")) {
        return None;
    }
    let value = codec::object(&text)?;
    let action = value["action"].as_str()?;
    let count = if scope == "mifi" && action == "material" {
        4
    } else {
        3
    };
    (value.as_object()?.len() == count
        && value["scope"] == scope
        && (value["version"].as_u64() == Some(1)
            || (scope == "bongoCat" && value["version"].as_f64() == Some(1.))))
    .then_some(value)
}
pub(super) const MATERIALS: [&str; 4] = ["liquid-glass", "frosted-glass", "none", "acrylic"];
fn material(name: &str) -> Option<i32> {
    if name == "follow" {
        Some(-1)
    } else {
        MATERIALS.iter().position(|&s| s == name).map(|i| i as i32)
    }
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Center {
    id: i32,
    failed: bool,
    tray_panel: bool,
}
impl Center {
    fn restore(data: &Value) -> Self {
        let current = data["version"].as_u64() == Some(1);
        Self {
            id: if current {
                data["material"].as_str().and_then(material).unwrap_or(-1)
            } else {
                -1
            },
            failed: false,
            // Older version 1 files contain only the material.
            tray_panel: !current || data["trayPanel"] != "system",
        }
    }
    fn material_name(&self) -> &'static str {
        MATERIALS.get(self.id as usize).copied().unwrap_or("follow")
    }
    fn tray_name(&self) -> &'static str {
        if self.tray_panel { "follow" } else { "system" }
    }
    fn change(&mut self, action: &str, save: impl FnOnce(&str) -> bool) -> i32 {
        let mut next = *self;
        match action {
            "snapshot" => return 1,
            "tray-follow" => next.tray_panel = true,
            "tray-system" => next.tray_panel = false,
            _ => match material(action) {
                Some(id) => next.id = id,
                None => return 0,
            },
        }
        let data =
            json!({"version":1,"material":next.material_name(),"trayPanel":next.tray_name()});
        if !save(&data.to_string()) {
            self.failed = true;
            return 1;
        }
        next.failed = false;
        *self = next;
        2
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_center_appearance_load(c: &mut Center, files: &Files, path: Str) {
    let data = path
        .get()
        .and_then(|s| files.text(s, 4096))
        .and_then(|text| codec::object(&text))
        .unwrap_or_default();
    *c = Center::restore(&data);
}
#[unsafe(no_mangle)]
extern "C" fn lens_center_appearance_state(c: &Center, out: Writer) {
    out.send(
        &json!({"version":1,"type":"controlCenter-state","material":c.material_name(),
        "trayPanel":c.tray_name(),"error":if c.failed{"save"}else{""}})
        .to_string(),
    );
}
#[unsafe(no_mangle)]
extern "C" fn lens_center_appearance_change(
    c: &mut Center,
    files: &Files,
    path: Str,
    input: Wide,
) -> i32 {
    let Some(cmd) = message(input, "controlCenter", 512) else {
        return 0;
    };
    let action = cmd["action"].as_str().unwrap_or_default();
    c.change(action, |data| {
        path.get()
            .is_some_and(|p| !p.is_empty() && files.replace(p, data))
    })
}

#[repr(C)]
struct Pet {
    enabled: bool,
    verification: bool,
    stopped: bool,
}
#[repr(C)]
struct Process {
    ctx: Ptr,
    available: extern "C" fn(Ptr) -> bool,
    running: extern "C" fn(Ptr) -> bool,
    start: extern "C" fn(Ptr) -> bool,
    stop: extern "C" fn(Ptr) -> bool,
}
impl Pet {
    fn snapshot(&self, p: &Process, error: &str) -> String {
        let running = (p.running)(p.ctx);
        let error = if !error.is_empty() || self.verification || self.stopped {
            error
        } else if !(p.available)(p.ctx) {
            "missing"
        } else if self.enabled != running {
            "runtime"
        } else {
            ""
        };
        json!({"version":1,"type":"bongoCat-state","enabled":self.enabled,
            "running":running,"error":error})
        .to_string()
    }
    fn toggle(
        &mut self,
        enable: bool,
        p: &Process,
        mut save: impl FnMut(bool) -> bool,
    ) -> &'static str {
        if self.verification {
            return if enable { "runtime" } else { "" };
        }
        if enable && !(p.start)(p.ctx) {
            return if (p.available)(p.ctx) {
                "runtime"
            } else {
                "missing"
            };
        }
        if self.enabled != enable && !save(enable) {
            if enable {
                (p.stop)(p.ctx);
            }
            return "save";
        }
        if !enable && !(p.stop)(p.ctx) {
            if self.enabled && !save(true) {
                self.enabled = false;
                return "save";
            }
            return "runtime";
        }
        self.enabled = enable;
        ""
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_pet_restore(
    state: &mut Pet,
    p: &Process,
    files: &Files,
    path: Str,
    verification: bool,
) {
    state.verification = verification;
    state.stopped = false;
    state.enabled = !verification
        && path
            .get()
            .and_then(|s| files.text(s, 128))
            .and_then(|s| codec::object(&s))
            .is_some_and(|v| v == json!({"enabled":true}));
    if state.enabled {
        (p.start)(p.ctx);
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_pet_shutdown(state: &mut Pet, p: &Process) -> bool {
    state.stopped = true;
    (p.stop)(p.ctx)
}
#[unsafe(no_mangle)]
extern "C" fn lens_pet_state(state: &Pet, p: &Process, out: Writer) {
    out.send(&state.snapshot(p, ""));
}
#[unsafe(no_mangle)]
extern "C" fn lens_pet_message(
    state: &mut Pet,
    p: &Process,
    files: &Files,
    path: Str,
    input: Wide,
    out: Writer,
) -> bool {
    if state.stopped {
        return false;
    }
    let Some(cmd) = message(input, "bongoCat", 320) else {
        return false;
    };
    let error = match cmd["action"].as_str() {
        Some("snapshot") => "",
        Some(action @ ("enable" | "disable")) => state.toggle(action == "enable", p, |enabled| {
            path.get().is_some_and(|s| {
                !s.is_empty() && files.replace(s, &json!({"enabled":enabled}).to_string())
            })
        }),
        _ => return false,
    };
    out.send(&state.snapshot(p, error));
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn tray_panel_preserves_material_and_only_applies_confirmed_changes() {
        let mut c = Center::restore(&json!({"version":1,"material":"liquid-glass"}));
        assert_eq!(
            (c.material_name(), c.tray_name()),
            ("liquid-glass", "follow")
        );
        assert!(Center::restore(&Value::Null).tray_panel);
        let mut saved = String::new();
        assert_eq!(
            c.change("tray-system", |s| {
                saved = s.to_owned();
                true
            }),
            2
        );
        let mut restored = Center::restore(&codec::object(&saved).unwrap());
        assert_eq!(restored.material_name(), "liquid-glass");
        assert!(!restored.tray_panel);
        assert_eq!(
            restored.change("follow", |s| {
                codec::object(s).unwrap()
                    == json!({"version":1,"material":"follow","trayPanel":"system"})
            }),
            2
        );
        assert_eq!(restored.change("tray-follow", |_| false), 1);
        assert!(restored.failed && !restored.tray_panel);
        let state = Writer::receive(|out| {
            lens_center_appearance_state(&restored, out);
            true
        })
        .unwrap();
        let state = codec::object(&String::from_utf16(&state).unwrap()).unwrap();
        assert_eq!(state["error"], "save");
        assert_eq!(state["trayPanel"], "system");
        assert_eq!(
            restored.change("snapshot", |_| panic!("unexpected save")),
            1
        );
        assert_eq!(
            restored.change("tray-other", |_| panic!("unexpected save")),
            0
        );
        assert_eq!(restored.change("tray-follow", |_| true), 2);
        assert!(restored.tray_panel && !restored.failed);
        assert_eq!(restored.material_name(), "follow");
    }

    #[test]
    fn process_toggle_failed_saves_and_stop() {
        extern "C" fn yes(_: Ptr) -> bool {
            true
        }
        extern "C" fn no(_: Ptr) -> bool {
            false
        }
        extern "C" fn stop(ctx: Ptr) -> bool {
            // SAFETY: the test port lives for this test.
            unsafe { &*ctx.cast::<Cell<bool>>() }.set(true);
            true
        }
        let mut stopped = Cell::new(false);
        let mut host = Process {
            ctx: (&raw mut stopped).cast(),
            start: yes,
            stop,
            available: yes,
            running: no,
        };
        let mut pet = Pet {
            enabled: false,
            verification: false,
            stopped: false,
        };
        assert_eq!(pet.toggle(true, &host, |_| false), "save");
        assert!(stopped.get() && !pet.enabled);
        assert_eq!(pet.toggle(true, &host, |_| true), "");
        host.stop = no;
        let mut writes = vec![];
        assert_eq!(
            pet.toggle(false, &host, |v| {
                writes.push(v);
                true
            }),
            "runtime"
        );
        assert!(pet.enabled);
        assert_eq!(writes, [false, true]);
        assert_eq!(pet.toggle(false, &host, |v| !v), "save");
        assert!(!pet.enabled);
        pet.verification = true;
        assert_eq!(
            pet.toggle(true, &host, |_| panic!("unexpected write")),
            "runtime"
        );
    }
}

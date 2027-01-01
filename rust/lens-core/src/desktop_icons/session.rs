//! Persisted icon policy and the UI thread's start/configure/rollback protocol.
use super::*;
use crate::widgets::{
    settings::Files,
    wire::{Ptr, Sink, Str},
};
use serde::{Deserialize, Serialize};

const LIMIT: usize = 4096;
const FRESH: i32 = 0;
const LOADED: i32 = 1;
const RECOVERED: i32 = 2;
const FAILED: i32 = 3;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Settings {
    version: u8,
    enabled: bool,
    enable_auto_hide: bool,
    auto_hide_delay: i32,
    show_icons_on_any_input: bool,
    manually_hidden: bool,
}
fn encode(p: &Preferences) -> Option<String> {
    if !lens_icons_valid(p) {
        return None;
    }
    serde_json::to_string(&Settings {
        version: 1,
        enabled: p.enabled,
        enable_auto_hide: p.auto_hide,
        auto_hide_delay: p.delay,
        show_icons_on_any_input: p.show_on_input,
        manually_hidden: p.manual,
    })
    .ok()
}
fn decode(text: &str) -> Option<Preferences> {
    if text.len() > LIMIT || !text.trim_start().starts_with('{') {
        return None;
    }
    let s: Settings = serde_json::from_str(text).ok()?;
    let p = Preferences {
        enabled: s.enabled,
        auto_hide: s.enable_auto_hide,
        delay: s.auto_hide_delay,
        show_on_input: s.show_icons_on_any_input,
        manual: s.manually_hidden,
    };
    (s.version == 1 && lens_icons_valid(&p)).then_some(p)
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_icons_encode(p: &Preferences, out: Sink) -> bool {
    encode(p).is_some_and(|s| out.send(&s))
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_icons_decode(text: Str, out: &mut Preferences) -> bool {
    let Some(p) = text.get().and_then(decode) else {
        return false;
    };
    *out = p;
    true
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_icons_load(files: &Files, path: Str, out: &mut Preferences) -> i32 {
    let Some(path) = path.get().filter(|s| !s.is_empty()) else {
        return FAILED;
    };
    let mut status = FRESH;
    for (name, state) in [(path, LOADED), (&format!("{path}.bak"), RECOVERED)] {
        if !files.exists(name) {
            continue;
        }
        if let Some(p) = files.text(name, LIMIT).as_deref().and_then(decode) {
            *out = p;
            return state;
        }
        status = FAILED;
    }
    status
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_icons_save(files: &Files, path: Str, p: &Preferences) -> bool {
    let Some(path) = path.get().filter(|s| !s.is_empty()) else {
        return false;
    };
    let Some(encoded) = encode(p) else {
        return false;
    };
    let original = if files.exists(path) {
        let Some(text) = files.text(path, LIMIT) else {
            return false;
        };
        Some(text)
    } else {
        None
    };
    let temp = format!("{path}.tmp");
    let backup = format!("{path}.bak.tmp");
    let fail = || {
        files.remove(&temp);
        files.remove(&backup);
        false
    };
    if !files.write(&temp, &encoded) {
        return fail();
    }
    let mut quarantine = None;
    if let Some(s) = original {
        if decode(&s).is_some() {
            if !files.write(&backup, &s) || !files.rename(&backup, &format!("{path}.bak")) {
                return fail();
            }
        } else {
            let base = format!("{path}.corrupt");
            let target = (0..1024)
                .map(|i| {
                    if i == 0 {
                        base.clone()
                    } else {
                        format!("{base}.{i}")
                    }
                })
                .find(|s| !files.exists(s));
            let Some(name) = target else { return fail() };
            if !files.rename(path, &name) {
                return fail();
            }
            quarantine = Some(name);
        }
    }
    if files.rename(&temp, path) {
        return true;
    }
    // Preserve the last known-good backup even if replacing corrupt data fails.
    if let Some(name) = quarantine {
        files.rename(&name, path);
    }
    fail()
}

#[repr(i32)]
#[derive(PartialEq, Debug)]
pub enum Step {
    Restore,
    Enable,
    Configure,
    Stop,
    Save,
}
const RUNTIME: i32 = 1;
const SAVE: i32 = 4;
const ROLLBACK: i32 = 5;
type Run = extern "C" fn(Ptr, Step, &Preferences) -> bool;

#[repr(C)]
pub struct Session {
    settings: Preferences,
    error: i32,
    restored: bool,
}
impl Session {
    fn apply(
        &mut self,
        previous: Preferences,
        mut next: Preferences,
        running: bool,
        mut run: impl FnMut(Step, &Preferences) -> bool,
    ) -> bool {
        next.manual = previous.manual;
        let saved = if next.enabled {
            run(
                if running {
                    Step::Configure
                } else {
                    Step::Enable
                },
                &next,
            )
        } else if !run(Step::Stop, &previous) {
            self.error = ROLLBACK;
            false
        } else if run(Step::Save, &next) {
            true
        } else {
            self.error = if running && !run(Step::Restore, &previous) {
                ROLLBACK
            } else {
                SAVE
            };
            false
        };
        self.settings = if saved { next } else { previous };
        saved
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_icons_restore(s: &mut Session, ctx: Ptr, run: Run) -> bool {
    if s.restored {
        return s.error == 0;
    }
    s.restored = true;
    !s.settings.enabled || run(ctx, Step::Restore, &s.settings)
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_icons_apply(
    s: &mut Session,
    active: Preferences,
    running: bool,
    next: Preferences,
    ctx: Ptr,
    run: Run,
) -> bool {
    s.error = 0;
    s.apply(
        if running { active } else { s.settings },
        next,
        running,
        |step, p| run(ctx, step, p),
    )
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_icons_result(s: &mut Session, ok: bool, active: Preferences, error: i32) {
    if ok {
        if s.settings.enabled {
            s.settings = active
        }
        s.error = 0;
    } else if s.error == 0 {
        s.error = if error == 0 { RUNTIME } else { error };
    }
}
const _: () = assert!(size_of::<Session>() == 20);

#[cfg(test)]
mod tests {
    use super::*;
    fn prefs() -> Preferences {
        Preferences {
            enabled: true,
            manual: true,
            delay: 5,
            show_on_input: true,
            auto_hide: false,
        }
    }
    #[test]
    fn disable_failure_restores_live_preferences_and_reports_restart_failure() {
        for can_restart in [false, true] {
            let mut s = Session {
                settings: prefs(),
                error: 0,
                restored: true,
            };
            let mut steps = Vec::new();
            let next = Preferences {
                enabled: false,
                manual: false,
                ..prefs()
            };
            assert!(!s.apply(prefs(), next, true, |step, p| {
                assert!(p.manual);
                let ok = match step {
                    Step::Restore => can_restart,
                    Step::Save => false,
                    _ => true,
                };
                steps.push(step);
                ok
            }));
            assert_eq!(steps, [Step::Stop, Step::Save, Step::Restore]);
            assert!(s.settings.enabled && s.settings.manual);
            assert_eq!(s.error, if can_restart { SAVE } else { ROLLBACK });
        }
    }
    #[test]
    fn invalid_record_cannot_enable_icon_management() {
        let text = encode(&prefs()).unwrap();
        assert!(decode(&text).unwrap().manual);
        for value in ["2", "61", "5.0", "5e0", "true", "\"5\""] {
            assert!(
                decode(&text.replace("\"autoHideDelay\":5", &format!("\"autoHideDelay\":{value}")))
                    .is_none()
            );
        }
        assert!(decode(&text.replace("\"version\":1", "\"version\":1,\"version\":1")).is_none());
    }
}

//! Settings schemas, opt-in rules and legacy migrations. The native store
//! owns atomic replacement and publishes only a successfully saved candidate.
use super::{Text, display::Bytes, reminders::minutes};
use serde_json::{Value, json};
use std::ffi::c_void;

#[repr(C)]
pub struct Writer {
    ctx: *mut c_void,
    send: unsafe extern "C" fn(*mut c_void, Bytes),
}
impl Writer {
    pub(super) fn put(&self, j: Value) {
        self.write(j.to_string().as_bytes())
    }
    pub(super) fn write(&self, raw: &[u8]) {
        unsafe { (self.send)(self.ctx, Bytes::from_bytes(raw)) }
    }
}
#[repr(C)]
#[derive(Default, PartialEq, Debug, Clone, Copy)]
pub struct Tools {
    clipboard: bool,
    stash: bool,
    limit: i32,
}
pub(super) fn capacity(n: u64) -> Option<u32> {
    (1..=1000).contains(&n).then_some(n as u32)
}
fn parse_tools(raw: &str) -> Option<Tools> {
    if raw.len() > 1024 {
        return None;
    }
    let j = serde_json::from_str::<Value>(raw).ok()?;
    let p = &j["preferences"];
    if j.as_object()?.len() != 2 || j["version"].as_u64() != Some(1) || p.as_object()?.len() != 3 {
        return None;
    }
    Some(Tools {
        clipboard: p["clipboardEnabled"].as_bool()?,
        stash: p["stashEnabled"].as_bool()?,
        limit: capacity(p["clipboardLimit"].as_u64()?)? as i32,
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_tools_read(input: Bytes, out: &mut Tools) -> bool {
    let Some(parsed) = parse_tools(input.string()) else {
        return false;
    };
    *out = parsed;
    true
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_tools_write(t: &Tools, out: Writer) -> bool {
    if capacity(t.limit as u64).is_none() {
        return false;
    }
    out.put(json!({"version":1,"preferences":{"clipboardEnabled":t.clipboard,"stashEnabled":t.stash,"clipboardLimit":t.limit}}));
    true
}

const FLAGS: [&str; 14] = [
    "waterEnabled",
    "standEnabled",
    "sleepEnabled",
    "offWorkEnabled",
    "weatherSevere",
    "weatherRain",
    "weatherTemperatureDrop",
    "messagesQQ",
    "messagesWeChat",
    "messagePreview",
    "updateEnabled",
    "wechatSummaries",
    "messagesAI",
    "codexTasks",
];
const WORK: usize = 3;
const QQ: usize = 7;
const WECHAT: usize = 8;
const PREVIEW: usize = 9;
const UPDATE: usize = 10;
const SUMMARY: usize = 11;
const AI: usize = 12;
const NUMBERS: [(&str, i32, i32); 8] = [
    ("waterIntervalMinutes", 15, 240),
    ("waterGoal", 1, 20),
    ("standIntervalMinutes", 15, 240),
    ("sleepLeadMinutes", 0, 120),
    ("temperatureDropDegrees", 1, 15),
    ("historyWeChatLimit", 1, 15),
    ("historyQQLimit", 1, 15),
    ("historyAILimit", 1, 15),
];
const STRINGS: [&str; 3] = ["sleepTime", "offWorkTime", "offWorkStyle"];
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
struct Values {
    flags: [bool; 14],
    numbers: [i32; 8],
}
#[repr(C)]
pub struct View {
    values: Values,
    strings: [Bytes; 3],
}
#[repr(C)]
pub struct Receiver {
    ctx: *mut c_void,
    send: unsafe extern "C" fn(*mut c_void, &View),
}
#[repr(C)]
pub struct Status {
    revision: u64,
    loaded: Bytes,
    error: Bytes,
    applied: bool,
    saved: bool,
}
#[derive(Clone, Debug)]
struct Profile {
    v: Values,
    strings: [String; 3],
}
impl Profile {
    fn new(view: &View) -> Self {
        Self {
            v: view.values,
            strings: view.strings.map(|s| s.string().to_owned()),
        }
    }
    fn send(&self, r: Receiver) {
        let value = View {
            values: self.v,
            strings: self.strings.each_ref().map(|s| Bytes::new(s)),
        };
        unsafe {
            (r.send)(r.ctx, &value);
        }
    }
    fn value(&self) -> Value {
        let mut j = json!({});
        for (k, v) in FLAGS.into_iter().zip(self.v.flags) {
            j[k] = json!(v);
        }
        for ((k, _, _), v) in NUMBERS.into_iter().zip(self.v.numbers) {
            j[k] = json!(v);
        }
        for (k, v) in STRINGS.into_iter().zip(&self.strings) {
            j[k] = json!(v);
        }
        j
    }
    fn set(&mut self, key: &str, value: &Value, loading: bool) -> Option<()> {
        if let Some(i) = FLAGS.iter().position(|&k| key == k) {
            if i == UPDATE && !loading {
                return None;
            }
            self.v.flags[i] = value.as_bool()?;
        } else if let Some(i) = NUMBERS.iter().position(|&(k, _, _)| k == key) {
            let (_, min, max) = NUMBERS[i];
            let n = i32::try_from(value.as_i64()?).ok()?;
            if !(min..=max).contains(&n) {
                return None;
            }
            self.v.numbers[i] = n;
        } else {
            let i = STRINGS.iter().position(|&k| k == key)?;
            let v = value.as_str()?;
            if i == 2 {
                self.strings[i] = match v {
                    "default" | "countdown" => v,
                    "squidward" if loading => "countdown",
                    _ => return None,
                }
                .to_owned();
            } else {
                if v.len() != 5 {
                    return None;
                }
                let time: Vec<u16> = v.encode_utf16().collect();
                minutes(Text {
                    ptr: time.as_ptr(),
                    size: time.len(),
                })?;
                self.strings[i] = v.to_owned();
            }
        }
        Some(())
    }
    fn can_summarize(&self) -> bool {
        self.v.flags[WECHAT] && self.v.flags[PREVIEW]
    }
    fn read(raw: &str, mut defaults: Self) -> Option<Self> {
        if raw.len() > 4096 {
            return None;
        }
        let mut j = serde_json::from_str::<Value>(raw).ok()?;
        let version = j["version"].as_u64()?;
        if !matches!(version, 1 | 2) || j.as_object()?.len() != 2 {
            return None;
        }
        let p = j.get_mut("preferences")?.as_object_mut()?;
        let mut masters = [true; 3];
        if !p.contains_key("offWorkStyle") {
            let has_work = p.contains_key("offWorkEnabled");
            if p.len() != if has_work { 20 } else { 18 }
                || has_work != p.contains_key("offWorkTime")
            {
                return None;
            }
            for (v, key) in
                masters
                    .iter_mut()
                    .zip(["careEnabled", "weatherEnabled", "messagesEnabled"])
            {
                *v = p.remove(key)?.as_bool()?;
            }
            if !has_work {
                p.insert("offWorkEnabled".into(), json!(false));
                p.insert("offWorkTime".into(), json!(defaults.strings[1]));
            }
            p.insert("offWorkStyle".into(), json!("default"));
        }
        // Only the five complete historical schemas are valid. A partial
        // record must not silently grant a new source access.
        let flags = match p.len() {
            18 => 10,
            19 => 11,
            20 => 12,
            22 | 25 => 14,
            _ => return None,
        };
        let numbers = if p.len() == 25 { 8 } else { 5 };
        for key in FLAGS[..flags]
            .iter()
            .copied()
            .chain(NUMBERS[..numbers].iter().map(|n| n.0))
            .chain(STRINGS)
        {
            defaults.set(key, p.get(key)?, true)?;
        }
        if !masters[0] {
            defaults.v.flags[..4].fill(false);
        }
        if !masters[1] {
            defaults.v.flags[4..7].fill(false);
        }
        if !masters[2] {
            defaults.v.flags[QQ..=WECHAT].fill(false);
        }
        defaults.v.flags[UPDATE] = false;
        if version == 1 || !defaults.can_summarize() {
            defaults.v.flags[SUMMARY] = false;
        }
        Some(defaults)
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_settings_read(input: Bytes, defaults: &View, out: Receiver) -> bool {
    let Some(next) = Profile::read(input.string(), Profile::new(defaults)) else {
        return false;
    };
    next.send(out);
    true
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_settings_write(input: &View, status: Option<&Status>, out: Writer) {
    let prefs = Profile::new(input).value();
    if let Some(s) = status {
        out.put(json!({"version":1,"type":"island-notifications-state","preferences":prefs,"revision":s.revision,
            "loaded":s.loaded.string(),"result":if s.applied{"applied"}else{"snapshot"},"saved":s.saved,
            "error":s.error.string(),"availability":"not-connected","receiving":false}));
    } else {
        out.put(json!({"version":2,"preferences":prefs}));
    }
}
#[repr(u32)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum Op {
    #[default]
    Ignore,
    Invalid,
    Snapshot,
    Apply,
    Acknowledge,
    Authorize,
    Settings,
}
#[repr(C)]
#[derive(Default, Debug)]
pub struct Effect {
    op: Op,
    cancel: bool,
    trim: bool,
    sync: bool,
}
const _: () = assert!(
    size_of::<Tools>() == 8
        && size_of::<View>() == 96
        && size_of::<Status>() == 48
        && size_of::<Effect>() == 8
);
fn command(
    raw: &str,
    old: &Profile,
    defaults: Profile,
    runtime: bool,
    enabled: bool,
) -> (Effect, Option<Profile>) {
    use Op::*;
    let reply = |op| {
        (
            Effect {
                op,
                ..Default::default()
            },
            None,
        )
    };
    if !raw.contains("island-notifications") {
        return reply(Ignore);
    }
    let Ok(Value::Object(m)) = serde_json::from_str::<Value>(raw) else {
        return reply(Ignore);
    };
    if m.get("scope").and_then(Value::as_str) != Some("island-notifications") {
        return reply(Ignore);
    }
    if m.get("version").and_then(Value::as_u64) != Some(1) {
        return reply(Invalid);
    }
    let action = m.get("action").and_then(Value::as_str).unwrap_or_default();
    let mut next = match (action, m.len()) {
        ("snapshot", 3) => return reply(Snapshot),
        ("authorize" | "open-system-settings", 3) if runtime => {
            if !enabled || !(old.v.flags[QQ] || old.v.flags[WECHAT] || old.v.flags[AI]) {
                return reply(Acknowledge);
            }
            return reply(if action == "authorize" {
                Authorize
            } else {
                Settings
            });
        }
        ("reset", 3) => defaults,
        ("set", 5) => {
            let (Some(key), Some(value)) = (m.get("key").and_then(Value::as_str), m.get("value"))
            else {
                return reply(Invalid);
            };
            let mut next = old.clone();
            if next.set(key, value, false).is_none()
                || key == FLAGS[SUMMARY] && next.v.flags[SUMMARY] && !next.can_summarize()
            {
                return reply(Invalid);
            }
            next
        }
        _ => return reply(Invalid),
    };
    if !next.can_summarize() {
        next.v.flags[SUMMARY] = false;
    }
    let cancel = old.v.flags[WORK]
        && old.strings[2] == "countdown"
        && (!next.v.flags[WORK] || next.strings[1..] != old.strings[1..]);
    let trim = old.v.numbers[5..] != next.v.numbers[5..];
    let sync = !trim || action == "reset";
    (
        Effect {
            op: Apply,
            cancel,
            trim,
            sync,
        },
        Some(next),
    )
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_settings_command(
    raw: Text,
    old: &View,
    defaults: &View,
    runtime: bool,
    enabled: bool,
    out: Receiver,
) -> Effect {
    if raw.size == 0 || raw.size > 1024 || raw.ptr.is_null() {
        return Effect::default();
    }
    let Ok(input) = String::from_utf16(raw.view()) else {
        return Effect::default();
    };
    let (effect, next) = command(
        &input,
        &Profile::new(old),
        Profile::new(defaults),
        runtime,
        enabled,
    );
    if let Some(next) = next {
        next.send(out);
    }
    effect
}
#[cfg(test)]
mod tests {
    use super::*;
    fn defaults() -> Profile {
        Profile {
            v: Values {
                flags: [false; 14],
                numbers: [60, 8, 60, 30, 5, 5, 5, 5],
            },
            strings: ["23:30".into(), "18:00".into(), "default".into()],
        }
    }
    #[test]
    fn denied_access_never_requests_a_receiver_and_effects_only_follow_valid_changes() {
        let mut p = defaults();
        let request = |p: &Profile, cmd: &str, enabled: bool| {
            let raw = format!(r#"{{"scope":"island-notifications","version":1,"action":"{cmd}"}}"#);
            command(&raw, p, defaults(), true, enabled).0
        };
        assert_eq!(request(&p, "authorize", true).op, Op::Acknowledge);
        for source in [QQ, WECHAT, AI] {
            p.v.flags[source] = true;
            assert_eq!(request(&p, "authorize", false).op, Op::Acknowledge);
            assert_eq!(request(&p, "authorize", true).op, Op::Authorize);
            assert_eq!(request(&p, "open-system-settings", true).op, Op::Settings);
            p.v.flags[source] = false;
        }
        p.v.flags[WORK] = true;
        p.strings[2] = "countdown".into();
        p.v.numbers[6] = 12;
        let e = request(&p, "reset", true);
        assert!(e.cancel && e.trim && e.sync);
    }
    #[test]
    fn old_consent_and_malformed_settings_never_enable_summary_collection() {
        let mut p = defaults();
        for i in [WECHAT, PREVIEW, SUMMARY] {
            p.v.flags[i] = true;
        }
        for (version, expected) in [(1, false), (2, true)] {
            let raw = json!({"version":version,"preferences":p.value()}).to_string();
            assert_eq!(
                Profile::read(&raw, defaults()).unwrap().v.flags[SUMMARY],
                expected
            );
        }
        for version in [json!(0), json!(3), json!(1.0), json!("2")] {
            let raw = json!({"version":version,"preferences":p.value()}).to_string();
            assert!(Profile::read(&raw, defaults()).is_none());
        }
        let mut bad = p.value();
        bad.as_object_mut().unwrap().remove("historyQQLimit");
        for version in [json!(1), json!(2), json!(3), json!(1.0)] {
            let raw = json!({"version":version,"preferences":bad}).to_string();
            assert!(Profile::read(&raw, defaults()).is_none());
        }
    }
    #[test]
    fn tools_accept_only_complete_integer_versioned_records() {
        let prefs = json!({"clipboardEnabled":true,"stashEnabled":false,"clipboardLimit":1000});
        for v in [json!(0), json!(2), json!(1.0), json!("1")] {
            assert!(parse_tools(&json!({"version":v,"preferences":prefs}).to_string()).is_none());
        }
        let valid = json!({"version":1,"preferences":prefs});
        assert_eq!(
            parse_tools(&valid.to_string()),
            Some(Tools {
                clipboard: true,
                stash: false,
                limit: 1000
            })
        );
        let mut malformed = valid.clone();
        malformed["preferences"]["clipboardLimit"] = json!(1001);
        assert!(parse_tools(&malformed.to_string()).is_none());
    }
}

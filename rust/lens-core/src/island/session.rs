//! Session policies shared by every monitor. Never deserialize clipboard
//! payloads, open files or address devices while validating a manager request.
use super::Text;
use serde_json::Value;

#[repr(u32)]
#[derive(Debug, PartialEq, Default)]
pub enum ToolOp {
    #[default]
    Ignore,
    Invalid,
    Snapshot,
    Watch,
    Clipboard,
    Stash,
    Limit,
    Copy,
    Remove,
    Preview,
    Missing,
}
#[repr(C)]
#[derive(Default, Debug)]
pub struct ToolCommand {
    id: u64,
    request: u32,
    op: ToolOp,
    value: u32,
    result: u32,
}
fn clip_id(v: &Value) -> Option<u64> {
    let s = v.as_str()?;
    if s.starts_with('0') || !s.bytes().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}
fn decode(raw: &str, enabled: bool, revision: u64) -> ToolCommand {
    use ToolOp::*;
    if !raw.contains("island-tools") {
        return ToolCommand::default();
    }
    let native = raw.starts_with('@');
    if native && !enabled {
        return ToolCommand::default();
    }
    let Ok(Value::Object(m)) = serde_json::from_str(raw.strip_prefix('@').unwrap_or(raw)) else {
        return ToolCommand::default();
    };
    let get = |key: &str| m.get(key).unwrap_or(&Value::Null);
    if get("scope") != "island-tools" {
        return ToolCommand::default();
    }
    let action = if get("version").as_u64() == Some(1) {
        get("action").as_str().unwrap_or_default()
    } else {
        ""
    };
    if native {
        if action != "preview" || m.len() != 6 {
            return ToolCommand::default();
        }
        let (Some(id), Some(request), Some(at)) = (
            clip_id(get("id")),
            get("requestId").as_u64(),
            get("revision").as_u64(),
        ) else {
            return ToolCommand::default();
        };
        if request == 0 || request > u32::MAX as u64 {
            return ToolCommand::default();
        }
        return ToolCommand {
            id,
            request: request as u32,
            op: if at == revision { Preview } else { Missing },
            ..Default::default()
        };
    }
    let result = match action {
        "set" => 1,
        "copy" => 2,
        "remove" => 3,
        _ => 0,
    };
    let mut cmd = ToolCommand {
        op: Invalid,
        result,
        ..Default::default()
    };
    let v = get("value");
    match (action, m.len()) {
        ("snapshot", 3) => cmd.op = Snapshot,
        ("watch", 4) if v.is_boolean() => {
            cmd.op = Watch;
            cmd.value = u32::from(v == true);
        }
        ("set", 5) => match get("key").as_str() {
            Some(key @ ("clipboardEnabled" | "stashEnabled")) if v.is_boolean() => {
                cmd.op = if key == "clipboardEnabled" {
                    Clipboard
                } else {
                    Stash
                };
                cmd.value = u32::from(v == true);
            }
            Some("clipboardLimit") => {
                if let Some(n) = v.as_u64().and_then(super::preferences::capacity) {
                    cmd.op = Limit;
                    cmd.value = n;
                }
            }
            _ => {}
        },
        ("copy" | "remove", 4) if enabled => {
            if let Some(id) = clip_id(get("id")) {
                cmd.op = if action == "copy" { Copy } else { Remove };
                cmd.id = id;
            }
        }
        _ => {}
    }
    cmd
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_tool_command(
    raw: Text,
    visible: bool,
    enabled: bool,
    revision: u64,
) -> ToolCommand {
    if raw.size == 0 || raw.size > 1024 || raw.ptr.is_null() {
        return ToolCommand::default();
    }
    String::from_utf16(raw.view())
        .map(|s| {
            if !visible && s.starts_with('@') {
                ToolCommand::default()
            } else {
                decode(&s, enabled, revision)
            }
        })
        .unwrap_or_default()
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Pending {
    same_id: bool,
    same_group: bool,
    message: bool,
    immediate: bool,
}
#[repr(C)]
#[derive(Default)]
pub struct Queue {
    rows: [Pending; 30],
    count: u32,
    message: bool,
    immediate: bool,
}
#[repr(C)]
#[derive(Default)]
pub struct Enqueue {
    expiry: u64,
    remove: u32,
    accept: bool,
    front: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_enqueue(q: &Queue, now: u64, lifetime: u64) -> Enqueue {
    if q.count > 30 {
        return Enqueue::default();
    }
    let mut remove = 0;
    let mut count = 0;
    let mut oldest = None;
    let mut last = None;
    for (i, row) in q.rows[..q.count as usize].iter().enumerate() {
        if row.same_id || (!q.message && row.same_group) {
            remove |= 1 << i;
        } else if row.message == q.message {
            count += 1;
            last = Some(i);
            if !row.immediate && oldest.is_none() {
                oldest = Some(i);
            }
        }
    }
    if count >= if q.message { 20 } else { 10 } {
        if let Some(i) = oldest.or(last.filter(|_| q.immediate)) {
            remove |= 1 << i;
        } else {
            return Enqueue {
                remove,
                ..Default::default()
            };
        }
    }
    let ttl = if q.immediate {
        1000
    } else {
        lifetime.max(1000)
    };
    Enqueue {
        expiry: now.saturating_add(ttl),
        remove,
        accept: true,
        front: q.immediate,
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_off_work(target: Text, current: u32, now: u64, due: u64) -> u32 {
    // Zero cancels. MAX keeps the existing timer when drift is under 25 ms.
    const DAY: u32 = 86400000;
    let Some(minutes) = super::reminders::minutes(target) else {
        return 0;
    };
    if current >= DAY {
        return 0;
    }
    let target = (minutes as u32 * 60000 + DAY - 5000) % DAY;
    let mut delay = (target + DAY - current) % DAY;
    if delay == 0 {
        delay = DAY;
    }
    if due != 0 && due.abs_diff(now.saturating_add(delay as u64)) <= 25 {
        u32::MAX
    } else {
        delay
    }
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Playback {
    action: u32,
    external: bool,
    available: bool,
    caption: bool,
    preview: bool,
    command: bool,
    control: bool,
    shared: bool,
    legacy: bool,
}
#[repr(u32)]
#[derive(Debug, PartialEq)]
pub enum Port {
    Ignore,
    Command,
    Control,
    Request,
    Set,
    External,
}
#[repr(C)]
pub struct Send {
    port: Port,
    optimistic: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_playback_port(p: Playback) -> Send {
    use Port::*;
    let toggle = p.action == 0 && p.available;
    // The production request port validates the selected player and can reject
    // an unqueued toggle. Keep the command-only port for older hosts.
    let port = if toggle && p.external && p.caption && p.command && p.shared {
        Request
    } else if p.external && p.available && p.command && (p.caption || matches!(p.action, 1..=4)) {
        Command
    } else if p.caption || p.preview || p.action > 2 {
        Ignore
    } else if p.available && !p.external && p.control {
        Control
    } else if toggle && p.external && p.shared {
        Request
    } else if toggle && p.legacy {
        Set
    } else {
        External
    };
    Send {
        optimistic: toggle && matches!(port, Control | Set | External),
        port,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_preview_is_separate_and_stale_requests_never_read_rows() {
        let raw = r#"@{"version":1,"scope":"island-tools","action":"preview","id":"18446744073709551615","requestId":42,"revision":17}"#;
        assert_eq!(decode(raw, false, 17).op, ToolOp::Ignore);
        assert_eq!(decode(raw, true, 16).op, ToolOp::Missing);
        assert_eq!(decode(&raw[1..], true, 17).op, ToolOp::Invalid);
        let valid = decode(raw, true, 17);
        assert_eq!(
            (valid.op, valid.id, valid.request),
            (ToolOp::Preview, u64::MAX, 42)
        );
        for invalid in [
            raw.replace("615", "616"),
            raw.replace("42", "0"),
            raw.replace("42", "4294967296"),
            raw.replace("preview", "copy"),
            raw.replace("184", "0184"),
            raw.replace("17}", "17,\"other\":1}"),
        ] {
            assert_eq!(decode(&invalid, true, 17).op, ToolOp::Ignore);
        }
    }
    #[test]
    fn clipboard_limits_and_ids_are_strictly_typed() {
        let raw = r#"{"version":1,"scope":"island-tools","action":"set","key":"clipboardLimit","value":1000}"#;
        assert_eq!(decode(raw, true, 0).op, ToolOp::Limit);
        for n in ["0", "1001", "true", "1.1", "\"42\""] {
            assert_eq!(decode(&raw.replace("1000", n), true, 0).op, ToolOp::Invalid);
        }
        let copy = r#"{"version":1,"scope":"island-tools","action":"copy","id":"45"}"#;
        assert_eq!(decode(copy, true, 0).op, ToolOp::Copy);
        assert_eq!(decode(copy, false, 0).op, ToolOp::Invalid);
        assert_eq!(
            decode(&copy.replace("copy", "remove"), false, 0).op,
            ToolOp::Invalid
        );
        for id in ["0", "01", "+2", "-1", "a", "1.1"] {
            assert_eq!(decode(&copy.replace("45", id), true, 0).op, ToolOp::Invalid);
        }
    }
    #[test]
    fn voice_requests_displace_ordinary_notices_without_merging_chat_messages() {
        let mut q = Queue {
            count: 30,
            ..Default::default()
        };
        for r in &mut q.rows[..20] {
            r.message = true;
            r.same_group = true;
        }
        for r in &mut q.rows[20..] {
            r.immediate = true;
        }
        assert!(!lens_island_enqueue(&q, 5, 9000).accept);
        q.immediate = true;
        let plan = lens_island_enqueue(&q, 5, 9000);
        assert_eq!(
            (plan.expiry, plan.front, plan.remove),
            (1005, true, (1 << 29) | ((1 << 20) - 1))
        );
        q.message = true;
        q.immediate = false;
        assert_eq!(lens_island_enqueue(&q, 5, 9000).remove, 1);
        q.rows[2].same_id = true;
        assert_eq!(lens_island_enqueue(&q, 5, 9000).remove, 4);
    }
    #[test]
    fn off_work_timer_crosses_midnight_and_avoids_rearming_identical_deadlines() {
        let time = |s: &str, at, due| {
            let units = super::super::paint::wide(s);
            lens_island_off_work(
                Text {
                    ptr: units.as_ptr(),
                    size: units.len(),
                },
                at,
                100,
                due,
            )
        };
        assert_eq!(time("00:00", 86394000, 0), 1000);
        assert_eq!(time("00:00", 86395000, 0), 86400000);
        assert_eq!(time("00:00", 86394000, 1125), u32::MAX);
        assert_eq!(time("24:00", 0, 0), 0);
    }
    #[test]
    fn shared_playback_commands_never_apply_optimistic_state_to_the_wrong_player() {
        let mut s = Playback {
            external: true,
            available: true,
            command: true,
            shared: true,
            ..Default::default()
        };
        let send = |s: &Playback| lens_island_playback_port(*s);
        let plan = send(&s);
        assert_eq!(plan.port, Port::Request);
        assert!(!plan.optimistic);
        s.caption = true;
        assert_eq!(send(&s).port, Port::Request);
        s.action = 1;
        assert_eq!(send(&s).port, Port::Command);
        s.action = 0;
        s.shared = false;
        assert_eq!(send(&s).port, Port::Command);
        s.shared = true;
        s.command = false;
        assert_eq!(send(&s).port, Port::Ignore);
        s.caption = false;
        s.shared = false;
        assert!(send(&s).optimistic);
    }
}

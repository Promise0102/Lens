//! HWND-lifetime state. A browser or native renderer can go away while the
//! manager is hidden. Keep visibility and boolean outcomes across that gap,
//! without retaining JSON messages, editable content, identifiers or paths.
use serde::Deserialize;
use std::collections::VecDeque;
use windows_sys::w;

// The host may also need to restore an editor route. Only the exact, public
// route fields may be retained, never a similarly-shaped nested object.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Route<'a> {
    version: u8,
    #[serde(rename = "type")]
    kind: &'a str,
    page: &'a str,
    section: Option<&'a str>,
}

fn is_route(text: &str) -> bool {
    let Ok(route) = serde_json::from_str::<Route<'_>>(text) else {
        return false;
    };
    if route.version != 1 || route.kind != "navigate" {
        return false;
    }
    match (route.page, route.section) {
        ("applicationSettings", Some("general" | "performance" | "autostart" | "diagnostics")) => {
            true
        }
        (
            "dynamicIsland",
            None
            | Some(
                "time" | "notifications" | "lyrics" | "clock" | "music" | "calendar-weather"
                | "todos" | "system" | "countdown",
            ),
        ) => true,
        ("radial", None | Some("shortcut")) | ("music", None | Some("desktop")) => true,
        (
            "clock" | "calendar" | "performance" | "pomodoro" | "countdown" | "moments"
            | "spectrum" | "almanac" | "todayTodo" | "weather" | "organizer" | "icons" | "taskbar"
            | "minimize" | "dock" | "mifi" | "widgets" | "systemGlass" | "link" | "clipboard",
            None,
        ) => true,
        _ => false,
    }
}

#[derive(Deserialize)]
struct Change<'a> {
    version: u8,
    #[serde(rename = "type")]
    kind: &'a str,
    result: Option<&'a str>,
    error: Option<&'a str>,
    saved: Option<bool>,
}

fn outcome(text: &str) -> Option<bool> {
    let report = serde_json::from_str::<Change<'_>>(text).ok()?;
    // Deliberately omit peers, transfers, clipboard, music, diagnostics,
    // device management, notifications and editors with user-supplied data.
    if report.version != 1
        || !matches!(
            report.kind,
            "settings"
                | "calendar-settings"
                | "taskbar-state"
                | "dock-state"
                | "dynamicIsland-state"
                | "home-backdrop-state"
                | "app-settings-state"
                | "icons-state"
                | "system-glass-state"
                | "controlCenter-state"
                | "bongoCat-state"
                | "performance-state"
                | "minimize-state"
                | "spectrum-state"
                | "radial-state"
        )
    {
        return None;
    }
    if matches!(report.result, Some("snapshot" | "cancelled")) {
        return None;
    }
    if report.error.is_some_and(|code| !code.is_empty()) || report.result == Some("failed") {
        return Some(false);
    }
    if report.result == Some("applied") {
        return Some(report.saved != Some(false));
    }
    (report.result.is_none() && report.saved == Some(true)).then_some(true)
}

struct Session {
    visible: bool,
    outcomes: VecDeque<bool>,
}

#[unsafe(no_mangle)]
extern "C" fn lens_manager_session_new() -> *mut Session {
    Box::into_raw(Box::new(Session {
        visible: true,
        outcomes: VecDeque::new(),
    }))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lens_manager_session_free(session: *mut Session) {
    if !session.is_null() {
        drop(unsafe { Box::from_raw(session) });
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_manager_session_visibility(
    session: &mut Session,
    show: bool,
    covered: bool,
) -> bool {
    // A foreground game has its own pause signal; leaving it still requires
    // fresh snapshots. Suppress duplicate WM_SIZE and in-place view switches.
    std::mem::replace(&mut session.visible, show) != show && (show || !covered)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lens_manager_session_message(
    session: &mut Session,
    words: *const u16,
    len: usize,
    waiting: bool,
) -> bool {
    if len == 0 || len > 32768 || (!waiting && len > 512) {
        return false;
    }
    let Ok(text) = String::from_utf16(unsafe { std::slice::from_raw_parts(words, len) }) else {
        return false;
    };
    if len <= 512 && is_route(&text) {
        return true;
    }
    if !waiting {
        return false;
    }
    if let Some(saved) = outcome(&text) {
        let queue = &mut session.outcomes;
        if queue.back() == Some(&saved) {
            return false;
        }
        if queue.len() == 32 {
            queue.pop_front();
        }
        queue.push_back(saved);
    }
    false
}

#[unsafe(no_mangle)]
extern "C" fn lens_manager_session_next(session: &mut Session) -> *const u16 {
    match session.outcomes.pop_front() {
        Some(true) => w!(r#"{"version":1,"type":"manager-change","saved":true}"#),
        Some(false) => w!(r#"{"version":1,"type":"manager-change","saved":false}"#),
        None => std::ptr::null(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resume_is_once_per_hide_across_renderer_rebuilds() {
        unsafe {
            let ptr = lens_manager_session_new();
            let state = &mut *ptr;
            let mut notify = |show, covered| lens_manager_session_visibility(state, show, covered);
            assert!(!notify(true, false));
            assert!(notify(false, false));
            assert!(!notify(false, false));
            assert!(notify(true, false));
            assert!(!notify(true, false));
            assert!(!notify(false, true));
            assert!(notify(true, false));
            lens_manager_session_free(ptr);
        }
    }

    #[test]
    fn only_explicit_routes_can_be_restored() {
        assert!(is_route(
            r#"{"version":1,"type":"navigate","page":"dynamicIsland","section":"calendar-weather"}"#
        ));
        assert!(!is_route(
            r#"{"version":1,"type":"link-state","detail":{"type":"navigate","page":"link"}}"#
        ));
        assert!(!is_route(
            r#"{"version":1,"type":"navigate","page":"clipboard","draft":"ignored"}"#
        ));
        assert!(!is_route(
            r#"{"version":1,"type":"navigate","page":"dynamicIsland","section":"not-a-route"}"#
        ));
    }
    #[test]
    fn only_top_level_setting_results_survive_a_switch() {
        for message in [
            r#"{"version":1,"type":"dock-state","detail":{"saved":true,"result":"applied","error":"fail"}}"#,
            r#"{"version":1,"type":"dock-state","result":"snapshot","saved":true}"#,
            r#"{"version":1,"type":"dock-state","result":"cancelled","saved":false}"#,
            r#"{"version":1,"type":"clipboard-state","result":"applied","saved":true}"#,
            r#"{"version":1,"type":"link-state","error":"busy"}"#,
            r#"{"version":1,"type":"island-notifications-state","error":"save"}"#,
            r#"{"version":1,"type":"dock-state","saved":"true"}"#,
            r#"{"version":2,"type":"settings","error":"save"}"#,
            r#"{"version":1,"type":"dock-state","saved":true,"saved":false}"#,
        ] {
            assert_eq!(outcome(message), None);
        }
        assert_eq!(
            outcome(r#"{"version":1,"type":"dock-state","result":"applied","saved":true}"#),
            Some(true)
        );
        assert_eq!(
            outcome(r#"{"version":1,"type":"home-backdrop-state","error":"save"}"#),
            Some(false)
        );
        assert_eq!(
            outcome(r#"{"version":1,"type":"settings","saved":false,"error":""}"#),
            None
        );
    }

    #[test]
    fn replies_are_bounded_and_never_replay_a_payload() {
        let mut session = Session {
            visible: true,
            outcomes: VecDeque::new(),
        };
        for _ in 0..20 {
            for raw in [
                r#"{"version":1,"type":"settings","saved":true}"#,
                r#"{"version":1,"type":"dock-state","error":"save","metadata":{"title":"draft"}}"#,
            ] {
                let words: Vec<_> = raw.encode_utf16().collect();
                unsafe {
                    lens_manager_session_message(&mut session, words.as_ptr(), words.len(), true);
                }
            }
        }
        assert_eq!(session.outcomes.len(), 32);
        for _ in 0..16 {
            for saved in [true, false] {
                let reply = lens_manager_session_next(&mut session);
                let expected: Vec<_> =
                    format!(r#"{{"version":1,"type":"manager-change","saved":{saved}}}"#)
                        .encode_utf16()
                        .chain([0])
                        .collect();
                assert!(!reply.is_null());
                for (offset, unit) in expected.iter().enumerate() {
                    assert_eq!(unsafe { *reply.add(offset) }, *unit);
                }
            }
        }
        assert!(lens_manager_session_next(&mut session).is_null());
    }
}

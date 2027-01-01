//! Compile a synchronous navigation table for the injected DOM adapter.
//! A page change needs no round trip and never sends button or heading text
//! to the host. Unknown labels resolve to the empty page, never to a command.
use serde::Serialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::LazyLock};

pub const PAGES: [&str; 4] = ["monitor", "advanced", "sms", "traffic"];
pub const LABELS: [&str; 4] = ["系统监控", "高级网络", "短信管理", "流量统计"];
const ALIASES: [&[&str]; 4] = [
    &["System", "System Monitor"],
    &["Advanced", "Advanced Network", "Advanced Networking"],
    &["SMS", "SMS Management"],
    &["Traffic", "Traffic Statistics"],
];
const HOME: &str = PAGES[0];
const UNKNOWN: &str = "";

#[derive(Debug, Default, Serialize, PartialEq)]
struct Step {
    consume: bool,
    click: Option<&'static str>,
    scroll: bool,
    report: Option<&'static str>,
}

fn transition(
    current: &'static str,
    target: &'static str,
    blocked: bool,
    modal: bool,
    drawer: bool,
) -> Step {
    let mut step = Step::default();
    if blocked {
        step.report = Some("locked");
        return step;
    }
    if !modal {
        // Consume even an unavailable target. Only an open dialog defers a request.
        step.consume = true;
        let destination = if target != UNKNOWN {
            Some(target)
        } else {
            (current == UNKNOWN).then_some(HOME)
        };
        if let Some(page) = destination {
            step.scroll = true;
            step.click = (page != current || drawer).then_some(page);
            if page != current {
                // Wait for the new heading before telling the native tab bar.
                return step;
            }
        }
    }
    step.report = (current != UNKNOWN).then_some(current);
    step
}

fn policy() -> Value {
    let mut labels = BTreeMap::new();
    for ((page, label), aliases) in PAGES.into_iter().zip(LABELS).zip(ALIASES) {
        labels.insert(label, page);
        labels.extend(aliases.iter().map(|&name| (name, page)));
    }
    let mut sections = BTreeMap::new();
    let keys = PAGES.into_iter().chain([UNKNOWN]);
    for current in keys.clone() {
        let mut steps = BTreeMap::new();
        for target in keys.clone() {
            let flags = [false, true];
            let choices = flags.map(|blocked| {
                flags.map(|modal| {
                    flags.map(|drawer| transition(current, target, blocked, modal, drawer))
                })
            });
            steps.insert(target, choices);
        }
        let cards: &[&str] = if current == HOME {
            &["系统详情", "System Details"]
        } else {
            &[]
        };
        sections.insert(
            current,
            json!({
                "cards": cards,
                "inbox": current == "sms",
                "steps": steps,
            }),
        );
    }
    let inbox: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/inbox.wasm"));
    json!({"pages":PAGES, "anchor":HOME, "labels":labels, "sections":sections, "inbox":inbox})
}

pub fn bridge() -> &'static str {
    const DOM: &str = include_str!("../../../MiFi-client/src/navigation.js");
    const STYLE: &str = concat!(
        include_str!("../../../MiFi-client/src/compact.css"),
        "\n",
        include_str!("../../../MiFi-client/src/glass.css")
    );
    static BRIDGE: LazyLock<String> = LazyLock::new(|| {
        format!(
            "{}.bind(null,{},{})",
            DOM.trim_end(),
            json!(STYLE),
            policy()
        )
    });
    &BRIDGE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bilingual_sections_and_cards() {
        let p = policy();
        assert_eq!(p["labels"].as_object().unwrap().len(), 13);
        for ((page, name), aliases) in PAGES.into_iter().zip(LABELS).zip(ALIASES) {
            for label in [name].into_iter().chain(aliases.iter().copied()) {
                assert_eq!(p["labels"][label], page);
            }
            let section = &p["sections"][page];
            assert_eq!(section["inbox"], page == "sms");
            assert_eq!(
                section["cards"].as_array().unwrap().len(),
                if page == HOME { 2 } else { 0 }
            );
        }
        assert_eq!(p["sections"][UNKNOWN]["inbox"], false);
        assert!(p["labels"]["Unsupported"].is_null());
    }

    #[test]
    fn dialogs_defer_requests_and_never_click() {
        for key in PAGES.into_iter().chain([UNKNOWN]) {
            for target in PAGES.into_iter().chain([UNKNOWN]) {
                for drawer in [false, true] {
                    for (blocked, modal) in [(true, true), (true, false), (false, true)] {
                        let step = transition(key, target, blocked, modal, drawer);
                        assert!(!step.consume && !step.scroll && step.click.is_none());
                        let report = if blocked {
                            Some("locked")
                        } else {
                            (key != UNKNOWN).then_some(key)
                        };
                        assert_eq!(step.report, report);
                    }
                }
            }
        }
    }

    #[test]
    fn report_only_observed_headings_and_restore_unknown_pages() {
        for drawer in [false, true] {
            for page in PAGES {
                let here = transition(page, page, false, false, drawer);
                assert!(here.consume && here.scroll);
                assert_eq!(here.click, drawer.then_some(page));
                assert_eq!(here.report, Some(page));
                let idle = transition(page, UNKNOWN, false, false, drawer);
                assert!(idle.consume && !idle.scroll && idle.click.is_none());
                assert_eq!(idle.report, Some(page));
                for target in PAGES.into_iter().filter(|&other| other != page) {
                    let next = transition(page, target, false, false, drawer);
                    assert!(next.consume && next.scroll);
                    assert_eq!(next.click, Some(target));
                    assert_eq!(next.report, None);
                }
            }
            for target in PAGES.into_iter().chain([UNKNOWN]) {
                let fallback = transition(UNKNOWN, target, false, false, drawer);
                assert!(fallback.consume && fallback.scroll);
                assert_eq!(
                    fallback.click,
                    Some(if target == UNKNOWN { HOME } else { target })
                );
                assert_eq!(fallback.report, None);
            }
        }
    }
}

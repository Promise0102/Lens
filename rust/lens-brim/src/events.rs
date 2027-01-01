//! Adapted from BrimDeck.Core/Notices/WindowsNoticeTrigger.cs and
//! WindowsNoticeLogBatch.cs (Apache-2.0). Caller holds the batch lock until
//! drain finishes; events arriving concurrently belong to the following poll.
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};

pub const DELIVERED: u32 = 3052;
pub const SUBMITTED: u32 = 3053;
pub const CLEARED: u32 = 3055;
const MAX_IDS: usize = 256;

pub fn query(sid: &str) -> Option<String> {
    // Do not broaden the subscription to other users if identity is missing.
    if !(5..=184).contains(&sid.len())
        || !sid.starts_with("S-1-")
        || !sid[1..].bytes().all(|b| b == b'-' || b.is_ascii_digit())
    {
        return None;
    }
    let user = format!("Security[@UserID='{sid}']");
    Some(format!(
        "*[System[(EventID={DELIVERED} or EventID={CLEARED}) and {user}] or (System[EventID={SUBMITTED} and {user}] and EventData[Data[@Name='NotificationType']='toast'])]"
    ))
}

pub fn tracking_id(text: &str) -> Option<u32> {
    if !text.bytes().all(|value| value.is_ascii_digit()) {
        return None;
    }
    text.parse::<u32>().ok().filter(|id| *id > 0)
}

#[derive(Default)]
pub struct Batch {
    active: BTreeMap<u32, String>,
    ambiguous: HashSet<u32>,
    reconcile: bool,
}

impl Batch {
    pub fn add(&mut self, event: u32, kind: &str, app_id: &str, tracking: Option<u32>) -> bool {
        if event == CLEARED {
            self.reconcile = true;
            return true;
        }
        if event != DELIVERED && !(event == SUBMITTED && kind.eq_ignore_ascii_case("toast")) {
            return false;
        }
        let app = app_id.trim();
        let Some(id) = tracking.filter(|id| *id > 0 && !app.is_empty()) else {
            self.reconcile = true;
            return true;
        };
        if self.ambiguous.contains(&id) {
            return true;
        }
        if let Some(known) = self.active.get(&id) {
            if !known.eq_ignore_ascii_case(app) {
                self.active.remove(&id);
                self.ambiguous.insert(id);
                self.reconcile = true;
            }
        } else if self.active.len() == MAX_IDS {
            self.reconcile = true;
        } else {
            self.active.insert(id, app.into());
        }
        true
    }

    pub fn drain(&mut self) -> Value {
        let pending = std::mem::take(self);
        let items: Vec<_> = pending
            .active
            .into_iter()
            .map(|(id, app)| json!({"id":id, "app":app}))
            .collect();
        json!({"running":true, "items":items, "reconcile":pending.reconcile})
    }
}

// This diagnostic cannot start a subscription or consult a live batch.
pub fn fixture() -> Value {
    let mut test = Batch::default();
    for id in [30, 12, 30, 17] {
        test.add(DELIVERED, "toast", "QQ", Some(id));
    }
    test.add(DELIVERED, "toast", "other", Some(17));
    test.drain()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn require_current_user_for_both_event_kinds() {
        let scoped = query("S-1-5-123").unwrap();
        assert_eq!(scoped.matches("Security[@UserID='S-1-5-123']").count(), 2);
        assert!(scoped.contains("Data[@Name='NotificationType']='toast'"));
        for invalid in ["", "S-0-1", "S-1-", "S-1-3' or *"] {
            assert!(query(invalid).is_none());
        }
    }

    #[test]
    fn tracking_strings_are_positive_unsigned_decimal() {
        assert_eq!(tracking_id("4294967295"), Some(u32::MAX));
        for invalid in ["0", "-1", "+3", " 1", "4294967296", ""] {
            assert_eq!(tracking_id(invalid), None);
        }
    }

    #[test]
    fn coalesce_in_id_order_and_quarantine_conflicts_until_drain() {
        assert_eq!(
            fixture(),
            json!({"running":true,"reconcile":true,"items":[{"id":12,"app":"QQ"},{"id":30,"app":"QQ"}]})
        );
        let mut batch = Batch::default();
        assert!(!batch.add(SUBMITTED, "tile", "QQ", Some(1)));
        assert!(!batch.add(12, "toast", "QQ", Some(1)));
        assert!(batch.add(SUBMITTED, "TOAST", " QQ ", Some(1)));
        batch.add(DELIVERED, "", "qq", Some(1));
        batch.add(DELIVERED, "", "Other", Some(1));
        batch.add(DELIVERED, "", "QQ", Some(1));
        assert_eq!(
            batch.drain(),
            json!({"running":true,"items":[],"reconcile":true})
        );
        batch.add(DELIVERED, "", "QQ", Some(1));
        assert_eq!(
            batch.drain(),
            json!({"running":true,"items":[{"id":1,"app":"QQ"}],"reconcile":false})
        );
    }

    #[test]
    fn preserve_oldest_ids_and_fall_back_on_invalid_or_cleared() {
        let mut batch = Batch::default();
        for id in (1..=257).rev() {
            batch.add(DELIVERED, "", "QQ", Some(id));
        }
        let batch_full = batch.drain();
        assert_eq!(batch_full["items"].as_array().unwrap().len(), 256);
        assert_eq!(batch_full["items"][0]["id"], 2);
        assert_eq!(batch_full["reconcile"], true);
        for (event, app, id) in [
            (CLEARED, "QQ", Some(8)),
            (DELIVERED, " ", Some(1)),
            (DELIVERED, "QQ", None),
            (DELIVERED, "QQ", Some(0)),
        ] {
            batch.add(event, "toast", app, id);
            assert_eq!(
                batch.drain(),
                json!({"running":true,"items":[],"reconcile":true})
            );
        }
    }
}

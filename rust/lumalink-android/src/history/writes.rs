//! History writes on the v1 schema. Kotlin holds the SQLite write lock from
//! selection through commit. Only SQL templates and numeric bind values cross JNI.
use super::{JNIEnv, JObject, JString, jboolean, jint, jlong, jobjectArray, ptr, strings};

fn pin(pinned: bool) -> Vec<String> {
    if !pinned {
        return vec![
            "UPDATE transfer_history SET is_pinned = 0, pin_order = NULL WHERE id = ?".into(),
        ];
    }
    // The row we just updated determines whether this write crossed the threshold.
    // Keep the old ordering for ties when replacing sparse ranks with 1..N.
    vec![
        "UPDATE transfer_history SET is_pinned = 1, pin_order = \
         (SELECT COALESCE(MAX(pin_order), 0.0) + 1.0 FROM transfer_history WHERE is_pinned = 1) \
         WHERE id = ?"
            .into(),
        "SELECT id FROM transfer_history WHERE is_pinned = 1 AND EXISTS \
         (SELECT 1 FROM transfer_history WHERE id = ? AND pin_order > 10000.0) \
         ORDER BY pin_order, created_at_ms, id"
            .into(),
        "UPDATE transfer_history SET pin_order = ? WHERE id = ?".into(),
    ]
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_historyPin(
    mut env: JNIEnv,
    _: JObject,
    pinned: jboolean,
) -> jobjectArray {
    strings(&mut env, &pin(pinned != 0)).unwrap_or(ptr::null_mut())
}

// [optional read-only probe, rows to collect, delete predicate, ...binds].
// Only explicit deletions return IDs for receipt revocation. Automatic cleanup
// must leave live copies intact, even if it removes their backing history rows.
fn deletion(kind: i32, value: i64) -> Option<Vec<String>> {
    let mut probe = "";
    let mut order = "";
    let mut arg = None;
    let filter = match kind {
        0 => {
            arg = Some(value);
            "id = ?"
        }
        1 => "is_pinned = 0",
        2 => "1",
        3 => {
            arg = Some(value);
            probe =
                "SELECT 1 FROM transfer_history WHERE is_pinned = 0 AND created_at_ms < ? LIMIT 1";
            "is_pinned = 0 AND created_at_ms < ?"
        }
        4 => {
            // Select everything beyond the retained prefix again under the
            // write lock. One bind even when many thousands of rows expire.
            arg = Some(value.max(0));
            probe = "SELECT 1 FROM transfer_history WHERE is_pinned = 0 LIMIT 1 OFFSET ?";
            order = " ORDER BY created_at_ms, id";
            "id IN (SELECT id FROM transfer_history WHERE is_pinned = 0 \
             ORDER BY created_at_ms DESC, id DESC LIMIT -1 OFFSET ?)"
        }
        _ => return None,
    };
    let id = if kind < 3 { "id" } else { "NULL" };
    let collect =
        format!("SELECT {id}, payload_file_name FROM transfer_history WHERE {filter}{order}");
    let mut plan = vec![probe.into(), collect, filter.into()];
    if let Some(value) = arg {
        plan.push(value.to_string());
    }
    Some(plan)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_historyDelete(
    mut env: JNIEnv,
    _: JObject,
    kind: jint,
    value: jlong,
) -> jobjectArray {
    deletion(kind, value)
        .and_then(|plan| strings(&mut env, &plan))
        .unwrap_or(ptr::null_mut())
}

fn orphan(name: &str, referenced: bool) -> bool {
    name.starts_with("text-") && (name.ends_with(".tmp") || (!referenced && name.ends_with(".txt")))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_historyOrphan(
    mut env: JNIEnv,
    _: JObject,
    name: JString,
    referenced: jboolean,
) -> jboolean {
    env.get_string(&name)
        .ok()
        .is_some_and(|s| orphan(&String::from(s), referenced != 0))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pins_are_ranked_only_after_successful_pin() {
        assert_eq!(pin(false).len(), 1);
        assert!(pin(false)[0].contains("pin_order = NULL"));
        let plan = pin(true);
        assert!(plan[1].contains("pin_order > 10000.0"));
        assert!(plan[1].ends_with("ORDER BY pin_order, created_at_ms, id"));
    }
    #[test]
    fn only_user_deletions_collect_receipts() {
        for i in 0..5 {
            let plan = deletion(i, -123).unwrap();
            assert_eq!(plan[0].is_empty(), i < 3);
            assert_eq!(plan[1].starts_with("SELECT id,"), i < 3);
            assert!(plan[1].contains(&plan[2]));
            assert_eq!(plan[2].matches('?').count(), plan.len() - 3);
        }
        assert_eq!(deletion(4, -5).unwrap()[3], "0");
        assert_eq!(deletion(3, i64::MIN).unwrap()[3], i64::MIN.to_string());
        assert!(deletion(5, 0).is_none());
    }
    #[test]
    fn keep_referenced_payloads_and_unrelated_files() {
        assert!(!orphan("other.txt", false));
        assert!(!orphan("text-a.txt", true));
        assert!(orphan("text-a.txt", false));
        assert!(orphan("text-a.txt.tmp", true));
        assert!(!orphan("text-a.txt.bak", false));
    }
}

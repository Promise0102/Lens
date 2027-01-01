//! Parse the reset feed in memory. Free text and untrusted URLs never cross
//! into the calendar UI. Only typed dates and local labels leave this module.
#[cfg(test)]
mod tests;
mod time;
use serde_json::Value;
use std::collections::HashSet;
use time::{Window, day, instant, iso, midnight};

const MAX_BYTES: usize = 2 * 1024 * 1024;
#[repr(C)]
struct Summary {
    from: i64,
    through: i64,
    estimate_from: i64,
    estimate_through: i64,
    count: i32,
    degraded: bool,
    inferred: bool,
    day: [u8; 11],
    status: [u8; 12],
    kind: [u8; 8],
    observed: [u8; 14],
    next: [u8; 64],
    checked: [u8; 36],
    precision: [u8; 12],
    next_kind: [u8; 8],
    clock: [u8; 6],
}
const _: () = assert!(size_of::<Summary>() == 216);
fn field<const N: usize>(s: &str) -> Option<[u8; N]> {
    if s.len() >= N {
        return None;
    }
    let mut buf = [0; N];
    buf[..s.len()].copy_from_slice(s.as_bytes());
    Some(buf)
}
fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

// Match the previous streaming parser's event budget before building a DOM.
// Keys, primitives and both container edges count, including duplicate keys.
// serde_json is still responsible for the actual grammar and Unicode checks.
fn within_budget(bytes: &[u8]) -> bool {
    let mut input = bytes.iter().copied().peekable();
    let (mut depth, mut tokens) = (0u32, 0u32);
    while let Some(c) = input.next() {
        match c {
            b' ' | b'\n' | b'\r' | b'\t' | b':' | b',' => continue,
            b']' | b'}' => {
                let Some(prev) = depth.checked_sub(1) else {
                    return false;
                };
                depth = prev
            }
            _ if depth > 26 => return false,
            b'[' | b'{' => depth += 1,
            b'"' => loop {
                match input.next() {
                    Some(b'"') => break,
                    Some(b'\\') => {
                        input.next();
                    }
                    Some(_) => {}
                    None => return false,
                }
            },
            _ => {
                while input
                    .next_if(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'+' | b'-'))
                    .is_some()
                {}
            }
        }
        tokens += 1;
        if tokens > 160_000 {
            return false;
        }
    }
    depth == 0
}
fn kind(e: &Value) -> &'static str {
    if e["presentation"]["formUnclear"] == true {
        "unknown"
    } else if e["type"] == "direct_reset" {
        "direct"
    } else {
        "credit"
    }
}
struct Pending<'a> {
    id: &'a str,
    round: &'a str,
    precision: &'a str,
    kind: &'static str,
    plan: Window,
    estimate: Window,
    inferred: bool,
    order: i64,
}
fn pending<'a>(e: &'a Value, round: &'a str, now: i64, degraded: &mut bool) -> Option<Pending<'a>> {
    let p = &e["presentation"];
    if p["expired"] == true
        || p["phase"] == "unverified"
        || matches!(
            text(&p["status"]),
            "expired_unconfirmed" | "likely_completed"
        )
    {
        return None;
    }
    let s = &e["schedule"];
    let precision = match text(&s["precision"]) {
        v @ ("deadline" | "exact" | "approximate" | "date" | "window") => v,
        _ => "unknown",
    };
    let Some(mut plan) = Window::read(s, precision) else {
        *degraded = true;
        return None;
    };
    if plan.end().is_some_and(|end| end < now) {
        return None;
    }
    let mut estimate = Window::read(&e["estimate"], "window").unwrap_or_else(|| {
        *degraded = true;
        Window::default()
    });
    if estimate.end().is_some_and(|end| end < now) {
        plan.start()?;
        estimate = Window::default();
    }
    let inferred =
        p["timeInferred"] == true || plan.start().is_none() && estimate.start().is_some();
    if inferred {
        if estimate.start().is_none() {
            estimate = plan
        }
        plan = Window::default()
    }
    if let (Some(a), Some(b), Some(x), Some(y)) =
        (plan.start(), plan.end(), estimate.start(), estimate.end())
        && ((a, b) == (x, y) || precision != "deadline" && b > a && (y < a || x > b))
    {
        estimate = Window::default()
    }
    let order = plan
        .start()
        .or(estimate.start())
        .unwrap_or(1_000_000_000_000);
    (order != 0).then_some(Pending {
        id: text(&e["id"]),
        round,
        precision,
        kind: kind(e),
        plan,
        estimate,
        inferred,
        order,
    })
}
fn parse(input: &[u8]) -> Option<Summary> {
    if input.is_empty() || input.len() > MAX_BYTES {
        return None;
    }
    let bytes = input.strip_prefix(b"\xef\xbb\xbf").unwrap_or(input);
    if !within_budget(bytes) {
        return None;
    }
    let root: Value = serde_json::from_slice(bytes).ok()?;
    let events = root["events"].as_array()?;
    if root["schemaVersion"].as_i64() != Some(1)
        || root["timezone"] != "Asia/Shanghai"
        || events.len() > 1500
        || root["count"].as_u64() != Some(events.len() as u64)
    {
        return None;
    }
    let raw = text(&root["checkedAt"]);
    let checked = instant(raw);
    if !root["checkedAt"].is_null() && checked.is_none() {
        return None;
    }
    let today = if root["today"].is_null() {
        checked?.date
    } else {
        day(text(&root["today"]))?
    };
    if !(1970..=2200).contains(&today.year) {
        return None;
    }
    let now = midnight(today).max(checked.map_or(0, |s| s.tick));
    let mut result = Summary {
        from: 0,
        through: 0,
        estimate_from: 0,
        estimate_through: 0,
        count: 0,
        degraded: checked.is_none() || root["monitor"]["status"] != "healthy",
        inferred: false,
        day: field("")?,
        status: field("none")?,
        kind: field("unknown")?,
        observed: field("")?,
        next: field("")?,
        checked: field(raw)?,
        precision: field("")?,
        next_kind: field("unknown")?,
        clock: field("")?,
    };
    let mut counted = HashSet::new();
    let mut started = HashSet::new();
    let mut queue = Vec::new();
    let mut recognized = false;
    let mut latest = None;
    for e in events {
        let p = &e["presentation"];
        let receipt = &p["receipt"];
        let id = text(&e["id"]);
        let phase = text(&p["phase"]);
        let status = text(&e["status"]);
        let round = match text(&p["roundId"]) {
            "" => match text(&e["roundId"]) {
                "" => id,
                v => v,
            },
            v => v,
        };
        if id.is_empty()
            || id.len() > 256
            || round.len() > 256
            || (!p.is_object() && !p.is_null())
            || !matches!(status, "confirmed" | "announced")
            || !matches!(text(&e["type"]), "direct_reset" | "reset_credit")
        {
            result.degraded = true;
            continue;
        }
        recognized = true;
        let basis = text(&e["confirmationBasis"]);
        let start = instant(text(&p["startedAt"]));
        let confirmed = instant(text(&e["confirmedAt"]));
        let observed = &receipt["observed"];
        let measured = instant(text(&observed["from"]))
            .zip(instant(text(&observed["through"])))
            .filter(|(a, b)| {
                a.tick <= b.tick
                    && a.date == b.date
                    && (receipt["automatic"] == true || basis == "receipt_review")
            });
        let occurred = day(text(&e["occurredOn"])).or_else(|| day(text(&receipt["day"])));
        let landed = occurred.is_some()
            || measured.is_some()
            || phase == "received"
            || basis == "receipt_review";
        let done = phase == "completed"
            || phase.is_empty()
                && status == "confirmed"
                && (confirmed.is_some() || basis == "source_post");
        let mostly = phase == "mostly";
        let evidence = landed || done || mostly || start.is_some();
        let resolved = evidence
            || status == "confirmed"
            || confirmed.is_some()
            || phase == "in_progress"
            || matches!(
                text(&p["status"]),
                "confirmed" | "in_progress" | "likely_completed"
            );
        if resolved {
            started.insert(round);
            started.insert(id);
        }
        if !evidence {
            if !resolved
                && matches!(phase, "announced" | "")
                && let Some(row) = pending(e, round, now, &mut result.degraded)
            {
                queue.push(row)
            }
            continue;
        }
        let signal = confirmed
            .filter(|_| done)
            .or(start)
            .or_else(|| instant(text(&p["reportedAt"])));
        let Some(date) = occurred
            .or(measured.map(|(_, b)| b.date))
            .or(signal.map(|s| s.date))
            .filter(|d| (1970..=2200).contains(&d.year) && *d <= today)
        else {
            result.degraded = true;
            continue;
        };
        if kind(e) == "direct" && date.epoch_days() >= today.epoch_days() - 89 {
            counted.insert(round);
        }
        let verified = measured.filter(|(_, b)| b.date == date);
        let (rank, label) = if verified.is_some() {
            (5, "observed")
        } else if done {
            (4, "completed")
        } else if mostly {
            (3, "mostly")
        } else if landed {
            (2, "received")
        } else {
            (1, "started")
        };
        let score = (
            date,
            verified.map(|(_, b)| b).or(signal).map_or(0, |s| s.tick),
            rank,
        );
        if latest.is_some_and(|best| score <= best) {
            continue;
        }
        latest = Some(score);
        result.day = field(&iso(date))?;
        result.kind = field(kind(e))?;
        result.status = field(label)?;
        result.observed = field(
            &verified
                .map(|(a, b)| format!("{}–{}", a.clock(), b.clock()))
                .unwrap_or_default(),
        )?;
        let point = verified
            .map(|(_, b)| b)
            .or(if done { confirmed } else { start });
        result.clock = field(
            &point
                .filter(|s| s.date == date && p["timeInferred"] != true)
                .map(|s| s.clock())
                .unwrap_or_default(),
        )?;
    }
    if !recognized && !events.is_empty() {
        return None;
    }
    result.count = counted.len() as i32;
    if let Some(row) = queue
        .into_iter()
        .filter(|row| !started.contains(row.round) && !started.contains(row.id))
        .min_by_key(|row| row.order)
    {
        result.next = field(&row.plan.label(row.precision))?;
        (result.from, result.through) = row.plan.ticks();
        (result.estimate_from, result.estimate_through) = row.estimate.ticks();
        result.inferred = row.inferred;
        result.precision = field(row.precision)?;
        result.next_kind = field(row.kind)?;
    }
    Some(result)
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_radar_parse(bytes: *const u8, len: usize, out: *mut Summary) -> bool {
    if bytes.is_null() || out.is_null() || len == 0 || len > MAX_BYTES {
        return false;
    }
    // The caller owns the complete UTF-8 body and return slot for this call.
    let Some(summary) = parse(unsafe { std::slice::from_raw_parts(bytes, len) }) else {
        return false;
    };
    unsafe { out.write(summary) };
    true
}

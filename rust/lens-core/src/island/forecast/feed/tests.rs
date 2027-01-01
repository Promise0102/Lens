use super::super::{Phase, Product, Token};
use super::*;
use serde_json::json;

fn feed(events: Value) -> Value {
    json!({"schemaVersion":1,"timezone":"Asia/Shanghai","count":events.as_array().unwrap().len(),"events":events,
        "checkedAt":"2027-01-01T04:00:00.134Z","monitor":{"status":"healthy"}})
}
fn string(field: &[u8]) -> &str {
    std::str::from_utf8(field.split(|&b| b == 0).next().unwrap()).unwrap()
}

#[test]
fn wire_budget_includes_container_edges_keys_and_duplicates() {
    assert!(within_budget(
        format!("[{}0]", "0,".repeat(159_997)).as_bytes()
    ));
    assert!(!within_budget(
        format!("[{}0]", "0,".repeat(159_998)).as_bytes()
    ));
    assert!(!within_budget(
        format!(r#"{{{}"a":0}}"#, r#""a":0,"#.repeat(79_999)).as_bytes()
    ));
    assert!(within_budget(
        format!("{}{}", "[".repeat(27), "]".repeat(27)).as_bytes()
    ));
    assert!(!within_budget(
        format!("{}0{}", "[".repeat(27), "]".repeat(27)).as_bytes()
    ));
    let mut input = serde_json::to_vec(&feed(json!([]))).unwrap();
    assert!(parse(&[b"\xef\xbb\xbf".as_slice(), &input].concat()).is_some());
    input.resize(MAX_BYTES, b' ');
    assert!(parse(&input).is_some());
    input.push(b' ');
    assert!(parse(&input).is_none());
    let mut root = feed(json!([]));
    root["count"] = json!(0.0);
    assert!(parse(root.to_string().as_bytes()).is_none());
    assert!(parse(&[0xff; 64]).is_none());
    assert!(parse(br#"{"schemaVersion":1"#).is_none());
}

#[test]
fn strict_timestamps_and_half_open_midnight_ranges() {
    for bad in [
        "2100-02-29T02:23:59Z",
        "2004-00-31T12:00:00Z",
        "2026-02-31T12:00:00Z",
        "2000-02-29T00:00:60Z",
        "2000-02-29T00:00:59+14:01",
        "2000-02-29T00:00:59.1234567890Z",
        "2000-02-29T12:00:00+00:60",
        "2000-02-28T12:00:00.0",
        "2000-02-28T12:00:00.Z",
        "2000-02-二T12:00:00Z",
    ] {
        assert!(instant(bad).is_none(), "{bad}")
    }
    let utc = instant("2000-02-29T16:30:00.000000001Z").unwrap();
    assert_eq!(iso(utc.date), "2000-03-01");
    assert_eq!(utc.clock(), "00:30");
    let w = Window::read(
        &json!({"from":"2026-12-31T16:00:00Z","through":"2027-01-01T16:00:00Z"}),
        "date",
    )
    .unwrap();
    assert_eq!(w.label("date"), "北京时间 01/01");
    assert_eq!(w.end().unwrap() - w.start().unwrap(), time::DAY - 1);
    let reversed = json!({"from":"2026-12-31T16:00:00Z","through":"2026-12-31T14:00:00Z"});
    assert!(Window::read(&reversed, "window").is_none());
}

#[test]
fn history_deduplicates_rounds_and_hides_resolved_announcements() {
    let seen = json!({"id":"x","status":"confirmed","type":"direct_reset","presentation":{
        "roundId":"r","receipt":{"automatic":true,
        "observed":{"from":"2026-12-31T23:58:35+08:00","through":"2026-12-31T23:59:44+08:00"}}}});
    let due = json!({"id":"y","status":"announced","type":"direct_reset","roundId":"r",
        "schedule":{"precision":"deadline","through":"2027-01-02T16:00:00Z","label":"untrusted"}});
    let pending = json!({"id":"z","status":"announced","type":"reset_credit",
        "schedule":{"precision":"date","from":"2027-01-12","label":"untrusted"}});
    for rows in [
        json!([due, seen, seen, pending, {}]),
        json!([seen, due, pending, {}]),
    ] {
        let s = parse(feed(rows).to_string().as_bytes()).unwrap();
        assert!(s.degraded);
        assert_eq!(s.count, 1);
        assert_eq!(string(&s.day), "2026-12-31");
        assert_eq!(string(&s.observed), "23:58–23:59");
        assert_eq!(string(&s.clock), "23:59");
        assert_eq!(string(&s.next), "北京时间 01/12");
        assert_eq!(string(&s.next_kind), "credit");
    }
    assert!(parse(feed(json!([{}])).to_string().as_bytes()).is_none());
}

#[test]
fn forecast_frame_fixture_with_optional_offline_samples() {
    // Data is optional and supplied only by simulation/reset-radar/forecast.ps1.
    let folder = std::env::var_os("LENS_RADAR_PUBLIC_FIXTURE").map(std::path::PathBuf::from);
    let forecasts=["public-codex.json","public-antigravity.json"].map(|name|{
        let bytes=if let Some(root)=folder.as_ref(){
            std::fs::read(root.join(name)).unwrap()
        }else{
            let rows=if name=="public-codex.json" {json!([{
                "id":"codex","status":"announced","type":"direct_reset",
                "schedule":{"precision":"window","from":"2026-12-31T16:00:00+08:00","through":"2027-01-01T16:00:00+08:00"},
                "estimate":{"from":"2027-01-01T01:00:00+08:00","through":"2027-01-01T15:30:00+08:00"}
            }])}else{json!([{"id":"historical","status":"confirmed","type":"reset_credit","occurredOn":"2026-12-29"}])};
            serde_json::to_vec(&feed(rows)).unwrap()
        };
        let s=parse(&bytes).unwrap();
        let token=string(&s.precision);
        Product{
            start:s.from,end:s.through,estimate_from:s.estimate_from,estimate_to:s.estimate_through,
            inferred:s.inferred,announced:s.next[0]!=0,fetched:1_798_713_720,
            precision:Token{data:token.as_ptr(),len:token.len()},..Default::default()
        }.forecast(1_798_713_720,false)
    });
    assert_eq!(forecasts[0].phase, Phase::Window);
    assert_eq!(forecasts[0].headline, "2026/12/31 16:00 – 2027/01/01 16:00");
    assert!(!forecasts[0].estimate.is_empty());
    assert_eq!(forecasts[1].phase, Phase::Missing);
}

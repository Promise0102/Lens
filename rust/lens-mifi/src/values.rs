//! Parse one inbox row at a time. Keep just the three visible summaries in memory.
use chrono::{DateTime, Local, NaiveDateTime, TimeZone};
use regex::Regex;
use serde::{
    Deserialize, Deserializer,
    de::{Error, SeqAccess, Visitor},
};
use serde_json::{Value, json, value::RawValue};
use std::{fmt, sync::LazyLock};
const MAX: usize = 8 << 20;

#[derive(Default)]
pub struct Data {
    pub info: Option<String>,
    pub band: Option<String>,
    pub inbox: Option<String>,
    pub unauthorized: bool,
    pub request: crate::transport::Request,
    pub extra: [Option<String>; 2],
}

#[derive(Default)]
pub struct Card {
    mode: String,
    band: String,
    temp: String,
    recent: Vec<Row>,
    baseline: bool,
    valid: bool,
    high: i64,
    max_id: i64,
}
#[derive(Default, PartialEq, Eq)]
struct Row {
    at: i64,
    id: i64,
    sender: String,
    text: String,
    until: i64,
}

fn scalar(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

fn plain(v: &Value, n: usize) -> String {
    let mut out = [0; crate::inbox::BODY];
    let len = crate::inbox::preview(scalar(v).encode_utf16(), &mut out[..n]);
    String::from_utf16_lossy(&out[..len])
}
fn metric(v: &Value) -> String {
    let s = plain(v, 24);
    if matches!(
        s.to_ascii_lowercase().as_str(),
        "-" | "--" | "?" | "n/a" | "unknown"
    ) {
        String::new()
    } else {
        s
    }
}
fn temperature(v: &Value) -> Option<String> {
    static TEMP: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(-?[0-9]+(?:\.[0-9]+)?) *(?:° *[Cc]|℃|[Cc])?$").unwrap());
    let s = plain(v, 32);
    let n = TEMP.captures(&s)?[1].parse::<f64>().ok()?;
    if n == -1.0 || n.abs() > 7.922816251426433e28 {
        return None;
    }
    Some(format!("{} °C", (n * 10.).round() / 10.))
}
pub(crate) fn timestamp(v: &Value) -> Option<i64> {
    let s = scalar(v);
    if s.len() > 64 {
        return None;
    }
    if s.bytes().all(|b| b.is_ascii_digit()) {
        let n = s.parse::<i64>().ok()?;
        let ms = if n < 1_000_000_000_000 { n * 1000 } else { n };
        return (ms > 0 && ms <= 253_402_300_799_999).then_some(ms);
    }
    if let Ok(t) = DateTime::parse_from_rfc3339(&s) {
        return Some(t.timestamp_millis());
    }
    let local = NaiveDateTime::parse_from_str(&s.replace('T', " "), "%Y-%m-%d %H:%M:%S%.f").ok()?;
    Some(
        Local
            .from_local_datetime(&local)
            .earliest()?
            .timestamp_millis(),
    )
}
pub(crate) fn object(s: &str) -> Option<Value> {
    fn bounded(v: &Value, depth: usize) -> bool {
        match v {
            Value::Object(m) => depth < 12 && m.values().all(|v| bounded(v, depth + 1)),
            Value::Array(a) => depth < 12 && a.iter().all(|v| bounded(v, depth + 1)),
            _ => true,
        }
    }
    if s.len() > MAX {
        return None;
    }
    let v = serde_json::from_str(s).ok()?;
    bounded(&v, 0).then_some(v)
}
#[derive(Default)]
struct Inbox {
    rows: Vec<Row>,
    highest: i64,
}
impl<'de> Deserialize<'de> for Inbox {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Reader;
        impl<'de> Visitor<'de> for Reader {
            type Value = Inbox;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a bounded SMS list")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Inbox, A::Error> {
                let mut inbox = Inbox::default();
                while let Some(raw) = a.next_element::<&'de RawValue>()? {
                    if raw.get().len() > 256 << 10 {
                        return Err(A::Error::custom("oversized row"));
                    }
                    let v = object(raw.get()).ok_or_else(|| A::Error::custom("invalid row"))?;
                    let Some(at) = timestamp(&v["timestamp"]) else {
                        continue;
                    };
                    let id = scalar(&v["id"]).trim().parse().unwrap_or(0);
                    inbox.highest = inbox.highest.max(id);
                    let place = inbox.rows.partition_point(|r| (r.at, r.id) >= (at, id));
                    if place < 3 {
                        inbox.rows.insert(
                            place,
                            Row {
                                at,
                                id,
                                until: 0,
                                sender: plain(&v["sender"], crate::inbox::SENDER),
                                text: plain(&v["content"], crate::inbox::BODY),
                            },
                        );
                        inbox.rows.truncate(3);
                    }
                }
                Ok(inbox)
            }
        }
        d.deserialize_seq(Reader)
    }
}

impl Card {
    pub fn update(&mut self, d: &Data, now: i64) {
        let info = d.info.as_deref().and_then(object).unwrap_or_default();
        let radio = d.band.as_deref().and_then(object).unwrap_or_default();
        let signal = &radio[if scalar(&radio["Code"]) == "0" {
            "Data"
        } else {
            "data"
        }];
        self.mode = metric(&signal["network_type"]);
        self.band = metric(&signal["band"]);
        if self.mode.is_empty() {
            self.mode = metric(&info["network_type"]);
        }
        if self.band.is_empty() {
            self.band = metric(&info["network_band"]);
        }
        self.temp = temperature(&info["thermal_temp"]).unwrap_or_default();
        let Some(mut inbox) = d
            .inbox
            .as_ref()
            .filter(|s| s.len() <= MAX)
            .and_then(|s| serde_json::from_str::<Inbox>(s).ok())
        else {
            self.valid = false;
            self.recent.clear();
            return;
        };
        for row in &mut inbox.rows {
            if let Some(old) = self.recent.iter().find(|r| {
                r.at == row.at && r.id == row.id && r.sender == row.sender && r.text == row.text
            }) {
                row.until = old.until;
            } else if self.baseline
                && (row.at > self.high
                    || row.at == self.high && (row.id > self.max_id || row.id == 0 && self.valid))
            {
                row.until = now + 90_000;
            }
        }
        if let Some(first) = inbox.rows.first() {
            self.high = self.high.max(first.at);
        }
        self.max_id = self.max_id.max(inbox.highest);
        self.recent = inbox.rows;
        self.valid = true;
        self.baseline = true;
    }

    fn rows(&self, marks: bool, now: i64) -> Vec<Value> {
        let date = Local
            .timestamp_millis_opt(now)
            .single()
            .map(|d| d.date_naive());
        self.recent
            .iter()
            .filter_map(|row| {
                let fresh = row.until > now;
                if marks && !fresh {
                    return None;
                }
                let t = Local.timestamp_millis_opt(row.at).single()?;
                let label = t
                    .format(if Some(t.date_naive()) == date {
                        "%H:%M"
                    } else {
                        "%m/%d %H:%M"
                    })
                    .to_string();
                let mut item = json!({"sender":row.sender,"time":label,"text":row.text});
                if !marks {
                    item["fresh"] = fresh.into();
                }
                Some(item)
            })
            .collect()
    }
    pub fn marks(&self, now: i64) -> String {
        Value::Array(self.rows(true, now)).to_string()
    }
    pub fn packet(&self, demo: bool, now: i64) -> String {
        let fields = [&self.mode, &self.band, &self.temp]
            .into_iter()
            .filter(|s| !s.is_empty())
            .count();
        let status = if self.valid && fields == 3 {
            "ok"
        } else if self.valid || fields > 0 {
            "partial"
        } else {
            "offline"
        };
        json!({"status":status,"demo":demo,"network":self.mode,"band":self.band,"temp":self.temp,"messages":self.rows(false,now)}).to_string()
    }
}

pub fn empty(status: &str, demo: bool) -> String {
    json!({"status":status,"demo":demo,"network":"","band":"","temp":"","messages":[]}).to_string()
}

#[test]
fn summary_freshness_and_limits() {
    let mut s = Card::default();
    let now = 1767247300000;
    assert_eq!(s.packet(false, now), empty("offline", false));
    let mut data = Data {
        info: Some(
            json!({"thermal_temp":"39.04 ℃","network_type":"4G","network_band":"B3"}).to_string(),
        ),
        band: Some(json!({"Code":0,"Data":{"network_type":"5G SA","band":"n78"}}).to_string()),
        inbox: Some(
            json!([
                {"timestamp":1767247200,"id":1},
                {"timestamp":1767247220,"id":3,"sender":"third"},
                {"timestamp":"1767247210000","id":2,"sender":"second"},
                {"timestamp":1767247220,"id":4,"sender":"fourth"}
            ])
            .to_string(),
        ),
        ..Default::default()
    };
    s.update(&data, now);
    let packet: Value = serde_json::from_str(&s.packet(true, now)).unwrap();
    assert_eq!(packet["network"], "5G SA");
    assert_eq!(packet["temp"], "39 °C");
    assert_eq!(packet["band"], "n78");
    assert_eq!(packet["messages"].as_array().unwrap().len(), 3);
    assert_eq!(packet["messages"][0]["sender"], "fourth");
    assert_eq!(packet["messages"][1]["sender"], "third");
    assert_eq!(packet["messages"][2]["sender"], "second");
    assert_eq!(packet["messages"][0]["fresh"], false);
    assert_eq!(s.marks(now), "[]");
    data.inbox=Some(json!([
        {"id":5,"timestamp":"2026-01-01T06:00:30Z","sender":"  <a>\n  b\t\u{202e}c  ","content":format!("{}😃tail","a".repeat(118))},
        {"timestamp":1767247220,"id":3,"sender":"third"}
    ]).to_string());
    s.update(&data, now);
    s.update(&data, now + 89_000);
    let marks: Value = serde_json::from_str(&s.marks(now + 89_000)).unwrap();
    assert_eq!(marks.as_array().unwrap().len(), 1);
    assert_eq!(marks[0]["sender"], "＜a＞ b c");
    assert_eq!(marks[0]["text"], format!("{}…", "a".repeat(118)));
    assert_eq!(s.marks(now + 90_000), "[]");
    let only_inbox = Data {
        inbox: data.inbox.clone(),
        ..Default::default()
    };
    s.update(&only_inbox, now + 90_000);
    let result: Value = serde_json::from_str(&s.packet(false, now + 90_000)).unwrap();
    for name in ["network", "band", "temp"] {
        assert_eq!(result[name], "");
    }
    assert_eq!(result["status"], "partial");
    assert_eq!(result["messages"][0]["fresh"], false);
    data.band = None;
    data.inbox = None;
    s.update(&data, now);
    assert!(s.packet(false, now).contains("partial") && s.packet(false, now).contains("B3"));
    s.update(&Data::default(), now);
    assert_eq!(s.packet(false, now), empty("offline", false));
}

#[test]
fn updates_discard_stale_values_and_keep_watermark() {
    let mut card = Card::default();
    let now = 1767247300000;
    let mut data = Data {
        info: Some(r#"{"thermal_temp":-1}"#.into()),
        band: Some(r#"{"data":{"network_type":"unknown","band":"N/A"}}"#.into()),
        inbox: Some(r#"[{"id":5,"timestamp":1767247200}]"#.into()),
        ..Default::default()
    };
    card.update(&data, now);
    let result: Value = serde_json::from_str(&card.packet(true, now)).unwrap();
    assert_eq!(result.as_object().unwrap().len(), 6);
    assert_eq!(result["status"], "partial");
    for field in ["band", "network", "temp"] {
        assert_eq!(result[field], "");
    }
    data.inbox = Some(r#"[{"id":4,"timestamp":1767247200}]"#.into());
    card.update(&data, now);
    assert_eq!(card.marks(now), "[]");
    data.inbox = Some(
        r#"[{"id":6,"timestamp":1767247200,"sender":"new","content":"ok","extra":["]","}"]}]"#
            .into(),
    );
    card.update(&data, now);
    let marks: Value = serde_json::from_str(&card.marks(now)).unwrap();
    assert_eq!(marks[0].as_object().unwrap().len(), 3);
    assert_eq!(marks[0]["sender"], "new");
    let result = card.packet(true, now);
    assert!(result.len() < 16384);
    assert_eq!(
        serde_json::from_str::<Value>(&result).unwrap()["messages"][0]
            .as_object()
            .unwrap()
            .len(),
        4
    );
    card = Card::default();
    card.update(&data, now);
    assert_eq!(card.marks(now), "[]");
    data.inbox = Some("[{},".into());
    card.update(&data, now);
    assert_eq!(card.packet(false, now), empty("offline", false));
    assert_eq!(timestamp(&json!(999999999999_i64)), None);
    assert_eq!(
        timestamp(&json!(253402300799999_i64)),
        Some(253402300799999)
    );
}

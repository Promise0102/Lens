//! Only the selected native page owns detail text. The card pipe keeps
//! receiving the existing three-row summary, never the full device response.
use crate::{
    settings::PAGES,
    transport::Request,
    values::{Data, object, timestamp},
};
use chrono::{Local, TimeZone};
use serde_json::Value;

#[derive(Default)]
pub struct Dashboard {
    pub request: Request,
    pub rows: Vec<(String, String)>,
    pub index: usize,
    pub received: bool,
    pub available: bool,
}

fn value(v: &Value) -> String {
    match v {
        Value::String(s) if !s.trim().is_empty() => {
            s.chars().filter(|c| !c.is_control()).take(64).collect()
        }
        Value::Number(n) => n.to_string(),
        _ => "—".into(),
    }
}

fn unit(v: &Value, suffix: &str) -> String {
    let s = value(v);
    if s == "—" || s.ends_with(suffix.trim()) {
        s
    } else {
        s + suffix
    }
}
fn parse(s: Option<&str>) -> Value {
    s.and_then(object).unwrap_or_default()
}
fn inner(v: &Value) -> &Value {
    if v["Code"] == 0 {
        &v["Data"]
    } else {
        &v["data"]
    }
}
pub fn selected(page: &str) -> &'static str {
    PAGES
        .iter()
        .copied()
        .find(|p| *p == page)
        .unwrap_or("monitor")
}
impl Dashboard {
    pub fn select(&mut self, request: Request) -> bool {
        if self.request == request {
            return false;
        }
        *self = Self {
            request,
            ..Self::default()
        };
        true
    }
    pub fn step(&mut self, forward: bool) {
        if self.rows.is_empty() {
            return;
        }
        if forward {
            self.index = (self.index + 1) % self.rows.len();
        } else {
            self.index = (self.index + self.rows.len() - 1) % self.rows.len();
        }
    }
    pub fn update(&mut self, data: &Data) {
        if self.request != data.request || self.request.page.is_empty() {
            return;
        }
        self.received = true;
        let selected = self.rows.get(self.index).map(|x| x.0.clone());
        self.rows.clear();
        let mut push = |label: &str, text: String| self.rows.push((label.to_string(), text));
        let info = parse(data.info.as_deref());
        let radio = parse(data.band.as_deref());
        let current = inner(&radio);
        let first = parse(data.extra[0].as_deref());
        let second = parse(data.extra[1].as_deref());
        self.available = match self.request.page {
            "monitor" => {
                push(
                    "网络类型",
                    value(if current["network_type"].is_null() {
                        &info["network_type"]
                    } else {
                        &current["network_type"]
                    }),
                );
                push(
                    "当前频段",
                    value(if current["band"].is_null() {
                        &info["network_band"]
                    } else {
                        &current["band"]
                    }),
                );
                let temp = value(&info["thermal_temp"]);
                push(
                    "温度",
                    if temp == "-1" {
                        "—".into()
                    } else if temp.parse::<f64>().is_ok() {
                        temp + " °C"
                    } else {
                        temp
                    },
                );
                push("运营商", value(&info["carrier"]));
                push("主机名", value(&info["hostname"]));
                push(
                    "运行时间",
                    info["uptime"]
                        .as_u64()
                        .map(|v| format!("{} 小时 {} 分", v / 3600, v / 60 % 60))
                        .unwrap_or_else(|| "—".into()),
                );
                push("CPU 占用", unit(&info["cpu_usage"], "%"));
                push("可用内存", unit(&info["free_ram"], " MB"));
                push("电池电量", unit(&info["battery_capacity"], "%"));
                push("供电方式", value(&info["power_status"]));
                info.is_object() || current.is_object()
            }
            "advanced" => {
                for (label, key) in [("频段", "band"), ("频点", "arfcn"), ("小区 PCI", "pci")]
                {
                    push(label, value(&current[key]));
                }
                push("信号 RSRP", unit(&current["rsrp"], " dBm"));
                push("质量 RSRQ", unit(&current["rsrq"], " dB"));
                push("信噪比 SINR", unit(&current["sinr"], " dB"));
                for (name, key) in [("4G FDD", "4G_FDD"), ("4G TDD", "4G_TDD"), ("5G", "5G")] {
                    let text = first[key].as_array().map(|list| {
                        let locked = list
                            .iter()
                            .filter(|b| b["locked"] == true)
                            .map(|b| value(&b["label"]))
                            .take(8)
                            .collect::<Vec<_>>();
                        if locked.is_empty() {
                            format!("{} 个可用", list.len())
                        } else {
                            format!("已锁 {}", locked.join(" "))
                        }
                    });
                    push(name, text.unwrap_or_else(|| "—".into()));
                }
                push(
                    "可见邻区",
                    inner(&second)
                        .as_array()
                        .map(|list| {
                            list.iter()
                                .filter(|v| v["isServing"] == false)
                                .count()
                                .to_string()
                        })
                        .unwrap_or_else(|| "—".into()),
                );
                current.is_object() || first.is_object() || inner(&second).is_array()
            }
            "traffic" => {
                for (label, key) in [
                    ("本期合计", "total"),
                    ("累计合计", "cum_total"),
                    ("本期下载", "rx"),
                    ("本期上传", "tx"),
                    ("累计下载", "cum_rx"),
                    ("累计上传", "cum_tx"),
                ] {
                    push(label, value(&first[key]));
                }
                push(
                    "流量上限",
                    match second["switch"].as_u64() {
                        Some(0) => "未启用".into(),
                        Some(1) => second["much"]
                            .as_f64()
                            .map(|b| format!("{:.2} GB", b / 1073741824.))
                            .unwrap_or_else(|| "—".into()),
                        _ => "—".into(),
                    },
                );
                push(
                    "月度重置",
                    match second["reset_enabled"].as_u64() {
                        Some(0) => "未启用".into(),
                        Some(1) => format!("每月 {} 日", value(&second["reset_day"])),
                        _ => "—".into(),
                    },
                );
                first.is_object() || second.is_object()
            }
            "sms" => {
                let messages = parse(data.inbox.as_deref());
                if let Some(items) = messages.as_array() {
                    let mut items = items
                        .iter()
                        .filter_map(|x| {
                            Some((
                                timestamp(&x["timestamp"])?,
                                x["id"].as_i64().unwrap_or_default(),
                                x,
                            ))
                        })
                        .collect::<Vec<_>>();
                    items.sort_by_key(|(time, id, _)| std::cmp::Reverse((*time, *id)));
                    for (time, _, v) in items.into_iter().take(500) {
                        let Some(t) = Local.timestamp_millis_opt(time).single() else {
                            continue;
                        };
                        let sender = value(&v["sender"]);
                        let body = v["content"]
                            .as_str()
                            .unwrap_or("")
                            .chars()
                            .filter(|&c| c != '\0')
                            .take(8192)
                            .collect();
                        push(
                            &format!("{sender}      {}", t.format("%m/%d %H:%M:%S")),
                            body,
                        );
                    }
                }
                messages.is_array()
            }
            _ => false,
        };
        self.index = selected
            .filter(|_| self.index != 0)
            .and_then(|name| self.rows.iter().position(|(title, _)| title == &name))
            .unwrap_or(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_panels_and_isolation() {
        let mut dashboard = Dashboard::default();
        for page in PAGES {
            let request = Request { page, card: false };
            let data = crate::web::sample(request);
            assert_eq!(data.inbox.is_some(), page == "sms");
            assert!(dashboard.select(request));
            assert!(dashboard.rows.is_empty());
            dashboard.update(&data);
            assert!(dashboard.available);
            assert!(!dashboard.rows.is_empty());
            if page == "sms" {
                assert_eq!(dashboard.rows.len(), 6);
                dashboard.step(false);
                assert_eq!(dashboard.index, 5);
                dashboard.step(true);
                assert_eq!(dashboard.index, 0);
            }
            if page == "traffic" {
                assert_eq!(dashboard.rows[0].1, "12 GB");
            }
            if page == "advanced" {
                assert_eq!(dashboard.rows[1].1, "633984");
            }
            dashboard.select(Request {
                card: true,
                page: "",
            });
            dashboard.update(&data);
            assert!(dashboard.rows.is_empty());
        }
    }
    #[test]
    fn least_data_for_each_page() {
        let indices = |page, card| {
            Request { page, card }
                .paths()
                .map(|(i, _, _)| i)
                .collect::<Vec<_>>()
        };
        assert_eq!(indices("", true), [0, 1, 2]);
        assert_eq!(indices("monitor", false), [0, 1]);
        assert_eq!(indices("advanced", true), [0, 1, 2, 5, 6]);
        assert_eq!(indices("traffic", false), [3, 4]);
        assert_eq!(indices("sms", false), [2]);
        assert!(indices("", false).is_empty());
    }
}

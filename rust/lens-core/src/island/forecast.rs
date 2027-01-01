//! Reset feed timestamps are UTC seconds. The display always uses the
//! Beijing calendar day, independent of the OS locale and daylight savings.
mod feed;
use crate::productivity::Date;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Token {
    data: *const u8,
    len: usize,
}
impl Token {
    fn text(&self) -> &str {
        if self.len == 0 || self.data.is_null() {
            return "";
        }
        // Validated feed fields borrowed from Snapshot through one paint.
        let bytes = unsafe { std::slice::from_raw_parts(self.data, self.len) };
        std::str::from_utf8(bytes).unwrap_or_default()
    }
}

#[repr(C)]
#[derive(Default)]
pub(super) struct Product {
    day: Token,
    status: Token,
    clock: Token,
    precision: Token,
    start: i64,
    end: i64,
    estimate_from: i64,
    estimate_to: i64,
    pub(super) fetched: i64,
    pub(super) count: i32,
    inferred: bool,
    announced: bool,
    pending: bool,
    last_credit: bool,
    pub(super) credit: bool,
    pub(super) failed: bool,
    pub(super) degraded: bool,
}
#[derive(PartialEq, Eq, Debug, Default, Clone, Copy)]
pub(super) enum Phase {
    #[default]
    Missing,
    Untimed,
    Planned,
    Window,
    Pending,
}
#[derive(Default)]
pub(super) struct Forecast {
    pub(super) headline: String,
    pub(super) state: String,
    pub(super) estimate: String,
    pub(super) phase: Phase,
}
fn tr(en: bool, zh: &str, english: &str) -> String {
    if en { english } else { zh }.to_owned()
}
pub(super) fn date(epoch: i64) -> String {
    if !(1..=7_309_756_799).contains(&epoch) {
        return String::new();
    }
    let local = epoch + 8 * 3600;
    let Some(d) = Date::from_epoch((local / 86400) as i32) else {
        return String::new();
    };
    format!(
        "{:04}/{:02}/{:02} {:02}:{:02}",
        d.year,
        d.month,
        d.day,
        local / 3600 % 24,
        local / 60 % 60
    )
}
fn span(start: &str, end: &str) -> String {
    if start.is_empty() || end.is_empty() || start > end {
        return String::new();
    }
    if start == end {
        return start.to_owned();
    }
    let cut = if start[..10] == end[..10] {
        11
    } else if start[..4] == end[..4] {
        5
    } else {
        0
    };
    format!("{start} – {}", &end[cut..])
}
fn remaining(seconds: i64, en: bool) -> String {
    if seconds < 60 {
        return tr(en, "不足 1 分钟", "<1m");
    }
    let m = (seconds as u64).div_ceil(60);
    let (day, hour, min) = if en {
        ("d", "h", "m")
    } else {
        ("天", "小时", "分")
    };
    match m {
        0..60 => format!("{m}{}", if en { "m" } else { "分钟" }),
        60..1440 if m.is_multiple_of(60) => format!("{}{hour}", m / 60),
        60..1440 => format!("{}{hour} {}{min}", m / 60, m % 60),
        _ if m % 1440 < 60 => format!("{}{day}", m / 1440),
        _ => format!("{}{day} {}{hour}", m / 1440, m / 60 % 24),
    }
}
fn bound(en: bool, text: &str, deadline: bool) -> String {
    match (en, deadline) {
        (true, true) => format!("By {text}"),
        (true, false) => format!("From {text}"),
        (false, true) => format!("{text} 前"),
        (false, false) => format!("{text} 起"),
    }
}
impl Product {
    pub(super) fn last(&self, en: bool, narrow: bool) -> String {
        let day = self.day.text();
        let status = self.status.text();
        if status == "none" || day.len() != 10 || !day.is_ascii() {
            return tr(en, "暂无历史记录", "No reports yet");
        }
        let tag = match status {
            _ if self.last_credit => tr(en, "发卡", "Credits"),
            "observed" => tr(en, "实测", "Observed"),
            "started" => tr(en, "开始重置", "Started"),
            "mostly" => tr(en, "大部分完成", "Mostly done"),
            "received" => tr(en, "部分到账", "Reported"),
            "completed" => tr(en, "完成", "Confirmed"),
            _ => tr(en, "动态", "Latest"),
        };
        let prefix = if en || narrow { "" } else { "上次" };
        let mut text = format!("{prefix}{tag}  {}/{}", &day[5..7], &day[8..10]);
        if !self.clock.text().is_empty() {
            text.push(' ');
            text.push_str(self.clock.text());
        }
        text
    }
    fn estimate(&self, now: i64, en: bool) -> String {
        let (from, to) = (self.estimate_from, self.estimate_to);
        if from > 0 && to >= now && from <= to {
            return span(&date(from), &date(to));
        }
        if (from == 0 && to >= now) || (to == 0 && from >= now) {
            let time = date(from.max(to));
            if !time.is_empty() {
                return bound(en, &time, from == 0);
            }
        }
        String::new()
    }
    pub(super) fn forecast(&self, now: i64, en: bool) -> Forecast {
        use Phase::*;
        if self.fetched <= 0 {
            return Forecast {
                headline: if self.failed {
                    tr(en, "预告获取失败", "Forecast unavailable")
                } else {
                    tr(en, "正在获取预告…", "Loading forecast…")
                },
                state: if self.failed {
                    tr(en, "更新失败", "Offline")
                } else {
                    String::new()
                },
                ..Default::default()
            };
        }
        let mut estimate = self.estimate(now, en);
        let (begin, end) = (self.start, self.end);
        let (a, b) = (date(begin), date(end));
        // Estimates cannot start a countdown or imply a confirmed reset.
        if self.inferred
            || (a.is_empty() && b.is_empty())
            || (begin != 0 && end != 0 && begin > end)
        {
            let (phase, headline, state) = if !estimate.is_empty() {
                (
                    Untimed,
                    tr(en, "具体时间未公布", "No announced time"),
                    tr(en, "仅有推算", "Estimate only"),
                )
            } else if !self.announced || self.inferred {
                (
                    Missing,
                    tr(en, "暂无重置预告", "No reset announced"),
                    tr(en, "尚未公布", "Not scheduled"),
                )
            } else {
                (
                    Untimed,
                    tr(en, "具体时间待公布", "Time not yet announced"),
                    tr(en, "已有预告", "Announced"),
                )
            };
            return Forecast {
                phase,
                headline,
                state,
                estimate,
            };
        }
        let precision = self.precision.text();
        let deadline = precision == "deadline" || begin == 0;
        let single = !a.is_empty() && (b.is_empty() || a[..10] == b[..10]);
        let date_only = precision == "date"
            && !a.is_empty()
            && (single || (a.ends_with("00:00") && b.ends_with("23:59")));
        let until = if end == 0 { begin } else { end };
        let first = if deadline { until } else { begin };
        let range = !deadline && end > begin;
        let mut headline = if deadline {
            bound(en, &date(until), true)
        } else if date_only && single {
            a[..10].to_owned()
        } else if date_only {
            format!("{} – {}", &a[..10], &b[..10])
        } else if range {
            span(&a, &b)
        } else {
            a
        };
        if precision == "approximate" {
            headline = tr(en, "约 ", "Around ") + &headline;
        } else if !deadline && !range && !date_only && precision != "exact" {
            headline = bound(en, &headline, false);
        }
        let (phase, state) = if self.pending || now >= until {
            estimate.clear();
            (
                Pending,
                tr(
                    en,
                    if range {
                        "窗口结束 · 待确认"
                    } else {
                        "已到时间 · 待确认"
                    },
                    "Awaiting confirmation",
                ),
            )
        } else if date_only {
            (Untimed, tr(en, "仅公布日期", "Date only"))
        } else if range && now >= first {
            (Window, tr(en, "预告窗口内", "Within window"))
        } else {
            let prefix = if deadline {
                tr(en, "距截止 ", "Due in ")
            } else if range {
                tr(en, "距窗口开启 ", "Opens in ")
            } else {
                tr(en, "距预告时间 ", "In ")
            };
            (Planned, prefix + &remaining(first.saturating_sub(now), en))
        };
        Forecast {
            phase,
            state,
            headline,
            estimate,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn token(s: &'static str) -> Token {
        Token {
            data: s.as_ptr(),
            len: s.len(),
        }
    }
    #[test]
    fn utc_eight_midnight_leap_and_year_changes() {
        assert_eq!(date(0), "");
        assert_eq!(date(1), "1970/01/01 08:00");
        assert_eq!(date(1_709_136_000), "2024/02/29 00:00");
        assert_eq!(
            span(&date(1_704_038_399), &date(1_704_038_400)),
            "2023/12/31 23:59 – 2024/01/01 00:00"
        );
        assert_eq!(span(&date(1), &date(3601)), "1970/01/01 08:00 – 09:00");
        assert_eq!(date(i64::MAX), "");
        assert_eq!(remaining(61, true), "2m");
        assert_eq!(remaining(3660, false), "1小时 1分");
        assert_eq!(remaining(90000, true), "1d 1h");
    }
    #[test]
    fn radar_schedule_labels_and_countdowns_match_the_frame_fixture() {
        const START: i64 = 1_798_704_000;
        const END: i64 = 1_798_790_400;
        const CHECKED: i64 = 1_798_713_720;
        assert_eq!(
            span(&date(START), &date(END)),
            "2026/12/31 16:00 – 2027/01/01 16:00"
        );
        assert_eq!(
            span(&date(1_798_736_400), &date(1_798_788_600)),
            "2027/01/01 01:00 – 15:30"
        );
        assert!(span(&date(END), &date(START)).is_empty());
        assert!(date(-1).is_empty());
        let mut item = Product {
            fetched: CHECKED,
            start: START,
            end: END,
            precision: token("date"),
            estimate_from: 1_798_736_400,
            estimate_to: 1_798_788_600,
            ..Default::default()
        };
        assert_eq!(
            item.forecast(START - 59, false).state,
            "距窗口开启 不足 1 分钟"
        );
        assert_eq!(item.forecast(START - 5400, true).state, "Opens in 1h 30m");
        assert_eq!(item.forecast(START, false).phase, Phase::Window);
        let expired = item.forecast(END, false);
        assert_eq!(expired.phase, Phase::Pending);
        assert!(expired.estimate.is_empty());
        let mut other = Product {
            day: token("2026-12-29"),
            status: token("received"),
            clock: token("05:11"),
            last_credit: true,
            fetched: CHECKED,
            ..Default::default()
        };
        assert_eq!(other.forecast(CHECKED, false).phase, Phase::Missing);
        assert!(other.last(false, false).contains("05:11"));
        item.inferred = true;
        let estimated = item.forecast(CHECKED, false);
        assert_eq!(estimated.phase, Phase::Untimed);
        assert!(!estimated.headline.contains("16:00"));
        assert!(!estimated.estimate.is_empty());
        other.start = END;
        other.end = END;
        other.credit = true;
        other.precision = token("deadline");
        assert_eq!(
            other.forecast(CHECKED, true).headline,
            "By 2027/01/01 16:00"
        );
        other.start = 1_798_732_800;
        other.end = other.start + 86399;
        other.precision = token("date");
        assert_eq!(other.forecast(CHECKED, false).headline, "2027/01/01");
    }
    #[test]
    fn estimated_windows_never_start_countdowns_or_confirm_resets() {
        let mut p = Product {
            start: 3600,
            end: 7200,
            fetched: 100,
            inferred: true,
            estimate_from: 2000,
            estimate_to: 8000,
            ..Default::default()
        };
        let v = p.forecast(500, true);
        assert_eq!(
            (v.phase, v.state.as_str()),
            (Phase::Untimed, "Estimate only")
        );
        p.inferred = false;
        assert_eq!(p.forecast(500, false).phase, Phase::Planned);
        assert_eq!(p.forecast(3600, false).phase, Phase::Window);
        let expired = p.forecast(7200, true);
        assert_eq!(expired.phase, Phase::Pending);
        assert!(expired.estimate.is_empty());
        p.precision = token("date");
        assert_eq!(p.forecast(500, true).headline, "1970/01/01");
        p.precision = token("deadline");
        assert_eq!(p.forecast(500, true).headline, "By 1970/01/01 10:00");
        p.day = token("2024-01-01");
        p.status = token("observed");
        p.clock = token("09:15");
        assert_eq!(p.last(false, false), "上次实测  01/01 09:15");
    }
}

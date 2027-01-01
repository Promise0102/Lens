//! Strict ISO timestamps. All day arithmetic and labels use Beijing time,
//! independent of the machine's current timezone, locale and DST.
use super::{Value, text};
use crate::productivity::Date;

pub(super) const DAY: i64 = 86400;
const EAST: i64 = 8 * 3600;
pub(super) fn midnight(day: Date) -> i64 {
    i64::from(day.epoch_days()) * DAY - EAST
}
pub(super) fn iso(day: Date) -> String {
    format!("{:04}-{:02}-{:02}", day.year, day.month, day.day)
}
fn digits(s: &[u8]) -> Option<i32> {
    s.iter().try_fold(0, |n, b| {
        if b.is_ascii_digit() {
            Some(n * 10 + i32::from(*b - b'0'))
        } else {
            None
        }
    })
}
pub(super) fn day(bytes: &str) -> Option<Date> {
    let b = bytes.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let d = Date::new(digits(&b[..4])?, digits(&b[5..7])?, digits(&b[8..])?);
    ((1970..=2200).contains(&d.year) && d.valid()).then_some(d)
}
#[derive(Clone, Copy, Debug)]
pub(super) struct Stamp {
    pub(super) tick: i64,
    pub(super) date: Date,
}
impl Stamp {
    pub(super) fn clock(self) -> String {
        let m = (self.tick + EAST).rem_euclid(DAY) / 60;
        format!("{:02}:{:02}", m / 60, m % 60)
    }
    fn md(self) -> String {
        format!("{:02}/{:02}", self.date.month, self.date.day)
    }
    fn short(self) -> String {
        format!("{} {}", self.md(), self.clock())
    }
}
pub(super) fn instant(s: &str) -> Option<Stamp> {
    let b = s.as_bytes();
    if !(20..=35).contains(&b.len()) || b[10] != b'T' || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let date = day(s.get(..10)?)?;
    let (h, m, sec) = (
        digits(&b[11..13])?,
        digits(&b[14..16])?,
        digits(&b[17..19])?,
    );
    if h > 23 || m > 59 || sec > 59 {
        return None;
    }
    let mut zone = &b[19..];
    if let Some(rest) = zone.strip_prefix(b".") {
        let n = rest.iter().take_while(|b| b.is_ascii_digit()).count();
        if !(1..=9).contains(&n) {
            return None;
        }
        zone = &rest[n..]
    }
    let offset = match zone {
        b"Z" => 0,
        [sign @ (b'+' | b'-'), _, _, b':', _, _] => {
            let (oh, om) = (digits(&zone[1..3])?, digits(&zone[4..])?);
            if oh > 14 || om > 59 || oh == 14 && om != 0 {
                return None;
            }
            (oh * 60 + om) * if *sign == b'-' { -1 } else { 1 }
        }
        _ => return None,
    };
    let tick = midnight(date) + EAST + i64::from((h * 60 + m - offset) * 60 + sec);
    Some(Stamp {
        tick,
        date: Date::from_epoch((tick + EAST).div_euclid(DAY) as i32)?,
    })
}
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Window {
    from: Option<Stamp>,
    through: Option<Stamp>,
    whole_day: bool,
}
impl Window {
    pub(super) fn start(self) -> Option<i64> {
        self.from.or(self.through).map(|s| s.tick)
    }
    pub(super) fn end(self) -> Option<i64> {
        self.through.or(self.from).map(|s| s.tick)
    }
    pub(super) fn ticks(self) -> (i64, i64) {
        (
            self.from.map_or(0, |s| s.tick),
            self.through.map_or(0, |s| s.tick),
        )
    }
    pub(super) fn read(obj: &Value, precision: &str) -> Option<Self> {
        if obj.is_null() {
            return Some(Self::default());
        }
        if !obj.is_object() {
            return None;
        }
        let whole = precision == "date";
        let endpoint = |key: &str| -> Option<Option<Stamp>> {
            if obj[key].is_null() {
                return Some(None);
            }
            let raw = text(&obj[key]);
            let result = if whole && let Some(date) = day(raw) {
                Stamp {
                    date,
                    tick: midnight(date),
                }
            } else {
                instant(raw)?
            };
            Some(Some(result))
        };
        let mut w = Self {
            from: endpoint("from")?,
            through: endpoint("through")?,
            whole_day: false,
        };
        let Some(mut a) = w.from.or(w.through) else {
            return Some(w);
        };
        let mut b = w.through.unwrap_or(a);
        if a.tick > b.tick {
            return None;
        }
        if whole {
            if w.from.is_none()
                || w.through.is_none()
                || a.date == b.date
                || day(text(&obj["from"])).is_some()
                || day(text(&obj["through"])).is_some()
            {
                a.tick = midnight(a.date);
                b.tick = midnight(b.date) + DAY - 1;
            } else if a.tick == midnight(a.date) && b.tick == a.tick + DAY {
                // A single day encoded as a half-open midnight interval.
                b = a;
                b.tick += DAY - 1;
            } else {
                return Some(w);
            }
            w = Self {
                from: Some(a),
                through: Some(b),
                whole_day: true,
            };
        }
        Some(w)
    }
    pub(super) fn label(self, precision: &str) -> String {
        let Some(a) = self.from.or(self.through) else {
            return "已有预告".into();
        };
        let b = self.through.unwrap_or(a);
        let stamp = match precision {
            _ if self.whole_day && a.date == b.date => a.md(),
            _ if self.whole_day => format!("{}–{}", a.md(), b.md()),
            "deadline" => format!("{} 前", b.short()),
            "approximate" => format!("约 {}", a.short()),
            _ if a.tick != b.tick => format!(
                "{}–{}",
                a.short(),
                if a.date == b.date {
                    b.clock()
                } else {
                    b.short()
                }
            ),
            "exact" => a.short(),
            _ if self.from.is_none() => format!("{} 前", b.short()),
            _ => format!("{} 起", a.short()),
        };
        format!("北京时间 {stamp}")
    }
}

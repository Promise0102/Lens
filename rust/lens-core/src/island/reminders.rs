//! Monotonic activity intervals and civil-day reminders. All timestamps,
//! weather observations and texts are supplied by the current session.
use super::{Text, paint::wide};
use std::{collections::BTreeMap, ffi::c_void};
const MINUTE: u64 = 60000;
const HOUR: u64 = 60 * MINUTE;
pub(super) const MAX_AGE: u64 = 90 * MINUTE;
const GAP: u64 = 2 * MINUTE;

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Hour {
    label: Text,
    temperature: i32,
    code: i32,
}
#[repr(C)]
#[derive(Default)]
pub struct Tick {
    now: u64,
    day: i64,
    idle: u64,
    age: u64,
    revision: u64,
    sleep_time: Text,
    off_time: Text,
    city: Text,
    hours: [Hour; 6],
    count: usize,
    minute: i32,
    second: i32,
    water_interval: i32,
    water_goal: i32,
    stand_interval: i32,
    sleep_lead: i32,
    temperature: i32,
    code: i32,
    drop_degrees: i32,
    locked: bool,
    en: bool,
    water: bool,
    stand: bool,
    sleep: bool,
    off: bool,
    countdown: bool,
    severe: bool,
    rain: bool,
    cooling: bool,
    weather: bool,
}
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Water,
    Stand,
    Sleep,
    Severe,
    Rain,
    Cooling,
    Off,
}
#[repr(C)]
pub struct Output {
    ctx: *mut c_void,
    send: unsafe extern "C" fn(*mut c_void, Kind, Text, Text, bool),
}
const _: () = assert!(size_of::<Tick>() == 288 && size_of::<Output>() == 16);
fn text(s: &[u16]) -> Text {
    Text {
        ptr: s.as_ptr(),
        size: s.len(),
    }
}
fn pair(a: u16, b: u16) -> Option<i64> {
    if !(48..=57).contains(&a) || !(48..=57).contains(&b) {
        return None;
    }
    Some(i64::from((a - 48) * 10 + b - 48))
}
pub(super) fn minutes(input: Text) -> Option<i64> {
    let [a, b, 58, c, d] = *input.view() else {
        return None;
    };
    let hour = pair(a, b)?;
    let minute = pair(c, d)?;
    (hour < 24 && minute < 60).then_some(hour * 60 + minute)
}
fn hour_label(s: &[u16]) -> bool {
    let number = match s {
        [a, b, 58, c, d] if pair(*c, *d).is_some_and(|n| n < 60) => pair(*a, *b),
        [a, 58, c, d] if pair(*c, *d).is_some_and(|n| n < 60) => pair(48, *a),
        [a, b] => pair(*a, *b),
        [a] => pair(48, *a),
        _ => None,
    };
    number.is_some_and(|n| n < 24)
}
fn severe(code: i32) -> bool {
    matches!(code, 65 | 67 | 75 | 82 | 86 | 95 | 96 | 99)
}
fn rain(code: i32) -> bool {
    matches!(code,51|53|55..=57|61|63|65..=67|80..=82|95|96|99)
}
fn valid_temperature(temp: i32) -> bool {
    (-100..=70).contains(&temp)
}
#[derive(Default)]
struct Interval {
    minutes: Option<i32>,
    elapsed: u64,
}
impl Interval {
    fn due(&mut self, enabled: bool, interval: i32, elapsed: Option<u64>) -> bool {
        let new = enabled.then(|| interval.clamp(15, 240));
        if new != self.minutes || elapsed.is_none() {
            self.minutes = new;
            self.elapsed = 0;
            return false;
        }
        let Some(minutes) = new else {
            return false;
        };
        self.elapsed += elapsed.unwrap_or_default();
        if self.elapsed < minutes as u64 * MINUTE {
            return false;
        }
        self.elapsed = 0;
        true
    }
}
#[derive(PartialEq)]
enum AlertKey {
    Condition(i64, i32, Vec<u16>),
    Cooling(i64, i32, i32),
}
#[derive(Default)]
struct Alert {
    last: Option<u64>,
    key: Option<AlertKey>,
}
impl Alert {
    fn due(&mut self, now: u64, key: Option<AlertKey>) -> bool {
        if key.is_none() {
            self.key = None;
            return false;
        }
        if key == self.key
            || self
                .last
                .is_some_and(|last| now.saturating_sub(last) < 3 * HOUR)
        {
            return false;
        }
        self.key = key;
        self.last = Some(now);
        true
    }
}
#[derive(PartialEq)]
struct Forecast {
    revision: u64,
    code: i32,
    temperature: i32,
    alerts: [bool; 3],
    drop: i32,
    hours: Vec<(Vec<u16>, i32, i32)>,
}
#[derive(Default)]
pub struct Scheduler {
    last: Option<u64>,
    day: Option<i64>,
    water_count: i32,
    water: Interval,
    stand: Interval,
    sleep: Option<(i64, i32, i64)>,
    bed_day: Option<i64>,
    off: Option<(i64, bool, i64, bool)>,
    consumed: BTreeMap<i64, i64>,
    city: Vec<u16>,
    snapshot: Option<Forecast>,
    baseline: Option<(i32, u64)>,
    alerts: [Alert; 3],
}
impl Scheduler {
    fn sleep_due(&mut self, t: &Tick, valid: bool, present: bool) -> bool {
        let Some(bedtime) =
            minutes(t.sleep_time).filter(|_| valid && t.sleep && (0..=120).contains(&t.sleep_lead))
        else {
            self.sleep = None;
            return false;
        };
        let minute = t.day * 1440 + i64::from(t.minute);
        let before = bedtime - i64::from(t.sleep_lead);
        let trigger = t.day * 1440 + before.rem_euclid(1440);
        let day = t.day + i64::from(before < 0);
        let crossed = match self.sleep.replace((bedtime, t.sleep_lead, minute)) {
            Some((time, lead, old)) if time == bedtime && lead == t.sleep_lead => {
                old < trigger && minute >= trigger && minute - old <= 2
            }
            _ => minute == trigger,
        };
        if present && crossed && self.bed_day != Some(day) {
            self.bed_day = Some(day);
            true
        } else {
            false
        }
    }
    fn off_due(&mut self, t: &Tick, valid: bool, present: bool, gap: bool) -> bool {
        let Some(slot) = minutes(t.off_time).filter(|_| valid && t.off) else {
            self.off = None;
            return false;
        };
        let second = t.day * 86400 + i64::from(t.minute * 60 + t.second);
        let prior = self
            .off
            .replace((slot, t.countdown, second, present))
            .filter(|(time, style, _, _)| *time == slot && *style == t.countdown);
        let mut due = false;
        for day in [t.day - 1, t.day, t.day + 1] {
            let trigger = day * 86400 + slot * 60 - if t.countdown { 5 } else { 0 };
            let crossed = if let Some((_, _, old, _)) = prior {
                old < trigger && second >= trigger
            } else {
                second >= trigger && second - trigger < if t.countdown { 1 } else { 60 }
            };
            if !crossed || self.consumed.get(&slot).is_some_and(|&last| day <= last) {
                continue;
            }
            // Consume even a protected slot. Rollback or a style change must
            // not replay a reminder suppressed during a lock or long idle.
            self.consumed.insert(slot, day);
            let recent = prior.is_none_or(|(_, _, old, was_present)| {
                was_present && second - old <= (GAP / 1000) as i64
            });
            if present && recent && !gap && (!t.countdown || second - trigger <= 1) {
                due = true;
            }
        }
        due
    }
    fn weather(&mut self, t: &Tick, present: bool, gap: bool, mut emit: impl FnMut(Kind, bool)) {
        let fresh = (t.severe || t.rain || t.cooling)
            && present
            && t.weather
            && t.revision != 0
            && t.age <= MAX_AGE
            && valid_temperature(t.temperature)
            && t.city.size <= 240
            && t.city.view().iter().any(|c| !matches!(c, 9 | 10 | 13 | 32));
        if !fresh {
            self.snapshot = None;
            self.baseline = None;
            return;
        }
        if self.city != t.city.view() {
            self.city = t.city.view().to_vec();
            self.snapshot = None;
            self.baseline = None;
            self.alerts = Default::default();
        }
        let forecast = Forecast {
            revision: t.revision,
            code: t.code,
            temperature: t.temperature,
            alerts: [t.severe, t.rain, t.cooling],
            drop: t.drop_degrees,
            hours: t
                .hours
                .iter()
                .take(t.count)
                .map(|h| {
                    (
                        if h.label.size <= 5 {
                            h.label.view().to_vec()
                        } else {
                            vec![]
                        },
                        h.code,
                        h.temperature,
                    )
                })
                .collect(),
        };
        if self.snapshot.as_ref() == Some(&forecast) {
            return;
        }
        let mut storm = severe(t.code).then(|| AlertKey::Condition(t.day, t.code, vec![]));
        let mut showers = None;
        let mut low = None;
        // Forecast hours already use the selected city's timezone.
        for (label, code, temperature) in forecast
            .hours
            .iter()
            .skip((t.age / HOUR) as usize + 1)
            .take(3)
        {
            if !hour_label(label) {
                continue;
            }
            if storm.is_none() && severe(*code) {
                storm = Some(AlertKey::Condition(t.day, *code, label.clone()));
            }
            if showers.is_none() && rain(*code) {
                showers = Some(AlertKey::Condition(t.day, *code, label.clone()));
            }
            if valid_temperature(*temperature) {
                low = Some(low.map_or(*temperature, |v: i32| v.min(*temperature)));
            }
        }
        if self.alerts[0].due(t.now, storm.filter(|_| t.severe)) {
            emit(Kind::Severe, false);
        }
        if self.alerts[1].due(t.now, showers.filter(|_| t.rain)) {
            emit(Kind::Rain, false);
        }
        let threshold = t.drop_degrees.clamp(1, 15);
        let observed = self.baseline.is_some_and(|(temp, at)| {
            !gap && t.now >= at && t.now - at <= MAX_AGE && temp - t.temperature >= threshold
        });
        let predicted = low.filter(|l| t.temperature - *l >= threshold);
        let drop = (t.cooling && (observed || predicted.is_some())).then_some(AlertKey::Cooling(
            t.day,
            threshold,
            predicted.unwrap_or(t.temperature),
        ));
        if self.alerts[2].due(t.now, drop) {
            emit(Kind::Cooling, predicted.is_some());
        }
        self.baseline = Some((t.temperature, t.now));
        self.snapshot = Some(forecast);
    }
    fn tick(&mut self, t: &Tick, mut emit: impl FnMut(Kind, bool)) {
        let previous = self.last.replace(t.now);
        let gap = previous.is_some_and(|last| t.now < last || t.now - last > GAP);
        let present = !t.locked && t.idle < 5 * MINUTE;
        let elapsed = previous
            .filter(|_| present && !gap)
            .map(|last| t.now - last);
        if self.day.replace(t.day) != Some(t.day) {
            self.water_count = 0;
        }
        if self.water.due(t.water, t.water_interval, elapsed)
            && self.water_count < t.water_goal.clamp(1, 20)
        {
            self.water_count += 1;
            emit(Kind::Water, false);
        }
        if self.stand.due(t.stand, t.stand_interval, elapsed) {
            emit(Kind::Stand, false);
        }
        let valid = (0..1440).contains(&t.minute)
            && (0..60).contains(&t.second)
            && (-4000000..=4000000).contains(&t.day);
        if self.sleep_due(t, valid, present && !gap) {
            emit(Kind::Sleep, false);
        }
        if self.off_due(t, valid, present, gap) {
            emit(Kind::Off, false);
        }
        self.weather(t, present, gap, emit);
    }
}
fn localized(t: &Tick, kind: Kind, forecast: bool) -> (String, String) {
    let tr = |zh: &'static str, en: &'static str| if t.en { en } else { zh };
    let city = || String::from_utf16_lossy(t.city.view());
    let (title, body) = match kind {
        Kind::Water => (
            tr("该喝点水了", "Time for some water"),
            tr(
                "忙碌时，也记得补充水分。",
                "Take a moment to stay hydrated.",
            )
            .to_owned(),
        ),
        Kind::Stand => (
            tr("起来活动一下吧", "Time to take a break"),
            tr("起身走走，舒展一下。", "Stand up and stretch for a moment.").to_owned(),
        ),
        Kind::Sleep => {
            let bed = String::from_utf16_lossy(t.sleep_time.view());
            (
                tr("准备休息吧", "Time to wind down"),
                if t.en {
                    format!("Your bedtime is {bed}. Give yourself time to relax.")
                } else {
                    format!("设定的就寝时间是 {bed}，慢慢结束今天吧。")
                },
            )
        }
        Kind::Off if t.countdown => (
            tr("下班倒计时", "Workday countdown"),
            tr("下班啦，今天辛苦了！", "Time to sign off!").to_owned(),
        ),
        Kind::Off => (
            tr("该下班啦", "Time to finish work"),
            tr(
                "收尾一下今天的工作，准备下班吧。",
                "Wrap up for today and enjoy your evening.",
            )
            .to_owned(),
        ),
        Kind::Severe => (
            tr("强天气提醒", "Strong weather conditions"),
            city()
                + tr(
                    "近期天气数据中有较强降水、降雪或雷雨，出门前请留意天气。",
                    ": heavy rain, snow or thunderstorms are in the weather data. Check conditions before going out.",
                ),
        ),
        Kind::Rain => (
            tr("出门记得带伞", "Rain may be on the way"),
            city()
                + tr(
                    "未来几小时的逐时预报中有降雨，出门记得带伞。",
                    ": the hourly forecast shows rain in the next few hours.",
                ),
        ),
        Kind::Cooling => {
            let prefix = if forecast {
                tr(
                    "未来几小时可能降温至少 ",
                    ": the next few hours may be at least ",
                )
            } else {
                tr(
                    "最新气温较上次下降至少 ",
                    ": the latest reading is at least ",
                )
            };
            (
                tr("降温了，记得添衣", "The temperature is dropping"),
                format!(
                    "{}{prefix}{}{}",
                    city(),
                    t.drop_degrees.clamp(1, 15),
                    tr(
                        "°C，记得适当添衣。",
                        "°C cooler. Keep an extra layer handy."
                    )
                ),
            )
        }
    };
    (title.to_owned(), body)
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_island_reminder_new() -> *mut Scheduler {
    Box::into_raw(Box::default())
}
/// # Safety
/// The UI thread returns each owned scheduler exactly once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_island_reminder_drop(s: *mut Scheduler) {
    if !s.is_null() {
        drop(unsafe { Box::from_raw(s) });
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_reminder_tick(s: &mut Scheduler, t: &Tick, out: Output) {
    s.tick(t, |kind, forecast| {
        let (title, body) = localized(t, kind, forecast);
        let title = wide(&title);
        let body = wide(&body);
        unsafe {
            (out.send)(
                out.ctx,
                kind,
                text(&title),
                text(&body),
                kind == Kind::Off && t.countdown,
            )
        }
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn countdown_uses_target_day_and_cannot_be_replayed() {
        let midnight = wide("00:00");
        let mut tick = Tick {
            off: true,
            countdown: true,
            off_time: text(&midnight),
            day: 5,
            minute: 1439,
            second: 54,
            ..Tick::default()
        };
        let mut s = Scheduler::default();
        let mut seen = Vec::new();
        for second in [54, 55, 56, 54, 55] {
            tick.now += 1000;
            tick.second = second;
            s.tick(&tick, |k, _| seen.push(k));
        }
        assert_eq!(seen, [Kind::Off]);
    }
    #[test]
    fn stale_weather_and_locked_ticks_do_not_set_a_cooling_baseline() {
        let city = wide("Test");
        let mut t = Tick {
            weather: true,
            city: text(&city),
            temperature: 26,
            revision: 1,
            cooling: true,
            drop_degrees: 5,
            ..Tick::default()
        };
        let mut s = Scheduler::default();
        for (i, (temperature, locked, age)) in [
            (26, false, 0),
            (20, true, 0),
            (18, false, 0),
            (10, false, MAX_AGE + 1),
            (9, false, 0),
        ]
        .into_iter()
        .enumerate()
        {
            t.now = i as u64 * 1000;
            t.temperature = temperature;
            t.locked = locked;
            t.age = age;
            t.revision += 1;
            s.tick(&t, |_, _| panic!("invalid baseline"));
        }
    }
}

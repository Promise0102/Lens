use super::date::{Date, lens_month_length};
#[repr(C)]
#[derive(Default)]
pub(crate) struct Metrics {
    pub(crate) target: Date,
    pub(crate) set: bool,
    pub(crate) days: i32,
    progress: f64,
    pub(crate) count_up: bool,
    milestone: i32,
    to_milestone: i32,
}
const FIRST: i32 = -25567; // 1900-01-01
const TOTAL: i32 = 73414; // through 2100-12-31
#[unsafe(no_mangle)]
extern "C" fn lens_lunar_index(day: Date) -> i32 {
    if day.valid() && (1900..=2100).contains(&day.year) {
        day.epoch_days() - FIRST
    } else {
        -1
    }
}
pub(crate) type LunarMatch = extern "C" fn(i32, *const u8, usize) -> bool;
fn fixed(today: Date, month: i32, day: i32) -> Option<Date> {
    [today.year, today.year + 1]
        .into_iter()
        .map(|year| Date::new(year, month, day.min(lens_month_length(year, month))))
        .find(|d| d.valid() && *d >= today)
}
#[unsafe(no_mangle)]
pub(crate) extern "C" fn lens_countdown(
    preset: i32,
    days: i32,
    yearly: bool,
    count_up: bool,
    today: Date,
    matches: LunarMatch,
    out: &mut Metrics,
) -> bool {
    let custom = !matches!(preset, 1..=7);
    let target = if custom && days > 0 && (!yearly || count_up) {
        Date::from_epoch(days)
    } else if !today.valid() {
        None
    } else {
        let lunar = |label: &str| {
            let start = today.epoch_days() - FIRST;
            (start.max(0)..(start + 400).min(TOTAL))
                .find(|&i| matches(i, label.as_ptr(), label.len()))
                .and_then(|i| Date::from_epoch(FIRST + i))
        };
        match preset {
            1 => fixed(today, 1, 1),
            2 => lunar("正月初一"),
            3 => fixed(today, 5, 1),
            4 => lunar("五月初五"),
            5 => lunar("八月十五"),
            6 => fixed(today, 10, 1),
            7 => fixed(today, 12, 25),
            _ if days > 0 => Date::from_epoch(days).and_then(|d| fixed(today, d.month, d.day)),
            _ => None,
        }
    };
    let Some(target) = target else {
        return false;
    };
    out.target = target;
    if !today.valid() {
        return true;
    }
    out.set = true;
    out.days = target.ordinal() - today.ordinal();
    if preset == 0 && count_up && out.days <= 0 {
        let elapsed = -out.days;
        out.count_up = true;
        out.milestone = (elapsed / 100 + 1) * 100;
        out.to_milestone = out.milestone - elapsed;
        out.progress = f64::from(elapsed % 100) / 100.;
    } else {
        let span = if preset != 0 || yearly { 365. } else { 100. };
        out.progress = (1. - f64::from(out.days) / span).clamp(0., 1.);
    }
    true
}

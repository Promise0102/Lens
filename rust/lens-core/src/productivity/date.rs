//! Proleptic Gregorian dates. The UI uses 1..=9999 and pads edge grids
//! with the preceding December or following January.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Date {
    pub year: i32,
    pub month: i32,
    pub day: i32,
}
const fn before_year(year: i32) -> i32 {
    let y = year - 1;
    y * 365 + y / 4 - y / 100 + y / 400
}
const EPOCH: i32 = before_year(1970);
const END: i32 = before_year(10000);
impl Default for Date {
    fn default() -> Self {
        Self::new(1, 1, 1)
    }
}
impl Date {
    pub const fn new(year: i32, month: i32, day: i32) -> Self {
        Self { year, month, day }
    }
    pub fn valid(self) -> bool {
        (1..=lens_month_length(self.year, self.month)).contains(&self.day)
    }
    pub(super) fn ordinal(self) -> i32 {
        const START: [i32; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
        before_year(self.year) + START[(self.month - 1) as usize] + self.day - 1
            + i32::from(self.month > 2 && leap(self.year))
    }
    pub fn epoch_days(self) -> i32 {
        if self.valid() {
            self.ordinal() - EPOCH
        } else {
            0
        }
    }
    pub fn from_epoch(days: i32) -> Option<Self> {
        let n = days.checked_add(EPOCH)?;
        (0..END).contains(&n).then(|| Self::from_ordinal(n))
    }
    pub fn weekday(self) -> i32 {
        if self.valid() {
            (self.ordinal() + 1) % 7
        } else {
            -1
        }
    }
    #[allow(clippy::should_implement_trait)]
    pub fn add(self, days: i32) -> Option<Self> {
        if !self.valid() {
            return None;
        }
        Self::from_epoch(self.epoch_days().checked_add(days)?)
    }
    pub fn step_month(self, delta: i32) -> Option<Self> {
        if !self.valid() {
            return None;
        }
        let month = ((self.year - 1) * 12 + self.month - 1).checked_add(delta)?;
        if !(0..9999 * 12).contains(&month) {
            return None;
        }
        let (year, month) = (month / 12 + 1, month % 12 + 1);
        Some(Self::new(
            year,
            month,
            self.day.min(lens_month_length(year, month)),
        ))
    }
    pub fn same_month(self, d: Self) -> bool {
        self.year == d.year && self.month == d.month
    }
    fn from_ordinal(n: i32) -> Self {
        if n < 0 {
            return Self::new(0, 12, 32 + n);
        }
        if n >= END {
            return Self::new(10000, 1, n - END + 1);
        }
        // Split complete 400-year cycles, clamping the last day of a
        // century/four-year block to its final year.
        let cycle = n / 146097;
        let rest = n % 146097;
        let century = (rest / 36524).min(3);
        let rest = rest - century * 36524;
        let year = cycle * 400 + century * 100 + (rest / 1461) * 4 + (rest % 1461 / 365).min(3) + 1;
        let mut day = n - before_year(year) + 1;
        let mut month = 1;
        while month < 12 {
            let length = lens_month_length(year, month);
            if day <= length {
                break;
            }
            day -= length;
            month += 1;
        }
        Self::new(year, month, day)
    }
}
fn leap(year: i32) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_month_length(year: i32, month: i32) -> i32 {
    if !(1..=9999).contains(&year) {
        return 0;
    }
    match month {
        2 => 28 + i32::from(leap(year)),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => 0,
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_date_valid(date: Date) -> bool {
    date.valid()
}
#[unsafe(no_mangle)]
extern "C" fn lens_date_weekday(date: Date) -> i32 {
    date.weekday()
}
#[unsafe(no_mangle)]
extern "C" fn lens_date_day_of_year(date: Date) -> i32 {
    if date.valid() {
        date.ordinal() - before_year(date.year) + 1
    } else {
        0
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_date_epoch(date: Date) -> i32 {
    date.epoch_days()
}
#[unsafe(no_mangle)]
extern "C" fn lens_date_add(date: Date, days: i32, out: &mut Date) -> bool {
    if let Some(day) = date.add(days) {
        *out = day;
        true
    } else {
        false
    }
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(super) struct Cell {
    pub date: Date,
    pub(super) current: bool,
    pub(super) today: bool,
    pub selectable: bool,
}
pub(super) type Grid = [Cell; 42];
#[unsafe(no_mangle)]
pub(super) extern "C" fn lens_month_grid(
    year: i32,
    month: i32,
    today: Date,
    starts: i32,
    out: &mut Grid,
) {
    let first = Date::new(year, month, 1);
    if !first.valid() || !(0..=6).contains(&starts) {
        *out = [Cell::default(); 42];
        return;
    }
    let start = first.ordinal() - (first.weekday() - starts).rem_euclid(7);
    let today_valid = today.valid();
    for (i, cell) in out.iter_mut().enumerate() {
        let date = Date::from_ordinal(start + i as i32);
        *cell = Cell {
            date,
            current: date.same_month(first),
            today: today_valid && date == today,
            selectable: date.valid(),
        };
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn each_supported_day_round_trips() {
        for n in 0..END {
            let date = Date::from_ordinal(n);
            assert!(date.valid());
            assert_eq!(date.ordinal(), n);
        }
        assert_eq!(Date::from_epoch(0), Some(Date::new(1970, 1, 1)));
        assert_eq!(Date::default().add(i32::MIN), None);
        assert_eq!(Date::new(9999, 12, 31).add(i32::MAX), None);
    }
}

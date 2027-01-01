//! A clock adapter chooses the instant for an ambiguous local time. Resolve
//! checks the round trip so DST gaps cannot silently shift events.
use super::Date;
use std::ffi::c_void;
pub(super) const DAY: i64 = 86_400_000;
const HOUR: i64 = 3_600_000;
const MINUTE: i64 = 60_000;
const MAX_LEAD: i64 = 525_600 * MINUTE;
#[repr(C)]
#[derive(Clone, Copy, Default, Eq, PartialEq, PartialOrd, Ord)]
pub struct Local {
    pub date: Date,
    pub hour: i32,
    pub minute: i32,
    pub second: i32,
    pub ms: i32,
}
impl Local {
    pub fn midnight(self) -> bool {
        self.hour == 0 && self.minute == 0 && self.second == 0 && self.ms == 0
    }
    pub fn at(date: Date, minutes: i32) -> Self {
        Self {
            date,
            hour: minutes / 60,
            minute: minutes % 60,
            ..Self::default()
        }
    }
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(super) struct Schedule {
    pub start: i64,
    pub end: i64,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Port {
    context: *const c_void,
    to_local: extern "C" fn(*const c_void, i64, &mut Local) -> bool,
    from_local: extern "C" fn(*const c_void, &Local, &mut i64) -> bool,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Repeat {
    pub frequency: i32,
    pub interval: i32,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(super) struct Reminder {
    pub kind: i32,
    pub lead: i64,
    pub absolute: i64,
    pub legacy: bool,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(super) struct Timing {
    pub due: i64,
    pub reminder: i64,
    pub schedule: Schedule,
    pub has_due: bool,
    pub has_reminder: bool,
    pub scheduled: bool,
    pub deleted: bool,
}
fn assign<T>(out: &mut T, value: Option<T>) -> bool {
    if let Some(value) = value {
        *out = value;
        true
    } else {
        false
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_local_valid(t: &Local) -> bool {
    t.date.valid()
        && (0..24).contains(&t.hour)
        && (0..60).contains(&t.minute)
        && (0..60).contains(&t.second)
        && (0..1000).contains(&t.ms)
}
impl Port {
    pub fn local(self, time: i64) -> Option<Local> {
        let mut t = Local::default();
        ((self.to_local)(self.context, time, &mut t) && lens_local_valid(&t)).then_some(t)
    }
    pub fn resolve(self, local: Local) -> Option<i64> {
        let mut time = 0;
        (lens_local_valid(&local)
            && (self.from_local)(self.context, &local, &mut time)
            && self.local(time) == Some(local))
        .then_some(time)
    }
    pub fn schedule(self, start: i64, end: i64) -> Option<Schedule> {
        if end <= start {
            return None;
        }
        // The upper bounds of the host controls stop at minute precision.
        let start_local = self.local(start)?;
        let end_local = self.local(end)?;
        (start_local <= Local::at(Date::new(9999, 12, 30), 1439)
            && end_local <= Local::at(Date::new(9999, 12, 31), 1439))
        .then_some(Schedule { start, end })
    }
    pub fn default_schedule(self, date: Date, now: i64) -> Option<Schedule> {
        let today = self.local(now)?;
        let minutes = if date == today.date {
            (today.hour * 60 + today.minute + 15).min(1439)
        } else {
            9 * 60
        };
        let start = self.resolve(Local::at(date, minutes))?;
        self.schedule(start, start.checked_add(HOUR)?)
    }
    fn next(self, value: i64, repeat: Repeat) -> Option<i64> {
        if !(1..=365).contains(&repeat.interval) {
            return None;
        }
        let mut local = self.local(value)?;
        // Daily and weekly series use elapsed time. Monthly and weekday
        // series keep the wall clock time, even across a DST transition.
        if let Some(step) = repeat.step() {
            let next = value.checked_add(step)?;
            self.local(next)?;
            return Some(next);
        }
        match repeat.frequency {
            3 => local.date = local.date.step_month(repeat.interval)?,
            1 => {
                for _ in 0..repeat.interval {
                    let offset = match local.date.weekday() {
                        5 => 3,
                        6 => 2,
                        _ => 1,
                    };
                    local.date = local.date.add(offset)?;
                }
            }
            _ => return None,
        }
        self.resolve(local)
    }
}
impl Repeat {
    fn step(self) -> Option<i64> {
        let days = match self.frequency {
            0 => 1,
            2 => 7,
            _ => return None,
        };
        (1..=365)
            .contains(&self.interval)
            .then(|| DAY * days * i64::from(self.interval))
    }
}
impl Timing {
    fn start(self) -> i64 {
        if self.scheduled {
            self.schedule.start
        } else {
            self.due
        }
    }
    pub fn day(self, port: Port) -> Option<Date> {
        if self.deleted || (!self.scheduled && !self.has_due) {
            return None;
        }
        let t = port.local(self.start())?;
        if !self.scheduled && t.midnight() {
            t.date.add(-1)
        } else {
            Some(t.date)
        }
    }
    pub fn draft(self) -> Reminder {
        if !self.has_reminder {
            return Reminder::default();
        }
        if self.scheduled
            && self.reminder <= self.schedule.start
            && let Some(lead) = self.schedule.start.checked_sub(self.reminder)
        {
            return Reminder {
                kind: 1,
                lead,
                legacy: lead % MINUTE != 0 || lead > MAX_LEAD,
                ..Reminder::default()
            };
        }
        Reminder {
            kind: 2,
            absolute: self.reminder,
            ..Reminder::default()
        }
    }
    fn next(self, port: Port, repeat: Repeat) -> Option<Self> {
        if !self.has_due {
            return None;
        }
        // A midnight due instant is the exclusive end of the preceding day.
        let adjust = i64::from(port.local(self.due)?.midnight());
        let due = port
            .next(self.due.checked_sub(adjust)?, repeat)?
            .checked_add(adjust)?;
        port.local(due)?;
        let mut next = Self { due, ..self };
        if self.has_reminder {
            next.reminder = port.next(self.reminder, repeat)?;
        }
        if self.scheduled {
            let delta = due.checked_sub(self.due)?;
            next.schedule = port.schedule(
                self.schedule.start.checked_add(delta)?,
                self.schedule.end.checked_add(delta)?,
            )?;
        }
        Some(next)
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_time_add(a: i64, b: i64, out: &mut i64) -> bool {
    assign(out, a.checked_add(b))
}
#[unsafe(no_mangle)]
extern "C" fn lens_time_resolve(port: Port, t: &Local, out: &mut i64) -> bool {
    assign(out, port.resolve(*t))
}
#[unsafe(no_mangle)]
extern "C" fn lens_time_valid(port: Port, time: i64) -> bool {
    port.local(time).is_some()
}
#[unsafe(no_mangle)]
extern "C" fn lens_schedule_valid(port: Port, s: Schedule) -> bool {
    port.schedule(s.start, s.end).is_some()
}
#[unsafe(no_mangle)]
extern "C" fn lens_schedule_default(port: Port, date: Date, now: i64, out: &mut Schedule) -> bool {
    assign(out, port.default_schedule(date, now))
}
#[unsafe(no_mangle)]
extern "C" fn lens_schedule_move(port: Port, s: Schedule, start: i64, out: &mut Schedule) -> bool {
    if !lens_schedule_valid(port, s) {
        return false;
    }
    let end = s
        .end
        .checked_sub(s.start)
        .and_then(|duration| start.checked_add(duration));
    assign(out, end.and_then(|end| port.schedule(start, end)))
}
#[unsafe(no_mangle)]
extern "C" fn lens_schedule_day(port: Port, t: Timing, out: &mut Date) -> bool {
    assign(out, t.day(port))
}
#[unsafe(no_mangle)]
extern "C" fn lens_task_reminder(t: Timing, out: &mut Reminder) {
    *out = t.draft();
}
#[unsafe(no_mangle)]
extern "C" fn lens_repeat_time(port: Port, value: i64, repeat: Repeat, out: &mut i64) -> bool {
    assign(out, port.next(value, repeat))
}
const WALK_LIMIT: usize = 40_000;
#[unsafe(no_mangle)]
pub(super) extern "C" fn lens_next_instance(
    port: Port,
    t: &mut Timing,
    repeat: Repeat,
    completed: Option<&i64>,
) -> bool {
    let Some(mut next) = t.next(port, repeat) else {
        return false;
    };
    if next.scheduled
        && let Some(now) = completed
    {
        for _ in 0..WALK_LIMIT {
            if next.due > *now {
                break;
            }
            let Some(later) = next.next(port, repeat) else {
                return false;
            };
            next = later;
        }
    }
    *t = next;
    true
}
type Emit = extern "C" fn(*mut c_void, &Timing, Option<&Date>, &Reminder) -> bool;
fn skip_old(port: Port, mut current: Timing, repeat: Repeat, first: Date) -> Timing {
    let Some(step) = repeat.step() else {
        return current;
    };
    let Some(start) = port.resolve(Local::at(first, 0)) else {
        return current;
    };
    let mut skip = start.saturating_sub(current.start()) / step - 2;
    // Leave two intervals around the requested day and use the normal
    // midnight and DST handling for each chunk of at most 365 intervals.
    while skip > 0 {
        let count = skip.min(i64::from(365 / repeat.interval));
        let chunk = Repeat {
            interval: repeat.interval * count as i32,
            ..repeat
        };
        let Some(next) = current.next(port, chunk) else {
            break;
        };
        current = next;
        skip -= count;
    }
    current
}
#[unsafe(no_mangle)]
extern "C" fn lens_project(
    port: Port,
    mut current: Timing,
    repeat: Repeat,
    mode: i32,
    until: i64,
    count: usize,
    dates: *const Date,
    context: *mut c_void,
    emit: Emit,
) {
    let send = |row: Timing, day: Option<Date>| emit(context, &row, day.as_ref(), &row.draft());
    match mode {
        0 => {
            for _ in 0..count {
                let Some(next) = current.next(port, repeat) else {
                    break;
                };
                if next.start() > until || !send(next, next.day(port)) {
                    break;
                }
                current = next;
            }
        }
        1 if count != 0 => {
            // SAFETY: the host borrows a contiguous date vector for this call.
            let mut days = unsafe { std::slice::from_raw_parts(dates, count) }.to_vec();
            days.retain(|d| d.valid());
            days.sort_unstable();
            days.dedup();
            let Some(&last) = days.last() else {
                return;
            };
            current = skip_old(port, current, repeat, days[0]);
            while let Some(next) = current.next(port, repeat) {
                let Some(day) = next.day(port) else {
                    break;
                };
                if next.due <= current.due || day > last {
                    break;
                }
                if days.binary_search(&day).is_ok() && !send(next, Some(day)) {
                    break;
                }
                current = next;
            }
        }
        2 if current.has_reminder && current.reminder <= until => {
            for _ in 0..WALK_LIMIT {
                let Some(next) = current.next(port, repeat) else {
                    break;
                };
                if next.reminder >= until.saturating_sub(DAY)
                    && (!send(next, next.day(port)) || next.reminder > until)
                {
                    break;
                }
                current = next;
            }
        }
        _ => {}
    }
}
use super::todo::Error;
pub(super) fn edit_schedule(
    port: Port,
    time: &mut Timing,
    schedule: Option<&Schedule>,
    reminder: Option<&Reminder>,
    creating: bool,
    valid_color: bool,
) -> Error {
    let old = time.draft();
    let move_lead = |start: i64, lead: i64| {
        let instant = start.checked_sub(lead)?;
        port.local(instant)?;
        Some(instant)
    };
    if let Some(schedule) = schedule {
        if !lens_schedule_valid(port, *schedule) {
            return Error::Time;
        }
        time.scheduled = true;
        time.schedule = *schedule;
        time.due = schedule.end;
        time.has_due = true;
        if reminder.is_none() && old.kind == 1 {
            let Some(at) = move_lead(schedule.start, old.lead) else {
                return Error::Time;
            };
            time.reminder = at;
        }
    }
    if creating && !time.scheduled {
        return Error::Time;
    }
    if !valid_color {
        return Error::Task;
    }
    if let Some(r) = reminder {
        match r.kind {
            0 => time.has_reminder = false,
            1 if time.scheduled && (0..=MAX_LEAD).contains(&r.lead) && r.lead % MINUTE == 0 => {
                let Some(at) = move_lead(time.schedule.start, r.lead) else {
                    return Error::Time;
                };
                time.has_reminder = true;
                time.reminder = at;
            }
            2 if !creating && old.kind == 2 && r.absolute == old.absolute => {}
            _ => return Error::Reminder,
        }
    }
    Error::None
}

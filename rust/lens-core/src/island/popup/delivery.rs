//! Delivery order and retry policy. The host executes one effect at a time,
//! retaining ownership of ledger transactions and re-entrant UI callbacks.
use super::super::display::Bytes;
use super::{Text, c_void, wide};

#[repr(C)]
struct Local {
    year: i32,
    month: i32,
    day: i32,
    hour: i32,
    minute: i32,
    valid: bool,
}
impl Local {
    fn display(&self) -> String {
        if !self.valid {
            return "时间不可用".into();
        }
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute
        )
    }
}
#[repr(C)]
struct Schedule {
    begin: Local,
    finish: Local,
    start: i64,
    end: i64,
    now: i64,
    scheduled: bool,
}
fn label(s: &Schedule) -> (String, &'static str) {
    if !s.scheduled {
        return (s.begin.display(), "提醒时间已到");
    }
    let time = format!("{} — {}", s.begin.display(), s.finish.display());
    let status = if s.now < s.start {
        "即将开始"
    } else if s.now < s.end {
        "进行中"
    } else {
        "已结束"
    };
    (time, status)
}
#[unsafe(no_mangle)]
extern "C" fn lens_reminder_label(
    s: &Schedule,
    ctx: *mut c_void,
    emit: extern "C" fn(*mut c_void, Text, Text),
) {
    let (time, status) = label(s);
    let (time, status) = (wide(&time), wide(status));
    emit(
        ctx,
        Text {
            ptr: time.as_ptr(),
            size: time.len(),
        },
        Text {
            ptr: status.as_ptr(),
            size: status.len(),
        },
    )
}
#[unsafe(no_mangle)]
extern "C" fn lens_reminder_active(
    id: bool,
    completed: bool,
    deleted: bool,
    scheduled: bool,
) -> bool {
    id && !completed && !deleted && scheduled
}
#[unsafe(no_mangle)]
extern "C" fn lens_reminder_allowed(
    accepted: bool,
    foreground: bool,
    desktop: bool,
    full: bool,
) -> bool {
    accepted && foreground && desktop && !full
}
#[unsafe(no_mangle)]
extern "C" fn lens_reminder_delay(
    now: i64,
    next: i64,
    scheduled: bool,
    retry: bool,
    min: u32,
    max: u32,
) -> u32 {
    if !scheduled && !retry {
        return 0;
    }
    let mut delay = if retry { 30000 } else { max };
    if scheduled {
        let gap = if next <= now { 1 } else { next.abs_diff(now) };
        delay = gap.min(delay as u64) as u32;
    }
    delay.max(min).min(max)
}
#[unsafe(no_mangle)]
extern "C" fn lens_reminder_work(
    started: bool,
    stopped: bool,
    visible: bool,
    pending: usize,
    next: bool,
    retry: bool,
) -> bool {
    started && !stopped && (visible || pending != 0 || next || retry)
}
#[repr(C)]
struct Key {
    id: Bytes,
    at: i64,
}
#[unsafe(no_mangle)]
extern "C" fn lens_reminder_find(
    key: Key,
    count: usize,
    ctx: *const c_void,
    read: extern "C" fn(*const c_void, usize) -> Key,
) -> usize {
    (0..count)
        .find(|i| {
            let item = read(ctx, *i);
            item.at == key.at && item.id.bytes() == key.id.bytes()
        })
        .unwrap_or(count)
}
#[unsafe(no_mangle)]
extern "C" fn lens_reminder_available(
    stopped: bool,
    graphics: bool,
    count: usize,
    capacity: usize,
) -> bool {
    !stopped && graphics && count < capacity
}

#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Debug)]
enum Error {
    None = 0,
    Load = 3,
    Write = 4,
    Presenter = 5,
    Repository = 7,
}
#[repr(C)]
#[derive(Debug, PartialEq)]
struct State {
    pending: usize,
    error: Error,
    retry: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_reminder_unavailable(writable: bool, active: usize) -> State {
    State {
        pending: active,
        error: if writable {
            Error::Load
        } else {
            Error::Repository
        },
        retry: !writable || active > 0,
    }
}
// The host keeps the due list immutable. Rust returns the index of the next
// host effect. Accepted island deliveries are skipped by the fallback surface.
#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Debug)]
enum Op {
    Done,
    Offer,
    Mark,
    Allowed,
    Hide,
    Quiet,
    SaveQuiet,
    Capacity,
    Show,
}
#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Debug)]
#[allow(dead_code)] // Discriminants supplied by the host.
enum Reply {
    No,
    Yes,
    Wait,
    WriteFailed,
    PresenterFailed,
}
#[repr(C)]
struct Step {
    index: usize,
    pending: usize,
    op: Op,
    error: Error,
}
struct Batch {
    count: usize,
    left: Vec<usize>,
    cursor: usize,
    pending: usize,
    op: Op,
}
impl Batch {
    fn start(count: usize, offer: bool) -> Self {
        let op = if offer && count != 0 {
            Op::Offer
        } else {
            Op::Allowed
        };
        Self {
            count,
            left: if offer { vec![] } else { (0..count).collect() },
            cursor: 0,
            pending: count,
            op,
        }
    }
    fn step(&self, error: Error) -> Step {
        let index = if matches!(self.op, Op::Capacity | Op::Quiet | Op::Show) {
            self.left[self.cursor]
        } else {
            self.cursor
        };
        Step {
            op: self.op,
            index,
            pending: self.pending,
            error,
        }
    }
    fn next(&mut self, reply: Reply) -> Step {
        if matches!(reply, Reply::PresenterFailed | Reply::WriteFailed) {
            self.op = Op::Done;
            return self.step(if reply == Reply::WriteFailed {
                Error::Write
            } else {
                Error::Presenter
            });
        }
        let yes = reply == Reply::Yes;
        self.op = match self.op {
            Op::Done => Op::Done,
            Op::Offer if yes => Op::Mark,
            Op::Offer | Op::Mark => {
                if self.op == Op::Offer {
                    self.left.push(self.cursor)
                } else {
                    self.pending -= 1
                }
                self.cursor += 1;
                if self.cursor == self.count {
                    self.cursor = 0;
                    Op::Allowed
                } else {
                    Op::Offer
                }
            }
            Op::Allowed if !yes => Op::Hide,
            Op::Allowed => {
                if self.left.is_empty() {
                    Op::Done
                } else {
                    Op::Capacity
                }
            }
            Op::Hide => {
                if self.left.is_empty() {
                    Op::SaveQuiet
                } else {
                    Op::Quiet
                }
            }
            Op::Quiet => {
                self.cursor += 1;
                if self.cursor == self.left.len() {
                    Op::SaveQuiet
                } else {
                    Op::Quiet
                }
            }
            Op::SaveQuiet => {
                self.pending = 0;
                Op::Done
            }
            Op::Capacity => {
                if yes {
                    Op::Show
                } else {
                    Op::Done
                }
            }
            Op::Show => {
                self.pending -= 1;
                self.cursor += 1;
                if self.cursor == self.left.len() {
                    Op::Done
                } else {
                    Op::Capacity
                }
            }
        };
        self.step(Error::None)
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_reminder_batch(count: usize, offer: bool) -> *mut Batch {
    Box::into_raw(Box::new(Batch::start(count, offer)))
}
#[unsafe(no_mangle)]
extern "C" fn lens_reminder_step(s: &Batch) -> Step {
    s.step(Error::None)
}
#[unsafe(no_mangle)]
extern "C" fn lens_reminder_next(s: &mut Batch, reply: Reply) -> Step {
    s.next(reply)
}
/// # Safety
/// The host releases each batch handle once, including on callback failure.
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_reminder_drop(s: *mut Batch) {
    if !s.is_null() {
        drop(unsafe { Box::from_raw(s) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offered_keys_are_committed_before_popup_fallback() {
        let mut s = Batch::start(3, true);
        assert_eq!(s.next(Reply::Yes).op, Op::Mark);
        assert_eq!(s.next(Reply::Yes).pending, 2);
        assert_eq!(s.next(Reply::No).index, 2);
        assert_eq!(s.next(Reply::No).op, Op::Allowed);
        assert_eq!(s.next(Reply::Yes).index, 1);
        assert_eq!(s.next(Reply::Yes).op, Op::Show);
        assert_eq!(s.next(Reply::Yes).index, 2);
        let done = s.next(Reply::Wait);
        assert_eq!(
            (done.op, done.pending, done.error),
            (Op::Done, 1, Error::None)
        );
    }
    #[test]
    fn quiet_write_failure_cannot_release_popup_backlog() {
        let mut s = Batch::start(1, false);
        assert_eq!(s.next(Reply::No).op, Op::Hide);
        assert_eq!(s.next(Reply::Yes).op, Op::Quiet);
        assert_eq!(s.next(Reply::Yes).op, Op::SaveQuiet);
        let failure = s.next(Reply::WriteFailed);
        assert_eq!(
            (failure.op, failure.pending, failure.error),
            (Op::Done, 1, Error::Write)
        );
        assert_eq!(
            lens_reminder_delay(i64::MIN, i64::MAX, true, true, 10, 0x7fffffff),
            30000
        );
        assert_eq!(lens_reminder_delay(20, 1, true, false, 10, 0x7fffffff), 10);
        assert_eq!(lens_reminder_delay(20, 1, false, false, 10, 0x7fffffff), 0);
    }
    #[test]
    fn empty_batch_still_rechecks_attention() {
        let mut s = Batch::start(0, true);
        assert_eq!(s.op, Op::Allowed);
        assert_eq!(s.next(Reply::No).op, Op::Hide);
        assert_eq!(s.next(Reply::Yes).op, Op::SaveQuiet);
        assert_eq!(s.next(Reply::Yes).op, Op::Done);
        let mut s = Batch::start(1, true);
        assert_eq!(s.next(Reply::Yes).op, Op::Mark);
        assert_eq!(s.next(Reply::WriteFailed).error, Error::Write);
        let mut s = Batch::start(1, false);
        s.next(Reply::Yes);
        assert_eq!(s.next(Reply::PresenterFailed).error, Error::Presenter);
    }
}

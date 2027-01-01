//! A popup plus up to ten pending cards. The host retains only its resource
//! handles (callbacks, icons, sanitized strings). Rust orders their slots and
//! expiry, without retaining notification text, IDs or raw owner pointers.
use super::{Incoming, Match, Route, lens_island_route};
use crate::island::window::controls::{
    Delivery, Queue, lens_island_advance_notices, lens_island_deliver,
};
use std::ffi::c_void;
const EMPTY: u8 = 11;
#[repr(C)]
#[derive(Clone, Copy)]
struct Mailbox {
    expires: [u64; 11],
    transient: u32,
    waiting: [u8; 10],
    count: u8,
    active: u8,
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Offer {
    id: usize,
    title: usize,
    key: usize,
    duration: u32,
    same_id: u32,
    same_group: u32,
    detail: bool,
    voiced: bool,
    message: bool,
    immediate: bool,
    require_immediate: bool,
    reminder: bool,
}
#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum Change {
    #[default]
    Reject,
    Queue,
    Present,
    Interrupt,
    Replace,
    Refresh,
}
#[repr(C)]
#[derive(Default)]
struct ResultPlan {
    keep: u32,
    write: u32,
    change: Change,
    duration: u32,
    body: u32,
    title: u32,
}
const _: () = assert!(
    size_of::<Mailbox>() == 104 && size_of::<Offer>() == 48 && size_of::<ResultPlan>() == 24
);
impl Mailbox {
    fn slots(&self) -> Option<u32> {
        if self.active > EMPTY {
            return None;
        }
        let mut mask = if self.active == EMPTY {
            0
        } else {
            1 << self.active
        };
        for &slot in self.waiting.get(..self.count as usize)? {
            if slot >= EMPTY || mask & (1 << slot) != 0 {
                return None;
            }
            mask |= 1 << slot;
        }
        Some(mask)
    }
    fn retain(&mut self, mut keep: impl FnMut(usize, u8) -> bool) {
        let mut count = 0;
        for i in 0..self.count as usize {
            let slot = self.waiting[i];
            if keep(i, slot) {
                self.waiting[count] = slot;
                count += 1;
            }
        }
        self.count = count as u8;
    }
    fn commit(&mut self) -> u32 {
        let keep = self.slots().unwrap();
        self.transient &= keep;
        keep
    }
    fn offer(&mut self, input: Offer, now: u64) -> Option<ResultPlan> {
        let used = self.slots()?;
        let visible = self.active != EMPTY;
        let matches = |slot: u8| Match {
            transient: self.transient & (1 << slot) != 0,
            same_id: input.same_id & (1 << slot) != 0,
            same_group: input.same_group & (1 << slot) != 0,
        };
        let mut request = Incoming {
            id: input.id,
            title: input.title,
            key: input.key,
            duration: input.duration,
            count: self.count as u32,
            current: matches(self.active),
            visible,
            detail: input.detail,
            voiced: input.voiced,
            message: input.message,
            immediate: input.immediate,
            require_immediate: input.require_immediate,
            ..Default::default()
        };
        for i in 0..self.count as usize {
            request.queue[i] = matches(self.waiting[i]);
        }
        let plan = if input.reminder {
            let route = match lens_island_deliver(
                visible,
                request.current.transient,
                request.current.same_id,
                self.count as usize,
            ) {
                Delivery::Reject => return None,
                Delivery::Queue => Route::Append,
                Delivery::Show => Route::Present,
            };
            super::Notice {
                route,
                ..Default::default()
            }
        } else {
            lens_island_route(&request, now)
        };
        let free = (!used).trailing_zeros() as u8;
        let (change, slot) = match plan.route {
            Route::Reject => return None,
            Route::Append => {
                self.waiting[self.count as usize] = free;
                self.count += 1;
                (Change::Queue, free)
            }
            Route::UpdateQueued | Route::ReplaceQueuedGroup => {
                (Change::Queue, self.waiting[plan.index as usize])
            }
            Route::Update => (Change::Refresh, self.active),
            Route::Present => (Change::Present, if visible { self.active } else { free }),
            Route::ReplaceGroup => {
                self.retain(|i, _| plan.remove & (1 << i) == 0);
                (Change::Replace, self.active)
            }
            Route::Interrupt => {
                if plan.resume {
                    self.waiting.copy_within(..self.count as usize, 1);
                    self.waiting[0] = self.active;
                    self.count += 1;
                }
                (
                    Change::Interrupt,
                    if visible && !plan.resume {
                        self.active
                    } else {
                        free
                    },
                )
            }
        };
        if change != Change::Queue {
            self.active = slot
        }
        if !matches!(plan.route, Route::Update | Route::UpdateQueued) {
            self.expires[slot as usize] = plan.expires;
        }
        if input.reminder {
            self.transient &= !(1 << slot)
        } else {
            self.transient |= 1 << slot
        }
        Some(ResultPlan {
            change,
            keep: self.commit(),
            write: slot as u32,
            duration: plan.duration,
            body: plan.body,
            title: plan.title,
        })
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_island_popup_offer(state: &mut Mailbox, input: Offer, now: u64) -> ResultPlan {
    state.offer(input, now).unwrap_or_default()
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_popup_filter(state: &mut Mailbox, remove: u32) -> u32 {
    if state.slots().is_none() {
        return 0;
    }
    let affected = remove & state.transient;
    state.retain(|_, slot| affected & (1 << slot) == 0);
    state.commit()
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_popup_advance(
    state: &mut Mailbox,
    clear: bool,
    window: bool,
    suppressed: bool,
    ctx: *mut c_void,
    clock: extern "C" fn() -> u64,
    allowed: extern "C" fn(*mut c_void) -> bool,
) -> u32 {
    if state.slots().is_none() {
        return 0;
    }
    let mut q = Queue {
        clear,
        window,
        suppressed,
        count: state.count as u32,
        ..Default::default()
    };
    for i in 0..state.count as usize {
        let slot = state.waiting[i];
        if state.transient & (1 << slot) != 0 {
            q.transient |= 1 << i;
        }
        q.expires[i] = state.expires[slot as usize];
    }
    let next = lens_island_advance_notices(&q, ctx, clock, allowed);
    state.active = if next.show {
        state.waiting[next.discard as usize]
    } else {
        EMPTY
    };
    let skip = next.discard as usize + usize::from(next.show);
    state.retain(|i, _| i >= skip);
    state.commit()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn empty() -> Mailbox {
        Mailbox {
            expires: [0; 11],
            transient: 0,
            waiting: [0; 10],
            count: 0,
            active: EMPTY,
        }
    }
    fn transient() -> Offer {
        Offer {
            id: 5,
            title: 3,
            duration: 12000,
            ..Default::default()
        }
    }
    fn reminder() -> Offer {
        Offer {
            reminder: true,
            ..Default::default()
        }
    }
    extern "C" fn clock() -> u64 {
        61000
    }
    extern "C" fn allow(_: *mut c_void) -> bool {
        true
    }
    #[test]
    fn interrupt_does_not_resume_voice_or_overflow_the_last_slot() {
        let mut q = empty();
        let alarm = Offer {
            immediate: true,
            ..transient()
        };
        let first = q.offer(reminder(), 0).unwrap();
        let second = q.offer(alarm, 1).unwrap();
        assert_eq!(second.change, Change::Interrupt);
        assert_eq!(q.waiting[0], first.write as u8);
        let voiced = q
            .offer(
                Offer {
                    voiced: true,
                    ..alarm
                },
                2,
            )
            .unwrap();
        assert_eq!(voiced.write, second.write);
        for t in 0..9 {
            assert_eq!(q.offer(transient(), t).unwrap().change, Change::Queue)
        }
        assert_eq!(q.slots(), Some(2047));
        assert!(q.offer(transient(), 999).is_none());
        assert_eq!(q.offer(alarm, 1000).unwrap().write, second.write);
        assert_eq!(q.count, 10);
        assert_eq!(lens_island_popup_filter(&mut q, u32::MAX), 3);
        assert_eq!(
            lens_island_popup_advance(
                &mut q,
                false,
                true,
                false,
                std::ptr::null_mut(),
                clock,
                allow
            ),
            1
        );
        assert_eq!(q.active, first.write as u8);
    }
    #[test]
    fn update_preserves_expiry_replacing_group_discards_only_its_own_queue() {
        let mut q = empty();
        q.offer(transient(), 0).unwrap();
        let update = Offer {
            same_id: 1,
            message: true,
            ..transient()
        };
        assert_eq!(q.offer(update, 999).unwrap().change, Change::Refresh);
        assert_eq!(q.expires[0], 60000);
        let pending = q.offer(transient(), 100).unwrap();
        let row = Offer {
            same_id: 1 << pending.write,
            ..transient()
        };
        assert_eq!(q.offer(row, 200).unwrap().write, pending.write);
        assert_eq!(q.expires[pending.write as usize], 60100);
        q.offer(reminder(), 300).unwrap();
        let replace = Offer {
            key: 4,
            same_group: 3,
            ..transient()
        };
        assert_eq!(q.offer(replace, 350).unwrap().change, Change::Replace);
        assert_eq!(q.count, 1);
        assert_eq!(q.slots(), Some(5));
        assert_eq!(q.offer(transient(), 400).unwrap().write, pending.write);
        assert_eq!(
            lens_island_popup_advance(
                &mut q,
                false,
                true,
                false,
                std::ptr::null_mut(),
                clock,
                allow
            ),
            6
        );
        assert_eq!(q.active, 2);
        assert_eq!(
            lens_island_popup_advance(
                &mut q,
                false,
                true,
                false,
                std::ptr::null_mut(),
                clock,
                allow
            ),
            0
        );
        assert_eq!(q.active, EMPTY);
    }
    #[test]
    fn detail_updates_filter_sources_and_drop_stale_waiting_rows() {
        let mut q = empty();
        q.offer(transient(), 0).unwrap();
        q.offer(transient(), 10).unwrap();
        q.offer(transient(), 20).unwrap();
        let group = Offer {
            detail: true,
            key: 2,
            same_group: 3,
            ..transient()
        };
        assert_eq!(q.offer(group, 2000).unwrap().write, 1);
        assert_eq!(q.expires[1], 62000);
        let old = q;
        let mut invalid = old;
        invalid.waiting[0] = invalid.active;
        assert!(invalid.offer(transient(), 0).is_none());
        assert_eq!(lens_island_popup_filter(&mut q, 2), 5);
        let reminder = q.offer(reminder(), 3000).unwrap();
        let mask = lens_island_popup_advance(
            &mut q,
            false,
            true,
            true,
            std::ptr::null_mut(),
            clock,
            allow,
        );
        assert_eq!(mask, 1 << reminder.write);
        assert_eq!(q.active, EMPTY);
        assert_eq!(
            lens_island_popup_advance(
                &mut q,
                true,
                true,
                false,
                std::ptr::null_mut(),
                clock,
                allow
            ),
            0
        );
    }
}

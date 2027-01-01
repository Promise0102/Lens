//! Allocate the lowest available lane in each connected overlap group. The
//! native cache owns this array until a snapshot or local-time port changes.
use super::super::{
    schedule::{Port, Schedule},
    storage::Slice,
};
use super::{render::Block, *};
use std::{cmp::Reverse, collections::BinaryHeap};
fn arrange(blocks: &mut [Block]) {
    blocks.sort_by_key(|b| b.start as i32);
    let mut active = BinaryHeap::<Reverse<(i32, i32)>>::new();
    let mut free = BinaryHeap::<Reverse<i32>>::new();
    let mut first = 0;
    while first < blocks.len() {
        active.clear();
        free.clear();
        let mut last = first;
        let mut end = blocks[first].end;
        let mut lanes = 0;
        while last < blocks.len() && blocks[last].start < end {
            let b = &mut blocks[last];
            while let Some(&Reverse((stop, lane))) = active.peek() {
                if stop > b.start as i32 {
                    break;
                }
                active.pop();
                free.push(Reverse(lane));
            }
            b.lane = if let Some(Reverse(lane)) = free.pop() {
                lane
            } else {
                lanes += 1;
                lanes - 1
            };
            active.push(Reverse((b.end as i32, b.lane)));
            end = end.max(b.end);
            last += 1;
        }
        for block in &mut blocks[first..last] {
            block.lanes = lanes;
        }
        first = last;
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_calendar_time_blocks(
    port: Port,
    date: Date,
    ids: Slice<usize>,
    ctx: *const c_void,
    read: extern "C" fn(*const c_void, usize, &mut Schedule) -> bool,
    out: *mut Block,
) -> usize {
    let source = ids.get();
    if source.is_empty() {
        return 0;
    }
    // SAFETY: the host supplies one initialized scratch slot per input row.
    let blocks = unsafe { std::slice::from_raw_parts_mut(out, source.len()) };
    let mut count = 0;
    for &id in source {
        let mut timing = Schedule::default();
        if !read(ctx, id, &mut timing) {
            continue;
        }
        let Some(from) = port.local(timing.start) else {
            continue;
        };
        let to = port.local(timing.end);
        let minutes = |t: Local| (t.hour * 60 + t.minute) as f32;
        let start = if from.date == date { minutes(from) } else { 0. };
        let end = to
            .filter(|t| t.date == date)
            .map_or(1440., minutes)
            .max(start + 15.);
        blocks[count] = Block {
            id,
            start,
            end,
            lane: 0,
            lanes: 1,
            from,
            to: to.unwrap_or_default(),
            has_end: to.is_some(),
        };
        count += 1;
    }
    arrange(&mut blocks[..count]);
    count
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn adjacent_items_reuse_columns_and_disjoint_groups_reset_width() {
        let block = |start, end| Block {
            start,
            end,
            ..Block::default()
        };
        let mut rows = [
            block(60., 70.),
            block(10., 20.),
            block(12., 30.),
            block(20., 40.),
        ];
        arrange(&mut rows);
        assert_eq!(
            rows.map(|b| (b.lane, b.lanes)),
            [(0, 2), (1, 2), (0, 2), (0, 1)]
        );
    }
}

//! Pure Ctrl+V picker and history policy. Text stays in the caller's wipeable buffers.
use std::ffi::c_void;

#[unsafe(export_name = "lens_paste_default_limit")]
pub static DEFAULT_LIMIT: i32 = 5;
#[unsafe(export_name = "lens_paste_min_limit")]
pub static MIN_LIMIT: i32 = 1;
#[unsafe(export_name = "lens_paste_max_limit")]
pub static MAX_LIMIT: i32 = 50;
#[unsafe(export_name = "lens_paste_text_limit")]
pub static TEXT_LIMIT: usize = 65_536;
#[unsafe(export_name = "lens_paste_hold_ms")]
pub static HOLD_MS: u64 = 360;

#[unsafe(export_name = "lens_paste_clamp_limit")]
pub extern "C" fn clamp_limit(limit: i32) -> i32 {
    limit.clamp(MIN_LIMIT, MAX_LIMIT)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct Retention {
    /// Zero rejects the candidate. Otherwise includes the new front entry.
    pub capacity: usize,
    /// usize::MAX when the retained prefix has no duplicate.
    pub duplicate: usize,
}

pub fn retention<'a>(
    candidate: &[u16],
    rows: impl Iterator<Item = &'a [u16]>,
    limit: i32,
) -> Retention {
    if candidate.len() > TEXT_LIMIT
        || candidate.iter().all(|c| matches!(c, 9 | 10 | 13 | 32))
    {
        return Retention { capacity: 0, duplicate: usize::MAX };
    }
    let capacity = clamp_limit(limit) as usize;
    // Anything beyond this prefix is wiped by the caller's trim, even if it matches.
    let duplicate = rows.take(capacity - 1).position(|row| row == candidate);
    Retention { capacity, duplicate: duplicate.unwrap_or(usize::MAX) }
}

#[repr(C)]
pub struct Text {
    data: *const u16,
    len: usize,
}

/// # Safety
/// The caller holds the list lock. Each nonempty view must remain readable and
/// unchanged for this call. The callback returns a borrowed row for i < count.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_paste_retention(
    candidate: Text,
    limit: i32,
    context: *const c_void,
    count: usize,
    read: unsafe extern "C" fn(*const c_void, usize) -> Text,
) -> Retention {
    let units = |view: Text| {
        if view.len == 0 || view.len > TEXT_LIMIT || view.data.is_null() {
            &[][..]
        } else {
            // SAFETY: the C++ owner keeps all buffers live until this call returns.
            unsafe { std::slice::from_raw_parts(view.data, view.len) }
        }
    };
    let rows = (0..count).map(|i| units(unsafe { read(context, i) }));
    retention(units(candidate), rows, limit)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum Effect {
    None,
    Show,
    ShortPaste,
    Insert,
    Cancel,
}

#[derive(Default, Debug)]
#[repr(C)]
pub struct Selection {
    since: u64,
    count: usize,
    index: usize,
    wheel_remainder: i32,
    active: bool,
    held: bool,
    showing: bool,
}

const _: () = {
    use std::mem::{offset_of, size_of};
    let word = size_of::<usize>();
    assert!(size_of::<Selection>() == 16 + 2 * word);
    assert!(offset_of!(Selection, count) == 8 && offset_of!(Selection, index) == 8 + word);
    assert!(offset_of!(Selection, wheel_remainder) == 8 + 2 * word);
    assert!(offset_of!(Selection, active) == 12 + 2 * word);
    assert!(offset_of!(Selection, showing) == 14 + 2 * word);
};

impl Selection {
    #[unsafe(export_name = "lens_paste_begin")]
    pub extern "C" fn begin(&mut self, now: u64, size: usize, current: bool) {
        *self = Self { since: now, active: true, held: true, ..Self::default() };
        self.refresh(size, current);
    }

    // A delayed clipboard notification may arrive while the keys are already held.
    #[unsafe(export_name = "lens_paste_refresh")]
    pub extern "C" fn refresh(&mut self, size: usize, current: bool) {
        if !self.showing {
            self.count = size.min(MAX_LIMIT as usize);
            self.index = if current { 0 } else { self.count };
        }
    }

    fn end(&mut self, effect: Effect) -> Effect {
        self.active = false;
        self.held = false;
        self.showing = false;
        effect
    }

    #[unsafe(export_name = "lens_paste_cancel")]
    pub extern "C" fn cancel(&mut self) -> Effect {
        self.end(Effect::Cancel)
    }

    #[unsafe(export_name = "lens_paste_tick")]
    pub extern "C" fn tick(&mut self, now: u64, ctrl: bool) -> Effect {
        if !self.active {
            return Effect::None;
        }
        let elapsed = now.wrapping_sub(self.since);
        if elapsed > 30_000 {
            return self.cancel();
        }
        if !self.showing && self.held && ctrl && elapsed >= HOLD_MS {
            self.showing = true;
            return Effect::Show;
        }
        Effect::None
    }

    #[unsafe(export_name = "lens_paste_press_v")]
    pub extern "C" fn press_v(&mut self, ctrl: bool) -> Effect {
        // Key repeats do not advance the picker.
        if !self.active || self.held || !ctrl {
            return Effect::None;
        }
        self.held = true;
        self.wheel_remainder = 0;
        if !self.showing || self.count == 0 {
            return Effect::None;
        }
        self.index = if self.index >= self.count { 0 } else { (self.index + 1) % self.count };
        Effect::Show
    }

    #[unsafe(export_name = "lens_paste_wheel")]
    pub extern "C" fn wheel(&mut self, delta: i32, ctrl: bool) -> Effect {
        if !self.active || !self.showing || !ctrl || self.count == 0 || delta == 0 {
            return Effect::None;
        }
        let total = i64::from(self.wheel_remainder) + i64::from(delta);
        self.wheel_remainder = (total % 120) as i32;
        let steps = total / 120;
        if steps == 0 {
            return Effect::None;
        }
        // With no selection, down starts at the first row and up at the last.
        let start = if self.index < self.count { self.index as i64 } else if steps < 0 { -1 } else { 0 };
        let next = (start - steps).rem_euclid(self.count as i64) as usize;
        if next == self.index {
            return Effect::None;
        }
        self.index = next;
        Effect::Show
    }

    fn commit(&mut self) -> Effect {
        if !self.showing {
            self.end(Effect::ShortPaste)
        } else if self.index < self.count {
            self.end(Effect::Insert)
        } else {
            self.cancel()
        }
    }

    #[unsafe(export_name = "lens_paste_release_v")]
    pub extern "C" fn release_v(&mut self, ctrl: bool) -> Effect {
        if !self.active || !self.held {
            return Effect::None;
        }
        self.held = false;
        if self.showing && ctrl {
            return Effect::None;
        }
        self.commit()
    }

    #[unsafe(export_name = "lens_paste_release_ctrl")]
    pub extern "C" fn release_ctrl(&mut self) -> Effect {
        if !self.active || self.held {
            return Effect::None;
        }
        self.commit()
    }
}

// The host classifies only the selector chord, modifiers and cancellation.
// Arbitrary typed characters never cross this boundary.
#[repr(u32)]
#[derive(Clone, Copy, PartialEq)]
pub enum Key {
    Escape,
    Control,
    Other,
    LetterV,
}
#[repr(C)]
#[derive(Default)]
pub struct Keys {
    consume: bool,
    escape: bool,
}
#[repr(C)]
pub struct Action {
    effect: Effect,
    consume: bool,
    start: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_paste_key(
    selection: &mut Selection,
    keys: &mut Keys,
    key: Key,
    down: bool,
    ctrl: bool,
    blocked: bool,
    visible: bool,
    pending: bool,
) -> Action {
    let mut action = Action {
        effect: Effect::None,
        consume: false,
        start: false,
    };
    match key {
        Key::Escape => {
            if down && (selection.active || keys.escape || visible) {
                keys.escape = true;
                action.effect = selection.cancel();
                action.consume = true;
            } else if !down {
                action.consume = std::mem::take(&mut keys.escape);
            }
        }
        Key::Control => {
            if !down && selection.active && !ctrl {
                action.effect = selection.release_ctrl();
            }
        }
        Key::Other => {
            if down && (selection.active || visible) {
                action.effect = selection.cancel();
            }
        }
        Key::LetterV => {
            if !down {
                action.consume = std::mem::take(&mut keys.consume);
                if action.consume && selection.active {
                    action.effect = selection.release_v(ctrl);
                }
            } else if keys.consume {
                action.consume = true;
            } else if ctrl && !blocked {
                if selection.active {
                    keys.consume = true;
                    action.effect = selection.press_v(true);
                    action.consume = true;
                } else {
                    // Commit key consumption only after Win32 has checked
                    // integrity, focus and successfully installed the timer.
                    action.start = !visible && !pending;
                }
            }
        }
    }
    action
}

#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Field {
    Missing,
    Pending,
    Secret,
    Clear,
}
#[repr(u32)]
#[derive(PartialEq, Debug)]
pub enum Gate {
    Proceed,
    Inspect,
    Placeholder,
    Wait,
    Abort,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_paste_poll(
    elapsed: u64,
    field: Field,
    attempted: bool,
    waiting: bool,
    ctrl: bool,
) -> Gate {
    if field == Field::Secret {
        return Gate::Abort;
    }
    if elapsed >= 150 && field == Field::Missing && !attempted {
        return Gate::Inspect;
    }
    if elapsed >= HOLD_MS && field != Field::Clear {
        if elapsed >= 2500 {
            return Gate::Abort;
        }
        if !waiting && ctrl {
            return Gate::Placeholder;
        }
        return Gate::Wait;
    }
    Gate::Proceed
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_paste_recheck(
    visible: bool,
    initial: Field,
    second: Field,
    elapsed: u64,
    ctrl: bool,
    same: bool,
) -> Gate {
    if !visible || initial != Field::Clear {
        return Gate::Abort;
    }
    if second == Field::Missing {
        return Gate::Inspect;
    }
    if ctrl || second == Field::Pending {
        return if elapsed > 320 {
            Gate::Abort
        } else {
            Gate::Wait
        };
    }
    if second != Field::Clear || !same {
        return Gate::Abort;
    }
    Gate::Proceed
}

#[repr(u32)]
#[derive(PartialEq, Debug)]
pub enum Delivery {
    Cancel,
    Native,
    Selected,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_paste_delivery(
    effect: Effect,
    waiting: bool,
    picked: bool,
    ctrl: bool,
    index: usize,
    current: bool,
) -> Delivery {
    match effect {
        Effect::ShortPaste if !waiting => Delivery::Native,
        Effect::Insert if picked && !ctrl => {
            if index == 0 && current {
                Delivery::Native
            } else {
                Delivery::Selected
            }
        }
        _ => Delivery::Cancel,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_paste_retry(attempt: u32) -> u32 {
    match attempt {
        1..=4 => 30,
        5..=10 => 90,
        _ => 0,
    }
}

/// # Safety
/// The caller supplies a live UTF-16 span and a separate wipeable output
/// batch. Preserve CRLF normalization and do not split a surrogate pair.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_paste_batch(
    input: Text,
    offset: &mut usize,
    out: &mut [u16; 128],
) -> usize {
    if input.len > TEXT_LIMIT || input.data.is_null() || *offset >= input.len {
        return 0;
    }
    let text = unsafe { std::slice::from_raw_parts(input.data, input.len) };
    let mut n = 0;
    while let Some(&unit) = text.get(*offset) {
        if n == 128 || (n == 127 && !matches!(unit, 0xdc00..=0xdfff)) {
            break;
        }
        *offset += 1;
        if unit == 13 && text.get(*offset) == Some(&10) {
            *offset += 1;
        }
        out[n] = if unit == 10 { 13 } else { unit };
        n += 1;
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_paste_is_blocked_until_field_identity_and_sensitivity_are_checked() {
        assert_eq!(
            lens_paste_poll(150, Field::Missing, false, false, true),
            Gate::Inspect
        );
        assert_eq!(
            lens_paste_poll(360, Field::Pending, true, false, true),
            Gate::Placeholder
        );
        assert_eq!(
            lens_paste_poll(360, Field::Secret, true, true, true),
            Gate::Abort
        );
        assert_eq!(
            lens_paste_poll(2500, Field::Pending, true, true, true),
            Gate::Abort
        );
        assert_eq!(
            lens_paste_recheck(true, Field::Clear, Field::Pending, 320, false, false),
            Gate::Wait
        );
        assert_eq!(
            lens_paste_recheck(true, Field::Clear, Field::Pending, 321, false, false),
            Gate::Abort
        );
        assert_eq!(
            lens_paste_recheck(true, Field::Clear, Field::Clear, 0, false, false),
            Gate::Abort
        );
        assert_eq!(
            lens_paste_delivery(Effect::ShortPaste, true, false, false, 0, false),
            Delivery::Cancel
        );
        assert_eq!(
            lens_paste_delivery(Effect::Insert, false, true, false, 0, false),
            Delivery::Selected
        );
        assert_eq!(
            lens_paste_delivery(Effect::Insert, false, true, false, 0, true),
            Delivery::Native
        );
    }

    #[test]
    fn unicode_batch_keeps_pairs_and_collapses_newline_sequences() {
        let mut input = vec![65; 126];
        input.extend([0xd800, 0xdc01, 13, 10, 10, 13, 66]);
        let mut at = 0;
        let mut out = [0; 128];
        let mut next = |slice: &mut [u16; 128]| unsafe {
            lens_paste_batch(
                Text {
                    data: input.as_ptr(),
                    len: input.len(),
                },
                &mut at,
                slice,
            )
        };
        assert_eq!(next(&mut out), 128);
        assert_eq!(out[127], 0xdc01);
        assert_eq!(next(&mut out), 4);
        assert_eq!(&out[..4], &[13, 13, 13, 66]);
        assert_eq!(next(&mut out), 0);
    }

    #[test]
    fn retention_uses_exact_utf16_and_a_bounded_prefix() {
        let rows = [&[65][..], &[0xd800][..], &[65, 0][..]];
        for empty in [&[][..], &[9, 10, 13, 32], &vec![65; TEXT_LIMIT + 1]] {
            assert_eq!(retention(empty, rows.into_iter(), 5).capacity, 0);
        }
        assert_eq!(retention(&vec![65; TEXT_LIMIT], rows.into_iter(), i32::MAX).capacity, 50);
        assert_eq!(retention(&[0x3000], rows.into_iter(), i32::MIN).capacity, 1);
        assert_eq!(retention(&[0xd800], rows.into_iter(), 3).duplicate, 1);
        assert_eq!(retention(&[65, 0], rows.into_iter(), 5).duplicate, 2);
        assert_eq!(retention(&[65], rows.into_iter(), 1).duplicate, usize::MAX);
    }

    #[test]
    fn hold_boundary_wrapping_ticks_and_delayed_history() {
        let mut s = Selection::default();
        let start = u64::MAX - 1;
        s.begin(start, usize::MAX, false);
        assert_eq!((s.index, s.count), (50, 50));
        assert_eq!(s.tick(start.wrapping_add(359), true), Effect::None);
        s.refresh(3, true);
        assert_eq!(s.tick(start.wrapping_add(360), true), Effect::Show);
        s.refresh(0, false);
        assert_eq!((s.index, s.count), (0, 3));
        assert_eq!(s.tick(start.wrapping_add(30_000), true), Effect::None);
        assert_eq!(s.tick(start.wrapping_add(30_001), true), Effect::Cancel);
        assert_eq!(s.release_v(false), Effect::None);
    }

    #[test]
    fn accumulated_wheel_delta_cannot_overflow_or_leak_to_next_press() {
        let mut s = Selection::default();
        s.begin(0, 7, false);
        assert_eq!(s.tick(360, true), Effect::Show);
        assert_eq!(s.wheel(119, true), Effect::None);
        assert_eq!(s.wheel(i32::MAX, true), Effect::Show);
        assert_eq!(s.wheel_remainder, 6);
        assert_eq!(s.release_v(true), Effect::None);
        assert_eq!(s.press_v(true), Effect::Show);
        assert_eq!(s.wheel_remainder, 0);
        assert_eq!(s.wheel(-119, true), Effect::None);
        s.wheel(i32::MIN, true);
        assert_eq!(s.wheel_remainder, -7);
    }

    #[test]
    fn commit_once_in_either_release_order() {
        for ctrl_first in [false, true] {
            let mut s = Selection::default();
            s.begin(0, 1, true);
            assert_eq!(s.tick(360, true), Effect::Show);
            assert_eq!(s.press_v(true), Effect::None);
            if ctrl_first {
                assert_eq!(s.release_ctrl(), Effect::None);
                assert_eq!(s.release_v(false), Effect::Insert);
            } else {
                assert_eq!(s.release_v(true), Effect::None);
                assert_eq!(s.release_ctrl(), Effect::Insert);
            }
            assert_eq!(s.release_ctrl(), Effect::None);
            assert_eq!(s.release_v(false), Effect::None);
        }
    }
}

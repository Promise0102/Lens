//! Decisions for sampled reminders and visibility leases shared by all monitors.
//! No device or playback calls. A blocked battery alert is eligible again on
//! the next fresh sample and a disappearing device is not evidence of a charge.
use super::{
    Bytes, Text, clipped,
    content::{Output, wide},
};
use std::collections::BTreeMap;
type Device = (u32, usize);
#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Stage {
    None,
    Low,
    Critical,
}
#[derive(Default)]
pub struct Battery {
    warned: BTreeMap<Device, Stage>,
    next: u64,
    retries: u32,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_notice_battery_new() -> *mut Battery {
    Box::into_raw(Box::default())
}
/// # Safety
/// The session's single owner releases its state once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_notice_battery_drop(s: *mut Battery) {
    if !s.is_null() {
        drop(unsafe { Box::from_raw(s) })
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_notice_battery_due(s: &Battery, now: u64) -> bool {
    now >= s.next
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_notice_battery_sample(s: &mut Battery, now: u64, pending: bool) -> bool {
    if pending && s.retries < 5 {
        s.retries += 1;
        s.next = now.wrapping_add(1000);
        return false;
    }
    s.retries = 0;
    s.next = now.wrapping_add(60000);
    !pending
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_notice_battery_stage(
    s: &mut Battery,
    kind: u32,
    id: usize,
    percent: i32,
    charging: bool,
) -> Stage {
    let key = (kind, id);
    if charging || (25..=100).contains(&percent) {
        s.warned.remove(&key);
        return Stage::None;
    }
    if !(0..=100).contains(&percent) {
        return Stage::None;
    }
    if percent >= 15
        && let Some(old) = s.warned.get_mut(&key)
    {
        *old = Stage::Low
    }
    if percent > 20 {
        return Stage::None;
    }
    let stage = if percent <= 10 {
        Stage::Critical
    } else {
        Stage::Low
    };
    if s.warned.get(&key).is_some_and(|old| *old >= stage) {
        Stage::None
    } else {
        stage
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_notice_battery_shown(s: &mut Battery, kind: u32, id: usize, critical: bool) {
    s.warned.insert(
        (kind, id),
        if critical {
            Stage::Critical
        } else {
            Stage::Low
        },
    );
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_notice_battery_text(
    name: Text,
    percent: i32,
    critical: bool,
    english: bool,
    out: Output,
) -> u32 {
    let title = match (critical, english) {
        (true, true) => "Critically low battery",
        (true, false) => "外设电量严重不足",
        (false, true) => "Low peripheral battery",
        (false, false) => "外设电量低",
    };
    let mut body = wide(&format!("{percent}%  ·  "));
    body.extend_from_slice(clipped(name.view(), 80));
    out.put(&wide(title), &body);
    3000
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_notice_countdown_text(title: Bytes, english: bool, out: Output) {
    let title = match (title.string(), english) {
        ("", true) => "Countdown",
        ("", false) => "倒数日",
        (s, _) => s,
    };
    out.put(
        &wide(title),
        &wide(if english {
            "Today is the target date."
        } else {
            "今天是目标日。"
        }),
    );
}
#[repr(C)]
pub struct Style {
    icon: Bytes,
    duration: u32,
    immediate: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_notice_reminder(kind: u32, style: Bytes) -> Style {
    let icon = [
        "water",
        "stand",
        "sleep",
        "severe",
        "rain",
        "temperature",
        "off-work",
    ]
    .get(kind as usize)
    .copied()
    .unwrap_or_default();
    let immediate = icon == "off-work" && style.string() == "countdown";
    Style {
        icon: Bytes::new(icon),
        duration: if immediate { 8000 } else { 10000 },
        immediate,
    }
}
#[repr(C)]
#[derive(Default)]
pub struct Lease {
    viewers: u32,
    played: bool,
}
#[repr(u32)]
#[derive(PartialEq, Debug)]
pub enum Visibility {
    None,
    Start,
    Stop,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_notice_lease(s: &mut Lease, visible: bool) -> Visibility {
    if visible {
        s.viewers = s.viewers.saturating_add(1);
        if s.viewers == 1 && !s.played {
            s.played = true;
            return Visibility::Start;
        }
    } else if s.viewers != 0 {
        s.viewers -= 1;
        if s.viewers == 0 {
            return Visibility::Stop;
        }
    }
    Visibility::None
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_notice_position(
    last: u32,
    duration: u32,
    elapsed: u64,
    fallback: bool,
    finished: bool,
    actual: u32,
    known: bool,
) -> u32 {
    if fallback {
        elapsed.min(duration as u64) as u32
    } else if finished {
        duration
    } else if known {
        last.max(actual.min(duration))
    } else {
        last
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mirrors_may_stop_once_without_restarting() {
        let mut lease = Lease::default();
        for (on, want) in [
            (true, Visibility::Start),
            (true, Visibility::None),
            (false, Visibility::None),
            (false, Visibility::Stop),
            (false, Visibility::None),
            (true, Visibility::None),
        ] {
            assert_eq!(lens_notice_lease(&mut lease, on), want);
        }
        assert_eq!(
            lens_notice_position(300, 500, 0, false, false, 200, true),
            300
        );
        assert_eq!(
            lens_notice_position(300, 500, 600, true, true, 0, false),
            500
        );
    }
    #[test]
    fn blocked_warns_again_and_recharge_rearms_both_thresholds() {
        let mut s = Battery::default();
        for (percent, want, shown) in [
            (20, Stage::Low, false),
            (20, Stage::Low, true),
            (10, Stage::Critical, true),
            (-1, Stage::None, false),
            (101, Stage::None, false),
            (10, Stage::None, false),
            (15, Stage::None, false),
            (10, Stage::Critical, true),
            (25, Stage::None, false),
            (18, Stage::Low, true),
        ] {
            let level = lens_notice_battery_stage(&mut s, 0, 1, percent, false);
            assert_eq!(level, want);
            if shown {
                lens_notice_battery_shown(&mut s, 0, 1, level == Stage::Critical)
            }
        }
    }
}

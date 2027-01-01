//! Visibility decisions for a single desktop. The Windows adapter supplies
//! observed state, confirms completed changes and schedules the next wake.

mod session;
mod worker;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Preferences {
    pub(crate) enabled: bool,
    pub(crate) auto_hide: bool,
    pub(crate) delay: i32,
    pub(crate) show_on_input: bool,
    pub(crate) manual: bool,
}

#[repr(C)]
#[derive(Default)]
pub struct Observation {
    available: bool,
    visible: bool,
    input_known: bool,
    fullscreen: bool,
    now: u32,
    last_input: u32,
    x: i32,
    y: i32,
}

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    None,
    HideAuto,
    RestoreAuto,
    HideManual,
    ShowManual,
    RestoreOnStop,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Policy {
    settings: Preferences,
    auto_hidden: bool,
    hidden_at: u32,
    input_at_hide: u32,
    x_at_hide: i32,
    y_at_hide: i32,
}

#[repr(C)]
#[derive(Default)]
pub struct Click {
    target: usize,
    x: i32,
    y: i32,
    time: u32,
}

const _: () = {
    assert!(size_of::<Preferences>() == 12);
    assert!(size_of::<Observation>() == 20);
    assert!(size_of::<Policy>() == 32);
    assert!(
        size_of::<Click>()
            == if cfg!(target_pointer_width = "64") {
                24
            } else {
                16
            }
    );
};

#[unsafe(no_mangle)]
pub extern "C" fn lens_icons_valid(p: &Preferences) -> bool {
    (3..=60).contains(&p.delay)
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_icons_visible(change: Change) -> bool {
    matches!(
        change,
        Change::RestoreAuto | Change::ShowManual | Change::RestoreOnStop
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_icons_configure(p: &mut Policy, next: Preferences) -> bool {
    if !lens_icons_valid(&next) {
        return false;
    }
    p.settings = next;
    if !next.enabled {
        p.auto_hidden = false;
    }
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_icons_attached(p: &Policy, o: &Observation) -> Change {
    if p.settings.enabled && p.settings.manual && o.available && o.visible {
        Change::HideManual
    } else {
        Change::None
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_icons_toggle(p: &Policy, o: &Observation) -> Change {
    match (p.settings.enabled && o.available, o.visible) {
        (false, _) => Change::None,
        (true, true) => Change::HideManual,
        (true, false) => Change::ShowManual,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_icons_tick(p: &mut Policy, o: &Observation) -> Change {
    if !p.settings.enabled || !o.available {
        return Change::None;
    }
    if o.visible {
        p.auto_hidden = false;
    }
    if !p.settings.auto_hide || !o.input_known {
        return Change::None;
    }
    // GetTickCount and LASTINPUTINFO share the wrapping DWORD clock.
    let idle = o.now.wrapping_sub(o.last_input);
    if o.visible && !o.fullscreen && idle >= p.settings.delay as u32 * 1000 {
        Change::HideAuto
    } else if p.auto_hidden
        && p.settings.show_on_input
        && o.last_input != p.input_at_hide
        && idle <= o.now.wrapping_sub(p.hidden_at)
    {
        Change::RestoreAuto
    } else {
        Change::None
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_icons_input(p: &Policy, o: &Observation, button: bool) -> Change {
    if p.settings.enabled
        && o.available
        && !o.visible
        && p.auto_hidden
        && p.settings.show_on_input
        && (button || (o.x, o.y) != (p.x_at_hide, p.y_at_hide))
    {
        Change::RestoreAuto
    } else {
        Change::None
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_icons_stop(o: &Observation) -> Change {
    if o.available && !o.visible {
        Change::RestoreOnStop
    } else {
        Change::None
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_icons_confirm(p: &mut Policy, change: Change, o: &Observation) {
    if change == Change::None || !o.available || o.visible != lens_icons_visible(change) {
        return;
    }
    p.auto_hidden = change == Change::HideAuto;
    match change {
        Change::HideAuto => {
            p.hidden_at = o.now;
            p.input_at_hide = o.last_input;
            (p.x_at_hide, p.y_at_hide) = (o.x, o.y);
        }
        Change::HideManual => p.settings.manual = true,
        Change::ShowManual => p.settings.manual = false,
        _ => {}
    }
}

/// Zero means no timer. A due hide must still yield one message-loop turn.
#[unsafe(no_mangle)]
pub extern "C" fn lens_icons_next_wake(p: &Policy, o: &Observation) -> u32 {
    if !p.settings.enabled || !p.settings.auto_hide || !o.available {
        return 0;
    }
    if !o.visible {
        return if p.auto_hidden && p.settings.show_on_input {
            500
        } else {
            0
        };
    }
    if !o.input_known || o.fullscreen {
        return 1000;
    }
    (p.settings.delay as u32 * 1000)
        .saturating_sub(o.now.wrapping_sub(o.last_input))
        .max(1)
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_icons_press(
    click: &mut Click,
    target: usize,
    blank: bool,
    x: i32,
    y: i32,
    now: u32,
    interval: u32,
    half_width: i32,
    half_height: i32,
) -> bool {
    let matched = blank
        && target != 0
        && target == click.target
        && now.wrapping_sub(click.time) <= interval
        && i64::from(x.abs_diff(click.x)) <= i64::from(half_width)
        && i64::from(y.abs_diff(click.y)) <= i64::from(half_height);
    if matched || !blank || target == 0 {
        click.target = 0;
    } else {
        *click = Click {
            target,
            x,
            y,
            time: now,
        };
    }
    matched
}

/// Relative to PageCommand::IconsEnable. Reset preserves the user's
/// manually hidden state and the independent module switch.
#[unsafe(no_mangle)]
pub extern "C" fn lens_icons_edit(p: &mut Preferences, command: i32) -> bool {
    match command {
        0 | 1 => p.enabled = command == 0,
        2 | 3 => p.auto_hide = command == 2,
        4 | 5 => p.show_on_input = command == 4,
        6 => {
            p.auto_hide = false;
            p.delay = 5;
            p.show_on_input = true;
        }
        7..=64 => p.delay = command - 7 + 3,
        _ => return false,
    }
    true
}

#[test]
fn delay_range_and_reset_preserve_independent_ownership() {
    let mut p = Preferences {
        enabled: true,
        auto_hide: true,
        delay: 60,
        show_on_input: false,
        manual: true,
    };
    for index in 7..=64 {
        assert!(lens_icons_edit(&mut p, index));
        assert_eq!(p.delay, index - 4);
    }
    assert!(!lens_icons_edit(&mut p, 65));
    assert!(lens_icons_edit(&mut p, 6));
    assert!(p.manual && p.enabled && !p.auto_hide && p.show_on_input && p.delay == 5);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ownership_requires_confirmation_and_a_new_input_even_across_rollover() {
        let mut p = Policy {
            settings: Preferences {
                enabled: true,
                auto_hide: true,
                delay: 3,
                show_on_input: true,
                manual: false,
            },
            auto_hidden: false,
            hidden_at: 0,
            input_at_hide: 0,
            x_at_hide: 0,
            y_at_hide: 0,
        };
        let mut o = Observation {
            available: true,
            visible: true,
            input_known: true,
            last_input: 0u32.wrapping_sub(3000),
            ..Observation::default()
        };
        assert_eq!(lens_icons_tick(&mut p, &o), Change::HideAuto);
        lens_icons_confirm(&mut p, Change::HideAuto, &o);
        assert!(!p.auto_hidden);
        o.visible = false;
        lens_icons_confirm(&mut p, Change::HideAuto, &o);
        assert_eq!(lens_icons_tick(&mut p, &o), Change::None);
        assert_eq!(lens_icons_next_wake(&p, &o), 500);
        o.now = 1;
        o.last_input = 1;
        assert_eq!(lens_icons_tick(&mut p, &o), Change::RestoreAuto);
        o.visible = true;
        lens_icons_tick(&mut p, &o);
        assert!(!p.auto_hidden);
    }

    #[test]
    fn coordinate_extremes_and_inclusive_click_window() {
        let mut c = Click::default();
        assert!(!lens_icons_press(
            &mut c,
            2,
            true,
            i32::MIN,
            0,
            u32::MAX,
            1,
            2,
            2
        ));
        assert!(!lens_icons_press(&mut c, 2, true, i32::MAX, 0, 0, 1, 2, 2));
        assert!(lens_icons_press(
            &mut c,
            2,
            true,
            i32::MAX - 2,
            2,
            1,
            1,
            2,
            2
        ));
        assert!(!lens_icons_press(
            &mut c,
            2,
            true,
            i32::MAX - 2,
            2,
            1,
            1,
            2,
            2
        ));
    }
}

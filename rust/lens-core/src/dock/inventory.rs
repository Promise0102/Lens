//! Screen numbers in preferences are one-based. A missing bound panel keeps
//! its identity in settings while the bar temporarily moves to the primary.
use super::{ABSENT, View};

#[repr(C)]
struct Monitor {
    identity: View<u16>,
    primary: bool,
}

#[repr(C)]
#[derive(Debug, PartialEq)]
struct Selection {
    display: i32,
    bind: usize,
    count: usize,
}

/// # Safety
/// All UTF-16 descriptors are borrowed from the host for this call only.
/// When supplied, targets must hold one writable index per monitor.
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_dock_displays(
    inventory: View<Monitor>,
    screen: i32,
    identity: View<u16>,
    targets: *mut usize,
) -> Selection {
    let monitors = inventory.slice();
    let primary = monitors.iter().position(|m| m.primary).unwrap_or(0);
    let legacy = screen > 0 && identity.len == 0;
    let selected = if screen <= 0 {
        None
    } else if legacy {
        (screen as usize <= monitors.len()).then_some(screen as usize - 1)
    } else {
        monitors
            .iter()
            .position(|m| m.identity.slice() == identity.slice())
    };
    let display = match screen {
        ..0 => (primary + 1) as i32,
        0 => 0,
        _ => selected.map_or_else(
            || screen.max(monitors.len() as i32 + 1).min(64),
            |n| (n + 1) as i32,
        ),
    };
    let count = if screen == 0 {
        monitors.len()
    } else {
        usize::from(!monitors.is_empty())
    };
    if count > 0 && !targets.is_null() {
        // SAFETY: count never exceeds the inventory length.
        let out = unsafe { std::slice::from_raw_parts_mut(targets, count) };
        if screen == 0 {
            for (index, slot) in out.iter_mut().enumerate() {
                *slot = index;
            }
            out.swap(0, primary);
        } else {
            out[0] = selected.unwrap_or(primary);
        }
    }
    Selection {
        display,
        bind: if legacy {
            selected.unwrap_or(ABSENT)
        } else {
            ABSENT
        },
        count,
    }
}

/// # Safety
/// Both lists, including UTF-16 identities, remain readable until return.
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_dock_screen_choice(
    previous: View<Monitor>,
    current: View<Monitor>,
    screen: i32,
) -> bool {
    if screen == 0 {
        return true;
    }
    if !(1..=64).contains(&screen) {
        return false;
    }
    let index = screen as usize - 1;
    previous
        .slice()
        .get(index)
        .zip(current.slice().get(index))
        .is_some_and(|(a, b)| a.identity.slice() == b.identity.slice())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn span<T>(list: &[T]) -> View<T> {
        View {
            data: list.as_ptr(),
            len: list.len(),
        }
    }
    #[test]
    fn settings_and_targets_match_legacy_monitor_projection() {
        let ids: Vec<[u16; 1]> = (1..=67).map(|n| [n]).collect();
        for n in 0usize..=66 {
            for primary in [0, n / 2, n.saturating_sub(1_usize), n] {
                let inventory: Vec<_> = ids[..n]
                    .iter()
                    .enumerate()
                    .map(|(i, id)| Monitor {
                        identity: span(id),
                        primary: i == primary,
                    })
                    .collect();
                let first = inventory.iter().position(|m| m.primary).unwrap_or(0) + 1;
                for screen in [-1, 0, 1, 2, 32, 64] {
                    for id in [&[][..], &ids[0][..], &ids[n / 2][..], &ids[n][..]] {
                        let selected = if screen <= 0 {
                            0
                        } else if id.is_empty() {
                            if screen <= n as i32 { screen } else { 0 }
                        } else {
                            inventory
                                .iter()
                                .position(|m| m.identity.slice() == id)
                                .map_or(0, |i| i as i32 + 1)
                        };
                        let mut expected: Vec<_> = (0..n).collect();
                        if n > 0 {
                            if screen == 0 {
                                expected.swap(0, first - 1);
                            } else {
                                expected = vec![if selected == 0 {
                                    first - 1
                                } else {
                                    selected as usize - 1
                                }];
                            }
                        }
                        let display = if screen < 0 {
                            first as i32
                        } else if screen > 0 && selected == 0 {
                            64.min(screen.max(n as i32 + 1))
                        } else {
                            selected
                        };
                        let mut targets = vec![ABSENT; n];
                        // SAFETY: test arrays remain alive and disjoint.
                        let result = unsafe {
                            lens_dock_displays(
                                span(&inventory),
                                screen,
                                span(id),
                                targets.as_mut_ptr(),
                            )
                        };
                        assert_eq!(result.display, display);
                        assert_eq!(
                            result.bind,
                            if selected > 0 && id.is_empty() {
                                selected as usize - 1
                            } else {
                                ABSENT
                            }
                        );
                        assert_eq!(&targets[..result.count], expected);
                    }
                }
            }
        }
    }
    #[test]
    fn stale_monitor_click_requires_same_identity() {
        let prior = [Monitor {
            identity: span(&[1]),
            primary: true,
        }];
        let new = [Monitor {
            identity: span(&[2]),
            primary: true,
        }];
        // SAFETY: test data remains live.
        unsafe {
            assert!(lens_dock_screen_choice(span(&prior), span(&prior), 1));
            assert!(!lens_dock_screen_choice(span(&prior), span(&new), 1));
            assert!(!lens_dock_screen_choice(span(&prior), span(&[]), 1));
            assert!(lens_dock_screen_choice(span(&prior), span(&[]), 0));
        }
    }
}

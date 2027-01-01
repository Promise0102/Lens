//! Dialog and inline layouts. Only predicates, counters, resource indexes
//! and measured dimensions enter this module. Keep text and URI grants local.

pub(super) fn build(route: i32, state: &[i32]) -> Vec<i32> {
    match (route, state) {
        // Session event, selected mode, requested mode, running, owner active.
        // The bridge retains the actual credentials, result and exception.
        // Ignore repeat requests and callbacks that outlive the dialog.
        (51, &[event, mode @ 0..=2, requested @ 0..=2, running, active]) => {
            let waiting = running != 0;
            let action = match event {
                6 => 1, // clear the match on close
                _ if active == 0 => 0,
                0 if !waiting && requested != mode => 2, // switch tab
                1 if !waiting => 1, // an edited endpoint invalidates the result
                2 if !waiting && mode != 2 => 3, // start
                3 if waiting => 4,  // success
                4 if waiting => 5,  // failed
                5 if waiting => 1,  // cancelled
                _ => 0,
            };
            vec![
                action,
                i32::from(requested == 0),
                i32::from(action == 2 && requested == 1),
            ]
        }
        // PairingMode, running, match ready, existing device, replace, validation.
        (24, &[mode @ 0..=2, running, ready, existing, replace, error]) => {
            let manual = mode == 2;
            let update = !manual && ready != 0 && existing != 0 && replace != 0;
            let save = if running != 0 {
                0
            } else if manual {
                3
            } else if update {
                2
            } else {
                i32::from(ready != 0)
            };
            let mut tree = vec![save, i32::from(update)];
            match mode {
                0 => tree.extend([0, 1]),                // notice, search
                1 => tree.extend([0, 2, 3, 4]),          // host/port, pair
                _ => tree.extend([5, 6, 2, 3, 7, 8, 9]), // manual identity, endpoint, credentials
            }
            if error != 0 {
                tree.push(10);
            }
            if !manual {
                tree.push(11); // live result
                if ready != 0 {
                    if existing != 0 {
                        tree.push(12);
                    }
                    if !update {
                        tree.push(13);
                    }
                    tree.push(9);
                }
            }
            tree
        }
        // Reuse history policy presets. A negative value marks the custom editor.
        (25, [current, presets @ ..]) => {
            let mut options = vec![i32::from(!presets.contains(current))];
            for preset in presets.iter().copied().filter(|v| *v >= 0) {
                options.extend([
                    preset,
                    i32::from(preset == *current),
                    i32::from(preset == 0),
                ]);
            }
            options.extend([-1, options[0], 0]);
            options
        }
        (26, &[custom, valid, nonempty, listed, scanning, count]) => {
            let body = if custom == 0 {
                0
            } else if scanning != 0 {
                1
            } else if count <= 0 {
                2
            } else {
                3
            };
            vec![
                body,
                i32::from(custom == 0 || valid != 0),
                i32::from(custom != 0 && valid != 0 && listed == 0 && scanning == 0),
                i32::from(custom != 0 && nonempty != 0 && valid == 0),
            ]
        }
        // A narrow About dialog uses the link text in place of decorative icons.
        (27, &[width, scale]) => {
            let icons = i64::from(width) * 1000 >= 360 * i64::from(scale.max(1000));
            vec![i32::from(icons), if icons { 10 } else { 6 }, 0, 1, 2]
        }
        (26, &[custom, non_blank]) => vec![i32::from(custom != 0), i32::from(non_blank != 0)],
        (28, &[actionable]) => vec![match actionable {
            -1 => 2400,
            0 => 3500,
            _ => 6500,
        }],
        (28, &[width, line, count, review, density, 0]) => vec![super::feedback::reserve(
            width,
            line,
            count,
            review != 0,
            density,
        )],
        (28, &[visible, bottom, end, padding, required]) => vec![i32::from(
            visible != 0
                && i64::from(end) - i64::from(padding) - i64::from(bottom) >= i64::from(required),
        )],
        (28, &[width, scale, count, review]) => {
            let w = i64::from(width) * 1000;
            let n = i64::from(count.max(0));
            let font = i64::from(scale.clamp(1, 10000));
            let stack = n > 0 && w < 128 * font + (48 * n + 32) * 1000;
            let labels = w >= (160 + 112 * n).max(600) * font;
            let compact = width < 320 || font > 1000 || (!labels && review != 0 && n > 1);
            vec![
                i32::from(stack),
                i32::from(labels),
                i32::from(compact),
                i32::from(w >= 112 * n * font),
            ]
        }
        // FeedbackButtonKind: a failed clipboard copy must not hide saved files.
        (29, &[copy, content, share, trace]) => {
            let mut actions = vec![];
            if copy != 0 {
                actions.push(0);
            }
            if matches!(content, 1 | 3) {
                actions.push(1);
            }
            if content == 2 || (content == 3 && share != 0) {
                actions.push(2);
            }
            if trace != 0 {
                actions.push(3);
            }
            actions
        }
        (29, &[failures, copies]) => {
            let mixed = failures > 0 && copies > 0;
            vec![
                if mixed {
                    0
                } else if failures > 0 {
                    1
                } else {
                    2
                },
                i32::from(copies > 0),
                i32::from(failures == 0),
            ]
        }
        // Tile editor and launcher shortcut actions. Reset targets only the
        // selected tile, Save persists both tiles as one atomic draft.
        (30, &[busy, changed, custom, requester, failed]) => {
            let mut tree = vec![
                i32::from(busy == 0 && custom != 0),
                i32::from(busy == 0 && changed != 0),
            ];
            if requester != 0 {
                tree.push(0);
            } else if failed == 0 {
                tree.push(1);
            }
            if failed != 0 {
                tree.push(2);
            }
            tree
        }
        (30, &[busy, valid, ready, pinned, unchanged, custom, named, hex]) => {
            let reset = valid == 0 || custom != 0 || named != 0 || hex != 0;
            vec![
                i32::from(busy == 0 && reset),
                i32::from(busy == 0 && valid != 0 && ready != 0 && unchanged == 0),
                if pinned == 0 {
                    0
                } else if unchanged != 0 {
                    1
                } else {
                    2
                },
            ]
        }
        (31, &[name, custom, changed, missing, level, tighter, dynamic, sdk]) => {
            let mut tree = vec![i32::from(dynamic != 0 && sdk >= 31)];
            if name != 0 {
                tree.push(0);
            }
            tree.extend([1, 2, 3]);
            if custom != 0 || changed != 0 {
                tree.push(4);
                if custom != 0 && missing != 0 {
                    tree.push(5);
                }
            }
            if level != 0 {
                tree.push(6);
            }
            if tighter != 0 {
                tree.push(7);
            }
            tree
        }
        (31, &[warning, trace, home]) => {
            vec![if warning != 0 {
                i32::from(trace != 0)
            } else if home != 0 {
                2
            } else {
                0
            }]
        }
        // Sync bubble. Never request an image preview after eviction.
        (
            32,
            &[
                outgoing,
                image,
                png,
                chars,
                breaks,
                expanded,
                failed,
                skipped,
                receipt,
                html,
            ],
        ) => {
            let long = image == 0 && (chars > 300 || breaks >= 10);
            let tap = if image != 0 && png != 0 {
                1
            } else if long {
                2
            } else {
                0
            };
            let mut bubble = vec![
                tap,
                if expanded != 0 { i32::MAX } else { 10 },
                if outgoing != 0 { 20 } else { 4 },
                if outgoing != 0 { 4 } else { 20 },
                if outgoing != 0 { 0 } else { 36 },
                if outgoing != 0 { 36 } else { 0 },
                296,
                if failed != 0 {
                    1
                } else if skipped != 0 {
                    2
                } else {
                    0
                },
            ];
            if receipt != 0 {
                bubble.push(0);
            }
            bubble.push(if receipt != 0 { 1 } else { 2 });
            if html != 0 {
                bubble.push(3);
            }
            bubble
        }
        (33, &[outgoing, text, count, trace]) => {
            let mut rows = vec![
                if outgoing != 0 { 0 } else { 1 },
                if text != 0 && count != 0 { 2 } else { 3 },
            ];
            if trace != 0 {
                rows.push(4);
            }
            rows
        }
        // Resend with one target needs a separate confirmation. Clear is the
        // only destructive dialog where the user may opt into pinned rows.
        (34, &[kind, devices, pinned]) => match kind {
            0 => vec![i32::from(devices == 1), if devices == 1 { 3 } else { 0 }],
            1..=3 => vec![
                i32::from(kind == 3),
                i32::from(kind != 2),
                i32::from(kind == 3 && pinned != 0),
            ],
            _ => vec![],
        },
        // Fullscreen previews share the same controls. Keep Close live while
        // decoding. A separate title line frees the entire width for actions.
        (34, &[history, loading, available, width, scale]) => {
            let body = if loading != 0 {
                0
            } else if available != 0 {
                1
            } else {
                2
            };
            let buttons = if history != 0 { 4 } else { 3 };
            let separate =
                (i64::from(width) - 16 - buttons * 48) * 1000 < 96 * i64::from(scale.max(1000));
            let mut bar = vec![body, i32::from(separate), 0]; // close
            if !separate {
                bar.push(1);
            } // inline title
            if history != 0 {
                bar.extend([2, 4, 5]);
            } else {
                bar.extend([3, 6]);
            }
            bar
        }
        // Each diagnostic chip carries the selection to apply on click.
        (35, &[nonempty, levels @ 0..=128, stages @ 0..=256, level, stage]) => {
            let mut chips = vec![i32::from(nonempty != 0)];
            for row in 0..levels {
                chips.extend([0, row, i32::from(level == row), row]);
            }
            for row in -1..stages {
                chips.extend([
                    1,
                    row,
                    i32::from(stage == row),
                    if row == stage { -1 } else { row },
                ]);
            }
            chips
        }
        // The share sheet and transfer strip use the same progress facts.
        (36, &[preparing, sending, name, companion, files, relay, speed]) => {
            let title = if companion != 0 {
                1
            } else if sending != 0 && name != 0 {
                2
            } else if preparing != 0 {
                3
            } else {
                0
            };
            let mut progress = vec![title];
            if sending != 0 {
                progress.push(0);
                if files > 1 {
                    progress.push(1);
                }
                if relay != 0 {
                    progress.push(2);
                }
                progress.push(3);
                if speed != 0 {
                    progress.push(4);
                }
            }
            progress
        }
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::build;

    #[test]
    fn pairing_events_require_a_live_dialog_and_a_single_in_flight_request() {
        assert_eq!(build(51, &[0, 0, 1, 0, 1]), [2, 0, 1]);
        assert_eq!(build(51, &[0, 1, 0, 0, 1]), [2, 1, 0]);
        assert_eq!(build(51, &[0, 1, 1, 0, 1])[0], 0);
        for event in 0..=5 {
            assert_eq!(build(51, &[event, 0, 1, 0, 0])[0], 0);
            assert_eq!(build(51, &[event, 0, 1, 1, 0])[0], 0);
            assert_eq!(
                build(51, &[event, 0, 1, 1, 1])[0],
                [0, 0, 0, 4, 5, 1][event as usize]
            );
        }
        assert_eq!(build(51, &[2, 2, 2, 0, 1])[0], 0);
        assert_eq!(build(51, &[2, 1, 1, 0, 1])[0], 3);
        assert_eq!(build(51, &[6, 0, 1, 1, 0])[0], 1);
    }

    #[test]
    fn pairing_modes_gate_credentials_and_disable_save_in_flight() {
        for mode in 0..3 {
            for flags in 0..32 {
                let flag = |bit: u32| (flags >> bit) & 1;
                let tree = build(24, &[mode, flag(0), flag(1), flag(2), flag(3), flag(4)]);
                let update = mode != 2 && (flags & 14) == 14;
                assert_eq!(tree[0] != 0, flag(0) == 0 && (mode == 2 || flag(1) != 0));
                assert_eq!(tree[0] == 2, flag(0) == 0 && update);
                assert_eq!(tree[0] == 3, flag(0) == 0 && mode == 2);
                assert_eq!(tree[1] != 0, update);
                let rows = &tree[2..];
                assert_eq!(rows.contains(&13), mode != 2 && flag(1) != 0 && !update);
                assert_eq!(rows.contains(&10), flag(4) != 0);
                assert_eq!(rows.contains(&2), mode != 0);
                assert_eq!(rows.contains(&7), mode == 2);
                assert_eq!(rows.contains(&8), mode == 2);
                assert_eq!(rows.contains(&9), mode == 2 || flag(1) != 0);
            }
        }
    }

    #[test]
    fn custom_options_survive_stale_packages_and_scan() {
        assert_eq!(build(25, &[0, 0, 30]), [0, 0, 1, 1, 30, 0, 0, -1, 0, 0]);
        assert_eq!(build(25, &[42, 0, 30]), [1, 0, 0, 1, 30, 0, 0, -1, 1, 0]);
        assert_eq!(build(26, &[1, 1, 1, 0, 1, 1]), [1, 1, 0, 0]);
        assert_eq!(build(26, &[1, 1, 1, 0, 0, 0]), [2, 1, 1, 0]);
        assert_eq!(build(26, &[1, 0, 1, 0, 0, 1]), [3, 0, 0, 1]);
        assert_eq!(build(26, &[0, 0, 1, 0, 0, 1]), [0, 1, 0, 0]);
        assert_eq!(build(26, &[1, 0]), [1, 0]);
    }

    #[test]
    fn feedback_prefers_controls_over_decoration_and_preserves_recovery() {
        assert_eq!(build(27, &[360, 1000])[0], 1);
        assert_eq!(build(27, &[360, 1500])[0], 0);
        assert_eq!(build(28, &[320, 1800, 4, 1]), [1, 0, 1, 0]);
        assert_eq!(build(28, &[900, 1000, 2, 0]), [0, 1, 0, 1]);
        assert_eq!(build(28, &[1, 640, 900, 110, 150]), [1]);
        assert_eq!(build(28, &[1, 641, 900, 110, 150]), [0]);
        assert!(build(28, &[1])[0] > build(28, &[0])[0]);
        assert_eq!(build(29, &[1, 3, 1, 1]), [0, 1, 2, 3]);
        assert_eq!(build(29, &[0, 3, 0, 0]), [1]);
        assert_eq!(build(29, &[1, 1]), [0, 1, 0]);
        assert_eq!(build(29, &[0, 1]), [2, 1, 1]);
    }

    #[test]
    fn shortcut_and_tile_actions_cannot_race_an_active_save() {
        assert_eq!(build(30, &[1, 1, 1, 1, 1]), [0, 0, 0, 2]);
        assert_eq!(build(30, &[0, 1, 1, 0, 0]), [1, 1, 1]);
        assert_eq!(build(30, &[0, 1, 1, 1, 0, 0, 1, 0]), [1, 1, 2]);
        assert_eq!(build(30, &[1, 1, 1, 1, 0, 0, 1, 0]), [0, 0, 2]);
        assert_eq!(build(30, &[0, 1, 1, 1, 1, 0, 1, 0]), [1, 0, 1]);
        assert_eq!(build(30, &[0, 0, 1, 0, 0, 0, 0, 0]), [1, 0, 0]);
    }

    #[test]
    fn restore_warnings_override_home_notices_and_surface_missing_apps() {
        assert_eq!(build(31, &[1, 1, 1]), [1]);
        assert_eq!(build(31, &[1, 0, 1]), [0]);
        assert_eq!(build(31, &[0, 1, 1]), [2]);
        assert_eq!(
            build(31, &[1, 1, 0, 1, 1, 1, 1, 31]),
            [1, 0, 1, 2, 3, 4, 5, 6, 7]
        );
        assert_eq!(build(31, &[0, 0, 0, 1, 0, 0, 1, 30]), [0, 1, 2, 3]);
    }

    #[test]
    fn evicted_images_do_not_expand_as_text_and_history_clear_requires_opt_in() {
        assert_eq!(build(32, &[1, 1, 0, 301, 10, 0, 0, 0, 0, 0])[0], 0);
        assert_eq!(build(32, &[1, 1, 1, 0, 0, 0, 0, 0, 0, 0])[0], 1);
        assert_eq!(build(32, &[0, 0, 0, 300, 9, 0, 0, 0, 0, 0])[0], 0);
        assert_eq!(
            build(32, &[0, 0, 0, 300, 10, 1, 1, 0, 1, 1]),
            [2, i32::MAX, 4, 20, 36, 0, 296, 1, 0, 1, 3]
        );
        assert_eq!(build(33, &[1, 1, 1, 1]), [0, 2, 4]);
        assert_eq!(build(34, &[1, 1, 0, 180, 2000]), [0, 1, 0, 2, 4, 5]);
        assert_eq!(build(34, &[0, 0, 0, 360, 1000]), [2, 0, 0, 1, 3, 6]);
        assert_eq!(build(34, &[1, 0, 1, 360, 1000]), [1, 0, 0, 1, 2, 4, 5]);
        assert_eq!(build(34, &[0, 1, 0]), [1, 3]);
        assert_eq!(build(34, &[0, 2, 0]), [0, 0]);
        assert_eq!(build(34, &[1, 0, 1])[2], 0);
        assert_eq!(build(34, &[3, 0, 0])[2], 0);
        assert_eq!(build(34, &[3, 0, 1])[2], 1);
    }

    #[test]
    fn selected_stage_toggles_off_and_transfer_progress_omits_unavailable_values() {
        assert_eq!(
            build(35, &[1, 1, 2, 0, 1]),
            [1, 0, 0, 1, 0, 1, -1, 0, -1, 1, 0, 0, 0, 1, 1, 1, -1]
        );
        assert_eq!(build(36, &[0, 1, 1, 0, 4, 1, 1]), [2, 0, 1, 2, 3, 4]);
        assert_eq!(build(36, &[0, 1, 0, 0, 1, 0, 0]), [0, 0, 3]);
        assert_eq!(build(36, &[1, 0, 0, 0, 0, 0, 0]), [3]);
        assert_eq!(build(36, &[0, 0, 0, 1, 0, 0, 0]), [1]);
        for route in 24..=36 {
            assert!(build(route, &[]).is_empty());
        }
    }
}

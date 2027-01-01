//! Secondary page trees. Values on this wire are counts, states and node
//! indices only. The host keeps the actual credentials, text and file grants.

pub(super) fn build(route: i32, input: &[i32]) -> Vec<i32> {
    match (route, input) {
        // History detail: only share a primary payload. A saved download can
        // be copied independently, even when there is no item to preview.
        (7, &[kind, flags]) => {
            let plan = super::controls::history(kind, flags);
            let mut buttons = vec![plan & 7];
            if plan & 7 != 0 {
                buttons.push(0);
                if plan & 16 != 0 {
                    buttons.push(1);
                }
            }
            if plan & 32 != 0 {
                buttons.push(2);
            }
            if plan & 8 != 0 {
                buttons.push(3);
            }
            buttons.push(4);
            buttons
        }
        (8, &[payload]) => match payload {
            2 => vec![0, 1, 2], // PNG: copy, save, remove
            1 => vec![0, 2],    // text
            _ => vec![2],       // redacted/expired
        },
        (9, &[step, foreground, working, awaiting, notice, failed, devices]) => {
            let back = match (working, awaiting, step) {
                (1, _, _) => 0,     // block while writing
                (_, 1, _) => 1,     // cancel pending picker
                (_, _, 2 | 3) => 2, // return to form
                _ => 3,
            };
            let busy = working != 0 || awaiting != 0;
            let mut nodes = vec![
                back,
                i32::from(foreground != 0 && back != 3),
                i32::from(foreground != 0 && step == 1 && working == 0),
                i32::from(busy),
                i32::from(devices > 0 && failed == 0),
                // Delay the escape hatch to avoid a height jump on prompt launches.
                if back == 1 { 600 } else { 0 },
            ];
            match step {
                3 => nodes.push(0), // restore preview
                2 => nodes.push(1), // unlock
                _ => {
                    if notice != 0 {
                        nodes.push(2);
                    }
                    if failed != 0 {
                        nodes.push(3);
                    }
                    nodes.extend([4, 5]); // open document + export, also below scrim
                }
            }
            nodes
        }
        (10, &[count, filtered, loading, disk, width, scale]) => {
            let empty = count <= 0;
            let body = if !empty || loading != 0 {
                0
            } else if filtered != 0 {
                2
            } else {
                1
            };
            let strip = if filtered == 0 {
                0
            } else if empty {
                1
            } else {
                2
            };
            // A narrow toolbar retains refresh and moves self-check and clear
            // to overflow. The complete diagnostic bundle is always available.
            let narrow = width < 388 || scale > 1250;
            let mut menu = vec![
                body,
                strip,
                i32::from(disk == 0),
                i32::from(narrow),
                i32::from(!empty),
            ];
            if narrow {
                menu.extend([0, 1]);
            }
            menu.extend([2, if filtered != 0 { 4 } else { 3 }, 5]);
            menu
        }
        (
            11,
            &[
                direct,
                relay,
                relay_only,
                endpoint,
                pushing,
                has_host,
                usable,
            ],
        ) => {
            let host = if has_host != 0 {
                0
            } else if usable != 0 {
                1
            } else {
                2
            };
            let mut nodes = vec![
                host,
                i32::from(relay_only == 0),
                i32::from(direct != 0 || relay == 0),
                i32::from(relay != 0),
                i32::from(pushing == 0 && (relay == 0 || endpoint != 0)),
            ];
            // Use the same counted groups as the main settings page.
            nodes.extend([0, 5, 0, 1, 2, 3, 4]); // connection fields
            nodes.extend([1, 0]); // relay controls
            nodes.extend([2, 2, 0, 1]); // upload / download
            nodes.extend([3, 0]); // shortcut
            nodes.extend([4, 3, 0, 1, 2]); // home actions
            nodes
        }
        (12, &[items, events, paused, ack, pending, reconnect, diagnostic]) => {
            let empty = items <= 0 || (events == 0 && items <= 2);
            let mut nodes = vec![
                i32::from(empty),
                i32::from(empty && paused == 0),
                i32::from(paused != 0),
                // Limit following to readers stationed at the newest receipt.
                1,
                i32::from(ack != 0),
                i32::from(pending > 0),
            ];
            if reconnect != 0 {
                if diagnostic != 0 {
                    nodes.push(0);
                }
                nodes.push(1);
            }
            nodes
        }
        (12, &[running, sending, draft]) => {
            vec![i32::from(running != 0 && sending == 0 && draft != 0)]
        }
        (13, &[phase, files, unconfirmed, switch, trace, background]) => {
            // ShareSheetState: loading, load failed, no devices, choose, sending,
            // send failed, companion unavailable, companion failed.
            let mut nodes = vec![
                i32::from(phase != 4),
                i32::from(phase == 5 && unconfirmed != 0),
            ];
            if trace != 0 && matches!(phase, 1 | 5 | 6 | 7) {
                nodes.push(0);
            }
            match phase {
                1 => nodes.extend([1, 2]), // close, reload devices
                2 => nodes.extend([1, 3]), // close, open app
                3 => nodes.push(4),        // cancel
                4 => {
                    nodes.push(4);
                    if background != 0 {
                        nodes.push(5);
                    }
                }
                5 => {
                    nodes.push(1);
                    if switch != 0 {
                        nodes.push(6);
                    }
                    nodes.push(if unconfirmed == 0 {
                        7
                    } else if files != 0 {
                        8
                    } else {
                        9
                    });
                }
                // Files are already committed. Never expose a file retry or
                // device switch, even when an old callback is still present.
                6 => nodes.push(1),
                7 => nodes.extend([1, if unconfirmed != 0 { 9 } else { 10 }]),
                _ => (),
            }
            nodes
        }
        (14, &[phase, status, active, files, file_actions, copy]) => shortcut(
            phase,
            status,
            active != 0,
            files != 0,
            file_actions != 0,
            copy != 0,
        ),
        // ShortcutStatus -> presentation, base timeout in ms. Android extends
        // the timeout per accessibility service preferences.
        (15, &[status, files]) => match status {
            0 if files != 0 => vec![2, 3000],
            0 => vec![0, 900],
            4 => vec![1, 1200],
            _ => vec![3, 0],
        },
        // Only predicates for credential fields cross JNI. A busy export
        // leaves the form mounted, preserving both passwords and selection.
        (
            16,
            &[
                enabled,
                devices,
                settings,
                encrypt,
                has_password,
                confirms,
                same,
            ],
        ) => {
            let encrypted = encrypt != 0;
            let ready = enabled != 0
                && (devices != 0 || settings != 0)
                && (!encrypted || (has_password != 0 && same != 0));
            let hint = if !encrypted {
                0
            } else if confirms != 0 && same == 0 {
                2
            } else {
                1
            };
            vec![i32::from(ready), hint]
        }
        (17, [_, _, _, _, _, _, _, _, preview]) => {
            let mut rows = build(17, &input[..8]);
            if *preview != 0
                && let Some(settings) = rows[2..].iter().position(|&role| role == 2)
            {
                rows.insert(settings + 3, 6);
            }
            rows
        }
        (
            17,
            &[
                failed,
                changes,
                prefs,
                devices,
                matches,
                selected,
                can_apply,
                skipped,
            ],
        ) => {
            let hint = if can_apply != 0 || selected <= 0 || skipped <= 0 {
                0
            } else if prefs != 0 {
                1
            } else {
                2
            };
            let mut rows = vec![hint, i32::from(devices > 0 && selected == devices), 0];
            if failed != 0 && changes != 0 {
                rows.push(1);
            }
            if prefs != 0 {
                rows.push(2);
            }
            if devices > 0 {
                rows.push(3);
                if matches > 0 {
                    rows.push(4);
                }
                rows.push(5);
            }
            rows
        }
        (
            18,
            &[
                device,
                fields,
                session,
                operation,
                same_session,
                same_operation,
            ],
        ) => {
            let mut nodes = vec![i32::from(device != 0 || fields != 0)];
            if session != 0 && same_session == 0 {
                nodes.push(0);
            }
            if operation != 0 && same_operation == 0 {
                nodes.push(1);
            }
            nodes.push(2); // copy the event
            nodes
        }
        // The host maps opaque device IDs to unique slots. Preserve the
        // drag order across background updates and append new devices once.
        (19, [count @ 0..=2_000_000, order @ ..]) => {
            let mut seen = vec![false; *count as usize];
            let mut rows = Vec::with_capacity(seen.len());
            for id in order.iter().copied().chain(0..*count) {
                if let Some(slot) = seen.get_mut(id as usize) {
                    if !*slot {
                        rows.push(id);
                        *slot = true;
                    }
                }
            }
            rows
        }
        // Available space already excludes the IME and cutouts. Place
        // diagnostics in the toolbar only when the error banner will not fit.
        (20, &[width, height, scale, feedback, failed, clear]) => {
            let compact = height < 320;
            let split = compact && width >= 600 && feedback != 0;
            let labels = !compact && i64::from(width) * 1000 >= 296 * i64::from(scale.max(1000));
            let mut tree = vec![
                i32::from(compact),
                i32::from(split),
                i32::from(labels),
                i32::from(!compact && failed != 0),
                if compact { 48 } else { 64 },
            ];
            if compact && failed != 0 {
                tree.push(0);
            }
            if clear != 0 {
                tree.push(1);
            }
            if compact {
                tree.extend([2, 3]);
            }
            tree
        }
        // User refresh takes precedence over a simultaneous filter edit.
        (21, &[initial, manual, filter]) => vec![if initial != 0 {
            0
        } else if manual != 0 {
            2
        } else if filter != 0 {
            1
        } else {
            3
        }],
        (21, &[trigger, loaded, size, first_visible]) => {
            let limit = if trigger == 3 { size.max(loaded) } else { size };
            vec![
                limit,
                i32::from(trigger == 2),
                i32::from(trigger == 1 && first_visible > 0),
            ]
        }
        (21, &[count, last]) => vec![i32::from(count > 0 && last >= 0 && last >= count - 4)],
        // Certificate metadata is read-only. Android keeps the PEM, subject,
        // SANs, dates and TLS identity. Only the presentation state crosses.
        (22, &[before, after, domains, selected]) => {
            let status = if before < 0 {
                1
            } else if after > 0 {
                2
            } else {
                0
            };
            let mut rows = vec![status, 0, 1, 2, 3, 4];
            rows.push(if domains > 0 { 5 } else { 6 });
            if selected != 0 {
                rows.push(7);
            }
            rows
        }
        // RelayTestStatus. Leave space for both labels before putting the host
        // and port on the same line. A test owns its endpoint until completion.
        (23, &[width, scale, status, password, message, can_trace]) => {
            let large = i64::from(width) - 96 < 288 * i64::from(scale.max(1000)) / 1000;
            let mut form = vec![
                i32::from(large),
                i32::from(status == 1),
                i32::from(status == 3 && message != 0 && can_trace != 0),
                0,
                1,
            ];
            if password != 0 {
                form.push(2);
            }
            form.push(3);
            if message != 0 {
                form.push(4);
            }
            form
        }
        _ => vec![],
    }
}

fn shortcut(
    phase: i32,
    status: i32,
    active: bool,
    files: bool,
    file_actions: bool,
    copy: bool,
) -> Vec<i32> {
    // First value is scrim dismissal, remaining values are ShortcutNode ids.
    let mut tree = vec![i32::from(!matches!(phase, 1 | 2))];
    match phase {
        0..=2 => {
            tree.push(0); // progress mark + title
            if phase > 0 {
                tree.push(1);
            } // device
            if phase == 1 {
                tree.extend([10, 11]);
            } // cancel + handoff
            if phase == 2 && active {
                tree.extend([2, 11]);
            } // transfer strip has its own cancel
        }
        3 => tree.extend([3, 10]), // device chooser
        4 => {
            tree.push(4); // result
            match status {
                0 | 4 => {
                    tree.push(5);
                    if !files {
                        tree.push(1);
                    }
                }
                1 => tree.extend([6, 1, 7]),
                2 => tree.extend([5, 8]),
                _ => tree.extend([9, 7]),
            }
            if file_actions {
                tree.push(12);
            }
            if copy {
                tree.push(13);
            }
            if status == 2 {
                tree.push(14);
            }
            if status == 3 || file_actions || matches!(status, 1 | 2) {
                tree.push(15);
            }
            if matches!(status, 1 | 2) {
                tree.push(16);
            }
        }
        5..=7 => tree.extend([17, 15, if phase == 7 { 16 } else { 14 }]),
        _ => return vec![],
    }
    tree
}

#[cfg(test)]
mod tests {
    use super::build;

    #[test]
    fn history_and_sync_only_offer_available_payloads() {
        assert_eq!(build(7, &[0, 0]), [0, 4]);
        assert_eq!(build(7, &[0, 4]), [1, 0, 4]); // partial copy
        assert_eq!(build(7, &[3, 2]), [5, 0, 1, 4]); // primary already resends
        assert_eq!(build(7, &[1, 19]), [2, 0, 1, 2, 3, 4]);
        assert_eq!(build(8, &[0]), [2]);
        assert_eq!(build(8, &[1]), [0, 2]);
        assert_eq!(build(8, &[2]), [0, 1, 2]);
    }

    #[test]
    fn backup_back_policy_covers_in_flight_and_covered_routes() {
        for foreground in 0..=1 {
            let save = build(9, &[1, foreground, 0, 1, 1, 0, 2]);
            assert_eq!(save, [1, foreground, foreground, 1, 1, 600, 2, 4, 5]);
            let writing = build(9, &[1, foreground, 1, 0, 0, 1, 0]);
            assert_eq!(writing, [0, foreground, 0, 1, 0, 0, 3, 4, 5]);
            assert_eq!(
                build(9, &[2, foreground, 0, 0, 1, 1, 0]),
                [2, foreground, 0, 0, 0, 0, 1]
            );
            assert_eq!(
                build(9, &[3, foreground, 0, 0, 1, 1, 0]),
                [2, foreground, 0, 0, 0, 0, 0]
            );
        }
        assert_eq!(build(9, &[0, 1, 0, 0, 0, 0, 2]), [3, 0, 0, 0, 1, 0, 4, 5]);
    }

    #[test]
    fn encrypted_export_requires_matching_non_empty_fields() {
        for mask in 0..128 {
            let f: [i32; 7] = std::array::from_fn(|i| (mask >> i) & 1);
            let ready = f[0] == 1 && f[1] + f[2] > 0 && (f[3] == 0 || f[4] + f[6] == 2);
            let form = build(16, &f);
            assert_eq!(form[0] != 0, ready);
            assert_eq!(form[1] == 2, f[3] == 1 && f[5] == 1 && f[6] == 0);
        }
        assert_eq!(
            build(17, &[1, 1, 1, 2, 1, 2, 1, 1]),
            [0, 1, 0, 1, 2, 3, 4, 5]
        );
        assert_eq!(build(17, &[1, 0, 0, 1, 1, 1, 0, 1]), [2, 1, 0, 3, 4, 5]);
        assert_eq!(build(17, &[1, 0, 1, 0, 0, 0, 1, 0]), [0, 0, 0, 2]);
        assert_eq!(build(17, &[1, 0, 1, 0, 0, 0, 1, 0, 1]), [0, 0, 0, 2, 6]);
        assert_eq!(build(17, &[0, 0, 1, 1, 0, 0, 0, 0, 0]), [0, 0, 0, 2, 3, 5]);
    }

    #[test]
    fn diagnostics_moves_actions_but_keeps_full_export_and_clear() {
        assert_eq!(
            build(10, &[0, 1, 0, 1, 320, 1000]),
            [2, 1, 0, 1, 0, 0, 1, 2, 4, 5]
        );
        assert_eq!(
            build(10, &[0, 0, 1, 1, 600, 1000]),
            [0, 0, 0, 0, 0, 2, 3, 5]
        );
        assert_eq!(
            build(10, &[3, 1, 0, 0, 640, 2000]),
            [0, 2, 1, 1, 1, 0, 1, 2, 4, 5]
        );
        assert_eq!(build(18, &[0, 0, 0, 0, 0, 0]), [0, 2]);
        assert_eq!(build(18, &[1, 1, 1, 1, 0, 1]), [1, 0, 2]);
        assert_eq!(build(18, &[0, 1, 1, 1, 0, 0]), [1, 0, 1, 2]);
    }

    #[test]
    fn no_disabling_the_only_route_or_pushing_an_invalid_endpoint() {
        assert_eq!(build(11, &[0, 1, 1, 1, 0, 0, 1])[..5], [1, 0, 0, 1, 1]);
        assert_eq!(build(11, &[1, 1, 0, 1, 1, 1, 1])[..5], [0, 1, 1, 1, 0]);
        assert_eq!(build(11, &[1, 1, 0, 0, 0, 1, 0])[..5], [0, 1, 1, 1, 0]);
        assert_eq!(build(11, &[1, 0, 0, 0, 0, 1, 0])[..5], [0, 1, 1, 0, 1]);
        assert_eq!(build(19, &[4, 2, -1, 1, 2, i32::MAX]), [2, 1, 0, 3]);
        assert!(build(19, &[i32::MAX]).is_empty());
    }

    #[test]
    fn paused_sessions_do_not_prompt_or_send() {
        assert_eq!(build(12, &[2, 0, 1, 0, 0, 0, 1]), [1, 0, 1, 1, 0, 0]);
        assert_eq!(build(12, &[1, 1, 0, 0, 4, 1, 1]), [0, 0, 0, 1, 0, 1, 0, 1]);
        assert_eq!(build(12, &[3, 0, 0, 1, 0, 1, 0]), [0, 0, 0, 1, 1, 0, 1]);
        for running in 0..=1 {
            for sending in 0..=1 {
                for draft in 0..=1 {
                    assert_eq!(
                        build(12, &[running, sending, draft])[0],
                        running * (1 - sending) * draft
                    );
                }
            }
        }
    }

    #[test]
    fn companion_recovery_never_resends_files_or_switches_target() {
        for mask in 0..32 {
            let state = |phase| {
                build(
                    13,
                    &[
                        phase,
                        mask & 1,
                        (mask >> 1) & 1,
                        (mask >> 2) & 1,
                        (mask >> 3) & 1,
                        (mask >> 4) & 1,
                    ],
                )
            };
            assert_eq!(state(4)[0], 0);
            assert!(state(4)[2..].contains(&4));
            assert!(!state(4)[2..].contains(&0));
            for phase in [6, 7] {
                let tree = state(phase);
                assert_eq!(tree[0], 1);
                assert!(tree[2..].iter().all(|id| matches!(id, 0 | 1 | 9 | 10)));
                assert_eq!(tree[2..].iter().any(|id| matches!(id, 9 | 10)), phase == 7);
            }
        }
        assert_eq!(build(13, &[5, 1, 1, 1, 1, 0]), [1, 1, 0, 1, 6, 8]);
    }

    #[test]
    fn shortcut_commands_follow_transfer_ownership_and_timeout() {
        assert_eq!(build(14, &[1, -1, 0, 0, 0, 0]), [0, 0, 1, 10, 11]);
        assert_eq!(build(14, &[2, -1, 0, 0, 0, 0]), [0, 0, 1]);
        assert_eq!(build(14, &[2, -1, 1, 0, 0, 0]), [0, 0, 1, 2, 11]);
        assert_eq!(build(14, &[4, 2, 0, 0, 0, 0]), [1, 4, 5, 8, 14, 15, 16]);
        assert_eq!(build(14, &[4, 3, 0, 1, 1, 1]), [1, 4, 9, 7, 12, 13, 15]);
        assert_eq!(build(15, &[0, 0]), [0, 900]);
        assert_eq!(build(15, &[0, 1]), [2, 3000]);
        assert_eq!(build(15, &[4, 0]), [1, 1200]);
        for status in 1..=3 {
            assert_eq!(build(15, &[status, 1]), [3, 0]);
        }
    }

    #[test]
    fn composer_retains_send_and_retry_after_ime_resize() {
        assert_eq!(
            build(20, &[600, 240, 1000, 1, 1, 1]),
            [1, 1, 0, 0, 48, 0, 1, 2, 3]
        );
        assert_eq!(build(20, &[360, 640, 2000, 1, 1, 0]), [0, 0, 0, 1, 64]);
        assert_eq!(build(20, &[360, 640, 1000, 0, 0, 1]), [0, 0, 1, 0, 64, 1]);
    }

    #[test]
    fn reload_priority_and_pagination_depth() {
        assert_eq!(build(21, &[1, 1, 1]), [0]);
        assert_eq!(build(21, &[0, 1, 1]), [2]);
        assert_eq!(build(21, &[0, 0, 1]), [1]);
        assert_eq!(build(21, &[0, 0, 0]), [3]);
        assert_eq!(build(21, &[1, 92, 40, 7]), [40, 0, 1]);
        assert_eq!(build(21, &[2, 92, 40, 7]), [40, 1, 0]);
        assert_eq!(build(21, &[3, 92, 40, 7]), [92, 0, 0]);
        assert_eq!(build(21, &[1, -1]), [0]);
        assert_eq!(build(21, &[40, 35]), [0]);
        assert_eq!(build(21, &[40, 36]), [1]);
    }

    #[test]
    fn certificate_boundaries_and_relay_controls() {
        assert_eq!(build(22, &[0, 0, 0, 0]), [0, 0, 1, 2, 3, 4, 6]);
        assert_eq!(build(22, &[-1, -1, 2, 1]), [1, 0, 1, 2, 3, 4, 5, 7]);
        assert_eq!(build(22, &[1, 1, 1, 0]), [2, 0, 1, 2, 3, 4, 5]);
        assert_eq!(build(23, &[320, 1000, 0, 0, 0, 0]), [1, 0, 0, 0, 1, 3]);
        assert_eq!(
            build(23, &[400, 1000, 1, 1, 1, 1]),
            [0, 1, 0, 0, 1, 2, 3, 4]
        );
        assert_eq!(
            build(23, &[600, 2000, 3, 1, 1, 1]),
            [1, 0, 1, 0, 1, 2, 3, 4]
        );
    }
}

//! Long list plans carry only numeric metadata. Android retains the actual
//! payloads, text layout, thumbnails and stable keys for focus and recycling.
use super::{Panel, Rect, color, controls, mix, pages, sheets, views};

// Keep filter labels and the search input legible. The strip scrolls across
// on narrow displays and the header leaves at least 40% for results/feedback.
pub(super) fn history_controls(input: &[i32]) -> Vec<i32> {
    let &[width, scale] = input else {
        return vec![];
    };
    let scale = scale.clamp(1000, 1600);
    vec![
        48,
        if width < 300 { 4 } else { 8 },
        16,
        (252 * scale / 1000).min(400),
        (220 * scale / 1000).min(336),
        60,
    ]
}

// Numeric resources for all rows of one visible feed. Native text shaping
// and image loading never send a label, payload, path or URI to this API.
pub(super) fn feed(input: &[i32]) -> Vec<i32> {
    let &[width, scale] = input else {
        return vec![];
    };
    let compact = i64::from(width) * 1000 < 360 * i64::from(scale.max(1000));
    vec![
        600,
        16,
        14,
        48,
        20, // max width, card radius, inset, action target, icon
        15,
        12,
        11,
        14,
        13, // title, detail, caption, preview and group labels (sp)
        4,
        8,
        12,
        10,
        28, // line & section spacing, text insets, spinner
        22,
        18,
        10,
        12,
        48, // disclosure, file art, gap, corner, row min height
        i32::from(compact),
        3,
        8,
        14,
        10, // stacked file details, captions, avatar gap and bubble inset
        16,
        6,
        20,
        13,
        24, // message sp, label gap, top corner, code icon, empty pad
        100,
        220,
        120,
        720,
        16, // image min/max/loading height, decode limit in px, avatar icon
        5,
        2,
        12,
        8,
        28, // caption gap, status gap, side padding, avatar gap and size
        96,
        64, // required fresh pull and busy rebound distance
    ]
}

/// A single scroll axis per history sheet. Keep the commands above large
/// bodies so copying an entire transcript never requires loading its tail.
/// Only the number of virtual rows crosses the bridge, never a body or URI.
pub(super) fn details(input: &[i32]) -> Vec<i32> {
    let &[
        kind @ 0..=3,
        text @ 0..=3,
        preview,
        blocks,
        length,
        files,
        omitted,
        has_uri,
        expired,
        scale,
    ] = input
    else {
        return vec![];
    };
    let body = match (kind, text) {
        (0, 0) => 0, // waiting; a preview is deliberately not selectable
        (0, 1 | 2) if blocks > 0 => 1,
        (0, _) => 2, // lost or invalid
        (2, _) => 3,
        _ => 4,
    };
    let count = match body {
        1 => blocks,
        4 => files.max(0),
        _ => 0,
    };
    let before = match body {
        1 => count > 1 || length > 320,
        4 => count > if scale > 1200 { 2 } else { 4 },
        _ => false,
    };
    // Body, virtual count, command edge, image height (dp), followed by a
    // compact list of non-repeated content rows. All file names stay lazy.
    let mut result = vec![body, count, i32::from(before), 180];
    match body {
        0 => {
            result.push(0); // loading
            if preview != 0 {
                result.push(1);
            }
        }
        1 if text == 2 => result.push(2), // partial text warning
        2 => result.push(3),              // unavailable
        3 => {
            result.push(if files > 0 && has_uri != 0 { 4 } else { 5 });
            if files > 0 {
                result.push(if expired != 0 { 7 } else { 6 });
            }
        }
        4 if omitted > 0 => result.push(8), // always below virtual items
        _ => {}
    }
    result
}

#[test]
fn history_sheet_never_promotes_a_preview_or_eagerly_allocates_file_rows() {
    let plan = |kind, text, blocks, files, omitted| {
        details(&[kind, text, 1, blocks, 20, files, omitted, 1, 1, 1400])
    };
    assert_eq!(plan(0, 0, 9, 0, 0), [0, 0, 0, 180, 0, 1]);
    assert_eq!(plan(0, 1, 1, 0, 0), [1, 1, 0, 180]);
    assert_eq!(plan(0, 2, 6, 0, 0), [1, 6, 1, 180, 2]);
    assert_eq!(plan(0, 3, 6, 0, 0), [2, 0, 0, 180, 3]);
    assert_eq!(plan(2, 0, 0, 0, 0), [3, 0, 0, 180, 5]);
    assert_eq!(plan(2, 0, 0, 1, 0), [3, 0, 0, 180, 4, 7]);
    assert_eq!(plan(3, 0, 0, 100_000, 2), [4, 100_000, 1, 180, 8]);
    assert!(details(&[]).is_empty());
}

/// Compile one input bar and all enabled states per configuration. Typing
/// requires no host/native calls and never sends the draft across this wire.
pub(super) fn composer(input: &[i32]) -> Vec<i32> {
    let &[width, scale] = input else {
        return vec![];
    };
    let compact = i64::from(width) * 1000 < 320 * i64::from(scale.max(1000));
    let mut plan = vec![
        if compact { 4 } else { 8 },
        10,
        if compact { 3 } else { 6 }, // outer, vertical, gap
        48,
        24,
        20, // hit target, corner, send art
        if compact { 10 } else { 16 },
        12,
        16,
        1,
        4, // field padding, type, lines
    ];
    for flags in 0..8 {
        let running = flags & 1;
        let can_send = pages::build(12, &[running, (flags >> 1) & 1, flags >> 2])[0];
        plan.push(running | (can_send << 1));
    }
    plan
}

#[test]
fn composer_keeps_native_touch_targets_and_updating_a_draft_does_not_send_it() {
    for (width, scale) in [(200, 1000), (400, 1000), (600, 2300)] {
        let plan = composer(&[width, scale]);
        assert_eq!(plan[3], 48);
        assert_eq!(&plan[9..11], &[1, 4]);
        assert_eq!(&plan[11..], &[0, 1, 0, 1, 0, 3, 0, 1]);
        assert!(width > 2 * (plan[0] + plan[2] + plan[3] + plan[6]));
    }
}

/// Convert the receipt-first scene into Android's top-to-bottom order. The
/// indices refer to this snapshot only. The reader's distance from the end
/// is measured before appending, never from the already-updated item count.
pub(super) fn transcript(input: &[i32]) -> Vec<i32> {
    let &[
        idle,
        offer,
        count,
        threshold,
        distance,
        first,
        was_idle,
        arrived,
    ] = input
    else {
        return vec![];
    };
    if !(0..=100_000).contains(&count) {
        return vec![];
    }
    let mode = if idle != 0 {
        if first != 0 && distance >= 0 && was_idle != 0 {
            1
        } else {
            0
        }
    } else if was_idle != 0 || distance < 0 {
        2 // new conversation or first message after the status-only page
    } else if first != 0 {
        if distance == 0 { 2 } else { 1 } // restore a reader, not a stale row ID
    } else if arrived != 0 && distance <= threshold {
        3 // follow with motion
    } else {
        0 // preserve native scroll and keyboard focus
    };
    let mut result = vec![i32::from(idle == 0), mode, -1]; // session banner
    if idle == 0 {
        result.extend((0..count).rev());
    } else if offer != 0 {
        result.extend(0..count);
        result.push(-2); // foreground send action, omitted when paused
    }
    result
}

#[test]
fn transcript_keeps_a_reader_stationary_and_paused_sessions_quiet() {
    assert_eq!(transcript(&[0, 0, 3, 1, -1, 1, 0, 1]), [1, 2, -1, 2, 1, 0]);
    assert_eq!(transcript(&[1, 1, 2, 1, -1, 1, 0, 1]), [0, 0, -1, 0, 1, -2]);
    assert_eq!(transcript(&[1, 0, 2, 1, -1, 1, 0, 1]), [0, 0, -1]);
    for distance in 0..8 {
        assert_eq!(
            transcript(&[0, 0, 8, 1, distance, 0, 0, 1])[1],
            if distance <= 1 { 3 } else { 0 }
        );
        assert_eq!(
            transcript(&[0, 0, 8, 1, distance, 1, 0, 0])[1],
            if distance == 0 { 2 } else { 1 }
        );
        assert_eq!(transcript(&[0, 0, 8, 1, distance, 0, 0, 0])[1], 0);
    }
    assert!(transcript(&[0, 0, -1, 0, 0, 0, 0, 0]).is_empty());
}

/// Layout of the measured artwork, private text and controls. Reserve avatar
/// and action width before shaping text. Narrow cards move the actions down.
/// Only measure passes call this, never the scrolling/drawing hot path.
pub(super) fn position(density: f32, slots: &mut [i32]) {
    let &[kind, w, scale, rtl, left, lh, right, rh, limit, _] = &*slots else {
        return;
    };
    if !(0..=2).contains(&kind)
        || !(0.1..=32.).contains(&density)
        || ![w, left, lh, right, rh]
            .into_iter()
            .all(|x| (0..=1_000_000).contains(&x))
        || left > w
        || right > w
    {
        return;
    }
    let px = |n: f32| (n * density).round() as i32;
    let indent = if left == 0 {
        0
    } else if kind == 0 {
        px(12.)
    } else {
        px(8.)
    };
    let gap = if kind == 2 { px(8.) } else { 0 };
    let all = w - left - indent - right - gap;
    let target = if kind == 0 {
        px(116. * (scale as f32 / 1000.).clamp(1., 1.5))
    } else {
        px(72.)
    };
    let wrap = all < target;
    let separate = wrap && (kind != 0 || w - left - indent < px(68.));
    let width = if separate {
        w
    } else if wrap {
        w - left - indent
    } else {
        all
    };
    let width = if kind == 0 {
        width
    } else {
        width.min(px(limit.clamp(1, 600) as f32))
    };
    // Return the complete constraints and native alignment anchors before
    // Android shapes the text. No second JNI call depends on its dimensions.
    // Alignment units are half the free space: 0 top, 1 center, 2 bottom.
    let wrap_gap = px(4.);
    let (minimum, extra, alignment, dy, end_alignment) = if separate {
        let dy = lh + if lh > 0 { wrap_gap } else { 0 };
        let extra = dy + rh + if rh > 0 { wrap_gap } else { 0 };
        (0, extra, 0, dy, 2)
    } else if wrap {
        (lh, wrap_gap + rh, 1, 0, 2)
    } else if kind == 0 {
        (lh.max(rh), 0, 1, 0, 1)
    } else {
        (lh.max(rh), 0, 2, 0, 2)
    };
    let edge = if separate {
        0
    } else if kind == 2 {
        right + gap
    } else {
        left + indent
    };
    let from_right = (kind == 2) != (rtl != 0);
    slots.copy_from_slice(&[
        width,
        minimum,
        extra,
        if rtl == 0 { 0 } else { w - left },
        if from_right { w - edge } else { edge },
        i32::from(from_right),
        if rtl == 0 { w - right } else { 0 },
        alignment,
        dy,
        end_alignment,
    ]);
}

/// A small window of adjacent history entries, requested on first observation.
/// Each row layout and overflow menu uses the same policy as the detail sheet.
pub(super) fn cards(input: &[i32]) -> Vec<i32> {
    if input.len() > 4 * 32 || !input.len().is_multiple_of(4) {
        return vec![];
    }
    let mut rows = Vec::with_capacity(input.len() * 4);
    for &[kind, files, total, flags] in input.as_chunks::<4>().0 {
        let permissions = controls::history(kind, flags);
        let plan = views::entry(&[
            kind,
            files,
            total,
            i32::from(permissions & 7 == 4),
            i32::from(permissions & 64 != 0),
        ]);
        if plan.is_empty() {
            return vec![];
        }
        rows.push(plan.len() as i32);
        rows.extend(plan);
    }
    rows
}

fn number(low: i32, high: i32) -> i64 {
    (i64::from(high) << 32) | i64::from(low as u32)
}

/// One session snapshot drives ordering, receipts, recovery controls and
/// every bubble including its action sheet. No JNI calls on scroll or IME edits.
pub(super) fn timeline(input: &[i32]) -> Vec<i32> {
    let &[
        paused,
        pending,
        reconnect,
        diagnostic,
        running,
        lo,
        hi,
        ref data @ ..,
    ] = input
    else {
        return vec![];
    };
    let (events, tail) = data.as_chunks::<5>();
    if !tail.is_empty() {
        return vec![];
    }
    let ack = number(lo, hi);
    let count = events.iter().filter(|e| e[0] != 0).count();
    let header = pages::build(
        12,
        &[
            events.len() as i32,
            count as i32,
            paused,
            i32::from(ack > 0),
            pending,
            reconnect,
            diagnostic,
        ],
    );
    let empty = header[0] != 0;
    // Viewport max width and padding, then the status/recovery nodes.
    let mut rows = vec![600, 8, 12, header.len() as i32];
    rows.extend(&header);
    rows.push(if empty && header[1] == 0 {
        0
    } else {
        events.len() as i32
    });
    if empty && header[1] == 0 {
        return rows;
    }
    for i in 0..events.len() {
        // Tiny status-only sessions display chronologically. A scrollable
        // timeline anchors the newest message above the composer.
        let index = if empty { i } else { events.len() - 1 - i };
        rows.push(index as i32);
        let [flags, chars, breaks, low, high] = events[index];
        if flags == 0 {
            rows.push(0); // status
            continue;
        }
        let has = |n: u32| (flags >> n) & 1;
        let receipt = crate::runtime::receipt(
            has(7) != 0 && has(1) != 0,
            has(8) != 0,
            number(low, high),
            ack,
            running != 0,
        );
        let payload = if has(3) != 0 { 2 } else { has(9) };
        let folded = sheets::build(
            32,
            &[
                has(1),
                has(2),
                has(3),
                chars,
                breaks,
                0,
                has(4),
                has(5),
                i32::from(receipt != 0),
                has(6),
            ],
        );
        let actions = pages::build(8, &[payload]);
        // Folded line limit is part of the bubble plan. Expanding a keyed
        // text row does not require another snapshot or a host callback.
        rows.extend([folded.len() as i32, receipt, i32::MAX]);
        rows.extend(folded);
        rows.push(actions.len() as i32);
        rows.extend(actions);
    }
    rows
}

impl Panel<'_> {
    pub(super) fn status(&mut self) {
        let Some(actions) = self.data["actions"].as_array() else {
            return;
        };
        let lines = self.data["fields"]
            .as_array()
            .map_or(&[][..], Vec::as_slice);
        let kind = self.label("kind");
        let title = self.label("title");
        let step = 22. * self.scale;
        let heading = 26. * self.scale;
        let title_h = self.height(0, title.lines().count().max(1) as f32 * heading);
        let body_h = self.height(1, lines.len() as f32 * step);
        let heights: Vec<_> = (0..actions.len())
            .map(|i| (self.height(4 + i, 0.) + 16.).max(52.))
            .collect();
        let mut y = if kind == "home_error" {
            24.
        } else {
            114. + step + title_h - heading
        };
        self.plate(y + body_h + 30. + heights.iter().map(|h| h + 8.).sum::<f32>());
        if kind != "home_error" {
            let x = self.w / 2.;
            let tint = if kind == "history_error" {
                if self.flag("dark") {
                    0xffffacac
                } else {
                    0xffa41d32
                }
            } else {
                self.accent
            };
            self.rect(Rect(x - 30., 18., 60., 60.), 21., color(tint, 0.16));
            match kind {
                "sync_empty" => self.mark("sync", x, 48., tint),
                "empty" => self.mark("screen", x, 48., tint),
                "history_filter" => {
                    for i in 0..3 {
                        let d = 10. - i as f32 * 4.;
                        let dy = 42. + i as f32 * 6.;
                        self.line(x - d, dy, x + d, dy, 2., tint);
                    }
                    self.line(x - 10., 38., x + 10., 58., 2., tint);
                }
                _ => self.mark("history", x, 48., tint),
            }
            if self.flag("shaped") {
                self.local(
                    0,
                    title,
                    Rect(12., 91. + title_h / 2., self.w - 24., 0.),
                    18.,
                    self.ink,
                    3,
                );
            } else {
                for (i, line) in title.lines().enumerate() {
                    self.text(
                        line,
                        12.,
                        104. + i as f32 * heading,
                        self.w - 24.,
                        18.,
                        self.ink,
                        3,
                    );
                }
            }
        }
        // Android measures local paragraphs once to preserve CJK and combined
        // characters. Only application copy, never a user's text, is sent here.
        if self.flag("shaped") {
            self.local(
                1,
                self.label("detail"),
                Rect(12., y + body_h / 2., self.w - 24., 0.),
                14.,
                if kind == "home_error" {
                    self.ink
                } else {
                    self.muted
                },
                2,
            );
            y += body_h;
        } else {
            for line in lines {
                self.text(
                    line.as_str().unwrap_or(""),
                    12.,
                    y + step * 0.5,
                    self.w - 24.,
                    14.,
                    if kind == "home_error" {
                        self.ink
                    } else {
                        self.muted
                    },
                    2,
                );
                y += step;
            }
        }
        y += 16.;
        for (i, row) in actions.iter().enumerate() {
            let Some(role) = row[0].as_str() else {
                continue;
            };
            let w = (self.w - 24.).min(360.);
            self.chip(role, Rect((self.w - w) * 0.5, y, w, heights[i]), i == 0);
            y += heights[i] + 8.;
        }
    }

    pub(super) fn history_section(&mut self) {
        if self.label("kind") == "history_date" {
            self.frame.height = 36.;
            self.text(
                self.label("title"),
                6.,
                21.,
                self.w - 12.,
                14.,
                self.muted,
                1,
            );
            return;
        }
        self.frame.height = 48.;
        self.action_box("toggle", Rect(0., 0., self.w, 48.));
        self.rect(
            Rect(1., 3., self.w - 2., 42.),
            14.,
            color(self.accent, 0.08),
        );
        self.line(15., 16., 27., 16., 2., self.accent);
        self.line(18., 17., 16., 26., 2., self.accent);
        self.line(24., 17., 26., 26., 2., self.accent);
        self.line(14., 26., 28., 26., 2., self.accent);
        self.line(21., 26., 21., 33., 2., self.accent);
        self.text(
            self.label("title"),
            36.,
            24.,
            self.w - 82.,
            14.,
            self.accent,
            1,
        );
        let delta = mix(
            self.previous,
            u8::from(self.flag("open")) as f32,
            self.transition,
        ) * 6.
            - 3.;
        for side in [-6., 6.] {
            self.line(
                self.w - 24. + side,
                24. + delta,
                self.w - 24.,
                24. - delta,
                2.,
                self.accent,
            );
        }
    }
}

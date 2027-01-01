//! Home route. One snapshot plans both Canvas layers and individually focusable
//! Android controls. Only capability bits cross the boundary for offscreen peers.
//! Android retains stable list keys, localized strings, intents and window insets.
use super::{Panel, Rect, color, views};

// Same order as HomeCommand. Palette items use a separate seed index space.
const SETTINGS: i32 = 0;
const HISTORY: i32 = 2;
const BRIGHTNESS: i32 = 5;
const PALETTE: i32 = 6;
const MORE: i32 = 7;
const ADD: i32 = 8;
const RESTORE: i32 = 9;
const RETRY: i32 = 10;
const DIAGNOSTICS: i32 = 11;

fn group(out: &mut Vec<i32>, items: &[i32]) {
    out.push(items.len() as i32);
    out.extend_from_slice(items);
}

/// One group per visible peer. The host supplies the queued transfers
/// followed by live transfers. Unknown owners can occur during a removal.
/// Return positions only, even when two peers share an address or label.
pub(super) fn transfers(input: &[i32]) -> Vec<i32> {
    let [count @ 0..=2_000_000, slots @ ..] = input else {
        return vec![];
    };
    let mut lengths = vec![0; *count as usize];
    for &peer in slots {
        if let Some(len) = lengths.get_mut(peer as usize) {
            *len += 1;
        }
    }
    let mut out = vec![0; lengths.len() + lengths.iter().sum::<usize>()];
    let mut start = 0;
    for len in &mut lengths {
        out[start] = *len as i32;
        let next = start + 1 + *len;
        *len = start + 1;
        start = next;
    }
    for (index, &peer) in slots.iter().enumerate() {
        if let Some(offset) = lengths.get_mut(peer as usize) {
            out[*offset] = index as i32;
            *offset += 1;
        }
    }
    out
}

#[test]
fn queued_transfers_keep_their_recipient_and_never_shift_into_an_empty_row() {
    assert_eq!(
        transfers(&[4, 2, 0, -1, 2, 4, 0, 1]),
        [2, 1, 5, 1, 6, 2, 0, 3, 0]
    );
    assert_eq!(transfers(&[3]), [0; 3]);
    assert!(transfers(&[0, 1, 2]).is_empty());
    assert!(transfers(&[-1, 0]).is_empty());
}

pub(super) fn scene(input: &[i32]) -> Vec<i32> {
    let Some((params, peers)) = input.split_at_checked(11) else {
        return vec![];
    };
    let count = params[0];
    if count < -2 || peers.len() != count.max(0) as usize || !(1..=256).contains(&params[8]) {
        return vec![];
    }
    let p = views::home(params);
    // body, header surface, FAB, list insets/gap, maximum width, state
    // insets, popup width, progress spacing. Empty/error screens can scroll.
    let mut out = vec![
        p[0], p[2], p[5], p[6], p[7], p[8], p[9], 600, 24, 24, 272, 6,
    ];
    let mut header = Vec::with_capacity(5);
    if p[1] != 0 {
        header.extend([BRIGHTNESS, PALETTE]);
    }
    if p[2] != 0 && p[3] != 0 {
        header.extend([HISTORY, SETTINGS]);
    }
    header.push(MORE);
    group(&mut out, &header);
    let (overflow, palette) = p[11..].split_at(p[10] as usize);
    group(&mut out, overflow);
    group(&mut out, palette);
    group(
        &mut out,
        match count {
            -2 => &[RETRY, RESTORE, DIAGNOSTICS],
            0 => &[ADD, RESTORE],
            _ => &[],
        },
    );
    // Per peer: action permissions, status, hint, indicator delay, selected,
    // connected and a length-prefixed list of button IDs with enabled bits.
    out.push(peers.len() as i32);
    for &flags in peers {
        let bit = |i: i32| (flags >> i) & 1;
        let state: [i32; 10] = std::array::from_fn(|i| bit(i as i32));
        let row = views::device(&state);
        out.extend_from_slice(&row[..4]);
        let busy = bit(0) == 1 && bit(1) == 0 && bit(10) == 0;
        out.extend([
            if busy { 140 } else { 0 },
            bit(7),
            bit(9),
            row.len() as i32 - 4,
        ]);
        for &id in &row[4..] {
            let enabled = match id {
                1 | 5 | 6 => row[0],
                7 => row[1],
                _ => 1,
            };
            out.push(id * 2 + enabled);
        }
    }
    out
}

impl Panel<'_> {
    // One canvas for the complete popup. The Android window manages outside
    // taps, Back and scrolling. A checked option remains visible but inert.
    pub(super) fn home_menu(&mut self) {
        let Some(options) = self.data["actions"].as_array() else {
            return;
        };
        let mut y = 0.;
        let base = (40. + 11. * self.scale).max(48.);
        for (i, option) in options.iter().enumerate() {
            let Some(role) = option[0].as_str() else {
                continue;
            };
            let h = base.max(self.height(4 + i, 0.) + 18.);
            let r = Rect(2., y, self.w - 4., h);
            let id = i as i32 + 1;
            let c = y + h / 2.;
            let checked = option[2] == false;
            if checked {
                if self.flag("enabled") && self.flag("shaped") {
                    self.frame.disabled.push((r, id));
                }
                self.rect(r.inset(2.), 13., color(self.accent, 0.15));
                let x = self.w - 26.;
                self.line(x - 6., c, x - 2., c + 4., 2., self.accent);
                self.line(x - 2., c + 4., x + 6., c - 5., 2., self.accent);
            } else if self.flag("enabled") {
                self.frame.targets.push((r, id));
                if self.pressed == id {
                    self.rect(r.inset(2.), 13., color(self.accent, 0.22 * self.strength));
                }
            }
            let x = 27.;
            let tint = self.accent;
            match role {
                "sort" => {
                    for j in 0..3 {
                        let dy = c - 6. + j as f32 * 6.;
                        self.line(x - 9., dy, x + 9. - j as f32 * 5., dy, 2., tint);
                    }
                }
                "about" => {
                    self.rect(Rect(x - 10., c - 10., 20., 20.), 10., tint);
                    self.rect(Rect(x - 8., c - 8., 16., 16.), 8., self.card);
                    self.rect(Rect(x - 1., c - 5., 2., 2.), 1., tint);
                    self.line(x, c - 1., x, c + 5., 2., tint);
                }
                "copies" => {
                    self.rect(Rect(x - 9., c - 7., 13., 17.), 3., tint);
                    self.rect(Rect(x - 6., c - 11., 16., 19.), 3., self.card);
                    self.rect(Rect(x - 5., c - 10., 14., 17.), 3., tint);
                    self.rect(Rect(x - 3., c - 8., 10., 13.), 2., self.card);
                }
                "system" => self.mark("colors", x, c, tint),
                _ if role.starts_with("seed") => {
                    let swatch = self.data["fields"][i]
                        .as_str()
                        .and_then(|v| v.parse::<i32>().ok())
                        .map_or(tint, |v| v as u32);
                    self.rect(Rect(x - 11., c - 11., 22., 22.), 11., self.edge);
                    self.rect(Rect(x - 10., c - 10., 20., 20.), 10., swatch);
                }
                _ => self.mark(role, x, c, tint),
            }
            self.local_action(
                role,
                Rect(52., c, self.w - if checked { 97. } else { 63. }, 0.),
                15.,
                self.ink,
                i32::from(checked),
            );
            y += h;
            if role == "system" {
                self.line(12., y + 3., self.w - 12., y + 3., 1., self.edge);
                y += 6.;
            }
        }
        self.frame.height = y;
    }
}

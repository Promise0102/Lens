//! Shared by the native card and the inbox renderer in the router document.
//! The latter is a freestanding WebAssembly module with no host or network API.
#![cfg_attr(target_arch = "wasm32", no_std)]

pub const SENDER: usize = 48;
pub const BODY: usize = 120;

// Limits count UTF-16 units, including the ellipsis. Avoid saving a whole
// message when a long row is present and stop as soon as the preview is full.
fn separator(c: u16) -> bool {
    matches!(c, 0..=32 | 127..=160 | 0x1680 | 0x2000..=0x200a | 0x2028..=0x202f |
        0x205f | 0x2066..=0x2069 | 0x3000 | 0xfeff)
}
pub fn preview(input: impl Iterator<Item = u16>, out: &mut [u16]) -> usize {
    if out.is_empty() {
        return 0;
    }
    let mut len = 0;
    let mut gap = false;
    for c in input {
        if separator(c) {
            gap = len != 0;
            continue;
        }
        if len + usize::from(gap) >= out.len() {
            let mut end = out.len() - 1;
            if end > 0 && (0xd800..=0xdbff).contains(&out[end - 1]) {
                end -= 1;
            }
            out[end] = 0x2026;
            return end + 1;
        }
        if gap {
            out[len] = 32;
            len += 1;
            gap = false;
        }
        out[len] = match c {
            60 => 0xff1c,
            62 => 0xff1e,
            _ => c,
        };
        len += 1;
    }
    len
}

#[cfg(any(target_arch = "wasm32", test))]
mod matching {
    use super::*;

    // Calendar comparison is local and deliberately avoids timezone conversion.
    // Last year's anniversary is excluded because the card omits the year.
    type Day = (u32, u32, u32);
    fn month_end(year: u32, month: u32) -> u32 {
        match month {
            2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            1..=12 => 31,
            _ => 0,
        }
    }
    fn number(s: &[u16]) -> Option<u32> {
        s.iter().try_fold(0, |n, &c| {
            (48..=57).contains(&c).then(|| n * 10 + u32::from(c - 48))
        })
    }
    fn day_matches(date: &[u16], label: &[u16], today: Day) -> bool {
        if date.len() != 16 || date[4] != 47 || date[7] != 47 || date[10] != 32 || date[13] != 58 {
            return false;
        }
        let (Some(year), Some(month), Some(day), Some(hour), Some(minute)) = (
            number(&date[..4]),
            number(&date[5..7]),
            number(&date[8..10]),
            number(&date[11..13]),
            number(&date[14..]),
        ) else {
            return false;
        };
        if day == 0 || day > month_end(year, month) || hour >= 24 || minute >= 60 || today.0 == 0 {
            return false;
        }
        let before = today.0 - 1;
        let earliest = if month_end(before, today.1) < today.2 {
            (before, 3, 1)
        } else {
            (before, today.1, today.2)
        };
        let value = (year, month, day);
        value > earliest
            && value <= today
            && label
                == if value == today {
                    &date[11..]
                } else {
                    &date[5..]
                }
    }

    // The host presents normalized, bounded card summaries. DOM data is read
    // lazily and synchronously from a single snapshot. Neither is posted back.
    #[derive(PartialEq, Eq)]
    struct Row {
        sender: [u16; SENDER],
        stamp: [u16; 17],
        body: [u16; BODY],
        lens: [usize; 3],
    }
    impl Row {
        fn read(source: impl Fn(u32, u32) -> Option<u16>) -> Self {
            let mut row = Self {
                sender: [0; SENDER],
                stamp: [0; 17],
                body: [0; BODY],
                lens: [0; 3],
            };
            for (column, out) in [&mut row.sender[..], &mut row.stamp[..], &mut row.body[..]]
                .into_iter()
                .enumerate()
            {
                let units = (0..).map_while(|p| source(column as u32, p));
                row.lens[column] = preview(units, out);
            }
            row
        }
        fn matches(&self, mark: &Self, today: Day) -> bool {
            self.lens[0] != 0
                && self.lens[2] != 0
                && self.sender[..self.lens[0]] == mark.sender[..mark.lens[0]]
                && self.body[..self.lens[2]] == mark.body[..mark.lens[2]]
                && day_matches(
                    &self.stamp[..self.lens[1]],
                    &mark.stamp[..mark.lens[1]],
                    today,
                )
        }
    }
    fn unique(
        rows: u32,
        marks: u32,
        today: Day,
        blocked: bool,
        first: bool,
        read: impl Fn(bool, u32) -> Row,
    ) -> [Option<u32>; 3] {
        let mut found = [None; 3];
        if blocked || !first || rows == 0 || marks == 0 || marks > 3 {
            return found;
        }
        let keys: [_; 3] =
            core::array::from_fn(|i| (i < marks as usize).then(|| read(true, i as u32)));
        let mut ambiguous = [false; 3];
        for i in 0..rows {
            let row = read(false, i);
            for (j, key) in keys.iter().enumerate() {
                if !ambiguous[j] && key.as_ref().is_some_and(|k| row.matches(k, today)) {
                    if found[j].is_some() {
                        ambiguous[j] = true;
                        found[j] = None;
                    } else {
                        found[j] = Some(i);
                    }
                }
            }
        }
        found
    }

    #[cfg(target_arch = "wasm32")]
    #[link(wasm_import_module = "env")]
    unsafe extern "C" {
        fn unit(mark: bool, index: u32, column: u32, offset: u32) -> i32;
        fn select(row: u32);
    }
    #[cfg(target_arch = "wasm32")]
    #[unsafe(no_mangle)]
    pub extern "C" fn highlight(
        rows: u32,
        marks: u32,
        year: u32,
        month: u32,
        day: u32,
        blocked: bool,
        first: bool,
    ) {
        let chosen = unique(
            rows,
            marks,
            (year, month, day),
            blocked,
            first,
            |mark, index| {
                Row::read(|column, offset| {
                    // The document adapter returns a single code unit or -1.
                    u16::try_from(unsafe { unit(mark, index, column, offset) }).ok()
                })
            },
        );
        for index in chosen.into_iter().flatten() {
            // The only result is a row index within the supplied snapshot.
            unsafe { select(index) }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        fn row(time: &str, body: &str) -> Row {
            let cells = ["Sender", time, body];
            Row::read(|c, n| cells[c as usize].encode_utf16().nth(n as usize))
        }
        #[test]
        fn year_boundary_leap_and_invalid_local_times() {
            for (date, label, valid) in [
                ("2024/02/29 22:03", "22:03", true),
                ("2024/02/29 22:03", "02/29 22:03", false),
                ("2024/02/28 22:03", "02/28 22:03", true),
                ("2023/03/01 22:03", "03/01 22:03", false),
                ("2023/03/02 22:03", "03/02 22:03", true),
                ("2023/02/29 22:03", "02/29 22:03", false),
                ("2024/03/01 22:03", "03/01 22:03", false),
                ("2024/02/29 24:00", "24:00", false),
            ] {
                assert_eq!(
                    row(date, "A").matches(&row(label, "A"), (2024, 2, 29)),
                    valid
                );
            }
        }
        #[test]
        fn only_unique_rows_on_first_unlocked_page() {
            let run = |count, blocked, first| {
                unique(count, 1, (2025, 8, 14), blocked, first, |mark, _| {
                    if mark {
                        row("09:13", "X Y ＜test＞")
                    } else {
                        row("2025/08/14 09:13", " X\tY <test> ")
                    }
                })
            };
            assert_eq!(run(1, false, true), [Some(0), None, None]);
            for result in [
                run(2, false, true),
                run(1, true, true),
                run(1, false, false),
            ] {
                assert_eq!(result, [None; 3]);
            }
            let long = "a".repeat(118);
            assert!(
                row("2025/08/14 09:13", &format!("{long}😀ab"))
                    .matches(&row("09:13", &format!("{long}…")), (2025, 8, 14))
            );
        }
    }
}

#[cfg(target_arch = "wasm32")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}

//! Settings modal trees, keyed by the same setting ids as views::settings.
//! Neither device names nor installed application identifiers cross this API.
use super::sheets;

const TITLE: i32 = 0;
const HINT: i32 = 1;
const FIELD: i32 = 2;
const RESET: i32 = 3;
const CANCEL: i32 = 4;
const SAVE: i32 = 5;
const OPTION: i32 = 6;
const DIVIDER: i32 = 7;
const APP: i32 = 8;
const SCANNING: i32 = 9;
const EMPTY: i32 = 10;
const INVALID: i32 = 11;
const UNAVAILABLE: i32 = 12;
const DETECTED: i32 = 13;
const CLOSE: i32 = 14;
const LABEL: i32 = 15;

struct Form(Vec<i32>);

impl Form {
    fn row(&mut self, role: i32, index: i32, state: i32) {
        // role, stable index, state, sp, minimum height and content inset in dp.
        let metrics = match role {
            TITLE => [22, 0, 0],
            FIELD => [16, 52, 12],
            OPTION | APP => [16, 48, 8],
            RESET | CANCEL | CLOSE | SAVE => [15, 48, 10],
            DIVIDER => [0, 1, 0],
            _ => [14, 0, 0],
        };
        self.0.extend([role, index, state]);
        self.0.extend(metrics);
    }

    fn add(&mut self, role: i32) {
        self.row(role, 0, 0);
    }

    fn buttons(&mut self, valid: i32) {
        self.add(CANCEL);
        self.row(SAVE, 0, valid);
    }
}

pub(super) fn settings(input: &[i32]) -> Vec<i32> {
    // Width, inset, row gap, probe package, parsed retention and nested modal.
    let mut form = Form(vec![480, 20, 8, 0, -1, 0]);
    form.add(TITLE);
    match input {
        [0, custom, nonblank] => {
            let flags = sheets::build(26, &[*custom, *nonblank]);
            form.add(HINT);
            form.add(FIELD);
            if flags[0] != 0 {
                form.add(RESET);
            }
            form.buttons(flags[1]);
        }
        &[kind @ (4 | 8 | 10 | 16), count, selected] if (0..=100_000).contains(&count) => {
            for i in 0..count {
                form.row(OPTION, i, i32::from(i == selected));
            }
            if kind == 8 {
                form.add(HINT);
            }
            form.add(CLOSE);
        }
        [14 | 15, 0, current, presets @ ..] if presets.len() <= 1024 => {
            let options = sheets::build(25, &input[2..]);
            for choice in options[1..].chunks_exact(3) {
                if choice[0] < 0 {
                    form.add(DIVIDER);
                }
                // -1 denotes "custom"; a selected custom value is labelled
                // with the original limit, including when cancelling edits.
                form.row(OPTION, choice[0], choice[1] | (choice[2] << 1));
            }
            form.0[4] = *current;
            form.add(CLOSE);
        }
        [14 | 15, 1, digits @ ..] => {
            let valid =
                (1..=7).contains(&digits.len()) && digits.iter().all(|v| (0..=9).contains(v));
            if valid {
                form.0[4] = digits.iter().fold(0, |n, d| 10 * n + d);
            }
            form.0[5] = 1;
            form.add(HINT);
            form.add(FIELD);
            form.buttons(i32::from(valid));
        }
        &[
            7,
            choice @ 0..=2,
            valid,
            nonempty,
            selected,
            scanning,
            count,
            missing,
        ] if (0..=100_000).contains(&count) => {
            let listed = i32::from((0..count).contains(&selected));
            let flags = sheets::build(
                26,
                &[
                    i32::from(choice == 2),
                    valid,
                    nonempty,
                    listed,
                    scanning,
                    count,
                ],
            );
            for i in 0..3 {
                form.row(OPTION, i, i32::from(i == choice));
            }
            if flags[0] != 0 {
                form.add(DIVIDER);
                form.add(DETECTED);
                match flags[0] {
                    1 => form.add(SCANNING),
                    2 => form.add(EMPTY),
                    _ => {
                        for i in 0..count {
                            form.row(APP, i, i32::from(i == selected));
                        }
                    }
                }
                form.add(LABEL);
                form.row(FIELD, 0, flags[3]);
                if flags[3] != 0 {
                    form.add(INVALID);
                }
                if flags[2] != 0 && missing != 0 {
                    form.add(UNAVAILABLE);
                }
            }
            form.0[3] = flags[2];
            form.buttons(flags[1]);
        }
        _ => return vec![],
    }
    form.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn states(scene: &[i32], role: i32) -> Vec<(i32, i32)> {
        scene[6..]
            .chunks_exact(6)
            .filter(|r| r[0] == role)
            .map(|r| (r[1], r[2]))
            .collect()
    }

    #[test]
    fn save_and_reset_have_independent_availability() {
        for custom in 0..2 {
            for nonblank in 0..2 {
                let scene = settings(&[0, custom, nonblank]);
                assert_eq!(states(&scene, SAVE), [(0, nonblank)]);
                assert_eq!(states(&scene, RESET).len(), custom as usize);
            }
        }
        for setting in [4, 8, 10, 16] {
            for selected in 0..10 {
                let scene = settings(&[setting, 10, selected]);
                let rows = states(&scene, OPTION);
                assert_eq!(rows.len(), 10);
                assert_eq!(rows.iter().filter(|r| r.1 == 1).count(), 1);
                assert_eq!(rows[selected as usize], (selected, 1));
                assert_eq!(!states(&scene, HINT).is_empty(), setting == 8);
            }
        }
    }

    #[test]
    fn back_from_numeric_form_returns_to_the_original_radio_group() {
        for setting in [14, 15] {
            for current in [0, 7, 8] {
                let scene = settings(&[setting, 0, current, 0, 7]);
                assert_eq!(&scene[4..6], &[current, 0]);
                assert_eq!(
                    states(&scene, OPTION),
                    [
                        (0, 2 + i32::from(current == 0)),
                        (7, i32::from(current == 7)),
                        (-1, i32::from(current == 8))
                    ]
                );
            }
            for (digits, result) in [
                (vec![], -1),
                (vec![0], 0),
                (vec![0, 2, 8], 28),
                (vec![-1], -1),
                (vec![10], -1),
                (vec![9; 7], 9_999_999),
                (vec![9; 8], -1),
            ] {
                let mut input = vec![setting, 1];
                input.extend(digits);
                let scene = settings(&input);
                assert_eq!(&scene[4..6], &[result, 1]);
                assert_eq!(states(&scene, SAVE), [(0, i32::from(result >= 0))]);
            }
        }
    }

    #[test]
    fn scan_results_only_apply_to_an_active_custom_picker() {
        for choice in 0..=2 {
            for mask in 0..32 {
                let bit = |i| (mask >> i) & 1;
                let (valid, nonempty, selected, pending, missing) =
                    (bit(0), bit(1), bit(2) - 1, bit(3), bit(4));
                let scene = settings(&[7, choice, valid, nonempty, selected, pending, 3, missing]);
                let probe = choice == 2 && valid != 0 && selected < 0 && pending == 0;
                assert_eq!(scene[3] != 0, probe);
                assert_eq!(
                    states(&scene, SAVE),
                    [(0, i32::from(choice != 2 || valid != 0))]
                );
                assert_eq!(
                    !states(&scene, UNAVAILABLE).is_empty(),
                    probe && missing != 0
                );
                assert_eq!(
                    !states(&scene, INVALID).is_empty(),
                    choice == 2 && valid == 0 && nonempty != 0
                );
                assert_eq!(
                    states(&scene, APP).len(),
                    if choice == 2 && pending == 0 { 3 } else { 0 }
                );
                assert_eq!(states(&scene, FIELD).len(), usize::from(choice == 2));
            }
        }
        assert!(settings(&[7, 3, 1, 1, 0, 0, 0, 0]).is_empty());
    }
}

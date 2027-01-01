//! The document launcher and text editor stay on Android. This snapshot plans
//! the complete screen using availability and equality bits, never passwords.
use super::pages;

pub(super) fn screen(input: &[i32]) -> Vec<i32> {
    let [
        stage @ 0..=3,
        foreground,
        _,
        _,
        _,
        _,
        _,
        devices,
        settings,
        encrypted,
        password,
        confirmed,
        equal,
        unlocked,
    ] = *input
    else {
        return vec![];
    };
    let page = pages::build(9, &input[..7]);
    let available = foreground != 0 && page[3] == 0 && stage != 1;
    let devices = i32::from(devices != 0 && page[4] != 0);
    let export = pages::build(
        16,
        &[
            available.into(),
            devices,
            settings,
            encrypted,
            password,
            confirmed,
            equal,
        ],
    );
    let unlock = crate::workflow::page(44, &[1, unlocked, (!available).into()]);
    let submit = match stage {
        3 => 0,
        2 => unlock[0],
        _ => export[0],
    };
    let mut result = page[..6].to_vec();
    result.extend([stage, submit, export[1], available.into(), devices]);
    for role in &page[6..] {
        match role {
            0 => {} // restore owns its virtualized list
            1 => result.extend([3, 7, 10]),
            2 => result.push(0),
            3 => result.push(1),
            4 => result.push(2),
            5 => {
                result.extend([3, 4, 5, 6]);
                if encrypted != 0 {
                    result.extend([7, 8]);
                }
                if encrypted != 0 || devices != 0 || settings != 0 {
                    result.push(9);
                }
                result.push(10);
            }
            _ => return vec![],
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn busy_or_inactive_form_never_submits_or_changes_which_picker_owns_the_request() {
        for stage in 0..=3 {
            for mask in 0..64 {
                let on = |n: i32| (mask >> n) & 1;
                let (front, busy, pending, encrypted, equal, failed) =
                    (on(0), on(1), on(2), on(3), on(4), on(5));
                let plan = screen(&[
                    stage, front, busy, pending, 1, failed, 3, 1, 1, encrypted, 1, 1, equal, 1,
                ]);
                let active = front == 1 && busy == 0 && pending == 0;
                assert_eq!(plan[2] != 0, stage == 1 && front == 1 && busy == 0);
                assert_eq!(
                    plan[7] != 0,
                    active && (stage == 2 || stage == 0 && (encrypted == 0 || equal == 1))
                );
                assert_eq!(plan[10] != 0, failed == 0);
                match stage {
                    3 => assert_eq!(plan.len(), 11),
                    2 => assert_eq!(&plan[11..], &[3, 7, 10]),
                    _ => {
                        assert_eq!(plan[11], 0);
                        assert_eq!(plan[11..].contains(&1), failed == 1);
                        assert_eq!(plan[11..].contains(&7), encrypted == 1);
                        assert_eq!(plan[11..].contains(&8), encrypted == 1);
                        assert_eq!(plan.last(), Some(&10));
                    }
                }
            }
        }
    }
}

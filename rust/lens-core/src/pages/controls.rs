// core/dynamic_island/expanded_widgets.h stores up to four IDs as nonzero
// digits. Five IDs use a permutation rank over six or seven possible widgets.
pub fn encode_layout(ids: &[u32]) -> u32 {
    // Match the native sentinel for invalid layouts, including duplicates.
    if ids.len() > 5
        || ids
            .iter()
            .enumerate()
            .any(|(i, id)| *id > 6 || ids[..i].contains(id))
    {
        return 11033;
    }
    let countdown = ids.contains(&6);
    if ids.len() == 5 {
        let mut pool: Vec<u32> = (0..if countdown { 7 } else { 6 }).collect();
        let mut rank = 0;
        for id in ids {
            let Some(i) = pool.iter().position(|v| v == id) else {
                return 11033;
            };
            rank = rank * pool.len() as u32 + i as u32;
            pool.remove(i);
        }
        return rank + if countdown { 8513 } else { 3697 };
    }
    let (base, offset) = if countdown {
        (8, 4417)
    } else if ids.contains(&5) {
        (7, 1296)
    } else {
        (6, 0)
    };
    ids.iter().fold(0, |n, id| n * base + id + 1) + offset
}
pub fn decode_layout(code: u32) -> Option<Vec<u32>> {
    let mut ids = vec![];
    if (3697..4417).contains(&code) || (8513..=11032).contains(&code) {
        let (mut rank, n) = if code >= 8513 {
            (code - 8513, 7)
        } else {
            (code - 3697, 6)
        };
        let mut digits = [0; 5];
        for i in (0..5).rev() {
            let base = n - i as u32;
            digits[i] = (rank % base) as usize;
            rank /= base;
        }
        let mut pool: Vec<_> = (0..n).collect();
        for i in digits {
            ids.push(pool.remove(i));
        }
    } else {
        let (base, mut n) = match code {
            0..=1295 => (6, code),
            1296..=3696 => (7, code - 1296),
            4417..=8512 => (8, code - 4417),
            _ => return None,
        };
        while n != 0 {
            let id = (n % base).checked_sub(1)?;
            if ids.contains(&id) {
                return None;
            }
            ids.insert(0, id);
            n /= base;
        }
    }
    (encode_layout(&ids) == code).then_some(ids)
}

pub fn valid_radial_shortcut(code: u32) -> bool {
    let vk = code & 255;
    let mods = code >> 8;
    mods < 16
        && matches!(vk,8|9|13|19|20|32..=40|44..=46|48..=57|65..=90|96..=135|144|145|186..=192|219..=222|226)
        && !(vk == 9 && mods & 9 != 0 || vk == 46 && mods & 3 == 3 || vk == 76 && mods & 8 != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_layouts_include_the_reserved_focus_card() {
        // Sum of 7Pk from zero through five distinct widgets.
        let mut count = 0;
        for code in 0..=11032 {
            if let Some(ids) = decode_layout(code) {
                assert_eq!(encode_layout(&ids), code);
                count += 1;
            }
        }
        assert_eq!(count, 1 + 7 + 42 + 210 + 840 + 2520);
        assert_eq!(decode_layout(3), Some(vec![2]));
        for invalid in [&[1, 1][..], &[7], &[1, 2, 3, 4, 5, 6]] {
            assert_eq!(encode_layout(invalid), 11033);
        }
        assert_eq!(decode_layout(11033), None);
    }
}

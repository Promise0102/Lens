//! Clock settings and runtime transactions. The host owns the actual
//! window, files and DirectWrite resources. Callbacks are synchronous.
pub mod face;
pub mod geometry;

use super::{paint::*, wire::*};
use crate::productivity::profiles::lens_clock_change;
pub use crate::productivity::profiles::{Action, Clock, lens_clock_valid};
use serde_json::json;
use std::ffi::CStr;
const NAMES: [&CStr; 12] = [
    c"welfare",
    c"mond",
    c"insideDream",
    c"sevenSegment",
    c"pixel",
    c"simple",
    c"largeDate",
    c"analogClassic",
    c"digitalCard",
    c"analogMinimal",
    c"analogSquare",
    c"cityCard",
];
#[unsafe(no_mangle)]
extern "C" fn lens_clock_name(style: i32) -> *const std::ffi::c_char {
    NAMES.get(style as usize).unwrap_or(&NAMES[0]).as_ptr()
}
#[unsafe(no_mangle)]
extern "C" fn lens_clock_style(text: *const u8, n: usize) -> i32 {
    if n == 0 || n > 32 || text.is_null() {
        return -1;
    }
    // SAFETY: pointer and length from the host's string_view.
    let name = unsafe { std::slice::from_raw_parts(text, n) };
    NAMES
        .iter()
        .position(|s| s.to_bytes() == name)
        .map_or(-1, |n| n as i32)
}
fn default_profile(style: usize) -> Clock {
    let (x, y) = match style {
        0 => (789, 348),
        1 => (532, 288),
        2 => (660, 220),
        _ => (660, 348),
    };
    Clock {
        x,
        y,
        scale: 100,
        color: 0xffffff,
        alpha: 255,
        custom: false,
        locked: false,
        material: 1,
        legacy: false,
        width: 0,
        height: 0,
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_clock_defaults(profiles: &mut [Clock; 12]) {
    *profiles = std::array::from_fn(default_profile)
}

fn action(kind: i32, value: i32) -> Action {
    Action {
        kind,
        value,
        second: 0,
        width: 0,
        height: 0,
        scale: 0,
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_clock_page(id: i32, out: &mut Action) -> bool {
    *out = match id {
        11 | 12 => action(0, 12 - id),
        13..=15 => action(1, id - 13),
        16..=21 => action(1, id - 11),
        2963984 => action(1, 11),
        22..=25 => action(9, id - 22),
        26 => action(6, 0),
        2963615 => action(7, 0),
        2963616 => action(10, 0),
        2963617..=2963877 => action(2, (45 + id - 2963617) / 10 * 10),
        _ => return false,
    };
    true
}
pub fn menu(id: i32, locked: bool, out: &mut Action) -> bool {
    *out = match id {
        15..=26 => action(1, id - 15),
        7..=9 => action(9, id - 7),
        1461 => action(9, 3),
        4082..=4107 => action(2, 50 + (id - 4082) * 10),
        1460 => action(11, 0),
        4000 => action(0, 0),
        4109 => action(5, i32::from(!locked)),
        11 => action(8, 0),
        _ => return false,
    };
    true
}
#[unsafe(no_mangle)]
extern "C" fn lens_clock_state(
    p: &Clock,
    style: i32,
    enabled: bool,
    running: bool,
    error: Str,
    out: Writer,
) {
    let error = error.get().unwrap_or("runtime");
    let material = match p.material {
        1 => "liquid-glass",
        2 => "frosted-glass",
        3 => "acrylic",
        _ => "none",
    };
    let name = NAMES
        .get(style as usize)
        .unwrap_or(&NAMES[0])
        .to_string_lossy();
    let card = style >= 7;
    let mut state = json!({"enabled":enabled,"style":name,"running":running,"x":p.x,"y":p.y,"scale":p.percent(card),"color":p.color,"alpha":p.alpha,"customColor":p.custom,"locked":p.locked,"material":material});
    if card {
        let [w, h] = p.extent(true);
        state["width"] = json!(w.round() as i32);
        state["height"] = json!(h.round() as i32)
    }
    out.send(&json!({"version":1,"type":"settings","clock":state,"saved":error.is_empty(),"error":error}).to_string())
}
#[repr(C)]
struct Runtime {
    ctx: Ptr,
    apply: extern "C" fn(Ptr, bool, i32, &Clock) -> bool,
    save: extern "C" fn(Ptr, bool, i32, &[Clock; 12]) -> bool,
}
// 0 committed, 1 invalid command, 2 apply failed, 3 save failed, 4 rollback failed.
// Callbacks may re-enter the host. Only the stack copy is borrowed across them.
#[unsafe(no_mangle)]
extern "C" fn lens_clock_commit(
    host: &Runtime,
    mut enabled: bool,
    mut style: i32,
    profiles: &[Clock; 12],
    command: &Action,
) -> i32 {
    let Some(&old) = profiles.get(style as usize) else {
        return 1;
    };
    let previous = (enabled, style);
    let mut next = *profiles;
    let default = default_profile(style as usize);
    if !lens_clock_change(&mut enabled, &mut style, &mut next, command, &default) {
        return 1;
    }
    let applied = (host.apply)(host.ctx, enabled, style, &next[style as usize]);
    if applied && (host.save)(host.ctx, enabled, style, &next) {
        return 0;
    }
    if !(host.apply)(host.ctx, previous.0, previous.1, &old) {
        4
    } else if applied {
        3
    } else {
        2
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn page_controls_and_profiles() {
        let mut a = action(0, 0);
        for (id, style) in [(13, 0), (16, 5), (21, 10), (2963984, 11)] {
            assert!(lens_clock_page(id, &mut a));
            assert_eq!((a.kind, a.value), (1, style));
        }
        for style in 0..12 {
            assert!(lens_clock_valid(&default_profile(style)));
            assert_eq!(
                lens_clock_style(
                    NAMES[style].to_bytes().as_ptr(),
                    NAMES[style].to_bytes().len()
                ),
                style as i32
            );
        }
        assert!(lens_clock_page(2963617 + 5, &mut a));
        assert_eq!(a.value, 50);
        assert!(menu(4109, true, &mut a));
        assert_eq!(a.value, 0)
    }
}

//! The native EDIT supplies glyphs, IME and caret geometry. This module controls
//! both matte passes and the lifecycle of the editor on the UI thread.
use super::ffi::{Text, bytes};
use crate::dock::Rect;
use std::ffi::c_void;

fn px(value: u32, dpi: u32) -> i32 {
    ((value as u64 * dpi as u64 + 48) / 96).min(i32::MAX as u64) as i32
}
fn effective(dpi: u32) -> u32 {
    if dpi == 0 { 96 } else { dpi }
}

#[repr(C)]
struct Setup {
    limit: u32,
    centered: bool,
    select: bool,
    background: u8,
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_editor_setup(title: bool) -> Setup {
    // The EDIT limit counts UTF-16 code units, while persisted titles count scalars.
    Setup {
        limit: if title { 80 } else { 200 },
        centered: !title,
        select: title,
        background: if title { 15 } else { 0 },
    }
}

#[repr(C)]
struct Placement {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    dpi: u32,
    font: i32,
    weight: i32,
    padding: i32,
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_editor_placement(
    title: bool,
    header: f32,
    search: Rect,
    label: Rect,
    dpi: u32,
) -> Placement {
    let dpi = effective(dpi);
    let scale = dpi as f32 / 96.;
    let rect = if title {
        Rect {
            w: (header - 2. * label.x).max(0.),
            ..label
        }
    } else {
        search
    };
    Placement {
        x: (rect.x * scale) as i32,
        y: (rect.y * scale) as i32,
        w: (rect.w * scale) as i32,
        h: (rect.h * scale) as i32,
        dpi,
        font: -px(if title { 13 } else { 12 }, dpi),
        weight: if title { 600 } else { 400 },
        padding: if title { px(3, dpi) } else { 0 },
    }
}

#[repr(C)]
struct Frame {
    hint: Text,
    interval: u32,
    size: f32,
    ink: [u8; 2],
    background: [u8; 2],
    visible: bool,
    caret: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_editor_frame(
    title: bool,
    focus: bool,
    ime: bool,
    empty: bool,
    dpi: u32,
    blink: u32,
    current: u32,
    visible: bool,
) -> Frame {
    let focused = focus && !ime;
    let interval = if focused && !matches!(blink, 0 | u32::MAX) {
        blink.max(250)
    } else {
        0
    };
    let visible = visible || interval != current;
    Frame {
        hint: bytes(if !title && empty && !ime {
            "搜索名称或关键词"
        } else {
            ""
        }),
        interval,
        size: 12. * effective(dpi) as f32 / 96.,
        ink: [153, 255],
        background: [lens_organizer_editor_setup(title).background, 255],
        visible,
        caret: focused && visible,
    }
}

#[repr(u32)]
#[derive(Debug, PartialEq)]
enum Key {
    Pass,
    Save,
    Cancel,
    Close,
    First,
    Blur,
}
#[repr(C)]
struct Input {
    key: Key,
    ime: bool,
    filter: bool,
    paint: bool,
    commit: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_editor_input(
    msg: u32,
    key: usize,
    title: bool,
    mut ime: bool,
) -> Input {
    // Win32 WM_*, EM_SETSEL and EM_REPLACESEL. IME completion also changes
    // the search text. While composing, Enter and Escape belong to the IME.
    match msg {
        0x10d => ime = true,
        0x10e => ime = false,
        _ => {}
    }
    let input = match (msg, key, title, ime) {
        (0x100, 13, true, false) => Key::Save,
        (0x100, 27, true, false) => Key::Cancel,
        (0x100, 13, false, false) => Key::First,
        (0x100, 27, false, false) => Key::Close,
        (8, _, _, _) => Key::Blur,
        _ => Key::Pass,
    };
    let edited = matches!(
        msg,
        0x102 | 0x0c | 0x300 | 0x302..=0x304 | 0xc2 | 0x10e | 0x10f
    );
    let paint = edited
        || matches!(
            msg,
            0x30 | 5 | 7 | 8 | 0x100 | 0x101 | 0x201 | 0x202 | 0x114 | 0x115 | 0xb1 | 0x10d
        )
        || msg == 0x200 && key & 1 != 0;
    Input {
        key: input,
        ime,
        filter: !title && edited,
        paint,
        commit: title && msg == 8,
    }
}

#[repr(C)]
struct Request {
    visible: bool,
    post: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_editor_request(
    ready: bool,
    painting: bool,
    pending: bool,
    visible: bool,
    reset: bool,
    tick: bool,
) -> Request {
    let active = ready && !painting;
    Request {
        visible: if tick {
            !visible
        } else {
            visible || active && reset
        },
        post: active && !pending,
    }
}

#[repr(u32)]
#[derive(Debug, PartialEq)]
enum Title {
    Ignore,
    Invalid,
    Rename,
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_commit_title(
    previous: Text,
    value: Text,
    ctx: *mut c_void,
    emit: extern "C" fn(*mut c_void, Text),
) -> Title {
    let Some(title) = value.text().and_then(super::title) else {
        return Title::Invalid;
    };
    if title.as_bytes() == previous.slice() {
        return Title::Ignore;
    }
    emit(ctx, bytes(&title));
    Title::Rename
}

#[repr(u32)]
#[derive(PartialEq, Debug)]
enum Focus {
    Ignore,
    Clear,
    Close,
    Collapse,
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_focus(
    stopping: bool,
    applying: bool,
    menu: bool,
    dropping: bool,
    inside: bool,
    temporary: bool,
    search: bool,
) -> Focus {
    if stopping || applying || menu || dropping || inside {
        Focus::Ignore
    } else if temporary {
        Focus::Collapse
    } else if search {
        Focus::Close
    } else {
        Focus::Clear
    }
}
const _: () = {
    assert!(size_of::<Frame>() == 32 && size_of::<Placement>() == 32 && size_of::<Input>() == 8);
};

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn editor_timer_and_hint_follow_ime_and_focus() {
        for blink in [0, 1, 249, 250, 500, u32::MAX] {
            let plan = lens_organizer_editor_frame(false, true, false, true, 144, blink, 0, false);
            let ms = match blink {
                0 | u32::MAX => 0,
                1..=249 => 250,
                _ => blink,
            };
            assert_eq!(plan.interval, ms);
            assert_eq!(plan.caret, ms != 0);
            assert_eq!(plan.hint.text(), Some("搜索名称或关键词"));
            assert_eq!((plan.size, plan.ink), (18., [153, 255]));
            let ime = lens_organizer_editor_frame(false, true, true, true, 0, blink, 500, false);
            assert!(!ime.caret && ime.visible && ime.hint.slice().is_empty() && ime.interval == 0);
        }
        let title = lens_organizer_editor_frame(true, true, false, true, 0, 300, 300, false);
        assert!(!title.caret && title.hint.slice().is_empty());
        assert_eq!(title.background, [15, 255]);
        let rect = Rect {
            x: 10.,
            y: 5.,
            w: 100.,
            h: 20.,
        };
        let pos = lens_organizer_editor_placement(true, 240., Rect::default(), rect, 144);
        assert_eq!(
            (pos.w, pos.h, pos.font, pos.padding, pos.weight),
            (330, 30, -20, 5, 600)
        );
    }
    #[test]
    fn input_defers_ime_enter_and_coalesces_paints() {
        assert_eq!(
            lens_organizer_editor_input(0x100, 13, true, true).key,
            Key::Pass
        );
        assert_eq!(
            lens_organizer_editor_input(0x100, 13, true, false).key,
            Key::Save
        );
        assert_eq!(
            lens_organizer_editor_input(0x100, 27, false, false).key,
            Key::Close
        );
        assert_eq!(
            lens_organizer_editor_input(0x100, 13, false, false).key,
            Key::First
        );
        let end = lens_organizer_editor_input(0x10e, 0, false, true);
        assert!(end.filter && end.paint && !end.ime);
        assert!(!lens_organizer_editor_input(0x301, 0, false, false).filter);
        assert!(!lens_organizer_editor_request(true, false, true, false, true, false).post);
        assert_eq!(
            lens_organizer_focus(false, false, false, false, false, true, true),
            Focus::Collapse
        );
    }
}

//! Native controls retain Windows IME and accessibility. Keep the editor,
//! picker and sheet key routing identical even during synchronous teardown.
use super::*;
use crate::tooltip::{def_subclass, remove_subclass, set_subclass};
use windows_sys::Win32::{
    System::{LibraryLoader::GetModuleHandleW, SystemServices::MK_LBUTTON},
    UI::Input::Ime::*,
};

pub(super) const KEY: u32 = WM_APP + 530;
pub(super) const FOCUS: u32 = WM_APP + 531;
pub(super) const MOUSE: u32 = WM_APP + 540;
pub(super) const SURFACE_CHANGED: u32 = WM_APP + 541;
const COMPOSING: PCWSTR = w!("LumeTodoImeComposing");

#[unsafe(no_mangle)]
pub(super) extern "C" fn lens_todo_composing(hwnd: HWND) -> bool {
    unsafe {
        if !GetPropW(hwnd, COMPOSING.0).is_null() {
            return true;
        }
        let imc = ImmGetContext(hwnd);
        if imc.is_null() {
            return false;
        }
        let active = ImmGetCompositionStringW(imc, GCS_COMPSTR, null_mut(), 0) > 0;
        ImmReleaseContext(hwnd, imc);
        active
    }
}
pub(super) fn is_edit(hwnd: HWND) -> bool {
    let mut name = [0u16; 16];
    let n = unsafe { GetClassNameW(hwnd, name.as_mut_ptr(), 16) };
    n == 4
        && name[..4]
            .iter()
            .zip(b"EDIT")
            .all(|(&c, &expected)| c < 128 && (c as u8).to_ascii_uppercase() == expected)
}
unsafe extern "system" fn control(
    hwnd: HWND,
    msg: u32,
    w: usize,
    l: isize,
    id: usize,
    target: usize,
) -> isize {
    unsafe {
        let notify = |message, arg, data| SendMessageW(target as HWND, message, arg, data);
        if matches!(
            msg,
            WM_PAINT
                | WM_SETTEXT
                | WM_SETFONT
                | WM_ENABLE
                | WM_SHOWWINDOW
                | WM_SETFOCUS
                | WM_KILLFOCUS
                | WM_CHAR
                | WM_KEYDOWN
                | WM_KEYUP
                | WM_LBUTTONDOWN
                | WM_LBUTTONUP
                | WM_MOUSEWHEEL
                | WM_HSCROLL
                | WM_VSCROLL
                | EM_SETSEL
                | EM_REPLACESEL
                | WM_CUT
                | WM_PASTE
                | WM_CLEAR
                | WM_UNDO
                | BM_SETCHECK
                | BM_SETSTATE
                | WM_IME_COMPOSITION
                | WM_IME_ENDCOMPOSITION
        ) || msg == WM_MOUSEMOVE && w as u32 & MK_LBUTTON != 0
        {
            notify(SURFACE_CHANGED, msg as usize, 0);
            if IsWindow(hwnd) == 0 {
                return 0;
            }
        }
        match msg {
            WM_IME_STARTCOMPOSITION => {
                SetPropW(hwnd, COMPOSING.0, 1usize as _);
            }
            WM_IME_ENDCOMPOSITION => {
                RemovePropW(hwnd, COMPOSING.0);
            }
            WM_MOUSEACTIVATE | WM_LBUTTONDOWN => {
                notify(MOUSE, msg as usize, hwnd as isize);
            }
            WM_SETFOCUS => {
                notify(FOCUS, 0, hwnd as isize);
            }
            WM_GETDLGCODE => return def_subclass(hwnd, msg, w, l) | DLGC_WANTALLKEYS as isize,
            WM_KEYDOWN if !lens_todo_composing(hwnd) => {
                if w == b'A' as usize && GetKeyState(VK_CONTROL as i32) < 0 && is_edit(hwnd) {
                    SendMessageW(hwnd, EM_SETSEL, 0, -1);
                    return 0;
                }
                if matches!(
                    w as u16,
                    VK_TAB
                        | VK_ESCAPE
                        | VK_RETURN
                        | VK_LEFT
                        | VK_RIGHT
                        | VK_UP
                        | VK_DOWN
                        | VK_HOME
                        | VK_END
                ) && notify(KEY, w, hwnd as isize) != 0
                {
                    return 0;
                }
            }
            WM_CHAR if !lens_todo_composing(hwnd) => {
                if matches!(w as u16, VK_TAB | VK_ESCAPE)
                    || w == VK_RETURN as usize
                        && GetWindowLongPtrW(hwnd, GWL_STYLE) as i32 & ES_MULTILINE == 0
                {
                    return 0;
                }
            }
            WM_NCDESTROY => {
                RemovePropW(hwnd, COMPOSING.0);
                remove_subclass(hwnd, Some(control), id);
            }
            _ => {}
        }
        if msg != WM_NCDESTROY && IsWindow(hwnd) == 0 {
            return 0;
        }
        def_subclass(hwnd, msg, w, l)
    }
}
#[unsafe(no_mangle)]
pub(super) unsafe extern "C" fn lens_todo_add(
    parent: HWND,
    target: HWND,
    font: HFONT,
    kind: *const u16,
    label: *const u16,
    id: i32,
    style: u32,
    attach: extern "C" fn(HWND) -> bool,
) -> HWND {
    unsafe {
        let hwnd = CreateWindowExW(
            0,
            kind,
            label,
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | style,
            0,
            0,
            1,
            1,
            parent,
            id as isize as _,
            GetModuleHandleW(null()),
            null(),
        );
        if hwnd.is_null() {
            return hwnd;
        }
        SendMessageW(hwnd, WM_SETFONT, font as usize, 1);
        let button = PCWSTR(kind)
            .to_string()
            .is_ok_and(|name| name.eq_ignore_ascii_case("BUTTON"));
        let adapt = is_edit(hwnd) || button && style as i32 & BS_TYPEMASK != BS_OWNERDRAW;
        if adapt && !attach(hwnd) || set_subclass(hwnd, Some(control), 1, target as usize) == 0 {
            DestroyWindow(hwnd);
            return null_mut();
        }
        hwnd
    }
}
fn number(input: &[u16], min: i32, max: i32) -> Option<i32> {
    if input.is_empty() || input.len() > 10 {
        return None;
    }
    let mut n = 0i32;
    for &c in input {
        if !(48..=57).contains(&c) {
            return None;
        }
        n = n.checked_mul(10)?.checked_add((c - 48) as i32)?;
    }
    (min..=max).contains(&n).then_some(n)
}
#[unsafe(no_mangle)]
pub(super) extern "C" fn lens_todo_number(hwnd: HWND, min: i32, max: i32, out: &mut i32) -> bool {
    let mut text = [0u16; 12];
    let n = unsafe { GetWindowTextW(hwnd, text.as_mut_ptr(), 12) };
    if let Some(n) = number(&text[..n.max(0) as usize], min, max) {
        *out = n;
        true
    } else {
        false
    }
}
#[unsafe(no_mangle)]
pub(super) unsafe extern "C" fn lens_todo_focus(
    items: *const HWND,
    count: usize,
    current: HWND,
    backwards: bool,
) {
    if count == 0 {
        return;
    }
    // Do not retain any caller-owned control list across synchronous SetFocus.
    let target = next_focus(
        unsafe { std::slice::from_raw_parts(items, count) },
        current,
        backwards,
        |hwnd| unsafe { IsWindowEnabled(hwnd) != 0 && IsWindowVisible(hwnd) != 0 },
    );
    if let Some(target) = target {
        unsafe {
            SetFocus(target);
        }
    }
}
fn next_focus(
    items: &[HWND],
    current: HWND,
    backwards: bool,
    eligible: impl Fn(HWND) -> bool,
) -> Option<HWND> {
    let enabled: Vec<_> = items.iter().copied().filter(|&w| eligible(w)).collect();
    if enabled.is_empty() {
        return None;
    }
    let index = enabled.iter().position(|&w| w == current).unwrap_or(0);
    let next = if backwards {
        index + enabled.len() - 1
    } else {
        index + 1
    };
    Some(enabled[next % enabled.len()])
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tab_skips_hidden_cancel_and_disabled_fields_in_both_directions() {
        let [title, disabled, notes, cancel, save] = [101, 104, 105, 107, 106].map(|id| id as HWND);
        let fields = [title, disabled, notes, cancel, save];
        let next = |current, backwards| {
            next_focus(&fields, current, backwards, |w| {
                w != cancel && w != disabled
            })
        };
        assert_eq!(next(notes, false), Some(save));
        assert_eq!(next(save, true), Some(notes));
        assert_eq!(next(title, true), Some(save));
        assert_eq!(next(save, false), Some(title));
        assert_eq!(next(title, false), Some(notes));
        assert_eq!(next_focus(&fields, title, false, |_| false), None);
    }
    #[test]
    fn rejects_out_of_range_numeric_input() {
        let parse = |s: &str| number(&s.encode_utf16().collect::<Vec<_>>(), 0, i32::MAX);
        assert_eq!(parse("2147483647"), Some(i32::MAX));
        assert_eq!(parse("0012"), Some(12));
        for s in ["2147483648", "00000000000", "2.0", "-1", "１２", ""] {
            assert_eq!(parse(s), None)
        }
    }
}

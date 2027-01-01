use super::*;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;

pub(crate) type Callback =
    Option<unsafe extern "system" fn(HWND, u32, usize, isize, usize, usize) -> isize>;
// Match the Windows SDK comctl32.lib imports. Common Controls v5 lacks a
// named GetWindowSubclass export. The private names keep windows-sys raw
// import libraries from overriding the SDK ordinals during static linking.
#[link(name = "comctl32", kind = "raw-dylib")]
unsafe extern "system" {
    #[link_ordinal(410)]
    pub(crate) fn set_subclass(hwnd: HWND, callback: Callback, id: usize, data: usize) -> i32;
    #[link_ordinal(411)]
    fn get_subclass(hwnd: HWND, callback: Callback, id: usize, data: *mut usize) -> i32;
    #[link_ordinal(412)]
    pub(crate) fn remove_subclass(hwnd: HWND, callback: Callback, id: usize) -> i32;
    #[link_ordinal(413)]
    pub(crate) fn def_subclass(hwnd: HWND, msg: u32, w: usize, l: isize) -> isize;
}

const SUBCLASS: usize = 0x4c445754;
#[derive(Default)]
struct State {
    sizing: Cell<bool>,
    destroyed: Cell<bool>,
}

unsafe fn text(hwnd: HWND) -> Vec<u16> {
    unsafe {
        let mut current = TTTOOLINFOW {
            cbSize: std::mem::offset_of!(TTTOOLINFOW, lpReserved) as u32,
            ..Default::default()
        };
        if SendMessageW(hwnd, TTM_GETCURRENTTOOLW, 0, addr(&mut current)) == 0 {
            return vec![];
        }
        let mut text = vec![0u16; 8192];
        current.lpszText = text.as_mut_ptr();
        SendMessageW(hwnd, TTM_GETTEXTW, text.len(), addr(&mut current));
        text.truncate(text.iter().position(|&c| c == 0).unwrap_or(text.len() - 1));
        text
    }
}
unsafe fn style(hwnd: HWND) -> text::Style {
    unsafe {
        let dpi = GetDpiForWindow(hwnd);
        let mut s = text::Style {
            size: if dpi == 0 { 12. } else { dpi as f32 / 8. },
            weight: 400,
            italic: false,
            family: null(),
            flags: 0,
        };
        let handle = SendMessageW(hwnd, WM_GETFONT, 0, 0);
        let mut lf = LOGFONTW::default();
        if handle != 0
            && GetObjectW(
                handle as _,
                size_of::<LOGFONTW>() as _,
                (&raw mut lf).cast(),
            ) != 0
        {
            if lf.lfHeight != 0 {
                s.size = lf.lfHeight.unsigned_abs() as f32;
            }
            s.weight = lf.lfWeight;
            s.italic = lf.lfItalic != 0;
        }
        if GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & TTS_NOPREFIX != 0 {
            s.flags |= DT_NOPREFIX;
        }
        if SendMessageW(hwnd, TTM_GETMAXTIPWIDTH, 0, 0) > 0 {
            s.flags |= DT_WORDBREAK;
        }
        s
    }
}
unsafe fn resize(hwnd: HWND, state: &State, pos: *mut WINDOWPOS) {
    unsafe {
        let text = text(hwnd);
        if text.is_empty() || state.destroyed.get() {
            return;
        }
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        let work = if GetMonitorInfoW(
            MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        ) != 0
        {
            monitor.rcWork
        } else {
            RECT {
                left: 0,
                top: 0,
                right: GetSystemMetrics(SM_CXSCREEN),
                bottom: GetSystemMetrics(SM_CYSCREEN),
            }
        };
        let available = (work.right - work.left - 32).max(1);
        let max = SendMessageW(hwnd, TTM_GETMAXTIPWIDTH, 0, 0) as i32;
        let width = if max > 0 {
            available.min(max)
        } else {
            available
        };
        let extent = text::measure(&text, width as f32, &style(hwnd));
        if extent.X <= 0. || extent.Y <= 0. {
            return;
        }
        let mut bounds = RECT {
            left: 0,
            top: 0,
            right: extent.X.ceil() as i32 + 1,
            bottom: extent.Y.ceil() as i32 + 1,
        };
        SendMessageW(hwnd, TTM_ADJUSTRECT, 1, addr(&mut bounds));
        if state.destroyed.get() {
            return;
        }
        let p = &mut *pos;
        p.cx = bounds.right - bounds.left;
        p.cy = bounds.bottom - bounds.top;
        p.flags &= !SWP_NOSIZE;
        if p.flags & SWP_NOMOVE == 0 {
            p.x = p.x.clamp(work.left, work.left.max(work.right - p.cx));
            p.y = p.y.clamp(work.top, work.top.max(work.bottom - p.cy));
        }
    }
}
unsafe fn paint(hwnd: HWND, dc: HDC) {
    unsafe {
        let mut client = RECT::default();
        GetClientRect(hwnd, &mut client);
        let theme = OpenThemeData(hwnd, w!("TOOLTIP").0);
        let painted = theme != 0
            && DrawThemeBackground(theme, dc, TTP_STANDARD, TTSS_NORMAL, &client, null()) >= 0;
        if theme != 0 {
            CloseThemeData(theme);
        }
        if !painted {
            let brush = CreateSolidBrush(SendMessageW(hwnd, TTM_GETTIPBKCOLOR, 0, 0) as _);
            FillRect(dc, &client, brush);
            DeleteObject(brush);
            FrameRect(dc, &client, GetSysColorBrush(COLOR_WINDOWFRAME));
        }
        SendMessageW(hwnd, TTM_ADJUSTRECT, 0, addr(&mut client));
        let color = SendMessageW(hwnd, TTM_GETTIPTEXTCOLOR, 0, 0) as u32;
        text::draw_dc(dc, &text(hwnd), &client, color, &style(hwnd));
    }
}

unsafe extern "system" fn procedure(
    hwnd: HWND,
    msg: u32,
    w: usize,
    l: isize,
    id: usize,
    data: usize,
) -> isize {
    unsafe {
        // A tooltip callback may synchronously destroy the window while
        // DefSubclassProc or TTM_GETTEXTW resolves the label.
        let p = data as *const State;
        Rc::increment_strong_count(p);
        let state = Rc::from_raw(p);
        match msg {
            WM_NCDESTROY => {
                state.destroyed.set(true);
                remove_subclass(hwnd, Some(procedure), id);
                drop(Rc::from_raw(p));
            }
            WM_WINDOWPOSCHANGING if l != 0 && !state.sizing.get() => {
                state.sizing.set(true);
                let result = def_subclass(hwnd, msg, w, l);
                let pos = l as *mut WINDOWPOS;
                if !state.destroyed.get() && (*pos).flags & SWP_HIDEWINDOW == 0 {
                    resize(hwnd, &state, pos);
                }
                state.sizing.set(false);
                return result;
            }
            WM_PAINT => {
                let mut info = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut info);
                if !dc.is_null() {
                    paint(hwnd, dc);
                }
                EndPaint(hwnd, &info);
                return 0;
            }
            WM_PRINTCLIENT | WM_PRINT => {
                if w != 0 {
                    paint(hwnd, w as HDC)
                }
                return 0;
            }
            WM_ERASEBKGND => return 1,
            _ => {}
        }
        def_subclass(hwnd, msg, w, l)
    }
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lens_dwrite_tooltip(hwnd: HWND) -> bool {
    unsafe {
        if IsWindow(hwnd) == 0 {
            return false;
        }
        let mut data = 0;
        if get_subclass(hwnd, Some(procedure), SUBCLASS, &mut data) != 0 {
            return true;
        }
        let p = Rc::into_raw(Rc::new(State::default()));
        if set_subclass(hwnd, Some(procedure), SUBCLASS, p as usize) == 0 {
            drop(Rc::from_raw(p));
            return false;
        }
        true
    }
}

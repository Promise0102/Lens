//! Native Win32 controls. WebView is only created for explicit compatibility operations.
//! Queue commands for the main loop so COM message pumping cannot re-enter App.
use crate::{
    Screen, Settings,
    ipc::Action,
    settings::{LABELS, PAGES},
    web::View,
};
use std::mem::size_of;
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        NetworkManagement::IpHelper::*,
        Networking::WinSock::AF_UNSPEC,
        System::LibraryLoader::GetModuleHandleW,
        UI::{Controls::*, HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
    core::{Error, HSTRING, PCWSTR, Result, w},
};

#[derive(Copy, Clone, PartialEq)]
pub enum Command {
    Action(Action),
    Close,
    Quit,
    Stow,
    Pin,
    Options,
    Back,
    Default,
    Full,
    Connect,
    External,
    Demo,
    Retry,
    Changed,
    Resize,
    Network,
    SignIn,
    Remember,
    SignOut,
    Compatibility,
    Refresh,
    Previous,
    Next,
}
use Command::*;
const TRAY: u32 = WM_APP + 1;
const TASK: u32 = WM_APP + 2;
const PAGES_ACTION: [Action; 4] = [
    Action::Monitor,
    Action::Advanced,
    Action::Sms,
    Action::Traffic,
];
const PIN: usize = 1;
const OPTIONS: usize = 2;
const ADDRESS: usize = 3;
const TITLE: usize = 4;
const HINT: usize = 5;
const CONNECT: usize = 6;
const DEMO: usize = 7;
const RESET: usize = 8;
const OPEN: usize = 9;
const BACK: usize = 10;
const BANNER: usize = 11;
const RETRY: usize = 12;
const STATE: usize = 13;
const NAV: usize = 14;
const PASSWORD: usize = 18;
const LOGIN: usize = 19;
const REMEMBER: usize = 20;
const LOGOUT: usize = 21;
const COMPAT: usize = 22;
const REFRESH: usize = 23;
const SENDER: usize = 24;
const BODY: usize = 25;
const COUNT: usize = 26;
const PREV: usize = 27;
const NEXT: usize = 28;
const HINT2: usize = 29;
const METRIC: usize = 30;
const RESTORE: usize = METRIC + 10;
const QUIT: usize = 41;
const FULL: usize = 42;
const HIDE: usize = 43;
const CLOSE: usize = 44;
const CHANGED: usize = 45;
const RESIZE: usize = 46;
const NETWORK: usize = 47;
const BG: COLORREF = COLORREF(0x0c0907);

fn material(hwnd: HWND) {
    let set = |key, value: u32| unsafe {
        DwmSetWindowAttribute(hwnd, key, (&value as *const u32).cast(), 4)
    };
    let _ = set(DWMWA_USE_IMMERSIVE_DARK_MODE, 1);
    let _ = set(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND.0 as u32);
    let _ = set(DWMWA_BORDER_COLOR, 0x00978d89);
    // Preserve the previous Windows 11 acrylic and full-window glass.
    // Windows 10 and older compositors keep the opaque class background.
    let full = MARGINS {
        cxLeftWidth: -1,
        cxRightWidth: -1,
        cyTopHeight: -1,
        cyBottomHeight: -1,
    };
    unsafe {
        let acrylic = set(DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_TRANSIENTWINDOW.0 as u32).is_ok()
            && DwmExtendFrameIntoClientArea(hwnd, &full).is_ok();
        if !acrylic {
            let _ = set(DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_NONE.0 as u32);
            let _ = DwmExtendFrameIntoClientArea(hwnd, &MARGINS::default());
        }
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, acrylic as isize);
        let _ = InvalidateRect(Some(hwnd), None, true);
    }
}

fn translate(id: usize) -> Option<Command> {
    Some(match id {
        LOGIN => SignIn,
        REMEMBER => Remember,
        LOGOUT => SignOut,
        COMPAT => Compatibility,
        REFRESH => Refresh,
        PREV => Previous,
        NEXT => Next,
        PIN => Pin,
        OPTIONS => Options,
        CONNECT => Connect,
        DEMO => Demo,
        RESET => Default,
        OPEN => External,
        BACK => Back,
        RETRY => Retry,
        NAV..=17 => Action(PAGES_ACTION[id - NAV]),
        RESTORE => Action(Action::Restore),
        QUIT => Quit,
        FULL => Full,
        HIDE => Stow,
        CLOSE => Close,
        CHANGED => Changed,
        RESIZE => Resize,
        NETWORK => Network,
        _ => return None,
    })
}
fn send(hwnd: HWND, id: usize) {
    unsafe {
        let _ = PostMessageW(Some(hwnd), TASK, WPARAM(id), LPARAM(0));
    }
}
unsafe extern "system" fn network_change(
    ctx: *const std::ffi::c_void,
    _: *const MIB_UNICASTIPADDRESS_ROW,
    _: MIB_NOTIFICATION_TYPE,
) {
    // Post a notification only. Do not inspect or store the user's addresses.
    send(HWND(ctx.cast_mut()), NETWORK);
}
fn font(size: i32, weight: i32) -> HFONT {
    unsafe {
        CreateFontW(
            -size,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            w!("Microsoft YaHei UI"),
        )
    }
}
fn read(hwnd: HWND) -> String {
    let mut buf = [0u16; 2048];
    // A long SMS must not be reassigned every time a layout changes. Doing
    // so would reset the user's scroll and text selection in the read view.
    let count = unsafe { GetWindowTextLengthW(hwnd) };
    if count >= buf.len() as i32 {
        let mut text = vec![0u16; count.min(16_384) as usize + 1];
        let len = unsafe { GetWindowTextW(hwnd, &mut text) };
        return String::from_utf16_lossy(&text[..len as usize]);
    }
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..len as usize])
}
fn paint(item: &DRAWITEMSTRUCT) {
    let id = item.CtlID as usize;
    let label =
        matches!(id, TITLE | HINT | HINT2 | SENDER | COUNT | BANNER | STATE) || id >= METRIC;
    let dc = item.hDC;
    let mut r = item.rcItem;
    let text = read(item.hwndItem);
    unsafe {
        let selected = GetWindowLongPtrW(item.hwndItem, GWLP_USERDATA) != 0;
        let glass =
            GetParent(item.hwndItem).is_ok_and(|h| GetWindowLongPtrW(h, GWLP_USERDATA) != 0);
        let bg = CreateSolidBrush(if glass { COLORREF(0) } else { BG });
        FillRect(dc, &r, bg);
        let _ = DeleteObject(bg.into());
        if (METRIC..RESTORE).contains(&id) {
            let brush = CreateSolidBrush(COLORREF(0x28231f));
            let saved = SelectObject(dc, brush.into());
            let pen = SelectObject(dc, GetStockObject(NULL_PEN));
            let _ = RoundRect(dc, 0, 0, r.right, r.bottom, 16, 16);
            SelectObject(dc, pen);
            SelectObject(dc, saved);
            let _ = DeleteObject(brush.into());
            let dpi = GetDpiForWindow(item.hwndItem).max(96) as i32;
            let (label, value) = text.split_once('\n').unwrap_or(("", &text));
            let compact = r.bottom * 96 / dpi < 45;
            let half = r.bottom / 2;
            SetBkMode(dc, TRANSPARENT);
            for (caption, top, bottom, size, color, weight) in [
                (
                    label,
                    if compact {
                        0
                    } else {
                        (half - 20 * dpi / 96).max(0)
                    },
                    half,
                    if compact { 10 } else { 12 },
                    0xc8b9ac,
                    400,
                ),
                (
                    value,
                    half,
                    if compact {
                        r.bottom
                    } else {
                        (half + 27 * dpi / 96).min(r.bottom)
                    },
                    if compact { 12 } else { 16 },
                    0xfff7ef,
                    600,
                ),
            ] {
                let face = font(size * dpi / 96, weight);
                let old = SelectObject(dc, face.into());
                SetTextColor(dc, COLORREF(color));
                let mut box_rect = RECT {
                    left: 6,
                    top,
                    right: r.right - 6,
                    bottom,
                };
                DrawTextW(
                    dc,
                    &mut caption.encode_utf16().collect::<Vec<_>>(),
                    &mut box_rect,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                );
                SelectObject(dc, old);
                let _ = DeleteObject(face.into());
            }
            return;
        }
        if !label {
            let color = if item.itemState.0 & ODS_SELECTED.0 != 0 {
                0x74422a
            } else if selected {
                0xaa6230
            } else {
                0x382f29
            };
            let brush = CreateSolidBrush(COLORREF(color));
            let old = SelectObject(dc, brush.into());
            let pen = SelectObject(dc, GetStockObject(NULL_PEN));
            let radius = (r.bottom - r.top) / 2;
            let _ = RoundRect(dc, 0, 0, r.right, r.bottom, radius, radius);
            SelectObject(dc, pen);
            SelectObject(dc, old);
            let _ = DeleteObject(brush.into());
            if item.itemState.0 & ODS_FOCUS.0 != 0 && item.itemState.0 & ODS_NOFOCUSRECT.0 == 0 {
                let mut focus = r;
                let _ = InflateRect(&mut focus, -5, -4);
                let _ = DrawFocusRect(dc, &focus);
            }
        }
        let size = match id {
            TITLE => 20,
            HINT | BANNER | STATE => 12,
            _ => 13,
        };
        let f = font(
            size * GetDpiForWindow(item.hwndItem) as i32 / 96,
            if id == TITLE || selected { 600 } else { 400 },
        );
        let old = SelectObject(dc, f.into());
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(
            dc,
            COLORREF(if id == HINT {
                0xe0cab7
            } else if id == BANNER || id == STATE {
                0xffd4a5
            } else {
                0xfff5ef
            }),
        );
        let align = if id == BANNER || id == STATE {
            DT_LEFT
        } else {
            DT_CENTER
        };
        let flags = if id == HINT {
            DT_WORDBREAK
        } else {
            DT_SINGLELINE | DT_VCENTER
        };
        let _ = DrawTextW(
            dc,
            &mut text.encode_utf16().collect::<Vec<_>>(),
            &mut r,
            align | flags | DT_NOPREFIX | DT_END_ELLIPSIS,
        );
        SelectObject(dc, old);
        let _ = DeleteObject(f.into());
    }
}

fn menu(hwnd: HWND) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };
        let _ = AppendMenuW(menu, MF_STRING, RESTORE, w!("显示小窗"));
        for (i, label) in LABELS.iter().enumerate() {
            let _ = AppendMenuW(menu, MF_STRING, NAV + i, &HSTRING::from(*label));
        }
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let pinned = GetDlgItem(Some(hwnd), PIN as i32)
            .is_ok_and(|h| GetWindowLongPtrW(h, GWLP_USERDATA) != 0);
        let _ = AppendMenuW(
            menu,
            if pinned { MF_CHECKED } else { MF_STRING },
            PIN,
            w!("窗口置顶"),
        );
        let _ = AppendMenuW(menu, MF_STRING, OPTIONS, w!("连接设置"));
        let _ = AppendMenuW(menu, MF_STRING, FULL, w!("浏览器打开完整版"));
        let _ = AppendMenuW(menu, MF_STRING, QUIT, w!("退出"));
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let id = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            None,
            hwnd,
            None,
        );
        let _ = DestroyMenu(menu);
        if id.0 != 0 {
            send(hwnd, id.0 as usize);
        }
    }
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: the class receives only the native system structures associated
    // with these messages. Do not retain pointers across the dispatch.
    unsafe {
        match msg {
            WM_DWMCOMPOSITIONCHANGED => material(hwnd),
            WM_ERASEBKGND if GetWindowLongPtrW(hwnd, GWLP_USERDATA) != 0 => {
                let mut client = RECT::default();
                let _ = GetClientRect(hwnd, &mut client);
                let black = HBRUSH(GetStockObject(BLACK_BRUSH).0);
                FillRect(HDC(w.0 as *mut _), &client, black);
                return LRESULT(1);
            }
            WM_COMMAND => {
                let id = w.0 & 65535;
                if id == ADDRESS && w.0 >> 16 == EN_CHANGE as usize {
                    send(hwnd, CHANGED);
                } else if w.0 >> 16 == 0 {
                    send(hwnd, id);
                }
            }
            WM_CTLCOLORSTATIC if GetDlgCtrlID(HWND(l.0 as *mut _)) == BODY as i32 => {
                let dc = HDC(w.0 as *mut _);
                let color = COLORREF(0x28231f);
                SetTextColor(dc, COLORREF(0xfff7ef));
                SetBkColor(dc, color);
                SetDCBrushColor(dc, color);
                return LRESULT(GetStockObject(DC_BRUSH).0 as isize);
            }
            WM_DRAWITEM if l.0 != 0 => {
                paint(&*(l.0 as *const DRAWITEMSTRUCT));
                return LRESULT(1);
            }
            WM_GETMINMAXINFO if l.0 != 0 => {
                let dpi = GetDpiForWindow(hwnd).max(96) as i32;
                let work = monitor_info(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST)).rcWork;
                (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT {
                    x: (380 * dpi / 96).min(work.right - work.left),
                    y: (432 * dpi / 96).min(work.bottom - work.top),
                };
            }
            WM_DPICHANGED if l.0 != 0 => {
                let suggested = *(l.0 as *const RECT);
                let monitor = MonitorFromRect(&suggested, MONITOR_DEFAULTTONEAREST);
                let r = fit(suggested, monitor_info(monitor).rcWork);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                send(hwnd, RESIZE);
            }
            WM_SIZE => send(
                hwnd,
                if w.0 == SIZE_MINIMIZED as usize {
                    HIDE
                } else {
                    RESIZE
                },
            ),
            WM_CLOSE => send(hwnd, CLOSE),
            WM_ENDSESSION if w.0 != 0 => send(hwnd, QUIT),
            TRAY => match l.0 as u32 {
                WM_LBUTTONUP => send(hwnd, RESTORE),
                WM_RBUTTONUP => menu(hwnd),
                _ => {}
            },
            _ => return DefWindowProcW(hwnd, msg, w, l),
        }
        LRESULT(0)
    }
}

// Use a single desktop coordinate system for monitor origins. Sizes are DIPs
// on the target monitor, not the system DPI used for the virtual desktop.
fn save_bounds(s: &mut Settings, r: RECT, system: u32, monitor: u32) {
    let pos = 96. / system.max(96) as f64;
    let unit = 96. / monitor.max(96) as f64;
    s.x = Some(r.left as f64 * pos);
    s.y = Some(r.top as f64 * pos);
    s.width = (r.right - r.left) as f64 * unit;
    s.height = (r.bottom - r.top) as f64 * unit;
}

fn coordinates(s: &Settings, system: u32) -> Option<(i32, i32)> {
    let (x, y) = s.x.zip(s.y)?;
    let scale = system.max(96) as f64 / 96.;
    Some(((x * scale).round() as i32, (y * scale).round() as i32))
}

fn fit(r: RECT, work: RECT) -> RECT {
    let width = r
        .right
        .saturating_sub(r.left)
        .clamp(1, work.right - work.left);
    let height = r
        .bottom
        .saturating_sub(r.top)
        .clamp(1, work.bottom - work.top);
    let visible =
        r.right > work.left && r.left < work.right && r.bottom > work.top && r.top < work.bottom;
    let (left, top) = if visible {
        (
            r.left.clamp(work.left, work.right - width),
            r.top.clamp(work.top, work.bottom - height),
        )
    } else {
        (
            work.left + (work.right - work.left - width) / 2,
            work.top + (work.bottom - work.top - height) / 2,
        )
    };
    RECT {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}

fn target_rect(s: &Settings, position: Option<(i32, i32)>, dpi: u32) -> RECT {
    let scale = dpi.max(96) as f64 / 96.;
    let width = (s.width * scale).round() as i32;
    let height = (s.height * scale).round() as i32;
    let (left, top) = position.unwrap_or((i32::MIN, i32::MIN));
    RECT {
        left,
        top,
        right: left.saturating_add(width),
        bottom: top.saturating_add(height),
    }
}

fn monitor_info(monitor: HMONITOR) -> MONITORINFO {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..std::default::Default::default()
    };
    unsafe {
        if !GetMonitorInfoW(monitor, &mut info).as_bool()
            || info.rcWork.right <= info.rcWork.left
            || info.rcWork.bottom <= info.rcWork.top
        {
            info.rcWork = RECT {
                left: 0,
                top: 0,
                right: GetSystemMetrics(SM_CXSCREEN).max(1),
                bottom: GetSystemMetrics(SM_CYSCREEN).max(1),
            };
            info.rcMonitor = info.rcWork;
        }
    }
    info
}

fn placement(s: &Settings) -> RECT {
    unsafe {
        let system = GetDpiForSystem().max(96);
        let position = coordinates(s, system);
        let monitor = if position.is_some() {
            MonitorFromRect(&target_rect(s, position, system), MONITOR_DEFAULTTOPRIMARY)
        } else {
            MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY)
        };
        let (mut dpi, mut y) = (system, system);
        if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut y).is_err() {
            dpi = system;
        }
        fit(target_rect(s, position, dpi), monitor_info(monitor).rcWork)
    }
}

fn screen_bounds(r: RECT, info: MONITORINFO) -> RECT {
    // WINDOWPLACEMENT uses workspace coordinates for a standard top-level window.
    let dx = info.rcWork.left - info.rcMonitor.left;
    let dy = info.rcWork.top - info.rcMonitor.top;
    RECT {
        left: r.left + dx,
        right: r.right + dx,
        top: r.top + dy,
        bottom: r.bottom + dy,
    }
}

pub struct Host {
    pub hwnd: HWND,
    items: [HWND; RESTORE],
    icon: HICON,
    edit_font: HFONT,
    network: HANDLE,
}
impl Host {
    pub fn new(s: &Settings) -> Result<Self> {
        unsafe {
            let module = HINSTANCE(GetModuleHandleW(None)?.0);
            let class = w!("LensWiFiWindow");
            let icon = LoadIconW(Some(module), PCWSTR(1usize as *const u16))
                .or_else(|_| LoadIconW(None, IDI_APPLICATION))?;
            let bg = CreateSolidBrush(BG);
            let wc = WNDCLASSW {
                hInstance: module,
                lpfnWndProc: Some(proc),
                lpszClassName: class,
                hIcon: icon,
                hbrBackground: bg,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                ..std::default::Default::default()
            };
            if RegisterClassW(&wc) == 0 {
                return Err(Error::from_thread());
            }
            let r = placement(s);
            let (mut x, mut y, width, height) = (r.left, r.top, r.right - r.left, r.bottom - r.top);
            if cfg!(feature = "fixture") {
                x = -12000;
                y = -12000;
            }
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class,
                w!("Lens · WiFi"),
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                x,
                y,
                width,
                height,
                None,
                None,
                Some(module),
                None,
            )?;
            material(hwnd);
            let mut items = [HWND::default(); RESTORE];
            let edit_font = font(15 * GetDpiForWindow(hwnd).max(96) as i32 / 96, 400);
            for (i, item) in items.iter_mut().enumerate().skip(1) {
                let (class, style) = if i == PASSWORD {
                    (
                        w!("EDIT"),
                        WINDOW_STYLE((ES_PASSWORD | ES_AUTOHSCROLL) as u32)
                            | WS_BORDER
                            | WS_TABSTOP,
                    )
                } else if i == BODY {
                    (
                        w!("EDIT"),
                        WINDOW_STYLE((ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32)
                            | WS_VSCROLL
                            | WS_TABSTOP,
                    )
                } else if i == ADDRESS {
                    (
                        w!("EDIT"),
                        WINDOW_STYLE(ES_AUTOHSCROLL as u32) | WS_BORDER | WS_TABSTOP,
                    )
                } else {
                    (
                        w!("BUTTON"),
                        WINDOW_STYLE(BS_OWNERDRAW as u32)
                            | if matches!(i, TITLE | HINT | HINT2 | SENDER | COUNT | BANNER | STATE)
                                || i >= METRIC
                            {
                                WS_DISABLED
                            } else {
                                WS_TABSTOP
                            },
                    )
                };
                *item = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    class,
                    w!(""),
                    WS_CHILD | style,
                    0,
                    0,
                    0,
                    0,
                    Some(hwnd),
                    Some(HMENU(i as *mut _)),
                    Some(module),
                    None,
                )?;
            }
            SendMessageW(
                items[ADDRESS],
                WM_SETFONT,
                Some(WPARAM(edit_font.0 as usize)),
                Some(LPARAM(1)),
            );
            SendMessageW(items[ADDRESS], EM_SETLIMITTEXT, Some(WPARAM(1024)), None);
            for control in [PASSWORD, BODY] {
                SendMessageW(
                    items[control],
                    WM_SETFONT,
                    Some(WPARAM(edit_font.0 as usize)),
                    Some(LPARAM(1)),
                );
            }
            SendMessageW(items[PASSWORD], EM_SETLIMITTEXT, Some(WPARAM(1024)), None);
            SendMessageW(
                items[PASSWORD],
                EM_SETCUEBANNER,
                Some(WPARAM(1)),
                Some(LPARAM(w!("设备管理密码").as_ptr() as isize)),
            );
            if SetTimer(Some(hwnd), 1, 80, None) == 0 {
                return Err(Error::from_thread());
            }
            let mut network = HANDLE::default();
            if !cfg!(any(test, feature = "fixture")) {
                let _ = NotifyUnicastIpAddressChange(
                    AF_UNSPEC,
                    Some(network_change),
                    Some(hwnd.0),
                    false,
                    &mut network,
                );
            }
            let host = Self {
                hwnd,
                items,
                icon,
                edit_font,
                network,
            };
            host.set_address(&s.url);
            Ok(host)
        }
    }
    fn tray_icon(&self) -> NOTIFYICONDATAW {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
            hIcon: self.icon,
            uCallbackMessage: TRAY,
            ..std::default::Default::default()
        };
        for (slot, ch) in data.szTip.iter_mut().zip("Lens · WiFi".encode_utf16()) {
            *slot = ch;
        }
        data
    }
    fn tray(&self, add: bool) {
        if cfg!(feature = "fixture") {
            return;
        }
        let data = self.tray_icon();
        unsafe {
            let _ = Shell_NotifyIconW(if add { NIM_ADD } else { NIM_DELETE }, &data);
        }
    }
    pub fn show(&self, pin: bool) {
        if cfg!(feature = "fixture") {
            return;
        }
        self.tray(false);
        self.pin(pin);
        unsafe {
            let _ = ShowWindow(
                self.hwnd,
                if IsIconic(self.hwnd).as_bool() {
                    SW_RESTORE
                } else {
                    SW_SHOW
                },
            );
            let _ = SetForegroundWindow(self.hwnd);
        }
    }
    pub fn hide(&self, tray: bool) {
        self.tray(tray);
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }
    pub fn pin(&self, pin: bool) {
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                Some(if pin { HWND_TOPMOST } else { HWND_NOTOPMOST }),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
    pub fn take_password(&self) -> zeroize::Zeroizing<String> {
        let mut buf = zeroize::Zeroizing::new([0u16; 1025]);
        let len =
            unsafe { GetWindowTextW(self.items[PASSWORD], buf.as_mut_slice()) }.max(0) as usize;
        self.clear_password();
        zeroize::Zeroizing::new(String::from_utf16_lossy(&buf[..len]))
    }
    pub fn clear_password(&self) {
        unsafe {
            let _ = SetWindowTextW(self.items[PASSWORD], w!(""));
            SendMessageW(self.items[PASSWORD], EM_EMPTYUNDOBUFFER, None, None);
        }
    }
    pub fn focus_password(&self) {
        if !cfg!(any(test, feature = "fixture")) {
            unsafe {
                let _ = SetFocus(Some(self.items[PASSWORD]));
            }
        }
    }
    pub fn address(&self) -> String {
        read(self.items[ADDRESS])
    }
    pub fn set_address(&self, text: &str) {
        unsafe {
            let _ = SetWindowTextW(self.items[ADDRESS], &HSTRING::from(text));
        }
    }
    pub fn focus_address(&self) {
        unsafe {
            let _ = SetFocus(Some(self.items[ADDRESS]));
            SendMessageW(
                self.items[ADDRESS],
                EM_SETSEL,
                Some(WPARAM(0)),
                Some(LPARAM(-1)),
            );
        }
    }
    pub fn launch(&self, url: &str) {
        if cfg!(any(test, feature = "fixture")) {
            return;
        }
        unsafe {
            let _ = ShellExecuteW(
                Some(self.hwnd),
                w!("open"),
                &HSTRING::from(url),
                None,
                None,
                SW_SHOW,
            );
        }
    }
    pub fn bounds(&self, s: &mut Settings) {
        if cfg!(feature = "fixture") {
            return;
        }
        unsafe {
            let mut r = RECT::default();
            if IsIconic(self.hwnd).as_bool() || IsZoomed(self.hwnd).as_bool() {
                let mut info = WINDOWPLACEMENT {
                    length: size_of::<WINDOWPLACEMENT>() as u32,
                    ..std::default::Default::default()
                };
                if GetWindowPlacement(self.hwnd, &mut info).is_err() {
                    return;
                }
                let monitor = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
                r = screen_bounds(info.rcNormalPosition, monitor_info(monitor));
            } else if GetWindowRect(self.hwnd, &mut r).is_err() {
                return;
            }
            save_bounds(s, r, GetDpiForSystem(), GetDpiForWindow(self.hwnd));
        }
    }
    pub fn render(
        &self,
        screen: Screen,
        pin: bool,
        demo: bool,
        warning: bool,
        active: &str,
        note: &str,
        ready: bool,
        view: Option<&View>,
        hidden: bool,
        panel: Option<&crate::dashboard::Dashboard>,
        remember: bool,
        signing: bool,
    ) {
        let mut rect = RECT::default();
        unsafe {
            if GetClientRect(self.hwnd, &mut rect).is_err() {
                return;
            }
        }
        let dpi = unsafe { GetDpiForWindow(self.hwnd) }.max(96) as i32;
        let px = |n: i32| n * dpi / 96;
        let width = rect.right * 96 / dpi;
        let height = rect.bottom * 96 / dpi;
        let mut shown = [false; RESTORE];
        let mut place = |id: usize, x: i32, y: i32, w: i32, h: i32, title: &str, selected: bool| {
            let item = self.items[id];
            unsafe {
                let changed =
                    SetWindowLongPtrW(item, GWLP_USERDATA, selected as isize) != selected as isize;
                if id != ADDRESS && id != PASSWORD && read(item) != title {
                    let _ = SetWindowTextW(item, &HSTRING::from(title));
                }
                let _ = SetWindowPos(
                    item,
                    None,
                    px(x),
                    px(y),
                    px(w),
                    px(h),
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                if changed {
                    let _ = InvalidateRect(Some(item), None, false);
                }
            }
            shown[id] = true;
        };
        let online = screen == Screen::Online;
        let busy = screen == Screen::Opening;
        let missing = screen == Screen::Missing;
        let state = if demo && online {
            "离线体验"
        } else if online {
            "UDX710"
        } else if busy {
            "加载中"
        } else if screen == Screen::Edit {
            "本机设置"
        } else {
            "未连接"
        };
        if view.is_some() && !cfg!(feature = "fixture") {
            place(COMPAT, 12, 7, 100, 30, "返回原生", false);
        } else {
            place(
                STATE,
                16,
                7,
                width - 196,
                30,
                if screen == Screen::Login {
                    "设备登录"
                } else if !note.is_empty() && online {
                    note
                } else {
                    state
                },
                false,
            );
        }
        place(
            PIN,
            width - 172,
            7,
            68,
            30,
            if pin { "已置顶" } else { "置顶" },
            pin,
        );
        place(
            OPTIONS,
            width - 96,
            7,
            84,
            30,
            "连接设置",
            screen == Screen::Edit,
        );
        let top = if online && (warning || demo) {
            place(
                BANNER,
                16,
                45,
                width - 126,
                30,
                if demo {
                    "离线体验  ·  仅显示模拟数据"
                } else {
                    "暂时无法访问设备"
                },
                false,
            );
            place(
                RETRY,
                width - 96,
                45,
                84,
                30,
                if demo { "连接设备" } else { "重新连接" },
                false,
            );
            82
        } else {
            44
        };
        let nav = online && PAGES.contains(&active);
        if nav {
            let step = (width - 18) / 4;
            for (i, label) in LABELS.iter().enumerate() {
                place(
                    NAV + i,
                    12 + i as i32 * step,
                    height - 49,
                    step - 6,
                    38,
                    label,
                    active == PAGES[i],
                );
            }
        }
        if screen == Screen::Login {
            let address = self.address();
            let w = (width - 40).min(390);
            let x = (width - w) / 2;
            let y = ((height - 310) / 2 + 10).max(44);
            place(TITLE, x, y, w, 34, "登录 WiFi 设备", false);
            place(
                HINT,
                x,
                y + 36,
                w,
                42,
                if note.is_empty() { &address } else { note },
                false,
            );
            place(PASSWORD, x, y + 85, w, 34, "", false);
            place(
                REMEMBER,
                x,
                y + 128,
                w,
                31,
                if remember {
                    "✓  本机加密保留会话"
                } else {
                    "仅本次登录  ·  点此保留会话"
                },
                remember,
            );
            place(
                LOGIN,
                x,
                y + 170,
                w,
                38,
                if signing { "正在登录…" } else { "登录" },
                true,
            );
            place(COMPAT, x, y + 218, w / 2 - 4, 34, "完整操作", false);
            place(
                DEMO,
                x + w / 2 + 4,
                y + 218,
                w / 2 - 4,
                34,
                "离线体验",
                false,
            );
            place(
                HINT2,
                x,
                y + 262,
                w,
                30,
                "只在可信网络使用，密码不会保存。",
                false,
            );
            unsafe {
                let _ = EnableWindow(self.items[LOGIN], !signing);
            }
        } else if online && view.is_none() {
            let panel = panel.expect("native screen has a model");
            let sms = active == "sms";
            let y = top + 3;
            let w = width - 28;
            place(
                TITLE,
                14,
                y,
                w - 89,
                36,
                if !panel.received {
                    "正在读取…"
                } else if !panel.available {
                    "设备数据不可用"
                } else {
                    LABELS[PAGES.iter().position(|p| *p == active).unwrap_or(0)]
                },
                false,
            );
            place(REFRESH, width - 96, y + 2, 82, 32, "刷新", false);
            let controls = height - 96;
            if !demo {
                place(LOGOUT, 14, controls, (w - 8) / 3, 32, "退出登录", false);
                place(
                    COMPAT,
                    22 + (w - 8) / 3,
                    controls,
                    w - (w - 8) / 3 - 8,
                    32,
                    match active {
                        "traffic" => "限额与重置  ·  完整操作",
                        "advanced" => "频段与锁定  ·  完整操作",
                        "sms" => "发送与管理  ·  完整操作",
                        _ => "完整操作",
                    },
                    false,
                );
            } else {
                place(COMPAT, 14, controls, w, 32, "完整操作  ·  离线体验", false);
            }
            let first = y + 42;
            if sms {
                let total = panel.rows.len();
                if let Some((sender, body)) = panel.rows.get(panel.index) {
                    place(SENDER, 14, first, w, 33, sender, true);
                    place(
                        BODY,
                        14,
                        first + 37,
                        w,
                        (controls - first - 86).max(35),
                        body,
                        false,
                    );
                    place(PREV, 14, controls - 42, 84, 32, "上一条", false);
                    place(
                        COUNT,
                        104,
                        controls - 42,
                        w - 180,
                        32,
                        &format!("{} / {total}", panel.index + 1),
                        false,
                    );
                    place(NEXT, width - 98, controls - 42, 84, 32, "下一条", false);
                } else {
                    place(
                        HINT,
                        14,
                        first + 24,
                        w,
                        42,
                        if panel.received && panel.available {
                            "收件箱暂无短信"
                        } else if panel.received {
                            "暂时无法读取短信"
                        } else {
                            "正在读取收件箱…"
                        },
                        false,
                    );
                }
            } else if !panel.rows.is_empty() && panel.available {
                let rows = panel.rows.len().min(10).div_ceil(2) as i32;
                // A 380 × 432 window has only about 170 DIP below the banner.
                // Keep the last metric row above the operations and tab bars.
                let row_height = ((controls - first) / rows).clamp(26, 103);
                let cell = (w - 8) / 2;
                for (index, (label, text)) in panel.rows.iter().take(10).enumerate() {
                    let col = (index % 2) as i32;
                    place(
                        METRIC + index,
                        14 + col * (cell + 8),
                        first + index as i32 / 2 * row_height,
                        cell,
                        row_height - 5,
                        &format!("{label}\n{text}"),
                        false,
                    );
                }
            } else {
                place(
                    HINT,
                    14,
                    first + 14,
                    w,
                    42,
                    if panel.received {
                        "请检查设备网络，或点「完整操作」打开原管理页。"
                    } else {
                        "正在获取设备信息…"
                    },
                    false,
                );
            }
        } else if !online {
            let w = (width - 36).min(400);
            let x = (width - w) / 2;
            let y = (height - 288) / 2 + 12;
            let title = match screen {
                Screen::Opening if demo => "正在载入离线体验",
                Screen::Opening => "正在连接路由器",
                Screen::Missing => "需要 WebView2 运行时",
                Screen::Failed => "暂时无法连接路由器",
                _ => "连接设置",
            };
            place(TITLE, x, y, w, 35, title, false);
            place(
                HINT,
                x,
                y + 42,
                w,
                44,
                if !note.is_empty() {
                    note
                } else if busy {
                    "正在打开管理页…"
                } else {
                    "输入路由器的局域网地址和端口。"
                },
                false,
            );
            if !busy {
                place(ADDRESS, x, y + 92, w - 80, 32, "", false);
                place(RESET, x + w - 72, y + 92, 72, 32, "默认", false);
            }
            place(
                CONNECT,
                x,
                y + 137,
                w,
                40,
                if busy {
                    "取消连接"
                } else if screen == Screen::Edit {
                    "连接路由器"
                } else {
                    "重新连接"
                },
                true,
            );
            if !busy {
                place(DEMO, x, y + 187, w / 2 - 4, 36, "离线体验", false);
                place(
                    OPEN,
                    x + w / 2 + 4,
                    y + 187,
                    w / 2 - 4,
                    36,
                    if missing {
                        "获取运行时"
                    } else {
                        "浏览器完整版"
                    },
                    false,
                );
                if ready {
                    place(
                        BACK,
                        x,
                        y + 234,
                        w,
                        34,
                        if demo {
                            "返回离线体验"
                        } else {
                            "返回管理页"
                        },
                        false,
                    );
                }
            }
        }
        for (i, &show) in shown.iter().enumerate().skip(1) {
            if !show {
                unsafe {
                    let _ = ShowWindow(self.items[i], SW_HIDE);
                    if i == BODY && GetWindowTextLengthW(self.items[i]) > 0 {
                        let _ = SetWindowTextW(self.items[i], w!(""));
                    }
                }
            }
        }
        if let Some(view) = view {
            view.layout(
                RECT {
                    left: 0,
                    top: px(top),
                    right: rect.right,
                    bottom: (rect.bottom - px(if nav { 58 } else { 0 })).max(px(top + 1)),
                },
                online && !hidden,
            );
        }
    }
    #[cfg(all(feature = "fixture", test))]
    pub fn validate_native(&self, panel: &crate::dashboard::Dashboard) {
        // These controls belong only to our hidden, offline test HWND.
        unsafe {
            assert!(!IsWindowVisible(self.hwnd).as_bool());
            let dpi = GetDpiForWindow(self.hwnd) as i32;
            for (w, h) in [(380, 432), (464, 680)] {
                SetWindowPos(
                    self.hwnd,
                    None,
                    0,
                    0,
                    w * dpi / 96,
                    h * dpi / 96,
                    SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOMOVE,
                )
                .unwrap();
                for (screen, demo) in [
                    (Screen::Online, true),
                    (Screen::Online, false),
                    (Screen::Login, false),
                ] {
                    self.render(
                        screen,
                        false,
                        demo,
                        false,
                        panel.request.page,
                        "",
                        true,
                        None,
                        false,
                        Some(panel),
                        false,
                        false,
                    );
                    let mut client = RECT::default();
                    GetClientRect(self.hwnd, &mut client).unwrap();
                    let mut origin = POINT::default();
                    assert!(ClientToScreen(self.hwnd, &mut origin).as_bool());
                    let mut items: Vec<(usize, RECT)> = Vec::new();
                    for (i, &item) in self.items.iter().enumerate().skip(1) {
                        if GetWindowLongW(item, GWL_STYLE) as u32 & WS_VISIBLE.0 == 0 {
                            continue;
                        }
                        let mut r = RECT::default();
                        GetWindowRect(item, &mut r).unwrap();
                        let _ = OffsetRect(&mut r, -origin.x, -origin.y);
                        assert!(
                            r.top >= 0
                                && r.left >= 0
                                && r.right <= client.right
                                && r.bottom <= client.bottom,
                            "control {i} outside client at {w}x{h}"
                        );
                        for (j, prior) in &items {
                            assert!(
                                r.right <= prior.left
                                    || r.left >= prior.right
                                    || r.bottom <= prior.top
                                    || r.top >= prior.bottom,
                                "control {i} overlaps {j} at {w}x{h}"
                            );
                        }
                        items.push((i, r));
                    }
                    assert!(items.iter().any(|(i, _)| *i == COMPAT));
                }
            }
        }
    }

    #[cfg(feature = "fixture")]
    pub fn exercise(&self, view: &View) -> Result<String> {
        // Use only the hidden fixture HWND. Verify real styles and rectangles,
        // but deliver the click locally instead of adding a desktop tray icon.
        let require = |ok: bool| if ok { Ok(()) } else { Err(Error::from(E_FAIL)) };
        unsafe {
            let hwnd = self.hwnd;
            require(!IsWindowVisible(hwnd).as_bool())?;
            let dpi = GetDpiForWindow(hwnd) as i32;
            let mut outer = RECT::default();
            GetWindowRect(hwnd, &mut outer)?;
            let width = outer.right - outer.left;
            let height = outer.bottom - outer.top;
            require((width - 464 * dpi / 96).abs() <= 1 && (height - 680 * dpi / 96).abs() <= 1)?;
            let tray = self.tray_icon();
            require(
                tray.hWnd == hwnd
                    && tray.uCallbackMessage == TRAY
                    && tray.hIcon.0 != std::ptr::null_mut(),
            )?;
            SendMessageW(
                hwnd,
                TRAY,
                Some(WPARAM(1)),
                Some(LPARAM(WM_LBUTTONUP as isize)),
            );
            let mut msg = MSG::default();
            let mut restored = false;
            while PeekMessageW(&mut msg, Some(hwnd), TASK, TASK, PM_REMOVE).as_bool() {
                restored |= translate(msg.wParam.0) == Some(Action(Action::Restore));
            }
            require(restored)?;
            for pinned in [true, false] {
                self.pin(pinned);
                let topmost = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0;
                require(topmost == pinned && !IsWindowVisible(hwnd).as_bool())?;
            }
            for (cx, cy) in [(380 * dpi / 96, 432 * dpi / 96), (width, height)] {
                SetWindowPos(
                    hwnd,
                    None,
                    0,
                    0,
                    cx,
                    cy,
                    SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                )?;
                for screen in [Screen::Edit, Screen::Online] {
                    self.render(
                        screen,
                        false,
                        true,
                        false,
                        "traffic",
                        "",
                        true,
                        Some(view),
                        false,
                        None,
                        false,
                        false,
                    );
                    let mut client = RECT::default();
                    GetClientRect(hwnd, &mut client)?;
                    let mut origin = POINT::default();
                    require(ClientToScreen(hwnd, &mut origin).as_bool())?;
                    let mut areas = Vec::new();
                    if screen == Screen::Online {
                        areas.push(view.bounds()?);
                    }
                    for item in self.items.iter().skip(1) {
                        if GetWindowLongW(*item, GWL_STYLE) as u32 & WS_VISIBLE.0 == 0 {
                            continue;
                        }
                        let mut r = RECT::default();
                        GetWindowRect(*item, &mut r)?;
                        let _ = OffsetRect(&mut r, -origin.x, -origin.y);
                        areas.push(r);
                    }
                    // Header + banner + 4 tabs + browser or header + edit page.
                    require(areas.len() == if screen == Screen::Online { 10 } else { 11 })?;
                    for (index, r) in areas.iter().enumerate() {
                        require(
                            r.left >= 0
                                && r.top >= 0
                                && r.right <= client.right
                                && r.bottom <= client.bottom
                                && r.right > r.left
                                && r.bottom > r.top,
                        )?;
                        for other in &areas[..index] {
                            require(
                                r.right <= other.left
                                    || r.left >= other.right
                                    || r.bottom <= other.top
                                    || r.top >= other.bottom,
                            )?;
                        }
                    }
                }
            }
            let background = if GetWindowLongPtrW(hwnd, GWLP_USERDATA) != 0 {
                "acrylic"
            } else {
                "fallback"
            };
            Ok(format!(
                "{background} / {width}x{height} at {dpi} DPI / default and minimum / pin / tray callback"
            ))
        }
    }
    pub fn wait(&self) -> Option<Option<Command>> {
        unsafe {
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).0 > 0 {
                if m.hwnd == self.hwnd && m.message == WM_TIMER {
                    return Some(None);
                }
                if m.hwnd == self.hwnd && m.message == TASK {
                    return Some(translate(m.wParam.0));
                }
                if m.message == WM_KEYDOWN {
                    let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
                    match m.wParam.0 {
                        0x4c if ctrl => return Some(Some(Options)),
                        0x54 if ctrl => return Some(Some(Pin)),
                        13 if m.hwnd == self.items[PASSWORD] => return Some(Some(SignIn)),
                        13 if m.hwnd == self.items[ADDRESS] => return Some(Some(Connect)),
                        27 => return Some(Some(Back)),
                        9 => {
                            if IsDialogMessageW(self.hwnd, &m).as_bool() {
                                continue;
                            }
                        }
                        _ => {}
                    }
                }
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
        None
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        self.tray(false);
        unsafe {
            let _ = KillTimer(Some(self.hwnd), 1);
            if !self.network.is_invalid() {
                let _ = CancelMibChangeNotify2(self.network);
            }
            let _ = DestroyWindow(self.hwnd);
            let _ = DeleteObject(self.edit_font.into());
            // UnregisterClass releases the class background brush.
            let _ = UnregisterClassW(
                w!("LensWiFiWindow"),
                GetModuleHandleW(None).ok().map(|h| HINSTANCE(h.0)),
            );
        }
    }
}
pub fn error() {
    unsafe {
        let _ = MessageBoxW(None, w!("无法启动 WiFi 小窗。"), w!("Lens"), MB_ICONERROR);
    }
}

#[cfg(test)]
mod positioning {
    use super::*;
    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }
    #[test]
    fn mixed_density_monitors_round_trip_global_positions_and_logical_sizes() {
        for (system, display, x) in [(96, 144, -1600), (144, 96, 2051), (120, 192, -2339)] {
            let original = rect(x, 85, x + 464 * display / 96, 85 + 680 * display / 96);
            let mut settings = Settings::default();
            save_bounds(&mut settings, original, system, display as u32);
            assert_eq!((settings.width, settings.height), (464., 680.));
            let restored = target_rect(&settings, coordinates(&settings, system), display as u32);
            assert_eq!(restored, original);
        }
    }
    #[test]
    fn clamp_every_edge_and_center_a_disconnected_or_partial_saved_position() {
        let work = rect(-1540, 35, -20, 890);
        assert_eq!(
            fit(rect(-30, 840, 434, 1520), work),
            rect(-484, 210, -20, 890)
        );
        assert_eq!(
            fit(rect(-1830, -62, -1366, 618), work),
            rect(-1540, 35, -1076, 715)
        );
        assert_eq!(fit(rect(-1600, 0, 4000, 5000), work), work);
        let mut s = Settings::default();
        s.x = Some(-830.);
        let centered = fit(target_rect(&s, coordinates(&s, 144), 96), work);
        assert_eq!(centered, rect(-1012, 122, -548, 802));
        assert_eq!(fit(rect(3000, 0, 3464, 680), work), centered);
    }
    #[test]
    fn restore_bounds_correct_for_a_top_or_left_taskbar() {
        let monitor = MONITORINFO {
            rcMonitor: rect(-1920, 0, 0, 1080),
            rcWork: rect(-1850, 46, 0, 1080),
            ..std::default::Default::default()
        };
        assert_eq!(
            screen_bounds(rect(-1900, 12, -1500, 612), monitor),
            rect(-1830, 58, -1430, 658)
        );
    }
}

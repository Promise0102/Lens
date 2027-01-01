use crate::paths::{folder, wide};
use crate::release::{Handle, Release, ensure_closed};
use crate::shortcut::{Apartment, browse, default_target, desktop};
use std::cell::{Cell, RefCell};
use std::io::{Error, Result};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{LibraryLoader::*, Threading::CreateMutexW},
        UI::{
            Controls::*, HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::EnableWindow,
            WindowsAndMessaging::*,
        },
    },
    w,
};

const PATH: i32 = 202;
const BROWSE: i32 = 203;
const SHORTCUT: i32 = 205;
const NOTES: i32 = 206;
const METER: i32 = 207;
const STATUS: i32 = 208;
const TITLE: i32 = 210;
const UPDATE: u32 = WM_APP + 1;
const BACKGROUND: u32 = 0x1b1412;
const PANEL: u32 = 0x2e231f;
const LIGHT: u32 = 0xfdf6f4;
const MUTED: u32 = 0xceb7ac;

fn alert(owner: HWND, text: impl ToString, style: u32) {
    unsafe {
        MessageBoxW(
            owner,
            wide(text.to_string()).as_ptr(),
            w!("安装 Lens"),
            style,
        );
    }
}

// The current module stays mapped for the entire process lifetime. No external
// DLL or file is loaded to obtain the offline payload.
fn package() -> Result<&'static [u8]> {
    unsafe {
        let module = GetModuleHandleW(null());
        let resource = FindResourceW(module, 102 as _, 10 as _);
        if resource.is_null() {
            return Err(Error::other(
                "安装资源缺失，请使用 installer/build.ps1 打包离线安装资源。",
            ));
        }
        let size = SizeofResource(module, resource);
        let data = LockResource(LoadResource(module, resource));
        if size == 0 || data.is_null() {
            return Err(Error::other("安装资源无效。"));
        }
        Ok(std::slice::from_raw_parts(data.cast::<u8>(), size as usize))
    }
}

fn set_text(hwnd: HWND, id: i32, value: &str) {
    unsafe {
        SetDlgItemTextW(hwnd, id, wide(value).as_ptr());
    }
}

fn target(hwnd: HWND) -> String {
    let mut input = [0; 261];
    let count = unsafe { GetDlgItemTextW(hwnd, PATH, input.as_mut_ptr(), input.len() as i32) };
    String::from_utf16_lossy(&input[..count as usize])
}

fn show(hwnd: HWND, id: i32, visible: bool) {
    unsafe {
        ShowWindow(
            GetDlgItem(hwnd, id),
            if visible { SW_SHOW } else { SW_HIDE },
        );
    }
}

fn enable(hwnd: HWND, active: bool) {
    for id in [PATH, BROWSE, SHORTCUT, IDOK, IDCANCEL] {
        unsafe {
            EnableWindow(GetDlgItem(hwnd, id), active.into());
        }
    }
}

enum Update {
    Progress(u32),
    Finished(PathBuf, Result<Option<PathBuf>>),
}

struct State {
    initial: PathBuf,
    existing: bool,
    worker: RefCell<Option<Receiver<Update>>>,
    done: Cell<bool>,
    background: HBRUSH,
    panel: HBRUSH,
    primary: HBRUSH,
    title_font: Cell<HFONT>,
}

impl Drop for State {
    fn drop(&mut self) {
        for object in [
            self.background,
            self.panel,
            self.primary,
            self.title_font.get(),
        ] {
            if !object.is_null() {
                unsafe {
                    DeleteObject(object);
                }
            }
        }
    }
}

impl State {
    fn init(&self, hwnd: HWND) {
        unsafe {
            let icon = LoadIconW(GetModuleHandleW(null()), 101 as _);
            SendMessageW(hwnd, WM_SETICON, ICON_BIG as _, icon as _);
            SendMessageW(hwnd, WM_SETICON, ICON_SMALL as _, icon as _);
            let height = -(GetDpiForWindow(hwnd) as i32 * 18 / 72);
            let font = CreateFontW(
                height,
                0,
                0,
                0,
                700,
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                w!("Microsoft YaHei UI"),
            );
            self.title_font.set(font);
            SendDlgItemMessageW(hwnd, TITLE, WM_SETFONT, font as usize, 1);
            SendDlgItemMessageW(hwnd, PATH, EM_SETLIMITTEXT, 230, 0);
            SetWindowTheme(GetDlgItem(hwnd, SHORTCUT), w!(""), w!(""));
            CheckDlgButton(hwnd, SHORTCUT, BST_CHECKED);
        }
        set_text(hwnd, PATH, &self.initial.to_string_lossy());
        if self.existing {
            set_text(hwnd, STATUS, "已找到原安装目录，请先从托盘退出旧版。");
            set_text(hwnd, IDOK, "安装新版");
        }
    }

    fn draw_button(&self, item: &DRAWITEMSTRUCT) {
        let mut label = [0; 64];
        let mut rect = item.rcItem;
        let disabled = item.itemState & ODS_DISABLED != 0;
        let primary = item.CtlID == IDOK as u32 && !disabled;
        unsafe {
            let len = GetWindowTextW(item.hwndItem, label.as_mut_ptr(), label.len() as i32);
            FillRect(
                item.hDC,
                &rect,
                if primary { self.primary } else { self.panel },
            );
            if item.itemState & ODS_FOCUS != 0 {
                DrawFocusRect(item.hDC, &rect);
            }
            if item.itemState & ODS_SELECTED != 0 {
                rect.top += 2;
            }
            SetTextColor(item.hDC, if disabled { MUTED } else { LIGHT });
            SetBkMode(item.hDC, TRANSPARENT as i32);
            DrawTextW(
                item.hDC,
                label.as_ptr(),
                len,
                &mut rect,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        }
    }

    fn start(&self, hwnd: HWND) -> Result<()> {
        let path = folder(&target(hwnd))?;
        let data = package()?;
        let (tx, rx) = mpsc::channel();
        let window = hwnd as usize;
        std::thread::Builder::new()
            .name("lens-setup".into())
            .spawn(move || {
                let send = |value| {
                    if tx.send(value).is_ok() {
                        unsafe {
                            PostMessageW(window as HWND, UPDATE, 0, 0);
                        }
                    }
                };
                let result = Release::default().install(
                    data,
                    &path.to_string_lossy(),
                    ensure_closed,
                    |progress| {
                        send(Update::Progress(progress));
                        Ok(())
                    },
                    false,
                );
                send(Update::Finished(path, result));
            })?;
        self.worker.replace(Some(rx));
        enable(hwnd, false);
        set_text(hwnd, STATUS, "正在检查安装目录…");
        unsafe {
            SendDlgItemMessageW(hwnd, METER, PBM_SETPOS, 0, 0);
        }
        show(hwnd, METER, true);
        Ok(())
    }

    fn complete(&self, hwnd: HWND, root: &Path, backup: Option<&Path>) {
        let mut notes = format!("安装完成\r\n{}", root.display());
        if let Some(dir) = backup {
            notes.push_str(&format!("\r\n旧文件已备份至\r\n{}", dir.display()));
        }
        let mut status = "安装成功，可以打开 Lens。";
        if unsafe { IsDlgButtonChecked(hwnd, SHORTCUT) } == BST_CHECKED {
            match desktop().and_then(|desktop| Release::default().write_at(&desktop, root, backup))
            {
                Ok(()) => notes.push_str("\r\n已创建桌面快捷方式。"),
                Err(err) => {
                    alert(hwnd, format!("快捷方式未创建。\n{err}"), MB_ICONWARNING);
                    status = "已完成安装，未创建桌面快捷方式。";
                }
            }
        }
        self.done.set(true);
        for id in 201..=205 {
            show(hwnd, id, false);
        }
        show(hwnd, IDCANCEL, false);
        set_text(hwnd, NOTES, &notes);
        show(hwnd, NOTES, true);
        set_text(hwnd, STATUS, status);
        set_text(hwnd, IDOK, "完成");
        unsafe {
            SendDlgItemMessageW(hwnd, METER, PBM_SETPOS, 100, 0);
        }
    }

    fn update(&self, hwnd: HWND) {
        let next = self.worker.borrow().as_ref().map(Receiver::try_recv);
        match next {
            None | Some(Err(TryRecvError::Empty)) => return,
            Some(Ok(Update::Progress(value))) => {
                unsafe {
                    SendDlgItemMessageW(hwnd, METER, PBM_SETPOS, value as usize, 0);
                }
                set_text(
                    hwnd,
                    STATUS,
                    match value {
                        ..62 => "正在解压文件…",
                        62..79 => "正在核对已安装文件…",
                        _ => "正在安装…",
                    },
                );
                return;
            }
            Some(Ok(Update::Finished(path, Ok(backup)))) => {
                self.complete(hwnd, &path, backup.as_deref())
            }
            Some(error) => {
                set_text(hwnd, STATUS, "安装未完成。");
                show(hwnd, METER, false);
                if let Ok(Update::Finished(_, Err(e))) = error {
                    alert(hwnd, e, MB_ICONERROR);
                } else {
                    alert(hwnd, "安装线程意外中止。", MB_ICONERROR);
                }
            }
        }
        self.worker.replace(None);
        enable(hwnd, true);
    }
}

unsafe extern "system" fn dialog(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    // The modal DialogBoxParam call borrows State until the last callback.
    // All callbacks run on its creating thread. Reentrant messages only
    // borrow shared state and never receive a worker-owned pointer.
    unsafe {
        if msg == WM_INITDIALOG {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, lp);
            (*(lp as *const State)).init(hwnd);
            return 1;
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const State;
        let Some(state) = ptr.as_ref() else {
            return 0;
        };
        match msg {
            WM_CTLCOLORDLG => return state.background as isize,
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORBTN => {
                let id = GetDlgCtrlID(lp as HWND);
                let dc = wp as HDC;
                SetTextColor(
                    dc,
                    if matches!(id, 204 | 208 | 211) {
                        MUTED
                    } else {
                        LIGHT
                    },
                );
                SetBkColor(dc, if id == PATH { PANEL } else { BACKGROUND });
                return if id == PATH {
                    state.panel
                } else {
                    state.background
                } as isize;
            }
            WM_DRAWITEM if lp != 0 => state.draw_button(&*(lp as *const DRAWITEMSTRUCT)),
            WM_COMMAND | WM_CLOSE => {
                if state.worker.borrow().is_some() {
                    return 1;
                }
                let id = if msg == WM_CLOSE {
                    IDCANCEL
                } else {
                    (wp & 0xffff) as i32
                };
                match id {
                    IDOK if !state.done.get() => {
                        if let Err(e) = state.start(hwnd) {
                            alert(hwnd, e, MB_ICONERROR);
                        }
                    }
                    IDCANCEL | IDOK => {
                        EndDialog(hwnd, 0);
                    }
                    BROWSE => match browse(hwnd, &target(hwnd)) {
                        Ok(Some(path)) => set_text(hwnd, PATH, &path.to_string_lossy()),
                        Err(e) => alert(hwnd, e, MB_ICONERROR),
                        _ => {}
                    },
                    _ => return 0,
                }
            }
            UPDATE => state.update(hwnd),
            _ => return 0,
        }
        1
    }
}

fn state(initial: PathBuf, existing: bool) -> State {
    unsafe {
        InitCommonControlsEx(&INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_PROGRESS_CLASS,
        });
        State {
            initial,
            existing,
            worker: RefCell::new(None),
            done: Cell::new(false),
            background: CreateSolidBrush(BACKGROUND),
            panel: CreateSolidBrush(PANEL),
            primary: CreateSolidBrush(0xdc6a50),
            title_font: Cell::new(null_mut()),
        }
    }
}

#[cfg(test)]
pub fn check_hidden_dialog(module: HMODULE, root: &Path) {
    let state = state(root.to_owned(), false);
    unsafe {
        let hwnd = CreateDialogParamW(
            module,
            103 as _,
            null_mut(),
            Some(dialog),
            &state as *const State as isize,
        );
        assert!(!hwnd.is_null(), "{}", Error::last_os_error());
        assert_eq!(IsWindowVisible(hwnd), 0);
        assert_eq!(target(hwnd), root.to_string_lossy());
        assert_eq!(IsDlgButtonChecked(hwnd, SHORTCUT), BST_CHECKED);
        for id in [
            PATH, BROWSE, SHORTCUT, NOTES, METER, STATUS, TITLE, IDOK, IDCANCEL,
        ] {
            assert!(!GetDlgItem(hwnd, id).is_null(), "missing control {id}");
        }
        DestroyWindow(hwnd);
    }
}

fn open() -> Result<()> {
    let _com = Apartment::enter()?;
    let mutex = unsafe { CreateMutexW(null(), 1, w!(r"Local\Lens.OfflineSetup.11717")) };
    if mutex.is_null() {
        return Err(Error::last_os_error());
    }
    let _mutex = Handle(mutex);
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        alert(null_mut(), "安装程序已打开。", MB_ICONINFORMATION);
        return Ok(());
    }
    package()?;
    let existing = desktop()
        .ok()
        .and_then(|desk| Release::default().find_at(&desk));
    let upgrading = existing.is_some();
    let initial = match existing {
        Some(path) => path,
        None => default_target()?,
    };
    let state = state(initial, upgrading);
    unsafe {
        if DialogBoxParamW(
            GetModuleHandleW(null()),
            103 as _,
            null_mut(),
            Some(dialog),
            &state as *const State as isize,
        ) == -1
        {
            return Err(Error::last_os_error());
        }
    }
    Ok(())
}

pub fn run() {
    if let Err(e) = open() {
        alert(null_mut(), e, MB_ICONERROR);
    }
}

use super::{
    Apartment, AtomicI32, Menu, Wide,
    ipc::{MAX_PATH, MAX_PATHS},
};
use std::{
    mem::{self, size_of},
    ptr,
    sync::atomic::Ordering,
};
use windows::{
    Win32::{
        Foundation::{
            COLORREF, ERROR_CLASS_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, WPARAM,
        },
        System::{Com::CoTaskMemFree, LibraryLoader::GetModuleHandleW},
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            Shell::{
                BHID_SFUIObject, CMF_NORMAL, CMINVOKECOMMANDINFOEX, Common::ITEMIDLIST,
                IContextMenu, IContextMenu2, IContextMenu3, SEE_MASK_UNICODE,
                SHCreateShellItemArrayFromIDLists, SHParseDisplayName,
            },
            WindowsAndMessaging::*,
        },
    },
    core::{Interface, PCSTR, PCWSTR, w},
};

const FIRST: u32 = 1;
const LAST: u32 = 0x7fff;
const DOCK_BASE: u32 = 0x8000;
const FINISHED: u32 = WM_APP + 0x6c3;
const MATERIAL_BITS: u32 = 0b1111 << 11;

// Order and command numbers match the in-process Dock fallback.
type Item = (u32, &'static str, &'static str);
pub(super) const ACTIONS: &[Item] = &[
    (7, "打开", "Open"),
    (18, "打开文件所在位置", "Open file location"),
    (2, "固定到 Dock", "Pin to Dock"),
    (3, "从 Dock 移除", "Remove from Dock"),
    (4, "关闭窗口", "Close window"),
    (16, "重命名集合", "Rename collection"),
    (17, "删除集合", "Delete collection"),
    (9, "移除", "Remove"),
    (8, "新建集合", "New collection"),
    (15, "添加开始菜单", "Add Start menu"),
    (6, "选项", "Options"),
];
pub(super) const MATERIAL: &[Item] = &[
    (11, "透明", "Transparent"),
    (12, "液态玻璃", "Liquid glass"),
    (13, "磨砂玻璃", "Frosted glass"),
    (14, "亚克力", "Acrylic"),
];
pub(super) const SETTINGS: &[Item] = &[
    (5, "Dock 设置", "Dock settings"),
    (10, "关闭 Dock", "Close Dock"),
];

#[derive(Clone, Copy, Debug)]
pub(super) struct Dock {
    pub actions: u32,
    pub material: u32,
    pub english: bool,
}
impl Dock {
    pub fn new(actions: u32, material: u32, english: bool) -> Option<Self> {
        let allowed = (1 << 19) - 4;
        if actions == 0 || actions & !allowed != 0 || !matches!(material, 0 | 11..=14) {
            return None;
        }
        Some(Self {
            actions,
            material,
            english,
        })
    }
    pub(super) fn selection(self, id: u32) -> u32 {
        let n = id.wrapping_sub(DOCK_BASE);
        if (2..=18).contains(&n) && self.actions & (1 << n) != 0 {
            n
        } else {
            0
        }
    }
    fn append(self, root: &Popup) -> Option<()> {
        let menu = Popup::new()?;
        let fill = |target: &Popup, items: &[Item]| -> Option<()> {
            for &(id, zh, en) in items {
                if self.actions & (1 << id) == 0 {
                    continue;
                }
                let label = Wide::from_str(if self.english { en } else { zh });
                let flags = if self.material == id {
                    MF_STRING | MF_CHECKED
                } else {
                    MF_STRING
                };
                unsafe {
                    AppendMenuW(target.0, flags, (DOCK_BASE + id) as usize, label.ptr()).ok()?;
                }
            }
            Some(())
        };
        fill(&menu, ACTIONS)?;
        if self.actions & MATERIAL_BITS != 0 {
            let material = Popup::new()?;
            fill(&material, MATERIAL)?;
            menu.attach(
                material,
                if self.english {
                    w!("Material")
                } else {
                    w!("材质")
                },
            )?;
        }
        fill(&menu, SETTINGS)?;
        root.attach(menu, w!("Lens"))
    }
}

struct Popup(HMENU);
impl Popup {
    fn new() -> Option<Self> {
        unsafe { CreatePopupMenu().ok().map(Self) }
    }
    fn attach(&self, child: Self, label: PCWSTR) -> Option<()> {
        unsafe {
            AppendMenuW(self.0, MF_POPUP, child.0.0 as usize, label).ok()?;
        }
        mem::forget(child); // DestroyMenu on the parent will release it.
        Some(())
    }
}
impl Drop for Popup {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyMenu(self.0);
        }
    }
}

struct Pidls(Vec<*const ITEMIDLIST>);
impl Drop for Pidls {
    fn drop(&mut self) {
        for p in &self.0 {
            unsafe {
                CoTaskMemFree(Some(p.cast()));
            }
        }
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let raw = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut _;
        // Owner::new borrows the menu's IContextMenu, which outlives the HWND.
        if let Some(context) = IContextMenu::from_raw_borrowed(&raw) {
            match msg {
                WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM => {
                    if let Ok(extended) = context.cast::<IContextMenu2>() {
                        if extended.HandleMenuMsg(msg, w, l).is_ok() {
                            return LRESULT(0);
                        }
                    }
                }
                WM_MENUCHAR => {
                    if let Ok(extended) = context.cast::<IContextMenu3>() {
                        let mut result = LRESULT(0);
                        if extended
                            .HandleMenuMsg2(msg, w, l, Some(&mut result))
                            .is_ok()
                        {
                            return result;
                        }
                    }
                }
                _ => {}
            }
        }
        DefWindowProcW(hwnd, msg, w, l)
    }
}

struct Owner(HWND);
impl Owner {
    fn new(context: &IContextMenu) -> Option<Self> {
        unsafe {
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                hInstance: GetModuleHandleW(None).ok()?.into(),
                lpfnWndProc: Some(procedure),
                lpszClassName: w!("LumeShellContextMenuOwner"),
                ..Default::default()
            };
            if RegisterClassExW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return None;
            }
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_LAYERED,
                class.lpszClassName,
                w!(""),
                WS_POPUP,
                -32000,
                -32000,
                1,
                1,
                None,
                None,
                Some(class.hInstance),
                None,
            )
            .ok()?;
            let owner = Owner(hwnd);
            SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA).ok()?;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, context.as_raw() as isize);
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            Some(owner)
        }
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.0, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.0);
        }
    }
}

#[cfg(feature = "fixture")]
fn probe_menu(root: HMENU, native: i32, dock: bool) -> bool {
    fn label(menu: HMENU, index: i32) -> String {
        let mut data = [0; 128];
        let n = unsafe { GetMenuStringW(menu, index as u32, Some(&mut data), MF_BYPOSITION) };
        String::from_utf16_lossy(&data[..n.max(0) as usize])
    }
    fn clean(menu: HMENU) -> bool {
        unsafe {
            (0..GetMenuItemCount(Some(menu))).all(|i| {
                let child = GetSubMenu(menu, i);
                !matches!(label(menu, i).as_str(), "Lume 菜单" | "删除设置")
                    && (child.is_invalid() || clean(child))
            })
        }
    }
    if native <= 0 || !clean(root) {
        return false;
    }
    if !dock {
        return true;
    }
    unsafe {
        let child = GetSubMenu(root, native + 1);
        !child.is_invalid()
            && GetMenuItemCount(Some(root)) == native + 2
            && label(root, native + 1) == "Lens"
            && GetMenuItemCount(Some(child)) == 1
            && GetMenuItemID(child, 0) == DOCK_BASE + 5
    }
}

pub(super) fn claim(phase: &AtomicI32) -> bool {
    // Match InterlockedCompareExchange in organizer_icon_client.cpp. Once the
    // client cancels a slow request, a late context menu must never appear.
    phase
        .compare_exchange(0, 1, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
}

pub(super) fn show(req: Menu, phase: Option<&AtomicI32>, probe: bool) -> Option<u32> {
    if req.paths.is_empty() || req.paths.len() > MAX_PATHS {
        return None;
    }
    let parent = HWND(req.owner as _);
    let valid = || unsafe { IsWindow(Some(parent)).as_bool() };
    if !probe && !valid() {
        return None;
    }
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _sta = Apartment::init(true)?;
        let mut ids = Pidls(Vec::with_capacity(req.paths.len()));
        for path in &req.paths {
            if !(1..MAX_PATH).contains(&path.units().len()) {
                return None;
            }
            let mut id = ptr::null_mut();
            SHParseDisplayName(path.ptr(), None, &mut id, 0, None).ok()?;
            if id.is_null() {
                return None;
            }
            ids.0.push(id);
        }
        let items = SHCreateShellItemArrayFromIDLists(&ids.0).ok()?;
        let context: IContextMenu = items.BindToHandler(None, &BHID_SFUIObject).ok()?;
        let root = Popup::new()?;
        context
            .QueryContextMenu(root.0, 0, FIRST, LAST, CMF_NORMAL)
            .ok()
            .ok()?;
        let native = GetMenuItemCount(Some(root.0));
        if let Some(dock) = req.dock {
            if native <= 0 {
                return None;
            }
            AppendMenuW(root.0, MF_SEPARATOR, 0, PCWSTR::null()).ok()?;
            dock.append(&root)?;
        }
        #[cfg(feature = "fixture")]
        if probe {
            return probe_menu(root.0, native, req.dock.is_some()).then_some(0);
        }
        let owner = Owner::new(&context)?;
        if !valid()
            || phase.is_some_and(|p| !claim(p))
            || !SetForegroundWindow(owner.0).as_bool()
            || GetForegroundWindow() != owner.0
        {
            return None;
        }
        let selected = TrackPopupMenuEx(
            root.0,
            (TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
            req.x,
            req.y,
            owner.0,
            None,
        )
        .0 as u32;
        let result = if (FIRST..=LAST).contains(&selected) {
            let verb = (selected - FIRST) as usize;
            let invoke = CMINVOKECOMMANDINFOEX {
                cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32,
                fMask: SEE_MASK_UNICODE,
                hwnd: owner.0,
                lpVerb: PCSTR(verb as _),
                lpVerbW: PCWSTR(verb as _),
                nShow: SW_SHOWNORMAL.0,
                ..Default::default()
            };
            let _ = context.InvokeCommand((&raw const invoke).cast());
            0
        } else {
            if valid() {
                let _ = SetForegroundWindow(parent);
            }
            req.dock.map_or(0, |dock| dock.selection(selected))
        };
        drop(root);
        drop(owner);
        if req.dock.is_none() && valid() {
            let _ = PostMessageW(Some(parent), FINISHED, WPARAM(0), LPARAM(0));
        }
        Some(result)
    }
}

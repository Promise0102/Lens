//! Local desktop and identity boundaries. No message or notification carries
//! an executable, verb or argument. Only a user history action may start an app.
use super::content::{app_path, executable, identified, lower, wide};
use std::{collections::HashMap, ptr::null_mut};
use windows::Win32::{
    Foundation::DISP_E_PARAMNOTFOUND,
    System::{
        Com::*,
        Variant::{VARIANT, VT_BSTR, VT_ERROR},
    },
    UI::Shell::{FolderItem2, IShellDispatch},
};
use windows_core::{BSTR, Interface, w};
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_INSUFFICIENT_BUFFER, HWND},
    Security::{Cryptography::*, WinTrust::*},
    Storage::{FileSystem::*, Packaging::Appx::GetCurrentPackageFullName},
    System::{RemoteDesktop::ProcessIdToSessionId, StationsAndDesktops::*, Threading::*},
    UI::WindowsAndMessaging::*,
};

pub(super) fn packaged() -> bool {
    unsafe { GetCurrentPackageFullName(&mut 0, null_mut()) == ERROR_INSUFFICIENT_BUFFER }
}
pub(super) fn unlocked() -> bool {
    unsafe {
        let desk = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS);
        if desk.is_null() {
            return false;
        }
        let mut name = [0u16; 40];
        let mut bytes = 0;
        let ok = GetUserObjectInformationW(
            desk,
            UOI_NAME,
            name.as_mut_ptr().cast(),
            size_of_val(&name) as _,
            &mut bytes,
        ) != 0;
        CloseDesktop(desk);
        ok && bytes == 16 && name[7] == 0 && lower(&name[..7]) == wide("default")
    }
}
pub(super) fn enumerate(mut visit: impl FnMut(HWND) -> bool) {
    unsafe extern "system" fn next(hwnd: HWND, ctx: isize) -> i32 {
        let visit = unsafe { &mut *(ctx as *mut &mut dyn FnMut(HWND) -> bool) };
        i32::from(visit(hwnd))
    }
    let mut bound: &mut dyn FnMut(HWND) -> bool = &mut visit;
    unsafe {
        EnumWindows(Some(next), std::ptr::from_mut(&mut bound) as isize);
    }
}
pub(super) fn owner(hwnd: HWND) -> Option<u32> {
    let (mut pid, mut our, mut other) = (0, 0, 0);
    unsafe {
        let me = GetCurrentProcessId();
        (GetWindowThreadProcessId(hwnd, &mut pid) != 0
            && pid != 0
            && pid != me
            && ProcessIdToSessionId(me, &mut our) != 0
            && ProcessIdToSessionId(pid, &mut other) != 0
            && our == other)
            .then_some(pid)
    }
}
pub(super) fn path(hwnd: HWND, pid: u32) -> Option<Vec<u16>> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut name = vec![0u16; 32768];
        let mut len = name.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, name.as_mut_ptr(), &mut len) != 0;
        CloseHandle(process);
        if !ok || len == 0 || len >= 32768 || owner(hwnd) != Some(pid) {
            return None;
        }
        name.truncate(len as usize);
        Some(name)
    }
}
pub(super) fn application(hwnd: HWND, source: &str) -> bool {
    unsafe {
        if IsWindow(hwnd) == 0 || GetAncestor(hwnd, GA_ROOT) != hwnd {
            return false;
        }
    }
    owner(hwnd)
        .and_then(|pid| path(hwnd, pid))
        .is_some_and(|value| executable(source, &value))
}
pub(super) fn open(source: &str, history: bool) -> bool {
    let mut found = null_mut();
    enumerate(|hwnd| unsafe {
        if IsWindowVisible(hwnd) != 0
            && GetWindow(hwnd, GW_OWNER).is_null()
            && application(hwnd, source)
        {
            found = hwnd;
            false
        } else {
            true
        }
    });
    if found.is_null() || !application(found, source) {
        return history && installed(source).unwrap_or(false);
    }
    unsafe {
        ShowWindowAsync(found, SW_RESTORE);
        SetForegroundWindow(found) != 0
    }
}
fn installed(source: &str) -> windows_core::Result<bool> {
    struct Sta;
    impl Drop for Sta {
        fn drop(&mut self) {
            unsafe { CoUninitialize() }
        }
    }
    fn value(item: &FolderItem2, key: &str) -> Vec<u16> {
        let Ok(v) = (unsafe { item.ExtendedProperty(&BSTR::from(key)) }) else {
            return vec![];
        };
        if v.vt() != VT_BSTR {
            return vec![];
        }
        BSTR::try_from(&v).map(|s| s.to_vec()).unwrap_or_default()
    }
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let _sta = Sta;
        let cls = CLSIDFromProgID(w!("Shell.Application"))?;
        let shell: IShellDispatch =
            CoCreateInstance(&cls, None, CLSCTX_INPROC_SERVER | CLSCTX_LOCAL_SERVER)?;
        let items = shell
            .NameSpace(&VARIANT::from("shell:AppsFolder"))?
            .Items()?;
        for index in 0..items.Count()?.min(4096) {
            let Ok(item) = items
                .Item(&VARIANT::from(index))
                .and_then(|i| i.cast::<FolderItem2>())
            else {
                continue;
            };
            let id = value(&item, "System.AppUserModel.ID");
            if id.is_empty() || source == "qq" && !identified("qq", &id) {
                continue;
            }
            let mut target = value(&item, "System.Link.TargetParsingPath");
            if !app_path(source, &id, &target) {
                continue;
            }
            target.push(0);
            let attrs = GetFileAttributesW(target.as_ptr());
            if attrs == INVALID_FILE_ATTRIBUTES || attrs & FILE_ATTRIBUTE_DIRECTORY != 0 {
                continue;
            }
            let mut verb = VARIANT::default();
            let v = &mut *verb.Anonymous.Anonymous;
            v.vt = VT_ERROR;
            v.Anonymous.scode = DISP_E_PARAMNOTFOUND.0;
            return Ok(item.InvokeVerb(&verb).is_ok());
        }
        Ok(false)
    }
}

pub(super) fn local_wechat(path: &[u16]) -> bool {
    app_path("wechat", path, path)
}
fn publisher(path: &[u16]) -> bool {
    if !local_wechat(path) {
        return false;
    }
    let full: Vec<_> = path.iter().copied().chain([0]).collect();
    let root = [path[0], 58, 92, 0];
    const DRIVE_FIXED: u32 = 3;
    unsafe {
        if GetDriveTypeW(root.as_ptr()) != DRIVE_FIXED {
            return false;
        }
        let attrs = GetFileAttributesW(full.as_ptr());
        if attrs == INVALID_FILE_ATTRIBUTES
            || attrs
                & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_OFFLINE)
                != 0
        {
            return false;
        }
        let mut file = WINTRUST_FILE_INFO {
            cbStruct: size_of::<WINTRUST_FILE_INFO>() as _,
            pcwszFilePath: full.as_ptr(),
            ..Default::default()
        };
        let mut data = WINTRUST_DATA {
            cbStruct: size_of::<WINTRUST_DATA>() as _,
            dwUIChoice: WTD_UI_NONE,
            fdwRevocationChecks: WTD_REVOKE_NONE,
            dwUnionChoice: WTD_CHOICE_FILE,
            Anonymous: WINTRUST_DATA_0 { pFile: &mut file },
            dwStateAction: WTD_STATEACTION_VERIFY,
            dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
            ..Default::default()
        };
        let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        let ok = WinVerifyTrust(
            null_mut(),
            &mut action,
            std::ptr::from_mut(&mut data).cast(),
        ) == 0;
        let valid = ok && !data.hWVTStateData.is_null() && signer(&data);
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(
            null_mut(),
            &mut action,
            std::ptr::from_mut(&mut data).cast(),
        );
        valid
    }
}
unsafe fn signer(data: &WINTRUST_DATA) -> bool {
    unsafe {
        let state = WTHelperProvDataFromStateData(data.hWVTStateData);
        if state.is_null() {
            return false;
        }
        let signer = WTHelperGetProvSignerFromChain(state, 0, 0, 0);
        if signer.is_null() {
            return false;
        }
        let leaf = WTHelperGetProvCertFromChain(signer, 0);
        if leaf.is_null() || (*leaf).pCert.is_null() {
            return false;
        }
        let mut name = [0u16; 256];
        let count = CertGetNameStringW(
            (*leaf).pCert,
            CERT_NAME_ATTR_TYPE,
            0,
            szOID_ORGANIZATION_NAME.cast(),
            name.as_mut_ptr(),
            name.len() as _,
        );
        if !(2..=256).contains(&count) {
            return false;
        }
        let org = lower(&name[..count as usize - 1]);
        [
            "Tencent Technology (Shenzhen) Company Limited",
            "Shenzhen Tencent Computer Systems Company Limited",
            "Tencent Technology (Shenzhen) Co., Ltd.",
            "腾讯科技（深圳）有限公司",
            "深圳市腾讯计算机系统有限公司",
        ]
        .iter()
        .any(|name| lower(&wide(name)) == org)
    }
}

#[derive(Default)]
pub(super) struct SignedWindows {
    verified: HashMap<u32, Vec<u16>>,
}
impl SignedWindows {
    // Summary consent is checked both before enumerating and before calling
    // BrimDeck. The DLL validates the main window title, class and list.
    pub fn refresh(&mut self) -> Vec<u32> {
        let mut allowed = vec![];
        enumerate(|hwnd| unsafe {
            if IsWindowVisible(hwnd) == 0
                || !GetWindow(hwnd, GW_OWNER).is_null()
                || GetAncestor(hwnd, GA_ROOT) != hwnd
            {
                return true;
            }
            let mut name = [0u16; 64];
            if GetClassNameW(hwnd, name.as_mut_ptr(), 64) < 2 || name[..2] != [81, 116] {
                return true;
            }
            let Some(pid) = owner(hwnd) else { return true };
            if allowed.contains(&pid) {
                return true;
            }
            let Some(path) = path(hwnd, pid).filter(|p| local_wechat(p)) else {
                return true;
            };
            if self.verified.get(&pid) != Some(&path) {
                if !publisher(&path) || owner(hwnd) != Some(pid) {
                    return true;
                }
                self.verified.insert(pid, path);
            }
            allowed.push(pid);
            allowed.len() < 16
        });
        self.verified.retain(|pid, _| allowed.contains(pid));
        allowed
    }
}

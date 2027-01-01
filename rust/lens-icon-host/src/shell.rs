use super::{Apartment, Wide, ipc::MAX_PATH};
use std::{
    ffi::{OsStr, OsString},
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::Path,
};
use windows::{
    Win32::{
        Foundation::CloseHandle,
        Storage::FileSystem::{
            FILE_ATTRIBUTE_DIRECTORY, GetFileAttributesW, INVALID_FILE_ATTRIBUTES,
        },
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READ},
            Environment::ExpandEnvironmentStringsW,
            SystemInformation::GetWindowsDirectoryW,
            WindowsProgramming::{
                DRIVE_CDROM, DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOVABLE, GetPrivateProfileStringW,
            },
        },
        UI::{
            Shell::{
                IShellLinkW, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, SLGP_RAWPATH, ShellExecuteExW,
                ShellLink,
            },
            WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow, SW_SHOWNORMAL},
        },
    },
    core::{Interface, PCWSTR, w},
};

pub(super) fn directory(path: &Wide) -> Option<bool> {
    let attrs = unsafe { GetFileAttributesW(path.ptr()) };
    (attrs != INVALID_FILE_ATTRIBUTES).then_some(attrs & FILE_ATTRIBUTE_DIRECTORY.0 != 0)
}

fn load(path: &Wide) -> Option<IShellLinkW> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        link.cast::<IPersistFile>()
            .ok()?
            .Load(path.ptr(), STGM_READ)
            .ok()?;
        Some(link)
    }
}
fn target(link: &IShellLinkW, raw: bool) -> Option<Wide> {
    let mut path = vec![0u16; if raw { MAX_PATH } else { 260 * 4 }];
    let flags = if raw { SLGP_RAWPATH.0 as u32 } else { 0 };
    unsafe {
        link.GetPath(&mut path, std::ptr::null_mut(), flags).ok()?;
    }
    Wide::buffer(&path)
}
pub(super) struct Shortcut {
    pub target: Option<Wide>,
    pub custom: Option<(Wide, i32)>,
}

pub(super) fn shortcut(path: &Wide) -> Option<Shortcut> {
    let link = load(path)?;
    let target = target(&link, true);
    let mut icon = vec![0u16; MAX_PATH];
    let mut index = 0;
    let custom = unsafe { link.GetIconLocation(&mut icon, &mut index) }
        .ok()
        .and_then(|_| Wide::buffer(&icon))
        .map(|file| (file, index));
    Some(Shortcut { target, custom })
}

pub(super) fn local_resource(path: &Wide, drive: impl FnOnce(&Wide) -> u32) -> bool {
    let [letter, 58, 47 | 92, ..] = path.units() else {
        return false;
    };
    let root = Wide::new(&[*letter, 58, 92]);
    matches!(
        drive(&root),
        DRIVE_FIXED | DRIVE_REMOVABLE | DRIVE_CDROM | DRIVE_RAMDISK
    )
}

pub(super) fn expand(path: &Wide, local_only: bool) -> Option<Wide> {
    let mut buf = vec![0u16; MAX_PATH];
    let len = unsafe { ExpandEnvironmentStringsW(path.ptr(), Some(&mut buf)) } as usize;
    if len == 0 || len > MAX_PATH {
        return None;
    }
    let expanded = Wide::buffer(&buf)?;
    if local_only
        && !local_resource(&expanded, |root| unsafe {
            windows::Win32::Storage::FileSystem::GetDriveTypeW(root.ptr())
        })
    {
        return None;
    }
    Some(expanded)
}

pub(super) fn internet(path: &Wide) -> Option<(Wide, i32)> {
    let read = |key, default, limit| {
        let mut buf = vec![0u16; limit];
        let len = unsafe {
            GetPrivateProfileStringW(
                w!("InternetShortcut"),
                key,
                default,
                Some(&mut buf),
                path.ptr(),
            )
        } as usize;
        if len == 0 || len >= limit - 1 {
            return None;
        }
        Wide::buffer(&buf)
    };
    let file = read(w!("IconFile"), w!(""), MAX_PATH)?;
    let index = read(w!("IconIndex"), w!("0"), 24)?.number()?;
    Some((file, index))
}

pub(super) fn settings(path: &Wide) -> bool {
    let name = r"\ImmersiveControlPanel\SystemSettings.exe";
    if !path.ends(name) {
        return false;
    }
    let mut root = [0u16; 260];
    let n = unsafe { GetWindowsDirectoryW(Some(&mut root)) } as usize;
    n > 0
        && n < root.len()
        && path.units().len() == n + name.len()
        && path.units()[..n].iter().zip(&root).all(|(&a, &b)| {
            a == b || (a < 128 && b < 128 && (a as u8).eq_ignore_ascii_case(&(b as u8)))
        })
}

pub(super) fn working_directory(
    path: &Wide,
    exists: impl FnOnce(&Wide) -> Option<bool>,
) -> Option<Wide> {
    if !path.ends(".exe") && !path.ends(".lnk") {
        return None;
    }
    let file = OsString::from_wide(path.units());
    let file = Path::new(&file);
    if !file.is_absolute() || file.extension().is_none() || exists(path) != Some(false) {
        return None;
    }
    let parent: &OsStr = file.parent()?.as_os_str();
    Some(Wide::new(&parent.encode_wide().collect::<Vec<_>>()))
}

pub(super) fn open(path: &Wide) -> bool {
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
    if path.units().is_empty() {
        return false;
    }
    let Some(_sta) = Apartment::init(true) else {
        return false;
    };
    // Resolve only directory shortcuts. Starting an application's .lnk itself
    // preserves its arguments and explicit Start in directory.
    let folder = if path.ends(".lnk") {
        load(path)
            .and_then(|link| target(&link, false))
            .filter(|p| directory(p) == Some(true))
    } else {
        None
    };
    let file = folder.as_ref().unwrap_or(path);
    let cwd = working_directory(file, directory);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC,
        lpVerb: w!("open"),
        lpFile: file.ptr(),
        lpDirectory: cwd.as_ref().map_or(PCWSTR::null(), Wide::ptr),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe {
        let ok = ShellExecuteExW(&mut info).is_ok();
        if !info.hProcess.is_invalid() {
            let _ = CloseHandle(info.hProcess);
        }
        ok
    }
}

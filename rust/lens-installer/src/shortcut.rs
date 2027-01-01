use crate::paths::{below, folder, move_new, no_link, nonce, wide};
use crate::release::{APP, ICON, OLD, Release, app_version};
use std::fs;
use std::io::{Error, Result};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use windows::{
    Win32::{Foundation::HWND, System::Com::*, UI::Shell::*},
    core::{HSTRING, Interface, PCWSTR, w},
};

pub struct Apartment;

impl Apartment {
    pub fn enter() -> Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        }
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe {
            CoUninitialize();
        }
    }
}

fn system_folder(id: u32) -> Result<PathBuf> {
    let mut path = [0; 260];
    unsafe {
        SHGetFolderPathW(None, id as i32, None, 0, &mut path)?;
    }
    Ok(PathBuf::from(
        String::from_utf16_lossy(&path).trim_end_matches('\0'),
    ))
}

pub fn desktop() -> Result<PathBuf> {
    system_folder(CSIDL_DESKTOPDIRECTORY)
}

pub fn default_target() -> Result<PathBuf> {
    Ok(system_folder(CSIDL_LOCAL_APPDATA)?.join(r"Programs\Lens"))
}

pub fn browse(
    owner: windows_sys::Win32::Foundation::HWND,
    initial: &str,
) -> Result<Option<PathBuf>> {
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_DONTADDTORECENT)?;
        dialog.SetTitle(w!("选择安装位置，程序会自动添加“Lens”子目录。"))?;
        if Path::new(initial).is_dir()
            && let Ok(item) =
                SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(initial), None)
        {
            let _ = dialog.SetFolder(&item);
        }
        if let Err(err) = dialog.Show(Some(HWND(owner))) {
            if err.code().0 as u32 == 0x800704c7 {
                return Ok(None);
            }
            return Err(err.into());
        }
        let text = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let value = text.to_string();
        CoTaskMemFree(Some(text.0.cast()));
        let mut selected = PathBuf::from(value.map_err(Error::other)?);
        if !selected
            .file_name()
            .is_some_and(|part| part.eq_ignore_ascii_case("Lens"))
            && !selected.join(APP).exists()
            && !selected.join(OLD).exists()
        {
            selected.push("Lens");
        }
        Ok(Some(selected))
    }
}

pub fn save(link: &Path, target: &Path) -> Result<()> {
    let root = target
        .parent()
        .ok_or_else(|| Error::other("快捷方式目标无效。"))?;
    unsafe {
        let item: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        item.SetPath(PCWSTR(wide(target).as_ptr()))?;
        item.SetWorkingDirectory(PCWSTR(wide(root).as_ptr()))?;
        item.SetIconLocation(PCWSTR(wide(root.join(ICON)).as_ptr()), 0)?;
        item.SetDescription(w!("Lens"))?;
        item.cast::<IPersistFile>()?
            .Save(PCWSTR(wide(link).as_ptr()), true)?;
    }
    Ok(())
}

pub fn plain_target(link: &Path, verify_icon: bool) -> Result<PathBuf> {
    no_link(link)?;
    if !link.is_absolute() || !link.is_file() {
        return Err(Error::other("找不到快捷方式。"));
    }
    let mut text = vec![0; 32768];
    unsafe {
        let item: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        item.cast::<IPersistFile>()?
            .Load(PCWSTR(wide(link).as_ptr()), STGM_READ)?;
        item.GetArguments(&mut text)?;
        if text[0] != 0 {
            return Err(Error::other("保留含参数的快捷方式。"));
        }
        item.GetPath(&mut text, null_mut(), SLGP_RAWPATH.0 as u32)?;
        let target = String::from_utf16_lossy(&text);
        let target = target.split('\0').next().unwrap_or_default();
        let path = PathBuf::from(target);
        let root = path
            .parent()
            .ok_or_else(|| Error::other("快捷方式路径无效。"))?;
        if folder(&root.to_string_lossy())? != root || !path.is_absolute() {
            return Err(Error::other("快捷方式目标路径不规范。"));
        }
        if verify_icon {
            let mut index = -1;
            item.GetIconLocation(&mut text, &mut index)?;
            let icon = String::from_utf16_lossy(&text);
            if index != 0
                || !icon
                    .split('\0')
                    .next()
                    .unwrap_or_default()
                    .eq_ignore_ascii_case(&root.join(ICON).to_string_lossy())
            {
                return Err(Error::other("未能验证快捷方式图标。"));
            }
        }
        Ok(path)
    }
}

fn points_to(link: &Path, target: &Path) -> bool {
    plain_target(link, false)
        .is_ok_and(|path| path.as_os_str().eq_ignore_ascii_case(target.as_os_str()))
}

impl Release {
    pub fn find_at(&self, desktop: &Path) -> Option<PathBuf> {
        for (name, app) in [("Lens.lnk", APP), ("棱光桌面.lnk", OLD)] {
            let Ok(target) = plain_target(&desktop.join(name), false) else {
                continue;
            };
            if target
                .file_name()
                .is_some_and(|file| file.eq_ignore_ascii_case(app))
                && if app == APP {
                    app_version(&target).is_some()
                } else {
                    self.legacy(&target)
                }
            {
                return Some(target.parent()?.to_owned());
            }
        }
        None
    }

    pub fn write_at(&self, desktop: &Path, root: &Path, backup: Option<&Path>) -> Result<()> {
        if !desktop.is_absolute() || !desktop.is_dir() {
            return Err(Error::other("无法访问当前用户的桌面。"));
        }
        let root = folder(&root.to_string_lossy())?;
        let target = below(&root, APP)?;
        if app_version(&target).is_none() || !below(&root, ICON)?.is_file() {
            return Err(Error::other("Lens 主程序或图标尚未就绪。"));
        }
        let link = below(desktop, "Lens.lnk")?;
        let exists = link.try_exists()?;
        if exists && !points_to(&link, &target) {
            return Err(Error::other("已有同名的其他快捷方式，已保留。"));
        }
        let temp = below(desktop, &format!(".Lens-{}.lnk", nonce()?))?;
        if temp.try_exists()? {
            return Err(Error::other("临时快捷方式已存在。"));
        }
        let outcome = (|| {
            save(&temp, &target)?;
            if !plain_target(&temp, true)?
                .as_os_str()
                .eq_ignore_ascii_case(target.as_os_str())
            {
                return Err(Error::other("未能验证新快捷方式。"));
            }
            if exists {
                if !points_to(&link, &target) {
                    return Err(Error::other("桌面快捷方式已改变，已保留。"));
                }
                fs::rename(&temp, &link)
            } else {
                move_new(&temp, &link)
            }
        })();
        if outcome.is_err() {
            let _ = fs::remove_file(&temp);
        }
        outcome?;

        let Some(backup) = backup else {
            return Ok(());
        };
        let old = desktop.join("棱光桌面.lnk");
        let saved = folder(&backup.to_string_lossy())?;
        if points_to(&old, &root.join(OLD))
            && saved.parent() == Some(root.join("安装备份").as_path())
            && self.legacy(&below(&saved, OLD)?)
            && !root.join(OLD).exists()
            && points_to(&link, &target)
        {
            move_new(&old, &below(&saved, "棱光桌面.lnk")?)?;
        }
        Ok(())
    }
}

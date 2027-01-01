use std::ffi::OsStr;
use std::fs;
use std::io::{Error, ErrorKind, Result};
use std::os::windows::{ffi::OsStrExt, fs::MetadataExt};
use std::path::{Path, PathBuf};
use windows::Win32::System::Com::CoCreateGuid;
use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, MoveFileW};

pub fn wide(value: impl AsRef<OsStr>) -> Vec<u16> {
    value.as_ref().encode_wide().chain([0]).collect()
}

pub fn nonce() -> Result<String> {
    let id = unsafe { CoCreateGuid()? };
    Ok(format!("{:08x}{:04x}", id.data1, id.data2))
}

fn valid_segment(s: &str) -> bool {
    if s.is_empty()
        || s.encode_utf16().count() > 255
        || s.ends_with([' ', '.'])
        || s.contains(['\\', '/', ':', '?', '*', '"', '<', '>', '|', '\u{fffd}'])
        || s.chars().any(|ch| ch <= '\u{1f}')
    {
        return false;
    }
    let stem = s
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return false;
    }
    let device = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"));
    !matches!(
        device,
        Some("1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
    )
}

// Validate raw components before Path::components can normalize "." or separators.
pub fn relative(entry: &str) -> Result<Option<String>> {
    let entry = entry.replace('/', "\\");
    let name = entry.trim_start_matches(".\\");
    if name.is_empty() || name == "Lens\\" {
        return Ok(None);
    }
    let relative = name
        .strip_prefix("Lens\\")
        .ok_or_else(|| Error::other("安装包只能包含一个 Lens 目录。"))?;
    let path = relative.strip_suffix('\\').unwrap_or(relative);
    if !path.split('\\').all(valid_segment) {
        return Err(Error::other("安装包中有无效的路径。"));
    }
    let first = path.split('\\').next().unwrap_or_default();
    if relative.ends_with('\\')
        || ["Data", "Wallpapers", "Lyrics", "安装备份"]
            .iter()
            .any(|name| first.eq_ignore_ascii_case(name))
    {
        return Ok(None);
    }
    Ok(Some(path.to_owned()))
}

pub fn no_link(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 => Err(Error::other(
            "安装路径中包含链接或重定向文件夹，请选择普通目录。",
        )),
        Ok(_) => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

pub fn folder(input: &str) -> Result<PathBuf> {
    let text = input.trim().replace('/', "\\");
    let text = text.trim_end_matches('\\');
    if text.len() < 4
        || !text.as_bytes()[0].is_ascii_alphabetic()
        || !text[1..].starts_with(":\\")
        || !text[3..].split('\\').all(valid_segment)
    {
        return Err(Error::other(
            "请选择本地磁盘上的完整文件夹路径，不能选择磁盘根目录。",
        ));
    }
    let path = PathBuf::from(text);
    let mut cursor = PathBuf::new();
    for part in path.components() {
        cursor.push(part.as_os_str());
        if cursor.is_absolute() {
            no_link(&cursor)?;
        }
    }
    if path.is_file() {
        return Err(Error::other("所选路径是文件，请重新选择文件夹。"));
    }
    Ok(path)
}

pub fn below(root: &Path, relative: &str) -> Result<PathBuf> {
    let mut path = root.to_owned();
    no_link(&path)?;
    for part in relative.split('\\') {
        if !valid_segment(part) {
            return Err(Error::other("文件路径超出安装目录。"));
        }
        path.push(part);
        no_link(&path)?;
    }
    if path.as_os_str().encode_wide().count() >= 259 {
        return Err(Error::other("文件路径过长，请选择更短的安装位置。"));
    }
    Ok(path)
}

// std::fs::rename replaces a file on Windows. A competing writer must win.
pub fn move_new(from: &Path, to: &Path) -> Result<()> {
    no_link(from)?;
    no_link(to)?;
    if unsafe { MoveFileW(wide(from).as_ptr(), wide(to).as_ptr()) } == 0 {
        return Err(Error::last_os_error());
    }
    Ok(())
}

pub fn remove_stage(path: &Path) -> Result<()> {
    no_link(path)?;
    for entry in fs::read_dir(path)? {
        let item = entry?.path();
        no_link(&item)?;
        if item.is_dir() {
            remove_stage(&item)?;
        } else {
            fs::remove_file(&item)?;
        }
    }
    fs::remove_dir(path)
}

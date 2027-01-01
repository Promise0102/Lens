use crate::paths::{below, relative};
use crate::release::{APP, ICON, VERSION, app_version};
use crate::retired::RETIRED;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Cursor, Error, Read, Result};
use std::path::Path;
use windows_sys::Win32::Globalization::{MB_ERR_INVALID_CHARS, MultiByteToWideChar};
use zip::ZipArchive;

fn decode(raw: &[u8], legacy: bool) -> Result<String> {
    if !legacy {
        return String::from_utf8(raw.to_vec()).map_err(Error::other);
    }
    // Windows tar.exe may emit unflagged GBK names on Chinese Windows.
    let mut utf16 = vec![0; raw.len()];
    let length = unsafe {
        MultiByteToWideChar(
            936,
            MB_ERR_INVALID_CHARS,
            raw.as_ptr(),
            raw.len() as i32,
            utf16.as_mut_ptr(),
            utf16.len() as i32,
        )
    };
    if length <= 0 {
        return Err(Error::other("安装包文件名编码无效。"));
    }
    String::from_utf16(&utf16[..length as usize]).map_err(Error::other)
}

fn retired(rel: &str) -> bool {
    let lower = rel.to_ascii_lowercase();
    let windhawk = lower.strip_prefix(r"glass\windhawk\").unwrap_or("");
    lower.starts_with(r"plugins\")
        || lower.ends_with(".plugin")
        || windhawk.starts_with(r"modsruntime\")
        || windhawk.starts_with(r"appdata\engine\mods\32\")
        || (windhawk.starts_with("windhawk-mod") && windhawk.ends_with(".exe"))
        || (lower.starts_with(r"glass\")
            && lower.ends_with(".wh.cpp")
            && lower.matches('\\').count() == 1)
        || RETIRED.iter().any(|(old, _)| old.eq_ignore_ascii_case(rel))
}

// zip::ZipArchive indexes entries by the raw name. Reject exact duplicates
// before that index can hide them. The package limits never require ZIP64.
fn entry_count(bytes: &[u8]) -> Result<usize> {
    let offset = bytes.len().saturating_sub(22 + 65535);
    for footer in bytes[offset..].windows(22).enumerate().rev() {
        let (index, header) = footer;
        if !header.starts_with(b"PK\x05\x06") {
            continue;
        }
        let field = |i: usize| u16::from_le_bytes([header[i], header[i + 1]]) as usize;
        if offset + index + 22 + field(20) != bytes.len() {
            continue;
        }
        if field(4) != 0 || field(6) != 0 || field(8) != field(10) || field(10) > 30000 {
            return Err(Error::other("安装包分卷或目录数量异常。"));
        }
        return Ok(field(10));
    }
    Err(Error::other("安装包缺少 ZIP 目录。"))
}

pub fn extract(
    bytes: &[u8],
    stage: &Path,
    progress: &mut impl FnMut(u32) -> Result<()>,
) -> Result<Vec<String>> {
    let count = entry_count(bytes)?;
    let mut zip = ZipArchive::new(Cursor::new(bytes))?;
    if zip.len() != count {
        return Err(Error::other("安装包中有重复的文件。"));
    }
    // ZIP bit 11 on each entry overrides the fallback code page, including
    // archives combining Unicode filenames with older unflagged GBK entries.
    const UTF8: u16 = 1 << 11;
    let legacy = (0..count).any(|i| {
        zip.by_index_data(i).is_ok_and(|item| {
            item.flags().as_u16() & UTF8 == 0 && std::str::from_utf8(item.name_raw()).is_err()
        })
    });
    let mut seen = HashSet::new();
    let mut entries = Vec::new();
    let mut total = 0;
    for i in 0..count {
        let entry = zip.by_index_data(i)?;
        if entry.is_symlink() || entry.encrypted() {
            return Err(Error::other("安装包不能包含链接或加密文件。"));
        }
        let gbk = legacy && entry.flags().as_u16() & UTF8 == 0;
        let Some(path) = relative(&decode(entry.name_raw(), gbk)?)? else {
            continue;
        };
        if retired(&path) {
            return Err(Error::other("安装包包含已停用的组件。"));
        }
        if !seen.insert(path.to_uppercase()) {
            return Err(Error::other("安装包中有重复的文件。"));
        }
        let size = entry.size();
        if size > 512 * 1024 * 1024 || total + size > 1024 * 1024 * 1024 || entries.len() >= 15000 {
            return Err(Error::other("安装包大小或文件数量异常。"));
        }
        total += size;
        entries.push((i, path, size));
    }
    if !seen.contains("LENS.EXE") || !seen.contains("LENS.ICO") {
        return Err(Error::other("安装包缺少主程序或图标。"));
    }

    let mut paths = Vec::new();
    let mut written = 0;
    for (index, path, length) in entries {
        let destination = below(stage, &path)?;
        fs::create_dir_all(destination.parent().unwrap())?;
        let mut reader = zip.by_index(index)?.take(length + 1);
        let mut output = File::create_new(destination)?;
        if io::copy(&mut reader, &mut output)? != length {
            return Err(Error::other("安装包解压数据长度不符。"));
        }
        written += length;
        progress((written * 62 / total.max(1)) as u32)?;
        if !path.eq_ignore_ascii_case(APP) {
            paths.push(path);
        }
    }
    if app_version(&below(stage, APP)?) != Some(VERSION) || !below(stage, ICON)?.is_file() {
        return Err(Error::other("安装包主程序的名称或版本不匹配。"));
    }
    // Keep the launcher unpublished until all of its dependencies have landed.
    paths.push(APP.to_owned());
    Ok(paths)
}

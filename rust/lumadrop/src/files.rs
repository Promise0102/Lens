//! Windows local-only file access. Re-check the opened object before reading data.
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Result},
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::Path,
};
use windows_sys::Win32::Storage::FileSystem::*;

pub fn forbidden(c: char) -> bool {
    c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn normal(name: &str) -> bool {
    let device = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    if matches!(
        device.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return false;
    }
    if let Some(n) = device
        .strip_prefix("COM")
        .or_else(|| device.strip_prefix("LPT"))
    {
        if matches!(
            n,
            "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
        ) {
            return false;
        }
    }
    !name.trim().is_empty()
        && !name.ends_with([' ', '.'])
        && !name
            .chars()
            .any(|c| forbidden(c) || r#"<>:"/\|?*"#.contains(c))
}

pub fn local(path: &str) -> bool {
    let b = path.as_bytes();
    if !(4..=32767 * 4).contains(&b.len())
        || !b[0].is_ascii_alphabetic()
        || &b[1..3] != b":\\"
        || !path[3..].split('\\').all(normal)
    {
        return false;
    }
    let drive = [u16::from(b[0]), 58, 92, 0];
    // SAFETY: drive is a NUL-terminated UTF-16 root.
    matches!(unsafe { GetDriveTypeW(drive.as_ptr()) }, 2 | 3 | 5 | 6)
}

pub fn safe_path(path: &Path) -> bool {
    if !path.to_str().is_some_and(local) {
        return false;
    }
    path.ancestors()
        .take_while(|p| p.parent().is_some())
        .all(|p| {
            fs::symlink_metadata(p).is_ok_and(|m| {
                m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 && (p == path || m.is_dir())
            })
        })
}

pub fn open(path: &Path, max: u64, shared_log: bool) -> Option<(File, fs::Metadata)> {
    let name = path.file_name()?.to_str()?;
    if name.len() > 1024 || name.trim() != name || !safe_path(path) {
        return None;
    }
    let full = format!(r"\\?\{}", path.to_str()?);
    let shares = if shared_log {
        FILE_SHARE_WRITE | FILE_SHARE_DELETE
    } else {
        0
    };
    let f = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | shares)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_SEQUENTIAL_SCAN)
        .open(&full)
        .ok()?;
    let handle = f.as_raw_handle();
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    let mut buf = vec![0u16; full.encode_utf16().count() + 2];
    // SAFETY: the file owns handle through all three calls, output storage is valid.
    let len = unsafe {
        if GetFileType(handle) != FILE_TYPE_DISK
            || GetFileInformationByHandle(handle, &mut info) == 0
        {
            return None;
        }
        GetFinalPathNameByHandleW(handle, buf.as_mut_ptr(), buf.len() as u32, 0) as usize
    };
    if len == 0
        || len >= buf.len()
        || (shared_log && info.nNumberOfLinks != 1)
        || info.dwFileAttributes & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY) != 0
        || String::from_utf16(&buf[..len]).ok()?.to_lowercase() != full.to_lowercase()
    {
        return None;
    }
    let meta = f.metadata().ok()?;
    (meta.is_file() && meta.len() <= max).then_some((f, meta))
}

pub fn limited(path: &Path, max: u64) -> Option<Vec<u8>> {
    let (mut f, info) = open(path, max, false)?;
    let mut data = vec![0; usize::try_from(info.len()).ok()?];
    f.read_exact(&mut data).ok()?;
    Some(data)
}

// Atomic replacement with a new name in the same directory, never a partial snapshot.
pub fn save(dir: &Path, rows: &[crate::wire::Identity]) -> Result<()> {
    let mut temp = tempfile::Builder::new()
        .prefix("phones-")
        .suffix(".tmp")
        .tempfile_in(dir)?;
    serde_json::to_writer(temp.as_file_mut(), rows)?;
    temp.persist(dir.join("phones.json"))?;
    Ok(())
}

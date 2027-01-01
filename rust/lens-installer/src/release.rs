use crate::paths::{below, no_link, wide};
use crate::retired::RETIRED;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Error, Read, Result};
use std::path::Path;
use std::ptr::null_mut;
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE},
    Storage::FileSystem::*,
    System::{Diagnostics::ToolHelp::*, Threading::*},
};

pub const APP: &str = "Lens.exe";
pub const ICON: &str = "Lens.ico";
pub const OLD: &str = "LumaDesk.exe";
pub const VERSION: [u16; 4] = [1, 1, 7, 24];

pub fn sha256(path: &Path) -> Result<String> {
    no_link(path)?;
    let mut hash = Sha256::new();
    let mut file = File::open(path)?;
    let mut buffer = vec![0; 65536];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    Ok(hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect())
}

pub fn same_file(a: &Path, b: &Path) -> Result<bool> {
    Ok(a.metadata()?.len() == b.metadata()?.len() && sha256(a)? == sha256(b)?)
}

struct Resource(Vec<u8>);

impl Resource {
    fn load(path: &Path) -> Result<Self> {
        no_link(path)?;
        let name = wide(path);
        let len = unsafe { GetFileVersionInfoSizeW(name.as_ptr(), null_mut()) };
        if len == 0 || len > 4 * 1024 * 1024 {
            return Err(Error::other("无法验证主程序的版本信息。"));
        }
        let mut bytes = vec![0; len as usize];
        if unsafe { GetFileVersionInfoW(name.as_ptr(), 0, len, bytes.as_mut_ptr().cast()) } == 0 {
            return Err(Error::last_os_error());
        }
        Ok(Self(bytes))
    }

    fn query(&self, key: &str, unit: usize) -> Option<&[u8]> {
        let (mut value, mut len) = (null_mut(), 0);
        let key = wide(key);
        if unsafe { VerQueryValueW(self.0.as_ptr().cast(), key.as_ptr(), &mut value, &mut len) }
            == 0
        {
            return None;
        }
        // A version resource in a candidate installation is untrusted. Only
        // accept fields whose complete byte range belongs to this buffer.
        let offset = (value as usize).checked_sub(self.0.as_ptr() as usize)?;
        self.0
            .get(offset..offset.checked_add((len as usize).checked_mul(unit)?)?)
    }

    fn version(&self) -> Option<[u16; 4]> {
        let fixed = self.query("\\", 1)?;
        if fixed.len() < size_of::<VS_FIXEDFILEINFO>() {
            return None;
        }
        let fields = unsafe { fixed.as_ptr().cast::<VS_FIXEDFILEINFO>().read_unaligned() };
        let (hi, lo) = (fields.dwFileVersionMS, fields.dwFileVersionLS);
        (fields.dwSignature == 0xfeef04bd).then_some([
            (hi >> 16) as u16,
            hi as u16,
            (lo >> 16) as u16,
            lo as u16,
        ])
    }

    fn matches(&self, file: &str, company: &str, title: &str, version: Option<&str>) -> bool {
        let Some(translations) = self.query(r"\VarFileInfo\Translation", 1) else {
            return false;
        };
        translations.chunks_exact(4).any(|t| {
            let lang = u16::from_le_bytes([t[0], t[1]]);
            let page = u16::from_le_bytes([t[2], t[3]]);
            let field = |name: &str| {
                let key = format!(r"\StringFileInfo\{lang:04x}{page:04x}\{name}");
                let data = self.query(&key, 2).unwrap_or_default();
                let units: Vec<_> = data
                    .chunks_exact(2)
                    .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                    .collect();
                String::from_utf16_lossy(&units)
                    .trim_end_matches('\0')
                    .to_owned()
            };
            field("OriginalFilename").eq_ignore_ascii_case(file)
                && field("CompanyName") == company
                && field("ProductName") == title
                && field("FileDescription") == title
                && version.is_none_or(|expected| field("FileVersion") == expected)
        })
    }
}

pub fn app_version(path: &Path) -> Option<[u16; 4]> {
    let info = Resource::load(path).ok()?;
    let version = info.version()?;
    (version[0] >= 1 && info.matches(APP, "Lens", "Lens", None)).then_some(version)
}

pub struct Release {
    pub retired: BTreeMap<&'static str, String>,
}

impl Default for Release {
    fn default() -> Self {
        Self {
            retired: RETIRED.iter().map(|&(k, v)| (k, v.to_owned())).collect(),
        }
    }
}

impl Release {
    pub fn legacy(&self, file: &Path) -> bool {
        Resource::load(file).is_ok_and(|r| r.matches(OLD, "LumaDesk", "棱光桌面", Some("1.1.7.13")))
            && sha256(file).is_ok_and(|sum| sum == self.retired[OLD])
    }

    pub fn target(&self, root: &Path) -> Result<Option<&'static str>> {
        if !root.try_exists()? || fs::read_dir(root)?.next().is_none() {
            return Ok(None);
        }
        let app = below(root, APP)?;
        if app.try_exists()? {
            let version = app_version(&app).ok_or_else(|| {
                Error::other("该目录中已有其他 Lens.exe，已保留。请选择其他安装位置。")
            })?;
            if version > VERSION {
                return Err(Error::other("该目录已有更新版本，安装已停止。"));
            }
            return Ok(Some(APP));
        }
        if self.legacy(&below(root, OLD)?) {
            return Ok(Some(OLD));
        }
        Err(Error::other(
            "请选择空文件夹、Lens 安装目录或棱光桌面 1.1.7.13 的安装目录。",
        ))
    }

    pub fn pending(&self, root: &Path) -> Result<Vec<&'static str>> {
        let mut pending = Vec::new();
        for (&path, expected) in &self.retired {
            let file = below(root, path)?;
            if file.is_file() && sha256(&file)? == *expected {
                pending.push(path);
            }
        }
        Ok(pending)
    }
}

pub struct Handle(pub HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

pub fn ensure_closed(root: &Path) -> Result<()> {
    const PROGRAMS: &[&str] = &[
        "Lens",
        "LumaDesk",
        "LensTaskbar",
        "LumeTaskbarCore",
        "WiFi",
        "LumeIconHost",
        "LumeMinimizeHost32",
        "LumeMinimizeHost64",
        "WindSend-S-Rust",
        "LumaDrop",
        "windhawk",
        "windhawk-cli",
        "windhawk-ui",
    ];
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(Error::last_os_error());
    }
    let snapshot = Handle(snapshot);
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let prefix = format!("{}\\", root.display()).to_uppercase();
    let mut found = unsafe { Process32FirstW(snapshot.0, &mut entry) };
    while found != 0 {
        let exe = String::from_utf16_lossy(&entry.szExeFile);
        let stem = exe.trim_end_matches('\0');
        if let Some(name) = PROGRAMS
            .iter()
            .find(|name| stem.eq_ignore_ascii_case(&format!("{name}.exe")))
        {
            let process =
                unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, entry.th32ProcessID) };
            if !process.is_null() {
                let process = Handle(process);
                let mut image = vec![0; 32768];
                let mut count = image.len() as u32;
                if unsafe {
                    QueryFullProcessImageNameW(
                        process.0,
                        PROCESS_NAME_WIN32,
                        image.as_mut_ptr(),
                        &mut count,
                    )
                } != 0
                    && String::from_utf16_lossy(&image[..count as usize])
                        .to_uppercase()
                        .starts_with(&prefix)
                {
                    return Err(Error::other(format!(
                        "该目录中的 {name} 仍在运行。请从托盘退出主程序和 WiFi 小窗后重试。"
                    )));
                }
            }
        }
        found = unsafe { Process32NextW(snapshot.0, &mut entry) };
    }
    Ok(())
}

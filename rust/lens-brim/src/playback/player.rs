//! Same-session player lifetime and the existing Orpheus transport contract.
//! Process rules adapted from BrimDeck.Native/NeteaseSource.cs (Apache-2.0).
//! Do not run a registry command or use a shell. Only an active, validated
//! player can receive one of the locally generated playback commands.
use super::{lens_brim_earliest_tick, session::Track};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::json;
use std::{
    ffi::OsString,
    os::windows::{
        ffi::OsStringExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::{FILETIME, INVALID_HANDLE_VALUE, STILL_ACTIVE},
        System::{
            Diagnostics::ToolHelp::*,
            Registry::{HKEY_CLASSES_ROOT, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ, RegGetValueW},
            RemoteDesktop::ProcessIdToSessionId,
            SystemInformation::{GetSystemTimeAsFileTime, GetTickCount64},
            Threading::*,
        },
    },
    w,
};

pub fn uptime() -> i64 {
    unsafe { GetTickCount64() as i64 }
}

fn ticks(value: FILETIME) -> i64 {
    (i64::from(value.dwHighDateTime) << 32) | i64::from(value.dwLowDateTime)
}

fn session(pid: u32) -> Option<u32> {
    let mut session = 0;
    (unsafe { ProcessIdToSessionId(pid, &mut session) } != 0).then_some(session)
}

fn active(pid: u32) -> Option<(OwnedHandle, i64)> {
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if raw.is_null() {
        return None;
    }
    let process = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut exit = 0;
    let mut created = FILETIME::default();
    let mut ended = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    if unsafe { GetExitCodeProcess(raw, &mut exit) } == 0
        || exit != STILL_ACTIVE as u32
        || unsafe { GetProcessTimes(raw, &mut created, &mut ended, &mut kernel, &mut user) } == 0
    {
        return None;
    }
    Some((process, ticks(created)))
}

#[derive(Clone, Copy)]
pub struct Player {
    pub pid: u32,
    started: i64,
    pub first: i64,
}

impl Player {
    pub fn discover() -> Option<Self> {
        let current = session(unsafe { GetCurrentProcessId() })?;
        let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if raw == INVALID_HANDLE_VALUE || raw.is_null() {
            return None;
        }
        let _snapshot = unsafe { OwnedHandle::from_raw_handle(raw) };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut item = unsafe { Process32FirstW(raw, &mut entry) };
        let mut earliest: Option<Self> = None;
        while item != 0 {
            let pid = entry.th32ProcessID;
            let end = entry
                .szExeFile
                .iter()
                .position(|c| *c == 0)
                .unwrap_or(entry.szExeFile.len());
            if String::from_utf16_lossy(&entry.szExeFile[..end])
                .eq_ignore_ascii_case("cloudmusic.exe")
                && session(pid) == Some(current)
                && let Some((_, started)) = active(pid)
                && earliest.is_none_or(|player| started < player.started)
            {
                let mut now = FILETIME::default();
                unsafe { GetSystemTimeAsFileTime(&mut now) };
                let first = lens_brim_earliest_tick(uptime(), (ticks(now) - started) / 10000);
                earliest = Some(Self {
                    pid,
                    started,
                    first,
                });
            }
            item = unsafe { Process32NextW(raw, &mut entry) };
        }
        earliest
    }

    pub fn alive(self) -> bool {
        active(self.pid).is_some_and(|(_, started)| started == self.started)
    }

    pub fn handler(self) -> Option<PathBuf> {
        let (process, started) = active(self.pid)?;
        if started != self.started {
            return None;
        }
        let mut path = vec![0u16; 32768];
        let mut n = path.len() as u32;
        if unsafe {
            QueryFullProcessImageNameW(process.as_raw_handle(), 0, path.as_mut_ptr(), &mut n)
        } == 0
        {
            return None;
        }
        let exe = PathBuf::from(OsString::from_wide(path.get(..n as usize)?));
        let mut registered = vec![0u16; 32768];
        let mut bytes = (registered.len() * 2) as u32;
        let status = unsafe {
            RegGetValueW(
                HKEY_CLASSES_ROOT,
                w!("orpheus\\shell\\open\\command"),
                null(),
                RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
                null_mut(),
                registered.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        if status != 0 {
            return None;
        }
        let command = String::from_utf16(registered.get(..bytes as usize / 2)?).ok()?;
        matches_handler(&exe, command.trim_end_matches('\0')).then_some(exe)
    }

    pub fn send(self, command: &str, seconds: f64, track: &Track) -> bool {
        let Some(url) = command_url(command, seconds, track.known, track.item.duration) else {
            return false;
        };
        let Some(exe) = self.handler() else {
            return false;
        };
        let Some(folder) = exe.parent() else {
            return false;
        };
        Command::new(&exe)
            .arg(format!("--webcmd={url}"))
            .current_dir(folder)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .is_ok()
    }
}

fn matches_handler(exe: &Path, command: &str) -> bool {
    if !exe.is_absolute()
        || !exe
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("cloudmusic.exe"))
    {
        return false;
    }
    let Some(path) = exe.to_str() else {
        return false;
    };
    let Some(rest) = command.strip_prefix('"') else {
        return false;
    };
    let Some((binary, args)) = rest.split_once('"') else {
        return false;
    };
    binary.eq_ignore_ascii_case(path) && args.trim().eq_ignore_ascii_case("--webcmd=\"%1\"")
}

fn command_url(cmd: &str, seconds: f64, known: bool, duration: f64) -> Option<String> {
    let payload = match cmd {
        "seek"
            if known
                && duration > 0.
                && seconds.is_finite()
                && seconds >= 0.
                && seconds <= duration =>
        {
            json!({"cmd":cmd,"value":(seconds*1000.).round_ties_even()/1000.})
        }
        "pause" | "resume" | "previous" | "next" => json!({"cmd":cmd}),
        _ => return None,
    };
    Some(format!(
        "orpheus://{}",
        STANDARD.encode(payload.to_string())
    ))
}

pub fn fixture() -> bool {
    let path = Path::new(r"D:\Music\cloudmusic.exe");
    if !matches_handler(path, r#""D:\Music\cloudmusic.exe"--webcmd="%1""#)
        || matches_handler(path, r#""D:\Other\cloudmusic.exe" --webcmd="%1""#)
        || matches_handler(path, r#""D:\Music\cloudmusic.exe" --webcmd="%1" extra"#)
        || command_url("other", 0., true, 5.).is_some()
        || [-1., 5.1, f64::NAN]
            .into_iter()
            .any(|s| command_url("seek", s, true, 5.).is_some())
        || command_url("seek", 0., false, 5.).is_some()
    {
        return false;
    }
    ["previous", "pause", "resume", "next", "seek"]
        .into_iter()
        .all(|command| {
            let Some(url) = command_url(command, 2.875, true, 5.) else {
                return false;
            };
            let Some(data) = url
                .strip_prefix("orpheus://")
                .and_then(|text| STANDARD.decode(text).ok())
                .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            else {
                return false;
            };
            data["cmd"] == command && (command != "seek" || data["value"] == 2.875)
        })
}

#[cfg(test)]
mod tests {
    #[test]
    fn generated_commands_and_handler_identity_only() {
        assert!(super::fixture());
    }
}

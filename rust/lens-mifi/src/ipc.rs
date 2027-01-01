//! The named actions are fixed. Card data is sent to the verified sibling
//! process only. Keep all potentially blocking pipe work off the window thread.
use std::{
    env,
    mem::size_of,
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
};
use windows::{
    Win32::{
        Foundation::*,
        Security::{Authorization::ConvertSidToStringSidW, *},
        Storage::FileSystem::*,
        System::{IO::*, Pipes::*, RemoteDesktop::ProcessIdToSessionId, Threading::*},
    },
    core::{Error, HSTRING, PCWSTR, PWSTR, Result},
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Restore,
    Monitor,
    Sms,
    Traffic,
    Advanced,
    Widget,
    Demo,
}
use Action::*;
const ACTIONS: [Action; 7] = [Restore, Monitor, Sms, Traffic, Advanced, Widget, Demo];
impl Action {
    pub fn requested() -> Self {
        env::args()
            .skip(1)
            .find_map(|arg| {
                ACTIONS
                    .iter()
                    .copied()
                    .find(|v| format!("--{v:?}").to_lowercase() == arg)
            })
            .unwrap_or(Restore)
    }
    pub fn page(self) -> Option<&'static str> {
        match self {
            Monitor => Some("monitor"),
            Sms => Some("sms"),
            Traffic => Some("traffic"),
            Advanced => Some("advanced"),
            _ => None,
        }
    }
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

pub struct Instance {
    _mutex: Handle,
    actions: Vec<Handle>,
}
impl Instance {
    fn identity() -> Result<String> {
        // SAFETY: the returned SID points into the aligned buffer until converted.
        unsafe {
            let mut h = HANDLE::default();
            OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut h)?;
            let token = Handle(h);
            let mut size = 0;
            let _ = GetTokenInformation(token.0, TokenUser, None, 0, &mut size);
            if size < size_of::<TOKEN_USER>() as u32 {
                return Err(Error::from_thread());
            }
            let mut user = vec![0usize; (size as usize).div_ceil(size_of::<usize>())];
            GetTokenInformation(
                token.0,
                TokenUser,
                Some(user.as_mut_ptr().cast()),
                size,
                &mut size,
            )?;
            let mut ptr = PWSTR::null();
            ConvertSidToStringSidW((*user.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut ptr)?;
            let sid = ptr.to_string();
            let _ = LocalFree(Some(HLOCAL(ptr.0.cast())));
            Ok(format!(
                r"Local\LumaDesk-WiFi-{}{}",
                sid?,
                if cfg!(feature = "fixture") {
                    "-test"
                } else {
                    ""
                }
            ))
        }
    }
    pub fn start(action: Action) -> Result<Option<Self>> {
        let key = Self::identity()?;
        Self::register(action, &key)
    }
    fn register(action: Action, key: &str) -> Result<Option<Self>> {
        unsafe {
            let mut actions = Vec::new();
            for id in ACTIONS {
                actions.push(Handle(CreateEventW(
                    None,
                    false,
                    false,
                    &HSTRING::from(format!("{key}-{id:?}")),
                )?));
            }
            let mutex = Handle(CreateMutexW(None, false, &HSTRING::from(key))?);
            if GetLastError() == ERROR_ALREADY_EXISTS {
                SetEvent(actions[action as usize].0)?;
                return Ok(None);
            }
            Ok(Some(Self {
                _mutex: mutex,
                actions,
            }))
        }
    }
    pub fn next(&self) -> Option<Action> {
        self.actions
            .iter()
            .position(|h| unsafe { WaitForSingleObject(h.0, 0) == WAIT_OBJECT_0 })
            .map(|i| ACTIONS[i])
    }
}

fn session(pid: u32) -> Result<u32> {
    let mut session = 0;
    unsafe {
        ProcessIdToSessionId(pid, &mut session)?;
    }
    Ok(session)
}
fn connect() -> Result<Handle> {
    let expected = env::current_exe()
        .ok()
        .and_then(|p| Some(p.parent()?.parent()?.join("Lens.exe")))
        .ok_or(Error::from(E_FAIL))?;
    unsafe {
        let id = session(GetCurrentProcessId())?;
        let channel = if cfg!(feature = "fixture") {
            "Simulation"
        } else {
            "v2"
        };
        let name = HSTRING::from(format!(r"\\.\pipe\LumaDesk.Card.{channel}.{id}"));
        let flags = FILE_FLAG_OVERLAPPED
            | FILE_FLAGS_AND_ATTRIBUTES(SECURITY_SQOS_PRESENT.0 | SECURITY_IDENTIFICATION.0);
        let pipe = Handle(CreateFileW(
            &name,
            GENERIC_WRITE.0,
            FILE_SHARE_MODE(0),
            None,
            OPEN_EXISTING,
            flags,
            None,
        )?);
        let mut pid = 0;
        GetNamedPipeServerProcessId(pipe.0, &mut pid)?;
        if pid == 0 || session(pid)? != id {
            return Err(Error::from(E_ACCESSDENIED));
        }
        let server = Handle(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)?);
        let mut buf = vec![0u16; 32768];
        let mut count = buf.len() as u32;
        QueryFullProcessImageNameW(
            server.0,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut count,
        )?;
        let path = String::from_utf16(&buf[..count as usize]).map_err(|_| Error::from(E_FAIL))?;
        let mut code = 0;
        GetExitCodeProcess(server.0, &mut code)?;
        if code != STILL_ACTIVE.0 as u32
            || !expected
                .to_str()
                .is_some_and(|p| p.eq_ignore_ascii_case(&path))
        {
            return Err(Error::from(E_ACCESSDENIED));
        }
        Ok(pipe)
    }
}
fn send(pipe: &Handle, payload: &str) -> Result<()> {
    if payload.is_empty() || payload.len() >= 16384 {
        return Err(Error::from(E_INVALIDARG));
    }
    // SAFETY: after a timeout, cancel and drain the pending operation before
    // dropping its OVERLAPPED, event, and payload, even on disconnect.
    unsafe {
        let event = Handle(CreateEventW(None, true, false, PCWSTR::null())?);
        let mut op = OVERLAPPED {
            hEvent: event.0,
            ..Default::default()
        };
        if let Err(e) = WriteFile(pipe.0, Some(payload.as_bytes()), None, Some(&mut op)) {
            if e.code() != ERROR_IO_PENDING.to_hresult() {
                return Err(e);
            }
            if WaitForSingleObject(event.0, 300) != WAIT_OBJECT_0 {
                let _ = CancelIoEx(pipe.0, Some(&op));
                let _ = GetOverlappedResult(pipe.0, &op, &mut 0, true);
                return Err(Error::from(E_FAIL));
            }
        }
        let mut n = 0;
        GetOverlappedResult(pipe.0, &op, &mut n, true)?;
        if n as usize != payload.len() {
            return Err(Error::from(E_FAIL));
        }
        Ok(())
    }
}
pub struct Link {
    pub queue: SyncSender<String>,
    pub ready: Receiver<bool>,
}
impl Link {
    pub fn new() -> Self {
        let (queue, rx) = mpsc::sync_channel::<String>(1);
        let (tx, ready) = mpsc::channel();
        thread::spawn(move || {
            let mut pipe = None;
            while let Ok(packet) = rx.recv() {
                if pipe.is_none() {
                    pipe = connect().ok();
                }
                let ok = pipe.as_ref().is_some_and(|h| send(h, &packet).is_ok());
                if !ok {
                    pipe = None;
                }
                if tx.send(ok).is_err() {
                    break;
                }
            }
        });
        Self { queue, ready }
    }
}
#[test]
fn shortcut_ids() {
    assert_eq!(
        ACTIONS.map(|a| a.page()),
        [
            None,
            Some("monitor"),
            Some("sms"),
            Some("traffic"),
            Some("advanced"),
            None,
            None
        ]
    );
}

#[test]
fn independent_action_events() {
    // Exercise the existing named-event protocol without touching any live instance.
    let key = format!(r"Local\LumaDesk-WiFi-unit-{}", std::process::id());
    let _instance = Instance::register(Action::Restore, &key).unwrap().unwrap();
    for id in ACTIONS {
        assert!(Instance::register(id, &key).unwrap().is_none());
        assert_eq!(_instance.next(), Some(id));
        assert_eq!(_instance.next(), None);
    }
}

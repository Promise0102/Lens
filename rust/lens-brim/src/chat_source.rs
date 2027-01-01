//! Port of BrimDeck.Native/WeChatReader.cs and WeChatSource.cs (Apache-2.0).
//! The shell's MTA owns the session. It checks the separate summary consent,
//! locked state, current session, and publisher before passing up to 16 PIDs.
//! Only query the visible list under a verified top-level window.
use crate::chat::{self, Row, Watch};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::HashMap,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{FILETIME, HWND, LPARAM},
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            SystemInformation::GetLocalTime,
            Time::SystemTimeToFileTime,
            Variant::VARIANT,
        },
        UI::{Accessibility::*, WindowsAndMessaging::*},
    },
    core::{BOOL, Result},
};

#[derive(Clone, Copy)]
struct Window {
    hwnd: HWND,
    pid: u32,
    visible: bool,
}

fn owner(hwnd: HWND) -> u32 {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    pid
}

impl Window {
    fn valid(self) -> bool {
        unsafe {
            IsWindow(Some(self.hwnd)).as_bool()
                && owner(self.hwnd) == self.pid
                && GetWindow(self.hwnd, GW_OWNER).is_err()
                && IsWindowVisible(self.hwnd).as_bool()
        }
    }
}

struct Search<'a> {
    allowed: &'a [u32],
    windows: Vec<Window>,
}

impl Search<'_> {
    fn candidate(&mut self, hwnd: HWND) {
        let pid = owner(hwnd);
        if pid == 0 || !self.allowed.contains(&pid) || unsafe { GetWindow(hwnd, GW_OWNER) }.is_ok()
        {
            return;
        }
        let mut text = [0u16; 64];
        let len = unsafe { GetClassNameW(hwnd, &mut text) };
        if len <= 0 {
            return;
        }
        let class = String::from_utf16_lossy(&text[..len as usize]);
        if !class.starts_with("Qt") || class.contains("Tray") {
            return;
        }
        let len = unsafe { InternalGetWindowText(hwnd, &mut text) };
        if len <= 0
            || !matches!(
                String::from_utf16_lossy(&text[..len as usize]).as_str(),
                "微信" | "Weixin" | "WeChat"
            )
        {
            return;
        }
        let mut placement = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        if unsafe { GetWindowPlacement(hwnd, &mut placement) }.is_err() {
            return;
        }
        let rect = placement.rcNormalPosition;
        if rect.right.saturating_sub(rect.left) < 400 || rect.bottom.saturating_sub(rect.top) < 300
        {
            return;
        }
        let visible = unsafe { IsWindowVisible(hwnd) }.as_bool();
        let window = Window { hwnd, pid, visible };
        match self.windows.iter_mut().find(|row| row.pid == pid) {
            Some(previous) if visible && !previous.visible => *previous = window,
            Some(_) => (),
            None => self.windows.push(window),
        }
    }
}

unsafe extern "system" fn enumerate(hwnd: HWND, context: LPARAM) -> BOOL {
    let search = unsafe { &mut *(context.0 as *mut Search<'_>) };
    search.candidate(hwnd);
    BOOL(1)
}

fn verified_windows(allowed: &[u32]) -> Vec<Window> {
    if allowed.is_empty()
        || allowed.len() > 16
        || allowed.iter().any(|p| *p == 0 || *p > i32::MAX as u32)
    {
        return vec![];
    }
    let mut search = Search {
        allowed,
        windows: vec![],
    };
    // EnumWindows invokes the callback synchronously, before this stack frame exits.
    let result = unsafe {
        EnumWindows(
            Some(enumerate),
            LPARAM((&mut search as *mut Search<'_>) as isize),
        )
    };
    if result.is_err() {
        return vec![];
    }
    search.windows
}

struct Reader {
    api: IUIAutomation,
    list_id: IUIAutomationCondition,
    control_view: IUIAutomationCondition,
    cache: IUIAutomationCacheRequest,
}

impl Reader {
    fn new() -> Result<Self> {
        unsafe {
            let api: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let list_id = api.CreatePropertyCondition(
                UIA_AutomationIdPropertyId,
                &VARIANT::from("session_list"),
            )?;
            let control_view = api.ControlViewCondition()?;
            let cache = api.CreateCacheRequest()?;
            cache.SetTreeScope(TreeScope_Element)?;
            cache.SetAutomationElementMode(AutomationElementMode_None)?;
            cache.SetTreeFilter(&control_view)?;
            for property in [
                UIA_NamePropertyId,
                UIA_AutomationIdPropertyId,
                UIA_SelectionItemIsSelectedPropertyId,
            ] {
                cache.AddProperty(property)?;
            }
            Ok(Self {
                api,
                list_id,
                control_view,
                cache,
            })
        }
    }

    fn rows(&self, account: &mut Account) -> Result<Vec<Row>> {
        unsafe {
            if account.list.is_none() {
                let root = self.api.ElementFromHandle(account.hwnd)?;
                account.list = Some(root.FindFirst(TreeScope_Descendants, &self.list_id)?);
            }
            let Some(list) = account.list.as_ref() else {
                return Ok(vec![]);
            };
            let elements =
                list.FindAllBuildCache(TreeScope_Children, &self.control_view, &self.cache)?;
            let mut rows = vec![];
            for index in 0..elements.Length()? {
                let item = elements.GetElement(index)?;
                let id = item.CachedAutomationId()?.to_string();
                if !id.starts_with("session_item_") {
                    continue;
                }
                let text = item.CachedName()?.to_string();
                // Selection is optional. A non-selectable row must not discard
                // the entire verified list or confirm an open conversation.
                let selected = item
                    .GetCachedPropertyValueEx(UIA_SelectionItemIsSelectedPropertyId, true)
                    .ok()
                    .and_then(|value| bool::try_from(&value).ok())
                    .unwrap_or(false);
                if let Some(row) = chat::parse(&id, &text, selected) {
                    rows.push(row);
                }
            }
            Ok(rows)
        }
    }
}

struct Account {
    hwnd: HWND,
    list: Option<IUIAutomationElement>,
    watch: Watch,
    flashed: Option<Instant>,
}
impl Account {
    fn new(hwnd: HWND) -> Self {
        Self {
            hwnd,
            list: None,
            watch: Watch::default(),
            flashed: None,
        }
    }
}

#[derive(Default)]
struct Inbox {
    reader: Option<Reader>,
    accounts: HashMap<u32, Account>,
}

fn ticks() -> Option<i64> {
    // Wall-clock ticks preserve the local time shown on rows, including the
    // two-minute window across midnight. Flash confirmation uses Instant.
    let mut time = FILETIME::default();
    unsafe { SystemTimeToFileTime(&GetLocalTime(), &mut time) }.ok()?;
    Some((i64::from(time.dwHighDateTime) << 32) | i64::from(time.dwLowDateTime))
}

impl Inbox {
    fn poll(&mut self, windows: Vec<Window>, flash: bool, from: u32) -> Value {
        self.accounts.retain(|pid, account| {
            windows
                .iter()
                .any(|entry| entry.pid == *pid && entry.hwnd == account.hwnd)
        });
        let mut reading = false;
        let mut items = vec![];
        for main in windows {
            let account = self
                .accounts
                .entry(main.pid)
                .or_insert_with(|| Account::new(main.hwnd));
            if flash && (from == 0 || from == main.pid) {
                account.flashed = Some(Instant::now());
            }
            if !main.valid() {
                continue;
            }
            if self.reader.is_none() {
                self.reader = Reader::new().ok();
            }
            let Some(reader) = self.reader.as_ref() else {
                continue;
            };
            let rows = reader.rows(account).unwrap_or_default();
            if rows.is_empty() {
                account.list = None;
                continue;
            }
            if !main.valid() {
                continue;
            }
            let Some(now) = ticks() else { continue };
            reading = true;
            let flashed = account
                .flashed
                .is_some_and(|at| at.elapsed() <= Duration::from_secs(3));
            let foreground = owner(unsafe { GetForegroundWindow() }) == main.pid;
            for row in account.watch.observe(rows, flashed, foreground, now) {
                items.push(json!({"title":row.name,"body":row.summary,"pid":main.pid,"revision":row.revision}));
            }
        }
        json!({"reading":reading,"items":items})
    }
}

// All COM objects live on the calling MTA and are dropped together on clear
// before the native worker uninitializes its apartment.
thread_local! { static INBOX:RefCell<Inbox>=RefCell::new(Inbox::default()); }

pub fn poll(allowed: &[u32], flash: bool, from: u32) -> Option<Value> {
    INBOX
        .try_with(|state| {
            Some(
                state
                    .try_borrow_mut()
                    .ok()?
                    .poll(verified_windows(allowed), flash, from),
            )
        })
        .ok()?
}

pub fn clear() -> Option<Value> {
    INBOX
        .try_with(|state| {
            *state.try_borrow_mut().ok()? = Inbox::default();
            Some(json!({}))
        })
        .ok()?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_or_invalid_consent_scope_never_enumerates() {
        for scope in [vec![], vec![0], vec![u32::MAX], vec![1; 17]] {
            assert_eq!(
                poll(&scope, false, 0),
                Some(json!({"reading":false,"items":[]}))
            );
        }
        assert_eq!(clear(), Some(json!({})));
    }
}

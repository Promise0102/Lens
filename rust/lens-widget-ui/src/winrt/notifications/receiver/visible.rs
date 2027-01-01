//! The fallback inspects only a verified, visible and bounded popup. Its
//! geometry cache never contains text. A header-only scan must not read a
//! message, even when the shell exposes several cards in the same root.
use super::{
    Origin, Shared,
    content::{self, Content, Notice, Version, wide},
    desktop,
};
use lens_core::island::notifications::{self as policy, Options};
use windows::Win32::{
    Foundation::HWND as Handle,
    System::{Com::*, Variant::VARIANT},
    UI::Accessibility::*,
};
use windows_core::{Interface, Result};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::SystemInformation::GetWindowsDirectoryW,
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
};

pub(super) fn popup_class(name: &str) -> bool {
    matches!(
        name,
        "WeChatNotificationWnd"
            | "WeChatNotifyWnd"
            | "WeChatToastWnd"
            | "WeixinNotificationWnd"
            | "WeixinNotifyWnd"
            | "QQNotificationWnd"
            | "QQNotifyWnd"
            | "MessageNotificationWindow"
            | "NotificationPopup"
            | "NotificationWindow"
            | "MessageToast"
            | "ToastWindow"
            | "ToastWnd"
            | "ChatMessageNotification"
            | "MessageTipWindow"
            | "NewMessageNotification"
    )
}
pub(super) fn shell_class(name: &str) -> bool {
    matches!(
        name,
        "Windows.UI.Core.CoreWindow"
            | "ToastView"
            | "ToastWnd"
            | "Xaml_WindowedPopupClass"
            | "Windows.UI.Composition.DesktopWindowContentBridge"
    )
}
pub(super) fn header(name: &str) -> bool {
    matches!(
        name,
        "AppName"
            | "AppNameTextBlock"
            | "AppDisplayName"
            | "ToastAppName"
            | "ApplicationName"
            | "AttributionAppName"
            | "AppDisplayNameTextBlock"
            | "ToastAppNameTextBlock"
            | "AppNameText"
    )
}
pub(super) fn center(name: &str) -> bool {
    matches!(
        name,
        "ActionCenter" | "NotificationCenter" | "ActionCenterView" | "NotificationCenterView"
    )
}
pub(super) const TOASTS: [&str; 5] = [
    "ToastView",
    "ToastNotificationView",
    "ToastNotification",
    "ToastContentView",
    "ToastContent",
];

pub(super) fn geometry(
    width: i64,
    height: i64,
    dpi: u32,
    style: u32,
    ex: u32,
    shell: bool,
) -> bool {
    style & WS_CHILD == 0
        && ex & WS_EX_TOPMOST != 0
        && ex & WS_EX_APPWINDOW == 0
        && width >= 120
        && height >= 36
        && width * 96 <= 740 * i64::from(dpi)
        && height * 96 <= 510 * i64::from(dpi)
        && (shell || style & WS_POPUP != 0 && ex & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) != 0)
}
fn system_host(path: &[u16]) -> bool {
    let mut windir = [0u16; 260];
    let n = unsafe { GetWindowsDirectoryW(windir.as_mut_ptr(), 260) } as usize;
    if n == 0 || n >= windir.len() {
        return false;
    }
    let path = content::lower(path);
    let base = content::lower(&windir[..n]);
    let Some(relative) = path.strip_prefix(base.as_slice()) else {
        return false;
    };
    if relative == wide(r"\system32\shellhost.exe") {
        return true;
    }
    relative.starts_with(&wide(r"\systemapps\"))
        && relative.rsplit(|&x| x == 92).next().is_some_and(|file| {
            file == wide("shellexperiencehost.exe") || file == wide("shellhost.exe")
        })
}
fn intersects(rect: &RECT, node: windows::Win32::Foundation::RECT) -> bool {
    node.left.max(rect.left) < node.right.min(rect.right)
        && node.top.max(rect.top) < node.bottom.min(rect.bottom)
}
struct Surface {
    hwnd: HWND,
    pid: u32,
    source: &'static str,
    shell: bool,
    explicit: bool,
    rect: RECT,
}
impl Surface {
    fn valid(&self) -> bool {
        unsafe {
            let mut cloaked = 0u32;
            let mut rect = RECT::default();
            let hwnd = self.hwnd;
            IsWindowVisible(hwnd) != 0
                && IsIconic(hwnd) == 0
                && GetAncestor(hwnd, GA_ROOT) == hwnd
                && desktop::owner(hwnd) == Some(self.pid)
                && (DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_CLOAKED as _,
                    std::ptr::from_mut(&mut cloaked).cast(),
                    4,
                ) < 0
                    || cloaked == 0)
                && GetWindowRect(hwnd, &mut rect) != 0
                && EqualRect(&rect, &self.rect) != 0
        }
    }
    fn detect(hwnd: HWND, o: Options) -> Option<Self> {
        unsafe {
            let mut rect = RECT::default();
            if IsWindowVisible(hwnd) == 0
                || IsIconic(hwnd) != 0
                || GetWindowRect(hwnd, &mut rect) == 0
            {
                return None;
            }
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            let dpi = GetDpiForWindow(hwnd).max(96);
            let (w, h) = (
                i64::from(rect.right) - i64::from(rect.left),
                i64::from(rect.bottom) - i64::from(rect.top),
            );
            if !geometry(w, h, dpi, style, ex, true)
                || MonitorFromRect(&rect, MONITOR_DEFAULTTONULL).is_null()
            {
                return None;
            }
            let pid = desktop::owner(hwnd)?;
            let mut s = Self {
                hwnd,
                pid,
                source: "",
                shell: false,
                explicit: false,
                rect,
            };
            if !s.valid() {
                return None;
            }
            let path = desktop::path(hwnd, pid)?;
            let mut name = [0u16; 128];
            let len = GetClassNameW(hwnd, name.as_mut_ptr(), 128);
            if len <= 0 {
                return None;
            }
            let class = String::from_utf16(&name[..len as usize]).ok()?;
            s.shell = shell_class(&class) && system_host(&path);
            s.explicit = popup_class(&class);
            if !s.shell {
                if !o.preview
                    || !geometry(w, h, dpi, style, ex, false)
                    || !s.explicit && ex & WS_EX_NOACTIVATE == 0
                {
                    return None;
                }
                s.source = ["wechat", "qq"]
                    .into_iter()
                    .find(|app| o.selected(app) && content::executable(app, &path))?;
            }
            Some(s)
        }
    }
}
struct Reader {
    api: IUIAutomation,
    texts: IUIAutomationCondition,
    cache: IUIAutomationCacheRequest,
}
impl Reader {
    fn new() -> Result<Self> {
        unsafe {
            let api: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            if let Ok(limits) = api.cast::<IUIAutomation2>() {
                let _ = limits.SetConnectionTimeout(160);
                let _ = limits.SetTransactionTimeout(180);
            }
            let texts = api.CreatePropertyCondition(
                UIA_ControlTypePropertyId,
                &VARIANT::from(UIA_TextControlTypeId.0),
            )?;
            let cache = api.CreateCacheRequest()?;
            for id in [
                UIA_AutomationIdPropertyId,
                UIA_IsOffscreenPropertyId,
                UIA_IsPasswordPropertyId,
                UIA_BoundingRectanglePropertyId,
            ] {
                cache.AddProperty(id)?;
            }
            Ok(Self { api, texts, cache })
        }
    }
    fn card(&self, root: &IUIAutomationElement) -> Option<IUIAutomationElement> {
        unsafe {
            for name in TOASTS {
                let value = VARIANT::from(name);
                let a = self
                    .api
                    .CreatePropertyCondition(UIA_ClassNamePropertyId, &value)
                    .ok()?;
                let b = self
                    .api
                    .CreatePropertyCondition(UIA_AutomationIdPropertyId, &value)
                    .ok()?;
                let condition = self.api.CreateOrCondition(&a, &b).ok()?;
                let cards = root.FindAll(TreeScope_Descendants, &condition).ok()?;
                match cards.Length().ok()? {
                    0 => continue,
                    1 => return cards.GetElement(0).ok(),
                    _ => return None,
                }
            }
        }
        None
    }
    fn read(&self, s: &Surface, o: Options, current: impl Fn() -> bool) -> Option<Notice> {
        let allowed = || current() && s.valid() && desktop::unlocked();
        if !o.preview && !s.shell || !allowed() {
            return None;
        }
        unsafe {
            let mut root = self.api.ElementFromHandle(Handle(s.hwnd)).ok()?;
            let class = root.CurrentClassName().ok()?.to_string();
            let id = root.CurrentAutomationId().ok()?.to_string();
            if s.shell {
                if center(&class) || center(&id) {
                    return None;
                }
                if !TOASTS.contains(&class.as_str()) && !TOASTS.contains(&id.as_str()) {
                    root = self.card(&root)?;
                }
            } else if !s.explicit && !popup_class(&class) && !popup_class(&id) {
                return None;
            }
            let list = root
                .FindAllBuildCache(TreeScope_Descendants, &self.texts, &self.cache)
                .ok()?;
            let n = list.Length().ok()?;
            if !(1..=48).contains(&n) {
                return None;
            }
            let mut body = vec![];
            let mut source = s.source;
            let mut ai = "";
            for i in 0..n {
                let Ok(node) = list.GetElement(i) else {
                    continue;
                };
                if node.CachedIsOffscreen().map_or(true, |v| v.as_bool())
                    || node.CachedIsPassword().map_or(true, |v| v.as_bool())
                    || !node
                        .CachedBoundingRectangle()
                        .is_ok_and(|rect| intersects(&s.rect, rect))
                {
                    continue;
                }
                let Ok(tag) = node.CachedAutomationId() else {
                    continue;
                };
                if header(&tag.to_string()) {
                    if !s.shell {
                        continue;
                    }
                    if !source.is_empty() || !allowed() {
                        return None;
                    }
                    let name = node.CurrentName().ok()?;
                    source = policy::content::visible(&name);
                    if !o.selected(source) {
                        return None;
                    }
                    if source == "ai" {
                        ai = policy::content::ai_name(&name)
                    }
                } else if o.preview {
                    body.push(node)
                }
            }
            if !o.selected(source) || !allowed() {
                return None;
            }
            let mut item = Notice::new(source, String::new());
            if !s.shell {
                item.pid = s.pid;
            }
            if !o.preview {
                let label = match source {
                    "ai" if !ai.is_empty() => ai,
                    "qq" => "QQ",
                    "wechat" => "WeChat",
                    _ => return None,
                };
                item.title = wide(label);
                return Some(item);
            }
            let mut text = Content::default();
            let mut previous = None;
            for node in body {
                if !allowed() {
                    return None;
                }
                if node.CurrentIsOffscreen().map_or(true, |v| v.as_bool())
                    || node.CurrentIsPassword().map_or(true, |v| v.as_bool())
                {
                    continue;
                }
                let Ok(rect) = node.CurrentBoundingRectangle() else {
                    continue;
                };
                if !intersects(&s.rect, rect) {
                    continue;
                }
                if let Ok(name) = node.CurrentName()
                    && !name.is_empty()
                {
                    text.add(&name, true, previous == Some(rect));
                    previous = Some(rect)
                }
                if text.body.len() >= content::BODY {
                    break;
                }
            }
            if !allowed() {
                return None;
            }
            let name = match source {
                "ai" => ai,
                "qq" => "QQ",
                _ => "Weixin",
            };
            text.toast(&mut item, &wide(name), name);
            item.label_ai(ai);
            Some(item)
        }
    }
}
struct Stamp {
    hwnd: HWND,
    pid: u32,
    first: u64,
    ignore: bool,
    version: Version,
}
#[derive(Default)]
pub(super) struct Scan {
    reader: Option<Reader>,
    old: Vec<Stamp>,
    started: bool,
    next: u64,
    epoch: u64,
}
impl Scan {
    pub fn tick(
        &mut self,
        host: &Shared,
        o: Options,
        generation: u64,
        system: bool,
        now: u64,
    ) -> bool {
        let (epoch, access) = {
            let s = host.lock();
            if !s.current(generation) {
                return false;
            }
            (s.epoch, policy::access(&o, s.denied, true, system))
        };
        if self.epoch != epoch || !access.preview && !access.header {
            *self = Self {
                epoch,
                ..Default::default()
            };
        }
        if !access.preview && !access.header || now < self.next {
            return true;
        }
        self.next = now.saturating_add(450);
        if !desktop::unlocked() {
            *self = Self {
                epoch,
                next: self.next,
                ..Default::default()
            };
            let mut s = host.lock();
            if s.current(generation) {
                s.inbox.clear()
            }
            return false;
        }
        let mut surfaces = vec![];
        desktop::enumerate(|hwnd| {
            if let Some(s) = Surface::detect(hwnd, o) {
                surfaces.push(s)
            }
            surfaces.len() < 12
        });
        let mut next = Vec::with_capacity(surfaces.len());
        for surface in surfaces {
            let mut stamp = self
                .old
                .iter()
                .position(|old| old.hwnd == surface.hwnd && old.pid == surface.pid)
                .map(|i| self.old.swap_remove(i))
                .unwrap_or_else(|| Stamp {
                    hwnd: surface.hwnd,
                    pid: surface.pid,
                    first: now,
                    ignore: !self.started,
                    version: Version::default(),
                });
            if !stamp.ignore && now.saturating_sub(stamp.first) <= 30_000 {
                let current = || {
                    let s = host.lock();
                    s.current(generation) && !s.denied && s.epoch == epoch
                };
                if !current() {
                    return false;
                }
                if self.reader.is_none() {
                    self.reader = Reader::new().ok()
                }
                if let Some(mut item) = self
                    .reader
                    .as_ref()
                    .and_then(|r| r.read(&surface, o, current))
                {
                    if !access.header {
                        item.normalize()
                    }
                    let mut s = host.lock();
                    if s.current(generation)
                        && !s.denied
                        && s.epoch == epoch
                        && s.options.selected(item.source)
                        && (s.options.preview || access.header)
                        && let Some(label) = stamp.version.update(&item, &mut s.inbox.serial)
                    {
                        stamp.first = now;
                        if access.header {
                            item.title.clear()
                        }
                        item.id = format!("{}:visible:{label}", item.source);
                        s.push(item, Origin::Popup);
                    }
                }
            }
            next.push(stamp);
        }
        self.old = next;
        self.started = true;
        true
    }
}

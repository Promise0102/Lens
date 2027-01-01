//! Each controller is bound to exactly one configured origin. A separate
//! receiver belongs to each controller, so late completions can't populate
//! another device's dashboard.
use crate::{settings::PAGES, values::Data};
use std::{
    cell::Cell,
    collections::HashMap,
    path::Path,
    rc::Rc,
    sync::{
        LazyLock,
        mpsc::{self, Receiver},
    },
};
use url::Url;
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    Win32::{Foundation::*, UI::Shell::SHCreateMemStream},
    core::{BOOL, HSTRING, Interface, PCWSTR, PWSTR, w},
};
use zeroize::Zeroizing;

pub const DEMO: &str = "https://udx710-preview.invalid/";
const SNAPSHOT: &str = include_str!("../../../MiFi-client/src/snapshot.js");
static DEMO_DATA: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    serde_json::from_str(
        include_str!("../../../MiFi-client/vendor/preview.json").trim_start_matches('\u{feff}'),
    )
    .expect("bundled demo")
});
pub fn sample(request: crate::transport::Request) -> Data {
    let mut result = Data {
        request,
        ..Default::default()
    };
    for (i, path, _) in request.paths() {
        let value = DEMO_DATA.get(path).cloned();
        match i {
            0 => result.info = value,
            1 => result.band = value,
            2 => result.inbox = value,
            _ => result.extra[(i - 3) % 2] = value,
        }
    }
    result
}
fn same(url: &str, origin: &str) -> bool {
    Url::parse(url).is_ok_and(|u| {
        u.origin().ascii_serialization() == origin
            && u.username().is_empty()
            && u.password().is_none()
    })
}
fn probe_allowed(method: &str, path: &str) -> bool {
    let path = path.trim_end_matches('/');
    matches!(method, "GET" | "HEAD")
        && !path.contains('%')
        && (!path.to_ascii_lowercase().starts_with("/api/")
            || matches!(
                path,
                "/api/auth/status"
                    | "/api/security/status"
                    | "/api/info"
                    | "/api/current_band"
                    | "/api/data"
                    | "/api/roaming"
                    | "/api/get/Total"
                    | "/api/get/set"
            ))
}

struct Reply {
    code: i32,
    mime: &'static str,
    text: &'static str,
}
fn reply(uri: &str, method: &str, origin: &str, probe: bool) -> Option<Reply> {
    let demo = origin == DEMO.trim_end_matches('/');
    let path = Url::parse(uri)
        .ok()
        .map(|u| u.path().to_owned())
        .unwrap_or_default();
    if !same(uri, origin)
        || (probe && !probe_allowed(method, &path))
        || (demo && !matches!(method, "GET" | "HEAD"))
    {
        return Some(Reply {
            code: 403,
            mime: "application/json",
            text: r#"{"error":"请求已拦截，离线体验仅提供模拟数据。"}"#,
        });
    }
    if !demo {
        return (path.trim_end_matches('/') == "/api/update/check").then_some(Reply {
            code: 204,
            mime: "text/plain",
            text: "",
        });
    }
    Some(if let Some(body) = DEMO_DATA.get(&path) {
        let mime = if path == "/" {
            "text/html"
        } else if path.ends_with(".css") {
            "text/css"
        } else if path.ends_with(".js") {
            "text/javascript"
        } else {
            "application/json"
        };
        Reply {
            code: 200,
            mime,
            text: if method == "HEAD" { "" } else { body },
        }
    } else {
        Reply {
            code: 404,
            mime: "application/json",
            text: r#"{"error":"此功能需连接真实设备。"}"#,
        }
    })
}

pub enum Event {
    Loading,
    Ready,
    Error(&'static str, bool),
    Page(String),
    Open(String),
    Shortcut(crate::window::Command),
    Session(Option<Zeroizing<String>>),
    Empty,
    #[cfg(feature = "fixture")]
    Heading(String),
}
pub struct View {
    controller: ICoreWebView2Controller,
    core: ICoreWebView2,
    tx: mpsc::Sender<Event>,
    pub rx: Receiver<Event>,
    pub origin: String,
    pub probe: bool,
    shown: Rc<Cell<bool>>,
    navigation: Rc<Cell<u64>>,
}
impl Drop for View {
    fn drop(&mut self) {
        unsafe {
            let _ = self.controller.Close();
        }
    }
}

fn init(hwnd: HWND, folder: &Path) -> Result<(ICoreWebView2Environment, ICoreWebView2Controller)> {
    let profile = HSTRING::from(folder);
    let (tx, rx) = mpsc::channel();
    CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            let options: ICoreWebView2EnvironmentOptions =
                CoreWebView2EnvironmentOptions::default().into();
            if cfg!(feature = "fixture") {
                options.SetAdditionalBrowserArguments(w!("--host-resolver-rules=\"MAP * ~NOTFOUND\" --disable-background-networking --disable-component-update --no-proxy-server --disable-sync --no-first-run"))?;
            } else {
                options.SetAdditionalBrowserArguments(w!("--no-proxy-server"))?;
            }
            CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &profile, &options, &handler)
                .map_err(Error::WindowsError)
        }),
        Box::new(move |hr, env| {
            hr?;
            let _ = tx.send(env);
            Ok(())
        }),
    )?;
    let env = rx.recv().ok().flatten().ok_or(Error::TaskCanceled)?;
    let (tx, rx) = mpsc::channel();
    let create = env.clone();
    CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            create
                .CreateCoreWebView2Controller(hwnd, &handler)
                .map_err(Error::WindowsError)
        }),
        Box::new(move |hr, controller| {
            hr?;
            let _ = tx.send(controller);
            Ok(())
        }),
    )?;
    Ok((env, rx.recv().ok().flatten().ok_or(Error::TaskCanceled)?))
}
impl View {
    pub fn open(hwnd: HWND, folder: &Path, target: &str, probe: bool) -> Result<Self> {
        if target != DEMO
            && (cfg!(any(test, feature = "fixture")) || crate::settings::parse(target).is_none())
        {
            return Err(Error::TaskCanceled);
        }
        let origin = target.trim_end_matches('/').to_string();
        let (env, controller) = init(hwnd, folder)?;
        let (tx, rx) = mpsc::channel();
        // SAFETY: all WebView2 interface calls and callbacks run on the owning COM STA.
        unsafe {
            let core = controller.CoreWebView2()?;
            let view = Self {
                controller,
                core,
                tx,
                rx,
                origin,
                probe,
                shown: Rc::new(Cell::new(!probe)),
                navigation: Rc::new(Cell::new(0)),
            };
            view.controller.SetIsVisible(false)?;
            if let Ok(controller) = view.controller.cast::<ICoreWebView2Controller2>() {
                controller.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
                    A: 0,
                    R: 0,
                    G: 0,
                    B: 0,
                })?;
            }
            let core = &view.core;
            let prefs = core.Settings()?;
            prefs.SetAreHostObjectsAllowed(false)?;
            prefs.SetAreDevToolsEnabled(false)?;
            prefs.SetIsZoomControlEnabled(false)?;
            prefs.SetIsStatusBarEnabled(false)?;
            prefs.SetIsBuiltInErrorPageEnabled(false)?;
            prefs.SetAreDefaultContextMenusEnabled(false)?;
            prefs.SetAreDefaultScriptDialogsEnabled(!probe)?;
            prefs.SetIsWebMessageEnabled(!probe)?;
            if let Ok(s) = prefs.cast::<ICoreWebView2Settings4>() {
                s.SetIsPasswordAutosaveEnabled(false)?;
                s.SetIsGeneralAutofillEnabled(false)?;
            }
            if let Ok(s) = prefs.cast::<ICoreWebView2Settings6>() {
                s.SetIsSwipeNavigationEnabled(false)?;
            }
            let mut token = 0;
            let tx = view.tx.clone();
            view.controller.add_AcceleratorKeyPressed(
                &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL};
                    let Some(a) = args else { return Ok(()) };
                    let mut kind = COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN;
                    let mut key = 0;
                    a.KeyEventKind(&mut kind)?;
                    a.VirtualKey(&mut key)?;
                    if kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                        && GetKeyState(VK_CONTROL.0 as i32) < 0
                    {
                        let command = match key {
                            0x4c => crate::window::Command::Options,
                            0x54 => crate::window::Command::Pin,
                            _ => return Ok(()),
                        };
                        a.SetHandled(true)?;
                        let _ = tx.send(Event::Shortcut(command));
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            core.add_PermissionRequested(
                &PermissionRequestedEventHandler::create(Box::new(|_, args| {
                    if let Some(a) = args {
                        a.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            core.cast::<ICoreWebView2_4>()?.add_DownloadStarting(
                &DownloadStartingEventHandler::create(Box::new(|_, args| {
                    if let Some(a) = args {
                        a.SetCancel(true)?;
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let shown = view.shown.clone();
            core.cast::<ICoreWebView2_10>()?
                .add_BasicAuthenticationRequested(
                    &BasicAuthenticationRequestedEventHandler::create(Box::new(move |_, args| {
                        if !shown.get()
                            && let Some(a) = args
                        {
                            a.SetCancel(true)?;
                        }
                        Ok(())
                    })),
                    &mut token,
                )?;
            let origin = view.origin.clone();
            let tx = view.tx.clone();
            core.add_NewWindowRequested(
                &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                    if let Some(a) = args {
                        a.SetHandled(true)?;
                        let mut user = BOOL::default();
                        a.IsUserInitiated(&mut user)?;
                        if !probe && origin != DEMO.trim_end_matches('/') && user.as_bool() {
                            let mut p = PWSTR::null();
                            a.Uri(&mut p)?;
                            let uri = take_pwstr(p);
                            if same(&uri, &origin) {
                                let _ = tx.send(Event::Open(uri));
                            }
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            if let Ok(all) = core.cast::<ICoreWebView2_22>() {
                all.AddWebResourceRequestedFilterWithRequestSourceKinds(
                    w!("*"),
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                    COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
                )?;
            } else {
                core.AddWebResourceRequestedFilter(w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?;
            }
            let origin = view.origin.clone();
            core.add_WebResourceRequested(&WebResourceRequestedEventHandler::create(Box::new(move |_,args|{
                let Some(a)=args else{return Ok(())};
                let req=a.Request()?;
                let mut p=PWSTR::null();
                req.Uri(&mut p)?;let uri=take_pwstr(p);
                req.Method(&mut p)?;let method=take_pwstr(p);
                if let Some(r)=reply(&uri,&method,&origin,probe){
                    let headers=format!("Content-Type: {}; charset=utf-8\r\nCache-Control: no-store\r\nContent-Security-Policy: default-src 'none'; connect-src 'self'; script-src 'self' 'unsafe-inline' 'unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; form-action 'none'; base-uri 'none'; frame-src 'none'\r\n",r.mime);
                    let kind=match r.code{200=>"OK",204=>"No Content",403=>"Forbidden",_=>"Not Found"};
                    let content=SHCreateMemStream(Some(r.text.as_bytes()));
                    let response=env.CreateWebResourceResponse(content.as_ref(),r.code,&HSTRING::from(kind),&HSTRING::from(headers))?;
                    a.SetResponse(&response)?;
                }
                Ok(())
            })),&mut token)?;
            let origin = view.origin.clone();
            let tx = view.tx.clone();
            let navigation = view.navigation.clone();
            core.add_NavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                    if let Some(a) = args {
                        let mut p = PWSTR::null();
                        a.Uri(&mut p)?;
                        if !same(&take_pwstr(p), &origin) {
                            a.SetCancel(true)?;
                            let _ = tx.send(Event::Error(
                                "管理页跳转到了其他地址，请核对设备地址。",
                                false,
                            ));
                        } else {
                            navigation.set(navigation.get().wrapping_add(1));
                            let _ = tx.send(Event::Loading);
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let origin = view.origin.clone();
            let tx = view.tx.clone();
            core.add_NavigationCompleted(
                &NavigationCompletedEventHandler::create(Box::new(move |sender, args| {
                    if let (Some(s), Some(a)) = (sender, args) {
                        let mut ok = BOOL::default();
                        a.IsSuccess(&mut ok)?;
                        let mut code = 0;
                        if let Ok(a) = a.cast::<ICoreWebView2NavigationCompletedEventArgs2>() {
                            a.HttpStatusCode(&mut code)?;
                        }
                        let mut p = PWSTR::null();
                        s.Source(&mut p)?;
                        let source = take_pwstr(p);
                        let event = if !ok.as_bool() || code >= 400 {
                            let mut status = COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN;
                            a.WebErrorStatus(&mut status)?;
                            if (1..=5).contains(&status.0) {
                                Event::Error("证书验证失败，请检查路由器的 HTTPS 配置。", false)
                            } else {
                                Event::Error(
                                    "请检查与路由器的连接，核对管理地址和端口。",
                                    code < 400 || code >= 500,
                                )
                            }
                        } else if !same(&source, &origin) {
                            Event::Error("管理页地址与设置不一致。", false)
                        } else {
                            Event::Ready
                        };
                        let _ = tx.send(event);
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let tx = view.tx.clone();
            core.add_ProcessFailed(
                &ProcessFailedEventHandler::create(Box::new(move |_, args| {
                    if let Some(a) = args {
                        let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED;
                        a.ProcessFailedKind(&mut kind)?;
                        if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED
                            || kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                        {
                            let _ = tx.send(Event::Error("管理页已停止运行，请重新连接。", false));
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let origin = view.origin.clone();
            let tx = view.tx.clone();
            core.add_WebMessageReceived(
                &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                    if let Some(a) = args {
                        let mut p = PWSTR::null();
                        a.Source(&mut p)?;
                        if same(&take_pwstr(p), &origin)
                            && a.TryGetWebMessageAsString(&mut p).is_ok()
                        {
                            let page = take_pwstr(p);
                            if PAGES.contains(&page.as_str())
                                || matches!(page.as_str(), "locked" | "other")
                            {
                                let _ = tx.send(Event::Page(page));
                            }
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            core.Navigate(&HSTRING::from(target))?;
            Ok(view)
        }
    }
    #[cfg(feature = "fixture")]
    pub fn bounds(&self) -> windows::core::Result<RECT> {
        let mut r = RECT::default();
        unsafe { self.controller.Bounds(&mut r)? };
        Ok(r)
    }
    pub fn layout(&self, bounds: RECT, show: bool) {
        unsafe {
            let _ = self.controller.SetBounds(bounds);
            let _ = self.controller.SetIsVisible(show && !self.probe);
        }
    }
    pub fn visible(&self, show: bool) {
        self.shown.set(show);
        unsafe {
            if let Ok(s) = self.core.Settings() {
                let _ = s.SetAreDefaultScriptDialogsEnabled(show);
            }
            if !show {
                let _ = self.controller.SetIsVisible(false);
            }
            if let Ok(core) = self.core.cast::<ICoreWebView2_3>() {
                if show {
                    let _ = core.Resume();
                } else {
                    let shown = self.shown.clone();
                    let resume = core.clone();
                    let _ = core.TrySuspend(&TrySuspendCompletedHandler::create(Box::new(
                        move |_, _| {
                            if shown.get() {
                                let _ = resume.Resume();
                            }
                            Ok(())
                        },
                    )));
                }
            }
        }
    }
    fn script(&self, js: &str, cb: impl FnOnce(String) -> Option<Event> + 'static) {
        let tx = self.tx.clone();
        let navigation = self.navigation.clone();
        let started = navigation.get();
        unsafe {
            let _ = self.core.ExecuteScript(
                &HSTRING::from(js),
                &ExecuteScriptCompletedHandler::create(Box::new(move |hr, result| {
                    if hr.is_ok() && started == navigation.get() {
                        if let Some(event) = cb(result) {
                            let _ = tx.send(event);
                        }
                    }
                    Ok(())
                })),
            );
        }
    }
    pub fn setup(&self, page: &str) {
        if !PAGES.contains(&page) {
            return;
        }
        self.script(
            &format!(
                "{}('{page}',{})",
                crate::navigation::bridge(),
                serde_json::json!(self.origin)
            ),
            |_| None,
        )
    }
    pub fn jump(&self, page: &str) {
        if PAGES.contains(&page) {
            self.script(
                &format!("window.__mifiMove && window.__mifiMove('{page}')"),
                |_| None,
            );
        }
    }
    pub fn check(&self) {
        self.script("!!document.querySelector('#app:empty')", |s| {
            (s == "true").then_some(Event::Empty)
        });
    }
    pub fn marks(&self, json: &str) {
        self.script(
            &format!("window.__lumaNewSms={json};window.dispatchEvent(new Event('luma-newsms'))"),
            |_| None,
        );
    }
    pub fn session(&self) {
        if cfg!(any(test, feature = "fixture")) || self.origin == DEMO.trim_end_matches('/') {
            return;
        }
        self.script(
            &format!("{SNAPSHOT}({})", serde_json::json!(self.origin)),
            |s| {
                let raw = Zeroizing::new(s);
                Some(Event::Session(
                    serde_json::from_str::<String>(&raw)
                        .ok()
                        .map(Zeroizing::new),
                ))
            },
        );
    }
    #[cfg(feature = "fixture")]
    pub fn heading(&self) {
        self.script(
            "document.querySelector('#app main > header h2')?.textContent?.trim()",
            |s| Some(Event::Heading(serde_json::from_str(&s).unwrap_or_default())),
        );
    }
}
#[test]
fn demo_is_read_only() {
    let origin = DEMO.trim_end_matches('/');
    assert_eq!(reply(DEMO, "GET", origin, false).unwrap().mime, "text/html");
    for (url, method) in [
        (DEMO, "POST"),
        ("https://other.invalid/", "GET"),
        ("https://x@udx710-preview.invalid/", "GET"),
    ] {
        assert_eq!(reply(url, method, origin, false).unwrap().code, 403);
    }
    assert!(probe_allowed("GET", "/api/info"));
    assert!(!probe_allowed("GET", "/api/sms"));
    assert!(!probe_allowed("GET", "/API/info"));
    assert!(!probe_allowed("PUT", "/api/info"));
    assert!(!probe_allowed("GET", "/api%2Fsms"));
    let mut card = crate::values::Card::default();
    card.update(
        &sample(crate::transport::Request {
            page: "",
            card: true,
        }),
        42,
    );
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&card.packet(true, 42)).unwrap()["status"],
        "ok"
    );
}

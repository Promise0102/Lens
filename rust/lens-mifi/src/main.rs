#![windows_subsystem = "windows"]

mod inbox;
mod ipc;
mod navigation;
mod settings;
mod transport;
mod values;
mod web;
mod window;

use ipc::{Action, Instance, Link};
use settings::{PAGES, Settings};
use std::{
    env, fs,
    path::PathBuf,
    sync::mpsc::{self, Receiver},
    thread,
    time::Instant,
};
use transport::Transport;
use values::{Card, Data};
use web::{Event, View};
use window::{Command, Host};

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Opening,
    Online,
    Edit,
    Failed,
    Missing,
}
#[derive(Default)]
struct Summary {
    card: Card,
    transport: Option<Transport>,
    work: Option<Receiver<Data>>,
    login: bool,
    awaiting_identity: bool,
    sampled: bool,
    next: i64,
    probe_at: i64,
    marks_at: i64,
    marks: String,
}
impl Drop for Summary {
    fn drop(&mut self) {
        if let Some(t) = &self.transport {
            t.cancel();
        }
    }
}
impl Summary {
    fn recheck(&mut self) {
        if self.transport.is_some() {
            self.awaiting_identity = true;
            self.probe_at = 0;
        }
    }
    // snapshot.js returns null until Vue is ready. It is not a logout.
    fn pending(&mut self, now: i64) {
        self.awaiting_identity = true;
        self.probe_at = now + 300;
    }
    fn loading(&mut self, origin: &str, switched_mode: bool) {
        // Keep a previous sample private until the new page proves it belongs
        // to that same device and login. Marks are per-document state.
        if switched_mode
            || self.login
            || self
                .transport
                .as_ref()
                .is_some_and(|t| !t.at_origin(origin))
        {
            *self = Self::default();
            return;
        }
        self.awaiting_identity = self.transport.is_some();
        self.probe_at = 0;
        self.marks_at = 0;
        self.marks.clear();
    }
    fn session(&mut self, origin: &str, proof: &str) {
        if proof.is_empty() {
            *self = Self::default();
            self.login = true;
            return;
        }
        if !self
            .transport
            .as_ref()
            .is_some_and(|t| t.matches(origin, proof))
        {
            *self = Self::default();
            self.transport = Transport::new(origin, proof.to_string());
            self.login = self.transport.is_none();
        }
        self.awaiting_identity = false;
    }
    fn receive(&mut self) {
        // Consume a completed 401 before sending a card or revealing a
        // revalidated summary. Other sessions never share this receiver.
        if let Some(data) = self.work.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.work = None;
            if data.unauthorized {
                *self = Self::default();
                self.login = true;
                return;
            }
            self.card
                .update(&data, chrono::Local::now().timestamp_millis());
            self.sampled = true;
        }
    }
    fn sample(&mut self, now: i64, demo: bool, view: Option<&View>) {
        if self.awaiting_identity {
            return;
        }
        let local = chrono::Local::now().timestamp_millis();
        if self.work.is_none() && now >= self.next {
            if demo {
                let data = web::sample();
                #[cfg(feature = "fixture")]
                let data = if self.sampled {
                    let mut data = data;
                    if let Some(inbox) = &mut data.inbox {
                        inbox.insert_str(1,r#"{"id":97,"timestamp":1989999999,"sender":"测试助手","content":"仅用于模拟新短信到达"},"#);
                    }
                    data
                } else {
                    data
                };
                self.card.update(&data, local);
                self.sampled = true;
            } else if let Some(t) = self.transport.clone() {
                let (tx, rx) = mpsc::channel();
                self.work = Some(rx);
                thread::spawn(move || {
                    let _ = tx.send(t.read());
                });
            } else {
                return;
            }
            self.next = now + 15000;
        }
        if now >= self.marks_at
            && let Some(v) = view
        {
            self.marks_at = now + 3000;
            let marks = self.card.marks(local);
            if marks != self.marks {
                v.marks(&marks);
                self.marks = marks;
            }
        }
    }
    fn packet(&self, demo: bool, loading: bool) -> String {
        if self.awaiting_identity {
            values::empty("loading", demo)
        } else if self.login {
            values::empty("login", demo)
        } else if self.sampled {
            self.card
                .packet(demo, chrono::Local::now().timestamp_millis())
        } else if loading || self.work.is_some() {
            values::empty("loading", demo)
        } else {
            values::empty("offline", demo)
        }
    }
}

#[derive(Default)]
struct CardChannel {
    pipe: Option<Link>,
    connected: bool,
    failures: u8,
    post_at: i64,
}
impl CardChannel {
    // Only an external request can re-arm a detached pipe. Internal tab
    // changes should not initiate IPC or extend a failed connection attempt.
    fn open(&mut self, action: Action, summary: &mut Summary) {
        if action != Action::Demo && (self.pipe.is_none() || action == Action::Widget) {
            // The monitor can stay visible without polling the identity once
            // the pipe detaches. Never send the old inbox on a new connection.
            if self.pipe.is_none() {
                summary.recheck();
            }
            self.failures = 0;
            self.post_at = 0;
            self.pipe.get_or_insert_with(Link::new);
        }
    }
    fn report(&mut self, sent: bool, live_page: Option<&mut Summary>) {
        self.connected = sent;
        if sent {
            self.failures = 0;
        } else {
            // The OS pipe is dropped after one failure. The next delivery
            // may open a new pipe before this worker reaches its retry limit.
            if let Some(summary) = live_page {
                summary.recheck();
            }
            self.failures += 1;
            if self.failures >= 3 {
                self.pipe = None;
            }
        }
    }
}

struct App {
    home: PathBuf,
    cfg: Settings,
    host: Host,
    instance: Instance,
    screen: Screen,
    view: Option<View>,
    ready: bool,
    demo: bool,
    active: String,
    page: String,
    warning: bool,
    retry: bool,
    note: &'static str,
    busy_until: i64,
    check_at: i64,
    health: Option<Receiver<bool>>,
    health_at: i64,
    now: i64,
    channel: CardChannel,
    card_only: bool,
    hidden: bool,
    summary: Summary,
    quit: bool,
    #[cfg(feature = "fixture")]
    step: usize,
}

impl App {
    fn new(action: Action, instance: Instance, home: PathBuf) -> windows::core::Result<Self> {
        let cfg = Settings::load(&home);
        let host = Host::new(&cfg)?;
        let mut app = Self {
            home,
            cfg,
            host,
            instance,
            screen: Screen::Opening,
            view: None,
            ready: false,
            demo: cfg!(feature = "fixture"),
            active: String::new(),
            page: String::new(),
            warning: false,
            retry: false,
            note: "",
            busy_until: 0,
            check_at: 0,
            health: None,
            health_at: 0,
            now: 0,
            channel: CardChannel::default(),
            card_only: action == Action::Widget,
            hidden: true,
            summary: Summary::default(),
            quit: false,
            #[cfg(feature = "fixture")]
            step: 0,
        };
        app.external_action(action);
        Ok(app)
    }
    fn draw(&self) {
        self.host.render(
            self.screen,
            self.cfg.pinned,
            self.demo,
            self.warning,
            &self.active,
            self.note,
            self.ready,
            self.view.as_ref(),
            self.hidden,
        );
    }
    fn save(&mut self) {
        if !self.hidden {
            self.host.bounds(&mut self.cfg);
        }
        let _ = self.cfg.save(&self.home);
    }
    fn fail(&mut self, note: &'static str, retry: bool) {
        self.note = note;
        self.retry = retry;
        self.warning = false;
        self.screen = Screen::Failed;
        self.ready = false;
        self.view = None;
        self.busy_until = 0;
        self.check_at = 0;
        self.health = None;
        self.health_at = self.now + 25000;
        self.summary = Summary::default();
        self.draw();
    }
    fn connect(&mut self, demo: bool) {
        let demo = demo || cfg!(feature = "fixture");
        self.summary.loading(&self.cfg.url, self.demo != demo);
        self.demo = demo;
        self.ready = false;
        self.active.clear();
        self.view = None;
        self.screen = Screen::Opening;
        self.note = "";
        self.warning = false;
        self.retry = false;
        self.health = None;
        self.health_at = self.now + 25000;
        self.busy_until = self.now + if self.card_only { 12000 } else { 10000 };
        self.check_at = 0;
        self.host.set_address(&self.cfg.url);
        self.draw();
        if self.card_only && self.demo {
            self.screen = Screen::Online;
            self.busy_until = 0;
            return;
        }
        let target = if self.demo { web::DEMO } else { &self.cfg.url };
        match View::open(
            self.host.hwnd,
            &self.home.join("Browser"),
            target,
            self.card_only,
        ) {
            Ok(view) => self.view = Some(view),
            Err(_) => {
                self.fail("请检查 Microsoft Edge WebView2 运行时后重试。", false);
                self.screen = Screen::Missing;
                self.draw();
            }
        }
    }
    fn external_action(&mut self, action: Action) {
        self.channel.open(action, &mut self.summary);
        self.action(action);
    }
    fn action(&mut self, action: Action) {
        if action == Action::Widget {
            return;
        }
        let show = self.hidden;
        self.hidden = false;
        self.card_only = false;
        if let Some(page) = action.page() {
            self.page = page.to_string();
        }
        if show {
            self.host.show(self.cfg.pinned);
        }
        if let Some(view) = &self.view {
            view.visible(true);
        }
        if self.view.as_ref().is_none_or(|v| v.probe) || (action == Action::Demo && !self.demo) {
            self.connect(action == Action::Demo || self.demo);
        } else if self.ready && !self.page.is_empty() {
            self.screen = Screen::Online;
            if let Some(v) = &self.view {
                v.jump(&self.page);
            }
            self.page.clear();
        }
        self.draw();
    }
    fn hide(&mut self, to_card: bool) {
        self.save();
        self.hidden = true;
        self.card_only = to_card;
        self.host.hide(!to_card);
        if to_card {
            self.view = None;
            self.ready = false;
            if (self.summary.transport.is_none() || self.summary.awaiting_identity)
                && !self.demo
                && !self.summary.login
            {
                self.connect(false);
            }
        } else if let Some(v) = &self.view {
            v.visible(false);
        }
        self.draw();
    }
    fn edit(&mut self) {
        if self.hidden {
            self.action(Action::Restore);
        }
        if !self.ready {
            self.view = None;
            self.busy_until = 0;
        }
        self.note = "";
        self.screen = Screen::Edit;
        self.host.set_address(&self.cfg.url);
        self.draw();
        self.host.focus_address();
    }
    fn command(&mut self, cmd: Command) {
        match cmd {
            Command::Action(action) => self.action(action),
            Command::Close => {
                if self.channel.connected {
                    self.hide(true)
                } else {
                    self.quit = true;
                }
            }
            Command::Quit => self.quit = true,
            Command::Stow => self.hide(false),
            Command::Pin => {
                self.cfg.pinned = !self.cfg.pinned;
                self.host.pin(!self.hidden && self.cfg.pinned);
                self.save();
            }
            Command::Options => {
                if self.screen == Screen::Edit && self.ready {
                    self.screen = Screen::Online;
                } else {
                    self.edit();
                }
            }
            Command::Back => {
                if self.ready {
                    self.screen = Screen::Online;
                } else if self.screen == Screen::Opening {
                    self.edit();
                }
            }
            Command::Default => {
                self.host.set_address(settings::DEFAULT);
                self.host.focus_address();
            }
            Command::Full => self.host.launch(&self.cfg.url),
            Command::Connect | Command::External => {
                if cmd == Command::Connect && self.screen == Screen::Opening {
                    self.edit();
                    return;
                }
                if cmd == Command::External && self.screen == Screen::Missing {
                    self.host
                        .launch("https://developer.microsoft.com/microsoft-edge/webview2/");
                    return;
                }
                if let Some(url) = settings::parse(&self.host.address()) {
                    if cmd == Command::External {
                        self.host.launch(url.as_str());
                        return;
                    }
                    if self.cfg.url != url.as_str() {
                        self.cfg.page = "monitor".into();
                        self.page.clear();
                    }
                    self.cfg.url = url.into();
                    self.save();
                    self.connect(false);
                } else {
                    self.note = "请输入局域网管理地址，例如 192.168.66.1:6677";
                    self.host.focus_address();
                }
            }
            Command::Demo => self.connect(true),
            Command::Retry => {
                if self.demo {
                    self.edit();
                } else {
                    self.connect(false);
                }
            }
            Command::Changed => {
                if self.screen == Screen::Failed && self.host.address() != self.cfg.url {
                    self.screen = Screen::Edit;
                    self.note = "";
                }
            }
            Command::Resize => {}
            Command::Network => {
                self.health_at = self.now + 2000;
                return;
            }
        }
        self.draw();
    }
    fn event(&mut self, event: Event) {
        match event {
            Event::Loading => {
                self.ready = false;
                self.screen = Screen::Opening;
                self.busy_until = self.now + if self.card_only { 12000 } else { 10000 };
                self.summary.loading(&self.cfg.url, false);
            }
            Event::Ready => {
                self.ready = true;
                self.warning = false;
                self.screen = Screen::Online;
                self.check_at = self.now + 4500;
                if !self.card_only {
                    self.busy_until = 0;
                    let page = if !self.page.is_empty() {
                        &self.page
                    } else if self.demo {
                        "sms"
                    } else {
                        &self.cfg.page
                    };
                    if let Some(v) = &self.view {
                        v.setup(page);
                    }
                    self.page.clear();
                }
            }
            Event::Error(note, retry) => self.fail(note, retry),
            Event::Empty => self.fail("管理页资源加载失败，请重新连接。", true),
            Event::Open(url) => {
                if !self.hidden && !self.demo {
                    self.host.launch(&url);
                }
            }
            Event::Shortcut(cmd) => {
                if !self.hidden {
                    self.command(cmd);
                }
            }
            Event::Page(page) if self.ready => {
                if page == "locked" {
                    self.summary = Summary::default();
                    self.summary.login = true;
                } else if self.active == "locked" {
                    self.summary = Summary::default();
                }
                if !self.demo && PAGES.contains(&page.as_str()) && self.cfg.page != page {
                    self.cfg.page = page.clone();
                    self.save();
                }
                self.active = page;
            }
            Event::Page(_) => {}
            Event::Session(proof) => {
                if !self.ready || self.demo || self.active == "locked" {
                    return;
                }
                if let Some(proof) = proof {
                    self.summary.session(&self.cfg.url, &proof);
                    if self.card_only {
                        self.view = None;
                        self.ready = false;
                        self.busy_until = 0;
                    }
                } else {
                    self.summary.pending(self.now);
                }
                return;
            }
            #[cfg(feature = "fixture")]
            Event::Heading(heading) => {
                let with_card = matches!(Action::requested(), Action::Widget | Action::Sms);
                if self.step >= 4 || (with_card && !self.channel.connected) {
                    return;
                }
                let order = [2, 0, 1, 3];
                let i = order[self.step];
                if self.active == PAGES[i] && heading == settings::LABELS[i] {
                    self.step += 1;
                    if self.step == 4 {
                        let Some(view) = &self.view else {
                            self.quit = true;
                            return;
                        };
                        let Ok(layout) = self.host.exercise(view) else {
                            self.quit = true;
                            return;
                        };
                        if with_card {
                            self.command(Command::Close);
                            if !self.channel.connected || !self.card_only || self.view.is_some() {
                                self.quit = true;
                                return;
                            }
                        }
                        let _ = fs::write(
                            self.home.join("window-transition.txt"),
                            format!(
                                "PASS sms monitor advanced traffic / close and release / {layout}\n"
                            ),
                        );
                        self.quit = !with_card;
                    } else if let Some(v) = &self.view {
                        v.jump(PAGES[order[self.step]]);
                    }
                }
                return;
            }
        }
        self.draw();
    }

    fn link_tick(&mut self) {
        if let Some(sent) = self
            .channel
            .pipe
            .as_ref()
            .and_then(|l| l.ready.try_recv().ok())
        {
            let first = !self.channel.connected;
            let live_page = !self.card_only && self.view.is_some();
            self.channel
                .report(sent, live_page.then_some(&mut self.summary));
            if sent
                && first
                && self.card_only
                && self.view.is_none()
                && self.summary.transport.is_none()
                && !self.summary.login
            {
                self.connect(self.demo);
            } else if self.channel.pipe.is_none() && self.card_only {
                self.summary = Summary::default();
                self.quit = true;
            }
        }
        if let Some(link) = &self.channel.pipe {
            if self.now >= self.channel.post_at {
                self.channel.post_at = self.now + 2000;
                let loading = self.screen == Screen::Opening
                    || self.ready && self.summary.transport.is_none() && !self.demo;
                let packet = if self.warning {
                    values::empty("offline", self.demo)
                } else {
                    self.summary.packet(self.demo, loading)
                };
                let _ = link.queue.try_send(packet);
            }
        }
    }
    fn tick(&mut self) {
        while let Some(a) = self.instance.next() {
            self.external_action(a);
        }
        while let Some(event) = self.view.as_ref().and_then(|v| v.rx.try_recv().ok()) {
            self.event(event);
        }
        self.summary.receive();
        self.link_tick();
        if self.busy_until > 0 && self.now >= self.busy_until {
            self.fail("连接超时，请确认路由器网络。", true);
        }
        if self.ready && self.check_at > 0 && self.now >= self.check_at {
            self.check_at = 0;
            if let Some(v) = &self.view {
                v.check();
            }
        }
        if !self.warning
            && (self.channel.connected
                || (!self.hidden
                    && self.ready
                    && self.screen == Screen::Online
                    && self.active == "sms"))
        {
            if self.ready
                && !self.demo
                && !self.summary.login
                && self.active != "locked"
                && self.now >= self.summary.probe_at
            {
                self.summary.probe_at = self.now
                    + if self.summary.transport.is_some() && !self.summary.awaiting_identity {
                        3000
                    } else {
                        300
                    };
                if let Some(v) = &self.view {
                    v.session();
                }
            }
            self.summary.sample(self.now, self.demo, self.view.as_ref());
        }
        if !self.demo && (!self.hidden || self.channel.connected) {
            if let Some(ok) = self.health.as_ref().and_then(|rx| rx.try_recv().ok()) {
                self.health = None;
                if self.ready {
                    self.warning = !ok;
                    self.draw();
                } else if self.screen == Screen::Failed
                    && self.retry
                    && ok
                    && (self.card_only || self.host.address() == self.cfg.url)
                {
                    self.connect(false);
                }
            }
            if self.health.is_none()
                && self.now >= self.health_at
                && (self.ready || self.screen == Screen::Failed && self.retry)
            {
                self.health_at = self.now + 25000;
                let url = self.cfg.url.clone();
                let (tx, rx) = mpsc::channel();
                self.health = Some(rx);
                thread::spawn(move || {
                    let _ = tx.send(Transport::reachable(&url));
                });
            }
        }
        #[cfg(feature = "fixture")]
        if env::args().any(|a| a == "--exercise-window") {
            if self.now > 20000 && self.step < 4 {
                self.quit = true;
            }
            if self.step == 0
                && self.channel.connected
                && self.card_only
                && self.summary.sampled
                && self.view.is_none()
            {
                self.action(Action::Sms);
            }
            if self.ready
                && let Some(v) = &self.view
            {
                v.heading();
            }
        }
    }
}
fn run(home: PathBuf, action: Action) -> windows::core::Result<()> {
    let Some(instance) = Instance::start(action)? else {
        return Ok(());
    };
    fs::create_dir_all(&home)?;
    let start = Instant::now();
    let mut app = App::new(action, instance, home)?;
    while !app.quit {
        match app.host.wait() {
            Some(Some(cmd)) => app.command(cmd),
            Some(None) => {
                app.now = start.elapsed().as_millis() as i64;
                app.tick();
            }
            None => break,
        }
    }
    app.save();
    app.view = None;
    Ok(())
}

fn main() {
    let action = Action::requested();
    let Some(home) = (if cfg!(feature = "fixture") {
        env::current_exe()
            .ok()
            .and_then(|p| Some(p.parent()?.join("SimulationProfile")))
    } else {
        env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("Lume-MiFi"))
    }) else {
        return;
    };
    use windows::Win32::System::Com::*;
    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
            return;
        }
        if let Err(error) = run(home.clone(), action) {
            if cfg!(feature = "fixture") {
                let _ = fs::write(home.join("startup-error.txt"), error.to_string());
            } else if action != Action::Widget {
                window::error();
            }
        }
        CoUninitialize();
    }
}

#[cfg(all(test, not(feature = "fixture")))]
mod session_tests {
    use super::*;
    const LOCAL: &str = "http://127.0.0.1:65518/";
    const OTHER: &str = "http://127.0.0.1:65517/";
    const NOW: i64 = 1_767_247_300_000;

    // Construct a transport without reading it. Test data never leaves the process.
    fn active() -> Summary {
        let mut s = Summary::default();
        s.session(LOCAL, "local-test");
        for id in [1, 2] {
            s.card.update(&Data {
                inbox:Some(format!(r#"[{{"id":{id},"timestamp":1767247200,"sender":"sample","content":"event"}}]"#)),
                ..Data::default()
            },NOW);
        }
        s.sampled = true;
        s.marks = s.card.marks(NOW);
        s.next = 14_000;
        s.marks_at = 2_500;
        s
    }
    #[test]
    fn reload_requires_the_same_session_and_preserves_the_original_highlight_deadline() {
        let mut s = active();
        let initial = s.marks.clone();
        assert!(initial.contains("event"));
        s.loading(LOCAL, false);
        s.loading(LOCAL, false);
        s.pending(80);
        assert_eq!(s.probe_at, 380);
        assert_eq!(s.packet(false, false), values::empty("loading", false));
        assert!(s.marks.is_empty() && s.awaiting_identity);
        assert_eq!(s.marks_at, 0);
        s.session(LOCAL, "local-test");
        assert!(!s.awaiting_identity && s.sampled);
        assert_eq!(s.next, 14_000);
        assert_eq!(s.card.marks(NOW + 89_999), initial);
        assert_eq!(s.card.marks(NOW + 90_000), "[]");
    }
    #[test]
    fn switching_devices_mode_and_identity_cancels_pending_workers() {
        for change in 0..4 {
            let mut s = active();
            let old = s.transport.clone().unwrap();
            let (tx, rx) = mpsc::channel();
            s.work = Some(rx);
            match change {
                0 => s.loading(OTHER, false),
                1 => s.loading(LOCAL, true),
                2 => s.session(LOCAL, "replacement"),
                _ => s.session(LOCAL, ""),
            }
            assert!(!s.sampled && s.work.is_none() && !old.matches(LOCAL, "local-test"));
            assert!(tx.send(Data::default()).is_err());
            assert!(s.marks.is_empty());
            assert_eq!(s.card.marks(NOW), "[]");
            assert_eq!(s.login, change == 3);
        }
    }
    #[test]
    fn queued_unauthorized_reply_clears_before_the_first_reopened_packet() {
        let mut s = active();
        let (tx, rx) = mpsc::channel();
        s.work = Some(rx);
        s.loading(LOCAL, false);
        tx.send(Data {
            unauthorized: true,
            ..Data::default()
        })
        .unwrap();
        s.session(LOCAL, "local-test");
        s.receive();
        assert_eq!(s.packet(false, false), values::empty("login", false));
        assert!(!s.sampled && s.transport.is_none() && s.work.is_none());
    }
    #[test]
    fn reconnect_before_the_retry_limit_also_quarantines_the_visible_inbox() {
        for count in 1..=2 {
            let mut c = CardChannel::default();
            let mut s = Summary::default();
            c.open(Action::Monitor, &mut s);
            c.report(true, Some(&mut s));
            s = active();
            for _ in 0..count {
                c.report(false, Some(&mut s));
                assert!(c.pipe.is_some());
                assert_eq!(s.packet(false, false), values::empty("loading", false));
            }
            c.report(true, Some(&mut s));
            assert!(s.awaiting_identity);
            s.session(LOCAL, "local-test");
            assert!(!s.awaiting_identity && s.sampled);
            c.report(false, None); // A card-only process has no page to probe.
            assert!(!s.awaiting_identity);
        }
    }
    #[test]
    fn detached_monitor_must_not_send_cached_inbox_on_restore() {
        let mut c = CardChannel::default();
        let mut s = Summary::default();
        c.open(Action::Monitor, &mut s);
        c.report(true, Some(&mut s));
        s = active();
        s.probe_at = 30_000;
        for _ in 0..3 {
            c.report(false, Some(&mut s));
        }
        assert!(c.pipe.is_none());
        // The inbox tab can sample again without a card until another open.
        s.session(LOCAL, "local-test");
        c.open(Action::Restore, &mut s);
        assert_eq!(s.packet(false, false), values::empty("loading", false));
        assert_eq!(s.probe_at, 0);
        s.session(LOCAL, "local-test");
        assert!(s.card.marks(NOW).contains("event") && s.sampled);
    }
    #[test]
    fn external_open_rearms_the_channel_only_after_three_failures() {
        let mut c = CardChannel::default();
        let mut s = Summary::default();
        // No payload is queued, so the worker cannot open a pipe.
        c.open(Action::Demo, &mut s);
        assert!(c.pipe.is_none());
        for a in [
            Action::Widget,
            Action::Restore,
            Action::Sms,
            Action::Traffic,
            Action::Monitor,
            Action::Advanced,
        ] {
            c.open(a, &mut s);
            assert!(c.pipe.is_some() && c.failures == 0 && c.post_at == 0);
            c.report(false, None);
            c.open(Action::Sms, &mut s);
            assert_eq!(c.failures, 1);
            c.report(true, None);
            assert!(c.connected && c.failures == 0);
            c.post_at = 2000;
            for failure in 1..=3 {
                c.report(false, None);
                assert!(!c.connected);
                assert_eq!(c.pipe.is_none(), failure == 3);
            }
        }
    }
}

//! The UI thread may re-enter a session from a modal editor, tray command,
//! worker notification, or WebView callback. All mutations use short-lived
//! interior borrows. No exclusive Rust reference survives a host call.
mod messages;
mod platform;
mod services;

use super::{Desktop, Status, drive};
use platform::{Platform, Win32};
use services::{Op, Service, Services};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ffi::c_void,
};
use windows_sys::Win32::UI::WindowsAndMessaging::MSG;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Config {
    verification: bool,
    hidden: bool,
    radial: bool,
    notes: bool,
    minimize: bool,
    built_in_music: bool,
    music_widget: bool,
    library: bool,
    music_preferences: bool,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)] // DropSources remains a reserved ABI slot for the native shell.
enum Command {
    Attach,
    Watch,
    Observe,
    Backdrop,
    ResumeLink,
    MusicTimer,
    StartReminders,
    CreateTray,
    LogPath,
    Detach,
    DestroyTray,
    Unwatch,
    StopTimer,
    RefreshDock,
    Scale,
    RunManager,
    ClosePlayer,
    HidePlayer,
    Tools,
    PreviewOff,
    CancelRadial,
    CancelEditor,
    CancelPermission,
    StopReminders,
    HasWindow,
    RequestClose,
    Present,
    PageReady,
    PostNavigation,
    Wake,
    GlassChanged,
    PublishGlass,
    PasteCount,
    DrainLink,
    SetIdle,
    DropSources,
    FeedLyrics,
    Covered,
    DrainMaterial,
    FeedWidgets,
    PlayerCommand,
    PlayerDrain,
    Trace,
}
use Command::*;

#[repr(C)]
struct Host {
    context: *mut c_void,
    service: extern "C" fn(*mut c_void, Service, Op) -> i32,
    command: extern "C" fn(*mut c_void, Command, usize, usize) -> i32,
    slow: extern "C" fn(*mut c_void, *const MSG, f64, f64),
}

#[derive(Default)]
pub(super) struct State {
    services: Services,
    ran: Cell<bool>,
    failed: Cell<bool>,
    opening: Cell<bool>,
    exiting: Cell<bool>,
    awaiting_quit: Cell<bool>,
    visible: Cell<bool>,
    ready: Cell<bool>,
    paused: Cell<bool>,
    covered: Cell<bool>,
    idle: Cell<bool>,
    desired_idle: Cell<bool>,
    navigation: RefCell<Option<String>>,
    traced: RefCell<HashMap<String, String>>,
}

pub(super) struct Session {
    host: Host,
    config: Config,
    state: State,
}

impl std::ops::Deref for Session {
    type Target = State;
    fn deref(&self) -> &State {
        &self.state
    }
}

impl Session {
    fn send(&self, action: Command, arg: usize, len: usize) -> i32 {
        let result = (self.host.command)(self.host.context, action, arg, len);
        if result == i32::MIN {
            self.failed.set(true);
            return 0;
        }
        result
    }

    fn command(&self, action: Command) -> i32 {
        self.send(action, 0, 0)
    }

    fn flag(&self, action: Command, value: bool) {
        self.send(action, usize::from(value), 0);
    }

    fn text(&self, action: Command, value: &str) {
        self.send(action, value.as_ptr() as usize, value.len());
    }

    fn run(&self, platform: &impl Platform) -> i32 {
        if self.ran.replace(true) || self.services.closed.get() {
            return 1;
        }
        let thread = platform.queue();
        if !platform.enter_com() {
            return 1;
        }
        self.send(Attach, thread as usize, 0);
        let tray = !self.failed.get() && self.startup(platform);
        let mut driver = Driver {
            session: self,
            platform,
        };
        let result = if self.failed.get() {
            driver.shutdown(true);
            1
        } else {
            drive(&mut driver, self.config.hidden, tray)
        };
        self.command(DestroyTray);
        self.command(Unwatch);
        self.command(StopTimer);
        platform.leave_com();
        if self.failed.get() { 1 } else { result }
    }

    fn startup(&self, platform: &impl Platform) -> bool {
        // Visibility policy must be attached before restoring a single widget.
        if !self.config.verification {
            self.command(Watch);
        }
        if self.failed.get() {
            return false;
        }
        self.command(Observe);
        self.restore();
        if self.failed.get() {
            return false;
        }
        self.command(Backdrop);
        if !self.failed.get() && !self.config.verification && platform.resume_link() {
            self.command(ResumeLink);
        }
        if self.failed.get() {
            return false;
        }
        self.command(MusicTimer);
        if self.failed.get() {
            return false;
        }
        self.command(StartReminders);
        if self.failed.get() {
            return false;
        }
        let tray = self.command(CreateTray) != 0;
        if !self.failed.get() {
            self.command(LogPath);
        }
        tray
    }

    fn show(&self) -> i32 {
        if self.exiting.get() || self.failed.get() {
            return 1;
        }
        self.opening.set(false);
        self.visible.set(true);
        self.ready.set(false);
        self.paused.set(false);
        self.command(RefreshDock);
        self.command(Scale);
        let result = if self.failed.get() {
            1
        } else {
            self.command(RunManager)
        };
        if self.config.player() {
            self.command(ClosePlayer);
            self.command(HidePlayer);
        }
        self.visible.set(false);
        self.ready.set(false);
        self.flag(Tools, false);
        self.command(PreviewOff);
        self.command(CancelRadial);
        self.command(CancelEditor);
        self.command(RefreshDock);
        result
    }

    fn visibility(&self, visible: bool) {
        self.paused.set(!visible);
        self.flag(Tools, visible && self.ready.get() && !self.exiting.get());
        if visible {
            self.publish();
        } else {
            self.command(CancelPermission);
            self.command(PreviewOff);
            self.command(CancelRadial);
            if self.config.player() {
                self.command(HidePlayer);
            }
        }
    }

    fn close_manager(&self) {
        self.command(CancelPermission);
        self.command(CancelRadial);
        self.command(CancelEditor);
        self.command(RequestClose);
    }

    fn exit(&self, platform: &impl Platform) {
        if self.exiting.replace(true) {
            return;
        }
        self.opening.set(false);
        self.command(CancelPermission);
        self.command(StopReminders);
        self.command(CancelEditor);
        if self.command(HasWindow) != 0 {
            self.command(RequestClose);
        } else {
            // Native editors may consume and repost the quit to this thread.
            self.awaiting_quit.set(true);
            platform.quit();
        }
        self.command(Wake);
    }

    fn foreground(&self) -> bool {
        self.visible.get() && !self.paused.get() && !self.covered.get()
    }

    fn game(&self, idle: bool, covered: bool) {
        let was_idle = self.desired_idle.replace(idle);
        let was_covered = self.covered.replace(covered);
        if idle != was_idle || covered != was_covered {
            self.command(Wake);
        }
    }

    fn drain(&self) {
        if !self.exiting.get()
            && self.command(GlassChanged) != 0
            && self.foreground()
            && self.ready.get()
        {
            self.command(PublishGlass);
        }
        // Only send a count to a visible manager. No previews or acknowledgement
        // of pending settings commands may be generated by this wakeup.
        if !self.exiting.get() && self.foreground() && self.ready.get() {
            self.command(PasteCount);
        }
        if !self.exiting.get() {
            self.flag(DrainLink, self.foreground() && self.ready.get());
        }
        if !self.exiting.get() && self.idle.get() != self.desired_idle.get() {
            let idle = self.desired_idle.get();
            self.idle.set(idle);
            self.flag(SetIdle, idle);
            // Adjust polling, but keep the media session, artwork and current
            // lyric cursor live across a render-only pause.
            self.command(MusicTimer);
            if !idle {
                self.command(FeedLyrics);
            }
        }
        if !self.exiting.get() {
            self.flag(Covered, self.covered.get());
        }
        self.command(DrainMaterial);
        if self.config.player() {
            while !self.failed.get() && self.command(PlayerCommand) != 0 {}
            self.flag(PlayerDrain, !self.idle.get());
        } else if !self.idle.get() {
            self.command(FeedWidgets);
        }
    }
}

struct Driver<'a, P> {
    session: &'a Session,
    platform: &'a P,
}

impl<P: Platform> Desktop for Driver<'_, P> {
    fn status(&self) -> Status {
        let s = self.session;
        let has_work = s.config.hidden || (!s.failed.get() && s.has_work());
        let failed = s.failed.get();
        Status {
            opening: !failed && s.opening.get(),
            exiting: failed || s.exiting.get(),
            awaiting_quit: !failed && s.awaiting_quit.get(),
            has_work,
        }
    }

    fn show(&mut self) -> i32 {
        self.session.show()
    }

    fn pump(&mut self) -> Result<bool, ()> {
        self.platform.pump(self.session)
    }

    fn shutdown(&mut self, quit: bool) -> bool {
        let s = self.session;
        if quit || s.failed.get() {
            s.exiting.set(true);
            s.awaiting_quit.set(false);
        }
        s.command(Detach);
        s.shutdown_services() && !s.failed.get()
    }
}

// ABI for desktop_ffi.h. A session is borrowed by one native State, from its
// construction until all callback producers and component destructors finish.
#[unsafe(no_mangle)]
extern "C" fn lens_desktop_new(host: Host, config: Config) -> *mut Session {
    Box::into_raw(Box::new(Session {
        host,
        config,
        state: State::default(),
    }))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lens_desktop_free(ptr: *mut Session) {
    unsafe {
        drop(Box::from_raw(ptr));
    }
}

#[unsafe(no_mangle)]
pub(super) extern "C" fn lens_desktop_run(session: &Session) -> i32 {
    session.run(&Win32)
}

#[unsafe(no_mangle)]
extern "C" fn lens_desktop_shutdown(session: &Session) -> bool {
    session.shutdown_services()
}

#[repr(C)]
struct View {
    exiting: bool,
    visible: bool,
    ready: bool,
    foreground: bool,
    idle: bool,
}

#[unsafe(no_mangle)]
extern "C" fn lens_desktop_view(session: &Session) -> View {
    View {
        exiting: session.exiting.get(),
        visible: session.visible.get(),
        ready: session.ready.get(),
        foreground: session.foreground(),
        idle: session.idle.get(),
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_desktop_ready(session: &Session) {
    if session.exiting.get() {
        return;
    }
    session.ready.set(true);
    session.flag(Tools, session.visible.get());
    session.publish();
    session.navigate();
}

#[unsafe(no_mangle)]
extern "C" fn lens_desktop_visibility(session: &Session, visible: bool) {
    session.visibility(visible);
}

#[unsafe(no_mangle)]
extern "C" fn lens_desktop_close(session: &Session) {
    session.close_manager();
}

#[unsafe(no_mangle)]
extern "C" fn lens_desktop_exit(session: &Session) {
    session.exit(&Win32);
}

#[unsafe(no_mangle)]
extern "C" fn lens_desktop_tray(session: &Session, action: u32) {
    match action {
        0 => session.open(0, ""),
        3 => session.exit(&Win32),
        _ => {}
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_desktop_game(session: &Session, idle: bool, covered: bool) {
    session.game(idle, covered);
}

#[unsafe(no_mangle)]
extern "C" fn lens_desktop_drain(session: &Session) {
    session.drain();
}

#[cfg(test)]
mod tests;

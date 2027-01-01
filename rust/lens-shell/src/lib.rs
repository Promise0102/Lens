//! Lens Windows process entry and desktop session lifetime.

// The native host and native component tests share one archive. Keep UI
// exports in their own crate so tests never import the desktop entry point.
pub use lens_core;
#[cfg(windows)]
pub use lens_widget_ui;

mod backdrop;

#[cfg(windows)]
mod desktop;

#[cfg(windows)]
mod manager;
#[cfg(windows)]
mod ui;

#[cfg(all(windows, not(test)))]
mod windows;

use std::ffi::OsStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Launch {
    Interactive,
    Tray,
}

fn parse(mut args: impl Iterator<Item = impl AsRef<OsStr>>) -> Option<Launch> {
    let Some(first) = args.next() else {
        return Some(Launch::Interactive);
    };
    let flag = first.as_ref();
    if args.next().is_none() && (flag == "--tray-only" || flag == "-tray-only") {
        Some(Launch::Tray)
    } else {
        None
    }
}

trait Shell {
    type Instance;
    fn claim(&self) -> Result<(Self::Instance, bool), ()>;
    fn activate(&self);
    fn run(&self, hidden: bool) -> i32;
}

fn start(shell: &impl Shell, mode: Option<Launch>) -> i32 {
    let Some(mode) = mode else { return 2 };
    let Ok((_instance, primary)) = shell.claim() else {
        return 1;
    };
    if primary {
        shell.run(mode == Launch::Tray)
    } else {
        if mode == Launch::Interactive {
            shell.activate();
        }
        0
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Status {
    opening: bool,
    exiting: bool,
    awaiting_quit: bool,
    has_work: bool,
}

trait Desktop {
    fn status(&self) -> Status;
    fn show(&mut self) -> i32;
    fn pump(&mut self) -> Result<bool, ()>;
    fn shutdown(&mut self, quit: bool) -> bool;
}

// WebView consumes its own WM_QUIT. Native editors repost it, so an explicit
// quit must still use GetMessage until the thread's queue has been drained.
fn drive(desktop: &mut impl Desktop, hidden: bool, tray: bool) -> i32 {
    let mut result = 0;
    let mut quit = false;
    if !hidden || desktop.status().opening {
        result = desktop.show();
    }
    loop {
        let state = desktop.status();
        if state.opening && !state.exiting {
            result = desktop.show();
        } else if tray
            && !state.opening
            && (!state.exiting || state.awaiting_quit)
            && (hidden || state.has_work)
        {
            match desktop.pump() {
                Ok(true) => continue,
                Ok(false) => quit = true,
                Err(()) => {
                    quit = true;
                    result = 1;
                }
            }
            break;
        } else {
            break;
        }
    }
    if desktop.shutdown(quit) { result } else { 1 }
}

#[cfg(test)]
mod tests;
